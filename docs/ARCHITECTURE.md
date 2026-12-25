# Architecture

The engine, the `pikapro` crate, is a battle simulator only, the
counterpart of Pokémon Showdown's `sim/` directory. Showdown's text
formats, the team validator, the player view, the RL environment, the
Python bindings and the servers are separate crates built on top of it.

## Crates and dependency rules

Each crate depends only on the crates above it in this tree, and on
`pikapro-data`, which everything uses:

```
pikapro-data                    static tables (the `legality` feature: learnsets, events)
└─ pikapro                      the engine
   ├─ pikapro-protocol          Showdown's text formats
   │  ├─ pikapro-server         + teams: the battle stream
   │  │  └─ pikapro-showdown-server   + validate: the websocket server (publish = false)
   │  └─ pikapro-view           the player view
   ├─ pikapro-validate          the team validator (data with `legality`)
   │  └─ pikapro-teams          random teams, Showdown's random-battle generator
   ├─ pikapro-rl                + protocol, view, validate, teams
   │  └─ pikapro-py             + server: the Python package (publish = false)
   └─ pikapro-cli               + protocol, validate
pikapro-conformance, pikapro-bench   dev tools over the others (publish = false)
```

`pikapro-py` adds rayon-core, and PyO3 and numpy behind its `python` feature;
`pikapro-showdown-server` adds tokio; `pikapro-bench` adds Criterion.

Rules:

- **No external dependencies** in `pikapro-data`, `pikapro`, `pikapro-protocol`,
  `pikapro-validate`, `pikapro-teams`, `pikapro-server`, `pikapro-view` or `pikapro-rl`.
- **Core never formats text.** It emits typed [`BattleEvent`]s; the protocol
  crate renders them.
- **Core never performs I/O**, reads the clock, or uses thread-locals.

## Core concepts

