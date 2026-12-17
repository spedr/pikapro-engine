# Observations

An observation is one float vector per player, written by an encoder
from the player's view. Two ship: `"basic"`, and `"basic_ids"` (`basic`
followed by identity tokens). For features of your own, write a function
over `BattleView` in Python, or an encoder in Rust.

```python
import pikapro.rl as rl

env = rl.VecEnv("championsvgc", n=64, masks="joint")   # observation="basic"
out = env.reset(seed=0)
out.obs.shape                     # (64, 2, 1688) float32: 2 is the player
env.observation["columns"][:4]    # ['own0.present', 'own0.active', 'own0.fainted', 'own0.hp']
```

Each player's observation is ego-centric: its own Pokémon first
([rows](concepts.md#actions-and-rows)). A built-in opponent's row is
zeros unless the environment is made with `observe_builtin=True`.

## The `basic` vector

1,688 values per player, the same in every format. Flags and numbers
near 0 to 1, with no ids, for a plain network.
`env.observation["columns"]` names every value: `own0.hp`,
`foe3.move1_base_power`, `own_side.spikes`, `field.weather_rain`.

| block | values |
|---|---|
| 12 Pokémon rows (own, then foe; 136 each) | `present`, `active`, `fainted`, `hp` (fraction), `status_*` (6), `boost_*` (7, stage / 6), `type_*` (18), `gimmick` (Mega Evolved or Terastallized), then 4 moves |
| each move (25) | `known`, `base_power` (/ 200), `type_*` (18), `physical`, `special`, `status`, `pp` (fraction left), `disabled` |
| 2 sides (18 each) | `team_size` (/ 6), `fainted` (over the team size), `gimmick_used`, one value per side condition (layers over its maximum) |
| field (20) | `weather_*` (7), `terrain_*` (4), `trick_room`, `gravity`, `magic_room`, `wonder_room`, `turn` (min(turn, 100) / 100), `request_*` (4: wait, team preview, move, forced switch) |

Unknown is 0: a foe's unrevealed moves have `known` 0. A foe's `hp` is
the shown percentage, and 1 before any HP was shown. In a best-of series
it encodes each game alone; the score is in `Step.series`.

## The `basic_ids` vector

`basic` says what a Pokémon's moves *do* (types, base power, category) but
never *which* species, ability, item or move it is: two sets with the same
typing and similar moves look the same, and items and abilities aren't in
it at all. `"basic_ids"` keeps every `basic` value at the same offset and
appends 88 integer tokens per player, for a network with embedding
tables:

```python
env = rl.VecEnv("championsvgc", n=64, observation="basic_ids")
out = env.reset(seed=0)
out.obs.shape                     # (64, 2, 1776) float32
start = env.observation["id_start"]          # 1688: the tokens run to the end
dense = out.obs[..., :start]                 # exactly the basic vector
ids = out.obs[..., start:].astype(np.int64)  # exact: every token is < 2**24
rows = ids[..., : 12 * 7].reshape(64, 2, 12, 7)   # own 0..5, foe 0..5
slots = ids[..., 12 * 7 :].reshape(64, 2, 2, 2)   # (own, foe) x (slot 0, 1)
```

| block | values |
|---|---|
| 12 Pokémon rows (own, then foe; 7 each) | `species_id`, `ability_id`, `item_id`, `move0_id` .. `move3_id` |
| 2 sides (own, then foe; 2 each) | `slot0_row`, `slot1_row`: 1 + the row in that active slot, 0 if empty (or the format has no such slot) |

The rows and the move slots are `basic`'s: `own2.move1_id` is the move
whose facts are `own2.move1_*`. A token is:

| token | meaning |
|---|---|
| 0 (`pad`) | no Pokémon in this row |
| 1 (`unknown`) | not revealed yet: a foe's ability, item or move |
| 2 (`none`) | known to be nothing: no item (none held, or lost, consumed or knocked off), an empty move slot |
| 3 + id (`offset` + id) | the dex entry `id` |

`env.observation["id_tokens"]` holds these four numbers. The id is the
entry's index in `pikapro.names(table, format)` (`table` is `"species"`,
`"abilities"`, `"items"` or `"moves"`), so an embedding with
`len(pikapro.names(table, format)) + 3` rows covers every token:

```python
import pikapro

vocab = {t: len(pikapro.names(t, "championsvgc")) + 3 for t in ("species", "abilities", "items", "moves")}
name = pikapro.names("items", "championsvgc")[rows[0, 0, 0, 2] - 3]   # own row 0's item, if >= 3
```

**Ids are stable across releases.** They come from the append-only
ledgers in `crates/pikapro-data/src/ids/`: a Showdown re-pin appends new
species, moves, items and abilities at the end and never renumbers or
removes one. A model trained on one release keeps its embeddings in a
later one; grow each table to the new vocabulary and only the new rows
are untrained. Gen 9 and Champions share one id space.

Like `basic`, it is what the player knows: its own Pokémon exactly
(the ones left out at team preview too), a foe's species from team
preview, and its ability, item and moves as the log reveals them (all of
them from an Open Team Sheet). The species is the one shown now (a Mega
Evolution's forme once it has evolved); a Transformed Pokémon's own move
slots hold the moves it copied, as its request does. Under Illusion a foe
row shows what the log credits to it, as Showdown's client does.

## Your own features in Python

`env.view(i, player)` is the player's view as a `BattleView`: what it has
seen, with poke-env's names
([API reference](api.md#class-pikaprorlbattleview)). `rl.embed_all(env,
fn)` calls `fn(BattleView)` for every battle and stacks the results:

```python
import numpy as np

def embed(view):
    """The HP fraction of the six own and six foe rows."""
    mons = list(view.team.values()) + list(view.opponent_team.values())
    hp = [m.current_hp_fraction for m in mons]
    return np.array(hp + [0.0] * (12 - len(hp)), dtype=np.float32)

x = rl.embed_all(env, embed)      # (64, 12)
```

It costs Python per battle per step.
[`examples/custom_encoder.py`](../../crates/pikapro-py/examples/custom_encoder.py)
is a fuller one. On a server, `ChannelSession.view` is the same
`BattleView`.

## Your own encoder in Rust

An encoder runs on the environment's worker threads, with no Python per
step. Implement `pikapro_rl::encode::Encoder`:

```rust
pub trait Encoder: Send + Sync {
    fn size(&self) -> usize;
    fn encode(&self, view: &PlayerView<'_>, tables: &Tables, out: &mut [f32]);
}
```

It reads a view, never a battle, so it can't leak hidden information.
`ViewCtx::new(view, tables)` resolves the view into rows, and
`ctx.mon(side, row)` gives a `MonRef` with the facts as the player knows
them: `species`, `hp_frac`, `status`, `types`, `moves` (slots with PP,
uses, disabled), `item`, `ability`, `nature`, `exact_stats` and `boosts`.
`ctx.active_in(side, slot)` gives the Pokémon in a slot. `Tables` has the
format's dex and `move_facts`, `species_types` and `effect16` (type
effectiveness). `PlayerView::series` has the score and the earlier
games' records in a best-of series.

[`encode/basic.rs`](../../crates/pikapro-rl/src/encode/basic.rs) is a
complete encoder to copy;
[`encode/ids.rs`](../../crates/pikapro-rl/src/encode/ids.rs) extends it
(`Basic::write` writes `basic` from a `ViewCtx` already resolved, so an
encoder that adds to it resolves the view once). Pass yours as
`EnvConfig::observation` (`Observation::new(MyEncoder)`). To use it from
Python, add its name to `observation_arg` in
`crates/pikapro-py/src/rl.rs` and build the package from source
([install](install.md)).

## Layout versions

A trained model depends on which integer means which action.
`pikapro.ACTION_SPACE_VERSION` versions the action indexing
([actions](concepts.md#actions-and-rows)); a bump is a breaking change.
Store it with a checkpoint, along with the format and the observation's
`columns` (with `basic_ids`, the vocabulary sizes too), and compare them
when you load it:

```python
import pikapro

LAYOUT = {"actions": pikapro.ACTION_SPACE_VERSION, "columns": env.observation["columns"]}
```
