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

`pikapro-py` adds PyO3 and numpy behind its `python` feature;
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

- **No heap in state.** Teams, move slots and action lists are fixed-capacity
  inline `StackVec`s, and `BattleState` is `Copy`. A new battle starts as a
  copy of a blank one that is built once.
- **Volatile data belongs to the slots.** The order, durations and data of
  the volatiles (230 bytes) are `SideState::volatile_counters`, one per
  active slot: a Pokémon off the field has none. A switch out resets them
  and Ally Switch swaps them with the team positions. Baton Pass copies them:
  what it must not pass is kept out or reset there.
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
- **Work is skipped when nothing asks for it, and checked in debug builds.**
  Most hooks and events of a turn have no taker. An event nothing on the field
  handles is told from masks (`MasksMemo` in `resolve/events.rs`) and draws
  only what its sort would; `resolve/own.rs` has, per move, the steps the move
  has code for; `nothing_in_the_way` asks once what five steps before a hit
  would each ask every target. For shortcuts like these, debug builds also
  take the long way on a copy and compare. Keep that for every new one: it has
  caught a real parity bug.
- **Queued actions keep what was worked out.** Showdown works out the priority
  and speed of all queued actions again before each move. Here each action has
  a mark that says what that would give, and the refresh is skipped while all
  have one (`mark` in `resolve/queue.rs`, which lists the rules). Change a
  queued action only through `Queue::change`, and call `Queue::forget` when a
  Pokémon changes slots.
- **Hard-to-predict tests are arithmetic.** Which Pokémon is faster, how many
  tie or which slots are filled is close to a coin flip, and a wrong guess
  costs as much as 50 instructions. Sorts give each entry its rank, flags come
  from tables, and draws nobody reads go through `BattleRng::skip_if`. The
  compiler turns some of this back into branches; `core::hint::black_box` on
  the mask stops it, and the comments say where.
- **Small structs are written where they are read.** A struct written field by
  field and copied at once stalls the CPU until the writes reach the cache.
  Small results are returned in a register (`Relay`, `ActionSpeed`), larger
  ones written into the caller's place.
- **Battles are read ahead when they outgrow the caches.** `VecEnv` reads one
  field of each cache line of the next battle (`warm`) before its step, so the
  misses overlap. A new field on a line of its own belongs in `warm`.
- **Threads own their shards.** Each thread of the pool runs its own battles
  and steals only once it runs out (`Claims` in `pikapro-rl/src/pool.rs`), so
  a battle stays in one core's cache. The Python package runs large steps on
  threads that last (`StepThreads`).
- **Episodes restart in place.** `Env::restart` writes the next battle over
  the old one, and keeps a copy to put back if the start fails or panics.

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
