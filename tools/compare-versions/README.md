# compare-versions: this checkout's battles against another commit's

A change that should only make pikapro faster must not change a battle.
This plays the same random battles on two versions of the code and compares
everything that comes out: a check for refactoring and performance work.
[Conformance](../../docs/CONFORMANCE.md) is the check against Showdown.

```sh
python3 tools/compare-versions/compare.py                      # against main
python3 tools/compare-versions/compare.py HEAD~1 --battles 20000 --seed 5000000
python3 tools/compare-versions/compare.py --formats gen9doubles,championsvgc --checks
```

It needs cargo and Python 3.12 or later (3.9.17, 3.10.12 and 3.11.4 also
work), and builds in `target/compare-versions`. The first run takes a few minutes
more, for the two builds. The working copy is compared as it is, changes that
aren't committed included.

It exits with 0 if every battle is the same, and with 2 if a build or a run
fails. If battles differ, it exits with 1, says how many in each format, and
shows the first line that differs in a few of them (`--show N`: in how many):

```text
battle:championsvgc:any:7, line 158 of its log:
  base: ... target: Normal, disabled: false }, ...
  this: ... target: Normal, disabled: true }, ...
```

`target/compare-versions/build-this/target/release/compare-versions --show
battle:championsvgc:any:7` prints that battle's whole log. The other version is
in `build-base`; after `--checks`, both programs are in `target/checks`. For an
`env:` battle, add the run's `--seed`.

## What is compared

- **Engine battles** (`battle:FORMAT:KIND:SEED`), `--battles` of each kind per
  format: both sides' requests at every stop, the lists of legal actions,
  every event, the turn and the result.
- **Environment battles** (`env:FORMAT:ENV:BATTLE`), `--envs` environments per
  format: all that `VecEnv` writes at each step (observations, masks, rewards,
  episode ends and the rest). The environment's number picks its settings:
  threads, kind of mask, autoreset, series, open sheets, sides, how switches
  are numbered and how HP is shown. Most have 32 battles. Two in eight have
  1,024: only large steps read battles ahead and write straight into the
  caller's buffers from several threads.

The teams are of two kinds. `legal` ones come from `pikapro-teams`. `any`
ones draw from every species, ability, item and move, legal together or not,
and half of them favour the ones that change the order of the turn, a target
or a type. Keep both: two bugs of the performance work after 0.3.0 (a Curse
re-aimed by Color Change, and Sky Drop) showed up only in `any` battles,
and neither the recorded fixtures nor legal teams reach them.

`--checks` builds both versions with their debug assertions, which work many
shortcuts out the long way too. A battle that panics counts as different
unless it does so in both.

## Limits

- It says that two versions differ, not which one is right. A fix differs too:
  look at the lines it shows.
- `main.rs` is built against both versions, so it can only use what both
  have. If a breaking change stops it from building, change `main.rs` to
  suit both, or compare with a later commit.
- `main.rs` isn't part of the workspace, so CI doesn't build, format or lint
  it. After a change to it, run the comparison.
- Events and moves are compared as their `Debug` text. A renamed field shows
  as a difference in every battle.
- Random choices seldom reach some rules. The recorded fixtures and `cargo
  conformance --target` cover those.