| concept | type | notes |
|---|---|---|
| Battle | `Battle` | Owns format, state, RNG, pending choices and the event log. `Clone + Send + Sync`. |
| Battle state | `BattleState` | Plain `Copy` data: turn, two `SideState`s, `FieldState`. Cloning it is a snapshot. |
| Player state | `SideState` | Team (in Showdown's order), active slots and their `VolatileCounters`, side conditions, gimmicks used. |
| Pokémon state | `PokemonState` | Species, level, types, stats, HP, status, boosts, move slots, which volatiles are present. |
| Pokémon with its volatile data | `Mon`, `MonMut` | A `PokemonState` and its slot's `VolatileCounters`: what `BattleState::at` and `SideState::active` return. |
| Team (input) | `Team`, `PokemonSet`, `Investment`, `Gender` | What a player registers. Validated once, converted to state once. |
| Move | `pikapro_data::MoveData` + `MoveSlot` | Static data + per-Pokémon PP. |
| Action / choice | `Choice`, `SlotAction`, `Target` | What a player submits. |
| Request | `Request`, `RequestData` | What the battle waits for from a side: team preview, moves, forced switch. |
| Legal actions | `LegalActions` | Per-slot legal actions, joint validation, uniform sampling, enumeration. |
| Turn resolution | `resolve` module | Action queue, speed sort, moves, damage, switching, residuals, faint/win. |
| Battle result | `BattleResult`, `EndReason` | Winner (or tie), reason, turn count. |
| RNG / seed | `BattleRng`, `Seed` | Single randomness source; fast or Showdown-compatible backend. |
| Format / ruleset | `Format`, `Mechanics`, `GameType`, `StatSystem`, `TeamPreview`, `Gimmicks`, `Clauses` | Plain data. Mechanics branch on fields, never on format names. |

### Lifecycle

```
Battle::new(format, [team1, team2], options)
  ├─ validate teams, build SideStates (stats, PP, level rule)
  ├─ team preview? ── yes ─► requests = [TeamPreview; 2]
  └─ no ─► start: switch in leads, turn 1, requests = [Move; 2]

loop:
  battle.request(side) / battle.legal_actions(side)
  battle.submit(side, choice)   # validated; rejected choices change nothing
  └─ when every non-Wait side has submitted: resolve synchronously
       ├─ TeamPreview ─► reorder/truncate teams, start
       ├─ Move        ─► queue + speed sort, run actions, residual, faints,
       │                 then ForceSwitch requests or next turn
       └─ ForceSwitch ─► switch in replacements, next turn
until battle.result() is Some
```

### Turn resolution mirrors Showdown

`resolve/` ports Showdown's control flow, down to the order of random
draws, which is what makes the engine match it exactly
([CONFORMANCE.md](CONFORMANCE.md)):

- **A persistent action queue** (`resolve/queue.rs`, Showdown's
  `battle-queue.ts`). Team picks, switches, gimmicks, moves and the start
  and end of turn are queued actions with Showdown's `order` values,
  committed with `addChoice` and sorted with `speedSort`.
- **`commitChoices` → `turnLoop` → `runAction`** (`resolve/mod.rs`),
  including Showdown's end-of-action processing.
- **Target selection** (`resolve/targeting.rs`).
- **The move pipeline** (`resolve/moves.rs`): `runMove` → `useMove` →
  `trySpreadMoveHit`.
- **The event system** (`resolve/events.rs`): Showdown's `runEvent` /
  `singleEvent` / `eachEvent` without its dynamic dispatch, finding and
  sorting handlers in Showdown's order.

Each family of mechanics has a module in `resolve/`, called by the move
pipeline at Showdown's call sites. Anything data can express is read from
`MoveData`; `MoveData::unmodelled` names what needs code.

Team positions swap on every switch, like Showdown's `side.pokemon`.
`PokemonState::id` is the stable identity (the registration index) that
queued actions and consumers such as RL observations should key on.

### Hidden information

`BattleState` and `BattleEvent` are omniscient. `pikapro-protocol`'s
`Renderer` takes a `Perspective` (omniscient, a player, or spectator) and
shows foe HP as percentages, as Showdown does. `pikapro-view` builds each
player's view from the typed events and the player's own request, never
from the state, and the encoders in `pikapro-rl` read only that view.

## Performance design

- **No heap in state.** Teams, move slots and the action queue are
  fixed-capacity inline `StackVec`s, a slot's legal actions are a bit set
  (`SlotActions`), and `BattleState` is `Copy`. A new battle starts as a copy
  of a blank one that is built once.
- **Volatile data belongs to the slots.** The order, durations and data of
  the volatiles (230 bytes) are `SideState::volatile_counters`, one per
  active slot: a Pokémon off the field has none. Switching out resets them,
  Ally Switch swaps them with the two Pokémon, and Baton Pass copies them all
  (`copy_volatiles` in `resolve/order.rs`): a new field that must not be
  passed on has to be restored there.
- **`PokemonState` is in the order of use** (`#[repr(C)]`): what every step
  reads of a benched Pokémon comes first. Put a new field beside the ones it
  is read with.
- **Compact IDs.** Species, moves, abilities and items are `u16` indices into
  `&'static` tables.
- **Integer-only math.** `clippy::float_arithmetic` is denied in core and data.
- **Optional logging.** `BattleOptions::without_events()` turns the event log
  into a no-op branch for training runs.
- **Parallel by battle.** `Battle` is `Send + Sync` with no shared mutable
  state; run one battle per thread.
- **Search-friendly.** `Battle::clone()` is a full snapshot;
  `Battle::fork(seed)` clones with a new RNG stream.
- **Legal actions once per request.** They are computed when a request is
  issued and cached on the `Battle`.
- **Work nobody asks for is skipped.** Most events and move hooks of a turn
  have no handler. Cheap tests find that out: masks of the events that
  something on the field handles (`MasksMemo` in `resolve/events.rs`), and a
  table of the steps each move has code of its own for (`resolve/own.rs`). A
  skipped event still makes the random draws Showdown makes.
- **Debug builds check most shortcuts.** They also take the long way on a copy
  of the battle and compare. Do that for every new one: it has caught a real
  parity bug.
- **Queued actions keep their priority.** Showdown works out the priority and
  speed of every queued action again before each move. Here an action has a
  `mark` while nothing its priority depends on has changed. If all have one
  and the speeds are the same, only the random draws of that refresh are made
  (`refresh` and `mark` in `resolve/queue.rs` have the exact rules). So change
  a queued action only through `Queue::change`, and call `Queue::forget` when
  a Pokémon changes slots.
- **No branch where the CPU guesses badly.** Which Pokémon is faster or which
  slots are filled is close to a coin flip, and a wrong guess costs as much as
  50 instructions. Such tests are arithmetic or a table instead. Where the
  compiler would turn one back into a branch, `core::hint::black_box` stops
  it, and a comment says so.
- **Results aren't copied right after they are written.** Reading a struct
  back while its fields are still being written makes the CPU wait. Small
  results are returned in a register (`Relay`, `ActionSpeed`); larger ones
  are written where the caller keeps them.
- **Battles are read ahead when they outgrow the caches.** `VecEnv` reads the
  next battle's memory (`warm`) before its step, so that it arrives together
  and not piece by piece. A large new field belongs in `warm`.
- **Each thread keeps its own battles.** It gets the same ones in every call,
  so they stay in its core's cache; a thread that finishes early helps the one
  with the most left (`Claims` in `pikapro-rl/src/pool.rs`). The Python
  package runs large steps on a thread pool it keeps between steps
  (`StepThreads`).
- **Episodes restart in place.** `Env::restart` writes the next battle over
  the old one. It keeps the old one's state to put back if the start fails.

What was tried, kept and dropped, with measurements, is in the
[performance journal](PERF_JOURNAL.md).

## Data

`tools/datagen` generates the tables from Pokémon Showdown, at the
version the conformance oracle uses ([its README](../tools/datagen/README.md)).
`pikapro_data::gen9` and `pikapro_data::champions` share one ID space, so
the constants work with either; `Format::dex` selects one. IDs are
append-only across Showdown versions: the ID ledgers
(`crates/pikapro-data/src/ids/`) fix every ID given out, and new entries
go at the end. `MoveData`
represents Showdown's move fields structurally, and
`MoveData::unmodelled` lists by name what it cannot represent, which the
engine implements by hand. The generated files are never edited by hand.

[`BattleEvent`]: ../crates/pikapro/src/event.rs
