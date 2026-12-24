# Performance journal

A working log of the performance hunt on this branch
(`claude/pikapro-engine-perf-g973jd`). Newest results are in "Ideas tried".

- **Starting commit:** `bd86e07` (main, "Port Showdown's Champions changes up
  to 7aa073f and move the pin (#3)").
- **Goal:** training throughput. In order: VecEnv stepping with both players
  observed, battle simulation (championsvgc first), then the player view, the
  basic encoder, legal actions, fork, battle construction; 1 and 4 threads.
- **Rules kept:** bit-identical results and draws, no `unsafe`, no floats and
  no dependencies in the core crates, the basic observation's columns and the
  action indexing as they are, no evidence re-recorded,
  `benches/insns-baseline.txt` untouched (this machine is Ubuntu 24.04).

## Machine

4 vCPU Intel Xeon (Firecracker VM, shared), 48 KB L1d, 64 KB L1i, 2 MB L2 per
core. Random read latency measured with a pointer chase: 5.7 ns at 1 MB, 32 ns
at 4 MB, 95 ns at 16 MB, 165-200 ns from 30 MB on: so the usable share of the
L3 cache is about 10-16 MB. A sequential sweep costs 2-5 ns per line at any
size. No hardware counters (`perf` can't be installed, and the VM has no PMU).

## How to reproduce the measurements

- **Instruction counts:** in an untouched worktree of `bd86e07`,
  `cargo bench-insns check --save base.txt`; then on the branch
  `cargo bench-insns check --baseline base.txt`.
- **Wall clock:** the VM's neighbours make a core run in two modes (alone, or
  sharing its hyperthread: 30% slower), switching every few hundred
  milliseconds, so single runs differ by ±20%. What works: keep the old and
  the new binary alive side by side, let them take turns running one pass over
  *identical* work (same seeds, replayed actions; 20-300 ms), restart both
  four times (page placement), and report
  - `med`: the median of the pairs' ratios, with quartiles and wins, and
  - `best`: the ratio of the sums, over the work items of a pass, of each
    item's shortest time (the uncontended speed).

  The same binary against itself gives `best` within 0.5% up to n = 128, and
  within 2.5% at n = 1024 (4 s per binary).
- **Where the time goes**, without hardware counters: a small preloaded library
  that samples the instruction pointer every 97 us (see 21), callgrind with
  branch and cache simulation, a branch model calibrated against this CPU
  (see 38), and valgrind's `lackey` for a map of the lines a step touches (see 55).
- **Signs.** For times, `+` is faster and `-` is slower: main's or the parent's time
  over the new one's, less 1 (swapping the binaries turns +54.7% into -35.1%). For
  instructions it is the change in the count, so `-` is less work.
- Workloads: `env/F:T:N` is `VecEnv::step` with both players external and
  observed, `N` battles, `T` threads, replayed mask-legal actions; `battle/F`
  is `pikapro_bench::play` with the sample teams, `sets/F` with `set_teams`.

## Result: main (`bd86e07`) against the code of `74826a9`

**Python package** (`pikapro.rl.VecEnv`, plain wheels, both players observed,
`basic` observation, random actions, the sample teams; steps a second, medians;
pairs taking turns on the same seeds):

| format | n | threads | main | branch | med [quartiles] | wins |
|---|--:|--:|--:|--:|--:|--:|
| championsvgc | 64 | 1 | 120,615 | 199,136 | +66.1% [+61.8, +68.6] | 141/141 |
| championsvgc | 256 | 1 | 115,776 | 182,539 | +57.2% [+51.1, +65.8] | 130/130 |
| championsvgc | 1024 | 1 | 87,947 | 163,182 | +85.9% [+77.2, +100.3] | 116/116 |
| championsvgc | 64 | 4 | 264,141 | 385,943 | +47.7% [+40.8, +54.9] | 299/299 |
| championsvgc | 256 | 4 | 297,708 | 494,458 | +67.8% [+57.4, +79.2] | 348/348 |
| championsvgc | 1024 | 4 | 267,429 | 453,157 | +74.4% [+55.7, +93.1] | 353/353 |
| championsvgc | 4096 | 4 | 294,432 | 516,525 | +74.5% [+61.0, +84.1] | 646/646 |
| gen9singles | 64 | 1 | 195,499 | 291,282 | +47.8% [+43.6, +52.6] | 208/211 |
| gen9singles | 1024 | 1 | 116,702 | 228,821 | +96.4% [+84.0, +118.6] | 161/161 |
| gen9singles | 1024 | 4 | 482,636 | 826,349 | +67.2% [+40.4, +99.0] | 611/611 |

**Rust, plain builds** (workloads as above; the 4-thread ones on the Python
package's lasting threads), and **PGO against PGO** (with the threads
`EnvConfig::new` starts):

| workload | threads | plain: best | plain: med [quartiles] | wins | PGO: med [quartiles] |
|---|--:|--:|--:|--:|--:|
| VecEnv championsvgc, n = 16 | 1 | +67.4% | +67.3% [+52.9, +83.3] | 306/308 | +68.1% [+63.5, +73.9] |
| VecEnv championsvgc, n = 256 | 1 | +68.2% | +64.3% [+61.0, +66.3] | 83/83 | |
| VecEnv championsvgc, n = 1024 | 1 | +101.8% | +83.9% [+75.2, +92.3] | 58/58 | +88.2% [+79.6, +105.0] |
| VecEnv gen9singles, n = 16 | 1 | +47.2% | +46.8% [+42.4, +50.8] | 1180/1199 | +46.4% [+34.1, +58.7] |
| VecEnv gen9singles, n = 1024 | 1 | +101.8% | +84.0% [+53.0, +104.0] | 47/47 | |
| VecEnv championsvgc, n = 16 | 4 | +47.2% | +45.7% [+42.5, +48.9] | 642/660 | |
| VecEnv championsvgc, n = 256 | 4 | +72.8% | +57.5% [+55.1, +62.8] | 96/96 | |
| VecEnv championsvgc, n = 1024 | 4 | +82.8% | +78.1% [+70.4, +88.7] | 91/91 | +57.1% [+46.5, +66.1] |
| VecEnv championsvgc, n = 4096 | 4 | +81.2% | +65.0% [+60.1, +73.7] | 134/134 | |
| VecEnv gen9singles, n = 1024 | 4 | +68.6% | +54.4% [+43.6, +68.6] | 90/90 | |
| battle/championsvgc | 1 | +54.6% | +53.4% [+39.2, +72.1] | 126/126 | +51.5% [+41.7, +61.7] |
| battle/gen9vgc | 1 | +48.4% | +45.8% [+34.2, +59.8] | 267/273 | |
| battle/gen9ou | 1 | +46.4% | +46.5% [+35.8, +53.9] | 147/154 | +38.1% [+28.3, +45.8] |
| battle/gen9doubles | 1 | +49.9% | +46.7% [+37.1, +57.6] | 154/159 | |
| battle/gen9singles | 1 | +39.3% | +38.1% [+32.4, +44.1] | 123/127 | |
| battle-sets/championsvgc | 1 | +43.7% | +44.2% [+33.2, +62.1] | 134/138 | +37.9% [+33.0, +41.6] |
| battle-events/championsvgc | 1 | +54.1% | +51.6% [+40.8, +66.6] | 102/104 | |
| `Battle::new` championsvgc | 1 | +29.7% | +29.5% [+19.4, +39.4] | 978/1106 | +33.4% [+29.5, +37.9] |
| `Battle::fork` championsvgc | 1 | +31.2% | +29.0% [+17.7, +40.1] | 462/509 | +32.4% [+28.9, +39.6] |

**Instructions** (`cargo bench-insns check`, Ubuntu 24.04, so not comparable with
`benches/insns-baseline.txt`):

| workload | main | branch | change |
|---|--:|--:|--:|
| battle/championsvgc | 384,428,185 | 314,365,589 | -18.23% |
| battle/gen9vgc | 343,828,031 | 285,668,606 | -16.92% |
| battle/gen9ou | 791,413,021 | 622,826,903 | -21.30% |
| battle/gen9doubles | 606,960,932 | 502,122,683 | -17.27% |
| battle/gen9singles | 979,802,645 | 796,865,760 | -18.67% |
| battle-events/championsvgc | 198,193,222 | 163,022,933 | -17.75% |
| battle-sets/championsvgc | 251,681,732 | 211,649,077 | -15.91% |
| fork/championsvgc | 10,605,685 | 7,888,283 | -25.62% |
| legal/championsvgc | 2,699,135 | 2,209,990 | -18.12% |
| legal/gen9vgc | 2,907,945 | 2,195,080 | -24.51% |
| legal/gen9ou | 2,116,915 | 1,573,900 | -25.65% |
| legal/gen9doubles | 3,376,845 | 2,456,100 | -27.27% |
| legal/gen9singles | 2,020,755 | 1,453,700 | -28.06% |
| request/championsvgc | 10,294,221 | 10,025,824 | -2.61% |
| render/omniscient | 9,921,016 | 9,921,462 | +0.00% |
| render/p1 | 9,944,893 | 9,945,339 | +0.00% |
| render/spectator | 9,811,932 | 9,812,378 | +0.00% |
| view/championsvgc | 3,296,995 | 3,268,622 | -0.86% |
| encode-basic/championsvgc | 2,449,411 | 1,665,813 | -31.99% |
| vec-env/championsvgc | 285,333,120 | 230,125,508 | -19.35% |
| vec-env/gen9singles | 174,371,848 | 141,198,366 | -19.02% |
| vec-env-actions/championsvgc | 288,214,077 | 225,725,420 | -21.68% |
| overlay/championsvgc | 7,561,532 | 4,976,662 | -34.18% |
| construct/championsvgc | 3,389,758 | 2,817,956 | -16.87% |
| construct/gen9vgc | 3,234,758 | 2,682,956 | -17.06% |
| construct/gen9ou | 3,297,358 | 2,769,956 | -15.99% |
| construct/gen9doubles | 7,601,368 | 6,772,551 | -10.90% |
| construct/gen9singles | 5,099,063 | 4,457,846 | -12.58% |
| import/championsvgc | 23,927,346 | 24,004,111 | +0.32% |

## Checks on the final code (`74826a9`; only text changed after it)

- rustfmt, clippy, the dependency rule, notices, docs: clean.
- Rust: 769 tests passed, 0 failed, 1 ignored (golden replays, determinism and doc
  tests among them). All 1,841 recorded files (fixtures, `insns-baseline.txt` and
  the rest that isn't source or text) are byte for byte main's; no digest or
  tolerance was changed, and no test was removed (14 Rust and 2 Python ones are
  new). Tests that use a changed API follow it with the same expected values; the one
  expectation that changed is a layout: `volatiles_hold_every_flag` pinned
  `Volatiles` at 96 bytes and now pins 16, and 80 for the order (`fd82e0f`).
- Python, editable build and released wheel: 683 passed, 21 skipped, 1 failed each:
  `test_a_redirect_never_sends_the_token_in_clear_to_another_machine`, which fails
  on main too in this sandbox (its proxy). Skipped: tests that need torch,
  stable_baselines3 or poke_env, and those against a real Showdown server.
- Live Showdown conformance (`tools/showdown-oracle`): 60 battles in each of
  championsvgc, championsbss, gen9singles, gen9doubles, gen9vgc and gen9ou, 46,590
  choice probes, the view and the channel checks: 0 failed.
- 300 battles in each of several formats, every event and list of legal actions
  hashed: the same as main's.

**Not possible here, to be run by the maintainer:** `cargo bench-insns update` on
Ubuntu 22.04 (every improved workload is outside the baseline's 2%), timings on
Apple Silicon and ARM64 (nothing here was measured on either), PGO wheels from
Python (`tools/pgo_wheel.py`), `docs/python/gen_api.py --check`, and
`pytest --real-showdown`.

## Profile of the starting commit (championsvgc, both players observed)

Best-case ns per battle step, 1 thread, by phase:

|    n | engine | view | overlay | encode | masks | other | total |
|-----:|-------:|-----:|--------:|-------:|------:|------:|------:|
|   16 |   4642 |  480 |     366 |   1225 |   161 |   166 |  7039 |
|  128 |   5057 |  535 |     401 |   1522 |   177 |   203 |  7895 |
| 1024 |   7032 |  904 |     669 |   2783 |   212 |    98 | 11699 |

- About 62,000 instructions per step at an IPC near 3 when the data is cached:
  63% engine, 19% encoder, 5% tracker, 6% overlay.
- **At n = 1024 a step takes 60% longer than at n = 16, with the same
  instructions.** That is cold data: a battle's state (13.4 KB) and its two
  observation rows (13.4 KB) come from memory, line by line.
- A step touches about 158 of the 211 cache lines of an `Env<EnvSlot>`; of the
  rest, 34 are the two team slots Champions never fills.
- The turn loop misses the L1 instruction cache about 2,000 times per step
  (240 KB of code run by 100 battles, 131 KB of it hot).

## Profile of the last commit (championsvgc, both players observed)

Best-case ns per battle step, 1 thread, by phase, both binaries in one run:

|    n | | engine | view | overlay | encode | masks | other | total |
|-----:|-|-------:|-----:|--------:|-------:|------:|------:|------:|
|   16 | main | 4656 | 476 | 364 | 1217 | 158 | 162 | 7033 |
|   16 | branch | 2911 | 380 | 206 | 597 | 100 | 114 | 4307 |
| 1024 | main | 7063 | 890 | 657 | 2842 | 211 | 98 | 11761 |
| 1024 | branch | 3337 | 456 | 229 | 528 | 182 | 61 | 4793 |

(At n = 1024 the read-ahead is in the total only by what it takes, 28.8% of the
time: 15.1% reads the observation rows, 9.5% the battle.)

Time by function (sampled every 97 us):

- n = 16: the encoder 10.7% (16.7% in gen9singles), `memset` and `memcpy` 5.9%,
  `run_queue` 5.7%, `each_update` 3.5%, `spread_move_hit` 3.2%, the tracker's
  `apply` 3.1%, `use_move` 2.8%, the queue's refresh 2.4%, then nothing above
  2.4%. No line of this project's code takes more than 1.3%.
- battle/championsvgc: `run_queue` 8.2%, `each_update` 6.2%, `spread_move_hit`
  5.1%, `use_move` 4.1%, the queue's refresh 4.0%, `resolve_action_parts` 3.8%.

What it is made of: an IPC near 3, some 56 mispredicted branches a step (119
before idea 38, 56 after 43; spread thin; by a branch model calibrated on this
CPU), 8% of the time
on instructions right after a load (3.4% on wide loads).

**What was looked at and not tried, each worth half a percent or less by its
share of the profile:** an accuracy step with one event mask (0.4% of the
instructions), a "plain move" flag for `run_move_effects` (0.2 to 0.5%), a move's
target stored resolved (0.25%), one copy less of `MoveData` (0.4%), the two side
rows of an observation written once for both players (0.3%; nothing else in the two
observations is the same), teams prepared for `set_teams` (0.8% of
battle-sets only).

**What would need a decision:** see "Proposals" below.

## The last five ideas, side by side

54 to 58 were tried one after the other on the last kept code change (`74826a9`)
and first timed on different sets of workloads. This is all five on the same ones:
binaries taking turns, median of the pairs, every run listed. "Control" is the
unchanged source built a second time, so it shows what the bench can't tell from 0.
A `+` is a gain and a `-` a loss, so only a `+` could make an idea worth 1%.

| workload | threads | 54 | 55 | 56 | 57 | 58 | control |
|---|--:|--:|--:|--:|--:|--:|--:|
| VecEnv championsvgc, n = 16 | 1 | +0.21% | -0.31% | -0.35% | -0.10% | +0.53% | |
| VecEnv championsvgc, n = 1024 | 1 | +0.12, -1.02, -2.17% | -0.98, -2.42, -0.02% | -1.19, -3.37, +0.94% | -0.11, -2.02, -1.31% | -1.52, -0.29, -0.25% | -0.79% |
| VecEnv gen9singles, n = 16 | 1 | -0.29% | +0.13% | -0.60% | -0.03% | -0.10% | |
| VecEnv championsvgc, n = 64 | 4 | -0.39% | -0.24% | +0.23% | +0.15% | +0.08% | |
| VecEnv championsvgc, n = 1024 | 4 | -0.39% | -0.87% | -0.45% | +0.58% | +0.14% | |
| VecEnv championsvgc, n = 4096 | 4 | +0.82% | +0.66% | -0.50% | -0.16% | -0.04% | |
| VecEnv gen9singles, n = 4096 | 4 | | | +0.08, +0.63% | | | +0.30, -0.17% |
| battle/championsvgc | 1 | +0.09% | +0.12% | +0.43% | +0.03, +0.51, -0.27% | -0.11% | +0.49, +0.08% |
| battle/championsvgc | 4 | -0.28% | +0.70% | -0.08% | -0.35% | +0.09% | |
| battle/gen9vgc | 1 | -0.01% | +0.09% | +0.31% | +0.71% | +0.14% | |
| battle/gen9ou | 1 | -0.44% | +0.30% | -0.14% | +0.94, +0.28, +0.71% | +0.89, +0.06, +0.18% | |
| battle/gen9doubles | 1 | -0.13% | +0.12% | +0.42% | +0.64% | +0.16% | |
| battle/gen9singles | 1 | -0.22% | -0.09% | +0.17% | +0.68% | +0.42% | |
| battle-sets/championsvgc | 1 | +0.31% | -0.08% | +0.14% | -0.58% | -0.13% | |
| `Battle::fork` | 1 | -0.48, -0.19% | -0.92, +0.79% | +0.57, -0.26% | -3.57, -0.93% | -0.84, -0.83% | -0.95% |
| `Battle::new` | 1 | +1.27, +3.03% | +0.61% | +1.10, +1.63% | -0.26% | +0.74% | +1.03% |

Instructions of player view, basic encoder, legal actions and fork: +0.00% for all
five, so those have nothing to gain (58 changes how the environment writes its
masks, not `legal/*`: that phase takes 5 to 6% less at n = 16 and 10 to 19% less at
n = 1024, which is 0.1% and 0.3 to 0.7% of a step).

**`Battle::new` needed a closer look**, being over 1% for 54 and 56 (54 again at
+2.39% against the second build of the same source). But 54 runs exactly the same
instructions there (2,817,956 with and without it in championsvgc): what it skips
is in the hit loop, which a new battle doesn't reach. So both sides were linked
with the order of all functions shuffled (lld's `--shuffle-sections`, fixed seeds,
every seed counted, two runs each, median of the pairs):

| idea | placements | per placement | mean | 95% interval |
|---|--:|---|--:|---|
| 54 | 16 | -0.93% to +1.67% | +0.24% | -0.18% to +0.66% |
| 56 | 8 | -2.87% to +0.47% | -1.27% | -2.27% to -0.27% |

(54 was at +0.42%, -0.30% to +1.14%, after the first 8; the other 8 were added
once, to narrow that.) The 3% was where the linker put that one binary's code.
**Learned:** on something as short as `Battle::new` (0.8 us) placement alone moves
one binary by up to 3%, so a gain below that needs the comparison over shuffled
links. The gains credited there to 16 and 19 (+7% and +14%) are well above it.

**The largest losses in the table are noise too.** 56 reads down to -3.37% at
n = 1024 and 57 -3.57% on `Battle::fork`, each in one run. Over 8 shuffled links, two
runs each, all counted:

| workload | 56: mean (95% interval) | 57: mean (95% interval) |
|---|--:|--:|
| VecEnv championsvgc, n = 1024, 1 thread | +0.23% (-0.67% to +1.14%) | +0.10% (-0.64% to +0.84%) |
| `Battle::fork` | +0.55% (-0.86% to +1.95%) | +0.30% (-1.44% to +2.04%) |

The clock alone can't tell `Battle::fork` from +1%; what does is that it runs the same
7,888,283 instructions with either. (A first round of these is not counted: two
timing runs had overlapped.)

## Proposals (measured, not made)

- **`unsafe` in the pool** (own lasting workers that borrow the caller's buffers;
  prototype on a scratch branch, against commit `85ab8e1`, 4 threads,
  med (best)): n = 16 +6.5% (+15.8%), n = 64 +12.6% (+14.1%), n = 256 +14.7%
  (+20.8%), n = 1024 +10.4% (+21.7%), n = 4096 +1.7% (+1.3%). The Python package
  gained +8 to +12% (med) at n = 256 to 1024 without `unsafe` of its own, through
  rayon-core (`3bc1c32`); a Rust caller can do the same by implementing
  `StepThreads`.
- **`unsafe` prefetch instructions** for the read-ahead: +16% at n = 1024 against
  +13% with plain loads (prototype of 1).
- **Observation buffers that keep their contents between steps.** `step` zeroes
  and rewrites every row (1.5 to 1.9% of the time at n = 16), and bringing cold
  rows in is 15% at n = 1024. A caller that gave back the same row could have only
  what changed written.
- **A compact observation** (bytes or `f16` instead of `f32`): the rows are half of
  what a step brings in at large n. It changes the format trained models read.

## Ranked ideas at the start

| # | Idea | Expected | Risk |
|--:|------|----------|------|
| 1 | Read a battle's lines ahead of its step, side by side | 10-20% at large n | low |
| 2 | One hot event buffer per shard instead of a cold `Vec` per battle | 1-2% at large n | low |
| 3 | Fewer instructions in the encoder: precomputed move rows, cached static parts | 3-8% | medium |
| 4 | Fewer instructions in the turn loop (`each_update`, speeds, targets, requests) | 5-10% | medium |
| 5 | Overlay, own team and tracker updated from what changed | 2-5% | medium |
| 6 | Smaller or split hot and cold state | 2-4% | high |
| 7 | 4 threads: balance, per-call thread starts, false sharing | 5-20% at 4 threads | medium |
| 8 | Build settings, PGO training workload, function layout | 0-5% | low |
| 9 | Phase batching in a shard (resolve several battles, then observe them) | 0-5% | medium |

## Ideas tried

### 1. Read a battle ahead of its step: KEPT

`Battle::warm` and `env::battle::warm` copy a battle's plain data into a
`black_box` (one load per line, no `unsafe`) and read one value per line of its
observation rows before the step. The misses are then served side by side
instead of one after another. Only when a call goes through more bytes than
the caches hold (`outgrows_caches`: 12 MB + 2 MB per thread): for cached data
it costs 2-4%.

| env/championsvgc | best | med [quartiles] | wins |
|---|--:|--:|--:|
| 1 thread, n = 512 | +1.9% | +2.7% [-10.4, +17.5] | 25/40 |
| 1 thread, n = 1024 | +18.0% | +16.2% [+12.1, +18.3] | 36/39 |
| 1 thread, n = 2048 | +13.9% | +17.1% [+11.1, +23.9] | 27/28 |
| 4 threads, n = 1024 | +4.9% | +1.4% [-3.7, +6.8] | 36/62 |
| 4 threads, n = 4096 | +17.0% | +9.9% [+4.6, +20.8] | 38/43 |

Variants tried: every second or fourth line only (no gain: the hardware
prefetchers don't fill the gaps); real prefetch instructions for the next
battle (`unsafe`, prototype only: +16% against +13% for plain loads in the same
run, so not worth the rule); encoding into a hot scratch row and copying it out
(worse than touching the row first); writing only the lines that differ (worse).

### 2. One event buffer per shard: KEPT

Each battle kept its own heap `Vec<BattleEvent>` (72 bytes an event, about 15
events a step), cold at every step. `Battle::swap_events` lends the shard's
buffer to each battle for its step. Against the commit before:

| env/championsvgc | best | med [quartiles] | wins |
|---|--:|--:|--:|
| 1 thread, n = 16 | +1.0% | +1.5% [-0.0, +2.9] | 195/260 |
| 1 thread, n = 1024 | +3.8% | +3.5% [+1.2, +6.4] | 44/51 |
| 4 threads, n = 1024 | +0.8% | +2.0% [-4.3, +8.3] | 51/83 |
| 4 threads, n = 4096 | +6.7% | +3.2% [+1.2, +5.4] | 44/50 |

### 3. The encoder reads each kind of row with its own code: KEPT

Every fact of a `MonRef` asks which source has it (request, team, sheet,
log), for each of 24 rows and 96 move slots a step. `each_row` now hands
the encoder each row where its kind is known (own and listed, own and left
out, foe), inlined, so the questions fold away; `each_known_move` gives the
known move slots without the facts the encoder doesn't read. `ViewCtx::new`
is built by the same function, so there is one source of truth. A closure
was not inlined into the three places (-25% instead of -34%): hence the
`Rows` trait.

Instructions (against the starting commit): encode-basic -33.9%,
vec-env/championsvgc -3.6%, vec-env/gen9singles -5.0%,
vec-env-actions/championsvgc -6.9%. Wall clock against the commit before:

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +7.0% | +6.8% [+4.2, +8.5] | 221/248 |
| gen9singles, 1 thread, n = 16 | +9.4% | +9.1% [+6.4, +11.0] | 373/411 |
| championsvgc, 1 thread, n = 1024 | +6.9% | +5.1% [+1.5, +7.3] | 42/48 |
| championsvgc, 4 threads, n = 4096 | +5.3% | +6.4% [-1.5, +14.5] | 43/58 |

### 3b. One loop per kind of row, each with one path: KEPT

`callgrind --branch-sim` put 118 mispredicted branches a step in the
encoder. Now rows on the field, benched and left out each have their loop,
and statuses and second types are written without a branch.
Instructions: encode-basic -7.3%, vec-env-actions/championsvgc -1.1%.
Wall clock against 3 (n = 16, 1 thread; a noisy hour): championsvgc +2.4%
best, +1.8% med [-6.3, +14.2] 243/398; gen9singles +2.1% best, +1.2% med
[-6.3, +8.5] 374/668.

Taking the four move slots of a foe always, known or not, removed the most
simulated mispredictions (118 -> 34) but cost 400 more instructions a step
and was no faster: the processor predicts much better than the simulation,
which is only a hint.

### 11. Each thread has its own shards, and steals when it runs out: KEPT

Shards were claimed from one counter, so a battle was stepped by whichever
core came first and its 13 KB of state, and its observations, moved between
the cores' L2 caches. How much four threads lost, in thousands of steps per
second (`wall env/championsvgc`, medians of 3): n = 64: 329 in one 4-thread
environment, 384 in four 1-thread processes of n / 4; n = 1024: 307 against
376; n = 4096: 290 against 307.

Now a thread claims its own run of shards first, the same in every call, then
takes from the thread with the most left (`pool::Claims`, one cache line per
thread). Which thread runs a shard never changed results. Wall clock against
10, 4 threads:

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, n = 16 | +4.7% | +6.7% [+4.3, +9.4] | 1007/1082 |
| championsvgc, n = 64 | +7.5% | +6.1% [+4.2, +9.7] | 285/306 |
| gen9singles, n = 64 | +10.4% | +7.2% [+4.1, +11.6] | 514/571 |
| championsvgc, n = 256 | +3.5% | +3.7% [+0.7, +6.5] | 169/205 |
| championsvgc, n = 1024 | +1.6% | +3.3% [-0.8, +7.6] | 104/148 |
| championsvgc, n = 4096 | -1.2% | -0.1% [-3.6, +2.6] | 98/199 |

Knobs, with this: 8 shards per thread is on the plateau (2 is worse, 4 and 16
within noise). Writing straight into the caller's buffers pays from n = 512
on, as before.

**What is left at 4 threads:** a call that writes straight into the caller's
buffers starts 3 threads, 85 us each time here whatever their stack size or
who starts them (a call at n = 1024 takes 3.3 ms, at n = 512 1.6 ms), and a
smaller call copies the workers' outputs on the calling thread. Persistent
threads hand over in 0.6 us, but can only borrow the caller's buffers with
`unsafe`: see 11b.

### 11b. Steps run on threads that last: KEPT (rayon-core, in pikapro-py only)

Two prototypes, both writing straight into the caller's buffers from
persistent threads, against 11, 4 threads, championsvgc, median of pairs
(best in brackets):

| n | own workers, `unsafe` lifetime erasure, back to back | rayon-core, back to back | `unsafe`, 1 ms of policy between steps | rayon-core, 1 ms between |
|---|--:|--:|--:|--:|
| 16 | +6.5% (+15.8%) | | | |
| 64 | +12.6% (+14.1%) | -11.8% (-4.6%) | +7.7% (+13.6%) | +7.3% (+13.7%) |
| 256 | +14.7% (+20.8%) | +5.2% (+9.1%) | +13.1% (+25.6%) | +10.4% (+21.2%) |
| 1024 | +10.4% (+21.7%) | +7.0% (+4.0%) | +8.0% (+4.8%) | +7.5% (+9.8%) |
| 4096 | +1.7% (+1.3%) | +1.8% (-1.5%) | +3.3% (+3.2%) | +2.0% (+0.6%) |

The `unsafe` one stays out: `unsafe_code = forbid` is a project rule. It is
one `transmute` of the job's lifetime in `run_parts`, and a real version
must also wait for every worker to drop the job. It would add about 24% at
n = 64 and 9% at n = 256 over rayon-core back to back, 0 to 3% with a policy
between steps. (Local branch only, not pushed.)

What is kept breaks no rule: pikapro-rl has a trait, `StepThreads`, with the
threads started per call as its only implementation (`StartThreads`, the
default for Rust callers), and pikapro-py, which may have dependencies,
implements it over a rayon-core pool (`threads.rs`). **New dependency of the
wheel:** rayon-core and three crossbeam crates, all MIT OR Apache-2.0, in
THIRD_PARTY_NOTICES. After a fork the pool's threads are gone in the child,
so it goes back to starting threads there, as before.

rayon's threads sleep and wake more slowly than the pool's own, so the
workers with a copy still win for small calls. The crossing point back to
back is n = 128 at 4 threads (32: -23%, 64: -11%, 128: +0.3%, 192: +7.5%,
256: +16.4%), so the Python package goes direct from 384 KB per thread
(1 MB before, still the default in Rust). As kept, against 11, 4 threads,
workers' spin 50 us (the package's default):

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, n = 64 (still the workers) | -2.0% | -0.4% [-2.5, +2.1] | 92/209 |
| championsvgc, n = 128 | +2.2% | -0.5% [-3.2, +2.7] | 46/105 |
| championsvgc, n = 256 | +12.2% | +10.2% [+7.8, +13.9] | 105/106 |
| championsvgc, n = 512 | +10.2% | +11.6% [+8.9, +15.0] | 105/108 |
| championsvgc, n = 1024 | +13.8% | +8.0% [+3.6, +12.1] | 91/102 |
| championsvgc, n = 4096 | +1.1% | +0.9% [-3.2, +4.8] | 39/72 |
| gen9singles, n = 256 | +11.5% | +11.9% [+9.3, +15.3] | 126/130 |
| gen9singles, n = 1024 | +12.4% | +7.7% [+4.3, +11.9] | 124/131 |
| championsvgc, 1 ms between steps, n = 128 | +21.0% | +14.7% [+8.5, +25.5] | 27/32 |
| championsvgc, 1 ms between steps, n = 256 | +19.0% | +14.7% [+8.2, +20.1] | 46/48 |
| championsvgc, 1 ms between steps, n = 1024 | +11.7% | +9.7% [+4.6, +17.4] | 69/81 |

These time the Rust `VecEnv` with the package's threads and threshold, not
calls from Python. Results from Python are the same for 1, 2, 3, 4 and 8 threads
and in a forked child (new tests in `test_rl.py`). Full gate and the release
wheel: only the known redirect test fails.

### 58. The action masks asked place by place, without a loop over the listed moves: DROPPED

`fill_slot_mask_by` (1.0% of the time at n = 16) walks the listed moves bit by
bit, and how many there are is hard to predict. Asked instead for every action
of a move at once (16 bytes against a table of bits, a few SSE2 instructions):
no such branch left, but more instructions (522 to 867 a step,
vec-env-actions/championsvgc +0.67%, vec-env/gen9singles +0.49%). Time:
championsvgc n = 16 +0.4/+0.2% (best/med, 799 wins of 1,562), gen9singles n = 16
-0.3/-0.5%.

### 57. The refresh of the queue before a move, skipped when nothing changed: DROPPED

Before each queued move the engine works out all speeds and priorities again and
sorts (`update_speed`, the refresh, `queue::sort`: 7.3% of a battle's
instructions, 4.5% of an environment step's), and most moves change nothing of
that. Each queued action got two bytes, worked out with its speed: its Pokemon's
slot, whether its priority is fixed, and with which foes standing its target is
drawn. While every action is known and has its Pokemon's speed, only the draws
and the shuffles of tied actions are left. The full refresh then runs 0.25 times
a turn, not 3.5. Debug builds ran it on a copy each time and compared; all tests
passed.

Instructions: battle/championsvgc -1.61%, battle/gen9ou -1.15%,
vec-env-actions/championsvgc -1.00%, vec-env/gen9singles -0.21%. Time (best/med,
two runs): battle/championsvgc +0.3/+1.0% and +0.3/-0.0%, championsvgc n = 16
+0.2/-0.4% and +0.3/+0.7%, battle/gen9ou +0.8/-0.1%, gen9singles n = 16
-0.3/-0.2%. Not worth 150 lines.

Learned, for the third time (47, 52): what a skip saves here is well predicted
and overlaps with other work, at an IPC near 3. Two earlier versions kept the
facts in the queue instead of in the actions and cost more than they saved.

### 56. `PokemonState` in the order of use: DROPPED

A step reads about 5 cache lines of each of the 8 Pokemon in play, benched ones
too, because the compiler sorts the fields by alignment. With `repr(C)` and the
fields sorted by how often a step reads them (counted with valgrind's `lackey`),
what every step reads of a benched Pokemon is in its first 89 bytes and most of
what a turn reads in the first 128, at the same 304 bytes. The read-ahead
then needs 3 lines of a benched Pokemon, not 5. Instructions +0.05 to +0.14%, 7 KB
less code. Time (best/med): championsvgc 1 thread n = 1024 -1.1/-0.7%, n = 2048
-1.4/-0.3%, n = 16 -0.2/+0.1%; 4 threads n = 1024 +0.7/-0.2%, n = 4096 -2.7/-0.9%;
gen9singles 1 thread n = 1024 +0.3/-0.1%, 4 threads n = 4096 +0.8/+1.3% and
+2.3/+0.8%; battle/championsvgc +0.7/+0.6%, battle/gen9ou +0.2/+0.4%. That fits
the cost of a sequential sweep (2-5 ns a line, see "Machine"): lines next to one
that is fetched anyway cost little, so touching fewer of them saves little.

### 55. The read-ahead completed: DROPPED

At n = 1024 the read-ahead is 28.8% of the time (15.1% the observation rows, 9.5%
the battle, the rest the view). A map of every access of 901 real steps
(valgrind `lackey`, grouped by field) showed that a step uses 132 lines of its
10,448-byte `Env`, the read-ahead brings 128 of the right ones in and misses 9.7;
5.2 it brings in for nothing. `Env` aligned to 64 bytes fixes which field is on
which line; with five more fields read, 2.4 lines are missed. Time (best/med),
aligned only and with the fields too: championsvgc 1 thread n = 1024 -0.4/-0.1%
and +0.3/+0.2%; n = 2048 +0.7/-0.5% and +2.0/+0.8%, again +0.0/+0.1%; 4 threads
n = 1024 +12.4/+0.4% and +6.2/-0.3% (the best times are noise there), n = 4096
-0.8/-1.7% and -0.8/-0.4%. (Not measured, but likely: the lines it missed are
next to ones it reads, and the hardware fetches those by itself.)

### 54. The second `Update` around the end of the hit loop, skipped: DROPPED

Two `eachEvent('Update')` run around the end of the hit loop; when the first did
nothing at all (no handler, no draw) and no faint or recoil came between, the
second does nothing either. Instructions: battle/championsvgc -0.38%,
battle/gen9ou -0.10%, vec-env-actions/championsvgc -0.22%, vec-env/gen9singles
-0.11%. Time (best/med): championsvgc n = 16 +0.0/+0.2%, battle/championsvgc
-0.0/+0.6%, battle/gen9ou -0.7/-1.0%, gen9singles n = 16 -0.4/-0.1%.

### 53. One question for five hit steps: KEPT

`hit_steps` went over the targets six times before the accuracy step, and most of
those passes ask whether something rare is up: a target out of reach (Fly,
Commander), a guard on its side, Psychic Terrain, a protection, a powder, an own
`onTryImmunity`, a Prankster boost. Now one test asks all of it for all targets
(their volatiles and guards or-ed together, no branch in between), and only when
something is up do the steps run, unchanged, in their own functions. Debug builds
run them on a copy of the battle whenever they are skipped, and assert that they
stop nobody, change nothing, draw nothing and say nothing.

Instructions against 51: battle/championsvgc -1.51%, battle/gen9ou -1.79%,
vec-env-actions/championsvgc -0.95%, vec-env/gen9singles -0.68%.

| two runs | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +1.3%, +1.3% | +1.5% [-4.7, +9.6], +0.6% [-3.9, +5.2] | 424/725, 580/1068 |
| gen9singles, 1 thread, n = 16 | +1.9% | +0.9% [-3.3, +5.8] | 667/1166 |
| battle/championsvgc | +0.3%, +1.4% | +1.6% [-2.9, +4.9], +1.6% [-2.0, +4.9] | 251/396, 350/541 |
| battle/gen9ou | +5.3%, +2.8% | +3.9% [-2.3, +12.2], +2.6% [-0.4, +5.6] | 272/408, 430/597 |

### 52. One path for moves in `resolve_action_parts`: dropped

The function (4.4% of a battle's instructions) tests what kind of action it has six
times and looks up the Pokemon's position up to four times. One path for moves and
one for the rest, with the position found once: battle/championsvgc -0.98%
instructions, battle/gen9ou -0.99%, vec-env-actions/championsvgc -0.62%,
vec-env/gen9singles -0.50%. No gain in time: championsvgc n = 16 +0.2/-0.6% and
+0.3/-0.1% (best/med), battle/championsvgc +0.3/+0.1% and -0.1/+0.5%,
battle/gen9ou +0.5/+0.5%, battle/gen9doubles +0.1/-0.3%, gen9singles n = 16
-0.6/-0.1%. The tests it saved were well predicted and overlapped with other work.

### 51. The residual's handlers are collected in Showdown's order: KEPT

Found by asking why `sort_by_holder`, 1.2% of a battle's instructions but 1.8% of
its time, exists at all (47 had only made it cheaper, for nothing). Nine modules
each went over the field for their own volatiles, and the sort then put
everything back in the order `fieldEvent` collects it. Now one function goes over
the field in that order: the field's, then per side its conditions' and per
Pokemon status, volatiles, ability, item, slot conditions, and what the side and
the field do to it. Each module gives the handlers of one Pokemon. Only two or
more volatiles of one Pokemon (or two conditions of one slot) are still sorted, by
when they were added. Debug builds sort every list the old way and assert that
nothing moves.

Instructions against 50: battle/championsvgc -1.71%, battle/gen9ou -2.48%,
vec-env-actions/championsvgc -1.11%, vec-env/gen9singles -1.05%.

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +1.7% | +1.7% [-7.3, +9.6] | 409/707 |
| gen9singles, 1 thread, n = 16 | +1.0% | +1.3% [-6.9, +8.9] | 580/1032 |
| battle/championsvgc | +2.5% | +2.4% [-3.1, +8.5] | 238/360 |
| battle/gen9ou | +3.1% | +3.3% [-5.0, +12.5] | 245/376 |
| battle/gen9doubles | +0.5% | +0.3% [-5.2, +6.9] | 225/433 |
| championsvgc, 1 thread, n = 1024 | +1.4% | +1.0% [-3.8, +7.7] | 72/125 |
| championsvgc, 4 threads, n = 1024 | -3.4% | +1.7% [-2.5, +6.0] | 141/227 |

### 50. Three small helpers that run many times a turn: KEPT (small)

Self cost by source line, summed over every function a line is inlined into
(instead of by function), showed three helpers that no function's profile had:

- `position_of_mon` (642 instructions a turn, 20 calls): compares the two places'
  ids straight away, without an `Option` for each.
- `any_in_slots` (about 500: whether a Pokemon is to be dragged out, or is to
  switch, after every action): first asks the first two of each team, in a slot
  or not; only if one says yes does it look at who is in a slot.
- `draw_target` (600; 78 a call): what a queued move draws for its target is a
  constant table by kind of target, slot and location, with a bit per set of
  standing foes. (Debug builds compare each with `get_target`'s draws, as before.)

Instructions against 49: battle/championsvgc -1.12%, vec-env-actions/championsvgc
-0.71%, the singles -0.03%. Time (a noisy hour):

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +0.8% | +0.8% [-7.8, +10.0] | 390/721 |
| again | +0.9% | +0.3% [-8.3, +9.8] | 476/934 |
| battle/championsvgc | +1.1% | +0.5% [-9.4, +11.8] | 175/343 |
| again | +2.1% | +1.0% [-6.8, +8.1] | 256/472 |
| battle/gen9doubles | +1.4% | +1.8% [-6.2, +11.3] | 251/440 |
| battle/gen9ou | +2.2% | +1.5% [-6.2, +11.1] | 223/394 |
| championsvgc, 4 threads, n = 1024 | +7.6% | +0.9% [-1.4, +3.5] | 177/303 |

### 49. The damage roll asks its events of one mask: KEPT

`getDamage` runs up to 11 events, and most have no handler. Each worked that
out from the state (volatiles, status, ability and item masks, side and field):
some 1,000 of the roll's instructions, and `ModifyBoost` and `Effectiveness`
did it out of line. The roll runs in a stretch of cached masks already, where by
contract nothing that has handlers comes or goes, so `events::Heard` is one
`u128` for the user and one for the target, made at its start, and each event is
one bit test (`run_modify_heard`, `calculate_stat_with`,
`run_effectiveness_with`). Debug builds collect from fresh masks at every event
that isn't heard, and assert that there is no handler.

| instructions against the starting commit | before | after |
|---|--:|--:|
| battle/championsvgc | -12.60% | -14.57% |
| battle/gen9ou | -16.75% | -17.80% |
| vec-env-actions/championsvgc | -18.33% | -19.47% |
| vec-env/gen9singles | -16.94% | -17.58% |

Time, against the commit before (a noisy hour, so each was run up to three
times):

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +0.1% | +0.5% [-5.3, +6.5] | 410/752 |
| again | +0.9% | +1.6% [-4.8, +9.9] | 411/728 |
| again | +1.0% | +0.8% [-6.7, +8.0] | 533/963 |
| battle/championsvgc | +4.4% | +1.7% [-2.2, +7.0] | 244/376 |
| again | +2.9% | +1.4% [-5.9, +8.1] | 275/460 |
| battle/gen9doubles | +1.4% | +2.4% [-2.9, +9.1] | 284/439 |
| battle/gen9ou | -2.8% | +0.7% [-3.4, +5.1] | 224/404 |
| again | -1.0% | 0.0% [-7.3, +6.2] | 262/524 |
| gen9singles, 1 thread, n = 16 | -1.0% | +0.4% [-3.7, +6.2] | 588/1127 |
| championsvgc, 1 thread, n = 1024 | -2.8% | 0.0% [-7.0, +6.7] | 69/137 |
| championsvgc, 4 threads, n = 1024 | +1.1% | +0.9% [-2.1, +3.9] | 136/233 |

The same question ("does anything handle this event here?") still takes 3.6% of
a battle's instructions, but in 30 places, none above 0.6%, and between most of
them handlers can come and go.

### 48. A ready-made observation row per move: DROPPED

(Idea 3 of the first ranked list, second half.) The 24 columns of a known move
slot depend on the move, but for its PP and whether it is disabled. A table of
finished slots, one per move, was copied instead of writing base power and three
one-hot columns. Instructions 0.0% (championsvgc) and +0.1% (gen9singles); time
-0.3% / 0.0% (564/1133) at n = 16, +1.2% / -0.5% (gen9singles), 0.0% / -0.1% at
n = 1024. Five scattered stores without a branch cost what three vector copies
from a table cost, which also has to be in the cache.

### 47. Residual handlers ordered by index, without moving them: DROPPED

`sort_by_holder` puts the residual handlers in Showdown's collection order
before `speedSort`; that order only matters if two of them tie. First version:
place them by their final key when no two tie, else both sorts as before.
Ties are common, though (63% of turns: both sides hold Pokemon of equal
speed): +0.3% instructions. Second version: sort only keys and indices, both
times, and run the handlers through the index list, so no 48-byte handler
moves. battle/championsvgc -12.60% to -12.77%, but the time doesn't change:
championsvgc n = 16 0.0% / -0.1% [-2.1, +1.6] (421/868), battle/championsvgc
-0.3% / -0.1% (198/408), gen9doubles 0.0% / +0.1%, gen9ou -0.6% / -0.8%.
Copying five handlers twice is some 20 vector moves; there was nothing to win.

### 46. The read-ahead reads one field of each line: KEPT (large n)

`Battle::warm` and its like (1) copied whole structs to the stack to bring
their lines in: 2,443 instructions per step, and 10 KB of stores into the L1
cache that the step wants. Now `warm` is called on a small field of each line
(`PokemonState::warm`, `MasksMemo::warm`, `PublicTracker::warm`, ...): 1,227
instructions, no large copies. It also reads the slots' `volatile_counters`,
which 30 had moved out of the Pokemon and the read-ahead had not followed.
Only the calls that read ahead change (over 14 MB at 1 thread, 20 MB at 4):

| championsvgc | best | med | wins |
|---|--:|--:|--:|
| 1 thread, n = 1024 | +1.0% | +0.9% [-3.6, +5.9] | 158/290 |
| 1 thread, n = 2048 | +1.1% | +2.1% [-3.8, +7.0] | 118/190 |
| 4 threads, n = 1024 | -0.5% | +0.1% [-3.9, +4.0] | 232/455 |
| 4 threads, n = 4096 | +3.4% | +2.1% [-1.5, +5.6] | 171/263 |

Two earlier, noisier runs: n = 1024 +1.8% (93/169) and -0.5% (51/112), n = 2048
+2.0% (71/122), 4 threads n = 4096 +0.9% (120/223), gen9singles n = 1024 +2.6%
(142/237).

**The threshold stays.** n = 256 takes longer per step than n = 1024 (5,136 ns
against 4,872, by phase), so I tried reading ahead always. On a quiet machine
it loses 3.6% at n = 32 to 256 and 1.6% at 512 (medians; best case 3.4% to 5.3%).
With other tenants busy in the shared L3 it won 9% and 19% at n = 512 and 4% at
256; with 4 MB read between steps, as a policy network's weights would be, it
lost 2% to 4% up to n = 256 and won 4% at 512. Data in the L2 or an undisturbed
L3 comes fast enough by itself. Anyone training with 256 to 512 battles on a
busy machine might gain from a lower `outgrows_caches`; there is no value that
is right for both.

### 45. The queue's refresh works out once what its actions share: KEPT (small)

Before each move Gen 8+ refreshes every queued action's speed and priority and
sorts again. Each action worked out for itself which foes stand and whether
anything handles `ModifyPriority`, though nothing changes in between: both are
now worked out once (`queue::refresh_speeds`). And `queue::sort` leaves a queue
whose keys already rise strictly: no two are equal, so the sort would draw
nothing (debug builds check that against `speed_sort`).

Instructions against main: vec-env-actions/championsvgc -17.58% to -18.33%,
battle/championsvgc -11.34% to -12.60%, battle/gen9ou -16.36% to -16.75%,
vec-env/gen9singles -16.59% to -16.94%. Time against 43, on a machine noisier
than before, so the quartiles include 0; the wins are far from chance and every
workload agrees with the instructions:

| | best | med | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +0.4% | +0.8% [-3.0, +4.8] | 915/1,583 |
| battle/championsvgc, 1 thread | -2.9% | +0.7% [-2.6, +4.1] | 451/763 |
| gen9singles, 1 thread, n = 16 | +0.6% | +0.6% [-1.2, +2.6] | 1,018/1,700 |
| battle/gen9doubles, 1 thread | +2.6% | +0.2% [-2.7, +3.0] | 339/632 |
| battle/gen9ou, 1 thread | +3.1% | -0.4% [-3.1, +2.9] | 248/562 |
| championsvgc, 4 threads, n = 1024 | +0.2% | +0.2% [-4.6, +4.1] | 203/394 |

### 44. The encoder's divisions from tables, again: DROPPED

(A repeat of 26, which I had overlooked; it doesn't count as another idea.)
A fresh profile (`samp.py`, 2026-12-24) puts samples on the lines after the
encoder's divisions: base power / 200 and PP / max PP, some 40 per encoded
player. Tables made at compile time with the same division (a test compared all
65,536 PP pairs bit for bit) replaced them. championsvgc n = 16 +0.6% best,
-0.5% med; gen9singles -0.3% / -0.3%; n = 1024 -0.3% / -0.5%, and 0.4% to 0.6%
more instructions. The divisions don't depend on each other and the core
already runs them behind everything else: samples after a division show where it
is waited for at retirement, not time that goes away with it.

### 43. A third batch of hard-to-predict tests: KEPT

Again from the top of the model's list (75.8 misses per env step at 41, 56.5
here, 42 included):

- `handlers::sort` sorts every list of handlers by `Handler::sort_key` when its
  fields fit (they nearly always do): two by a table of two, up to sixteen by
  the keyed sort of 37 (before: residual handlers only, 3 to 8). Debug builds
  compare order and draws with `speed_sort` each time.
- `queue::sort` and `sort_by_holder` (up to eight) put each entry at its rank.
- `valid_target_loc` is a table by format, user's slot, target type and
  location, made at compile time from the function it replaces.
- `update_speed` keeps an empty slot's speed by a mask (`black_box`, see 40).
- Nothing is asked when no handler for it is in the battle: Prankster's mark on
  a move, `MaybeTrapPokemon` (it looked for Ghost types first).
- The first two entries of `damaged_by` are always worked on; `deductPP` finds
  the move by comparing all eight; `prefixed_quiet` asks every active Pokemon;
  the action mask asks all six switch positions; a chosen target's index is
  arithmetic.

Instructions go up again (work done where it was skipped after a guess):
vec-env-actions/championsvgc -18.43% to -17.58% against main,
vec-env/gen9singles -16.99% to -16.59%, battle/championsvgc -12.41% to -11.34%,
battle/gen9ou -16.91% to -16.36%. Time against 42:

| | best | med | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +1.9% | +2.0% [+0.4, +3.7] | 919/1,132 |
| battle/championsvgc, 1 thread | +2.6% | +2.6% [+1.5, +3.4] | 491/539 |
| battle/gen9doubles, 1 thread | +1.4% | +1.7% [+0.5, +3.1] | 523/657 |
| battle/gen9ou, 1 thread | +0.7% | +0.7% [-0.5, +1.9] | 398/610 |
| gen9singles, 1 thread, n = 16 | +0.6% | +0.6% [-1.0, +2.3] | 1,080/1,726 |
| championsvgc, 1 thread, n = 1024 | +2.2% | +0.6% [-2.0, +3.6] | 114/198 |
| championsvgc, 4 threads, n = 16 | +1.7% | +1.5% [-0.2, +3.3] | 1,648/2,261 |
| championsvgc, 4 threads, n = 1024 | +1.4% | +1.7% [-0.6, +3.8] | 291/419 |

Checks on 42 and the docs commit after it: the full gate without the baseline
comparison (769 Rust tests, 683 Python tests passed; only the known redirect
test failed; the docs step failed at 42 because of links to `MoveId`, broken
since 33 and fixed in the commit after it) and live Showdown conformance (60
battles in each of six formats, 46,590 choice probes, channel check: 0 failed).

### 42. Encoder: one loop over all the moves the foes revealed: KEPT

The encoder's two largest entries on the model's list. A foe row loops over the
moves that Pokemon has shown, 0 to 4, and no one can predict how many (4.2
misses per env step). `Basic` now leaves those out of the rows and writes them
after, in one loop over a bit set of all the foes' revealed moves: one loop end
per player to guess, not one per foe. Rows with a team sheet are as before. And
a foe whose HP was never shown gets its 100/100 by addition, not by a branch
(2.0 misses; tried alone in 38, where the compiler kept the branch).

The columns and values are the same. Instructions against main:
vec-env-actions/championsvgc -19.18% to -18.43%, vec-env/gen9singles -17.71% to
-16.99% (+447 per step, all in the encoder). Time against 41:

| | best | med | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +1.6% | +1.5% [-0.3, +3.4] | 799/1,104 |
| gen9singles, 1 thread, n = 16 | +1.1% | +1.1% [-1.0, +3.1] | 1,040/1,625 |
| championsvgc, 1 thread, n = 1024 | +1.2% | +1.3% [-3.9, +6.5] | 108/194 |
| championsvgc, 4 threads, n = 16 | +1.1% | +1.1% [-0.4, +2.5] | 1,605/2,294 |
| championsvgc, 4 threads, n = 1024 | +1.7% | +1.5% [+0.2, +3.2] | 343/435 |

### 41. A second batch of hard-to-predict tests: KEPT

The next places on the model's list (93 misses per env step before, 76 after):

- `apply_stage` (a stat at its stage) was a branch on the sign and a division;
  now one multiplication by a ratio in 1/2^32. Exact for every `u16` and stage:
  `stages_are_exact` tries them all.
- `update_speed` works out an empty slot's speed too and writes back what was
  there.
- `sort_by_holder` puts up to four handlers at their rank, as 37 did for keys.
- Snipe Shot is told by its number, not by looking for "tracksTarget" in a
  list of strings (debug builds compare the two).
- The Emergency Exit check after a hit is skipped when nothing in the battle
  has a handler for it.
- The tracker: Protect and its like in a bit set, not eleven comparisons; the
  revealed move by comparing all eight places (`StackVec::find_all`).
- `|` and `&` for `||` and `&&` where both sides are cheap: usable moves, a
  Pokemon's type, its ability's and item's events, Psychic Terrain, a target's
  location, whether a benched Pokemon can come in, HP full or none.
- Two of those needed `black_box` (see 40): LLVM had made two branches of one.

Tried in two halves: the first (all but `apply_stage`, `update_speed`,
`sort_by_holder`, Emergency Exit and `black_box`) gave +1.1% on both
championsvgc workloads. Instructions hardly change against 40:
battle/championsvgc -12.26% to -12.41% against main, battle/gen9ou -16.62% to
-16.91%, vec-env-actions/championsvgc -19.30% to -19.18%, vec-env/gen9singles
-17.82% to -17.71%. Time against 40:

| | best | med | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +1.9% | +2.6% [+1.2, +3.6] | 600/705 |
| battle/championsvgc, 1 thread | +3.4% | +3.4% [+2.5, +4.3] | 322/348 |
| battle/gen9doubles, 1 thread | +1.0% | +2.4% [+1.2, +3.6] | 417/483 |
| championsvgc, 1 thread, n = 1024 | +2.4% | +2.2% [-3.3, +6.3] | 96/159 |
| championsvgc, 4 threads, n = 1024 | +2.1% | +2.3% [-0.6, +5.6] | 209/294 |
| battle/gen9ou, 1 thread | +1.1% | +0.7% [-0.1, +1.4] | 296/404 |
| gen9singles, 1 thread, n = 16 | +0.1% | +0.2% [-1.1, +1.4] | 702/1,289 |

### 40. Draws nobody reads and waiting berries, without branches (doubles): KEPT

What 39 left on top of the engine's list (99.9 misses per env step):

- `getActionSpeed` draws a random target for every queued move whose target is
  gone or not chosen, and never reads it; a sort of equal speeds whose order
  nobody reads only draws. Whether they draw is hard to predict (2.2 and 1.5
  misses). `BattleRng::skip_if` steps the xoshiro state under a mask.
  LLVM sees that the mask is all or nothing and makes the branch again, so the
  mask goes through `black_box`. Without that it was 0.3% to 0.9% *slower*.
- `eachEvent('Update')` was asked again for every Pokemon with a berry (6.7
  times per env step, all but 5% a Sitrus Berry that waits; 1.8 misses). A bit in the
  slot's mask now says "does nothing while well", and "well" (over half its
  HP, no status, not confused) is three comparisons.

Each alone gave +0.4% to +0.9% in championsvgc and *lost* 0.3% to 1.7% in
gen9ou, where neither is hard to predict. So the test is compiled apart for
singles and doubles, and only doubles does this. Instructions against main:
battle/championsvgc -14.47% to -12.26%, vec-env-actions/championsvgc -20.60% to
-19.30%, battle/gen9ou -16.41% to -16.62%, vec-env/gen9singles -17.76% to
-17.82%. Time against 39:

| | best | med | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +1.1% | +1.4% [-1.5, +4.1] | 480/758 |
| battle/championsvgc, 1 thread | +0.9% | +0.8% [-1.4, +2.6] | 234/379 |
| battle/gen9doubles, 1 thread | +2.8% | +0.7% [-3.2, +5.7] | 246/440 |
| championsvgc, 1 thread, n = 1024 | +1.5% | +1.7% [-3.8, +5.7] | 118/204 |
| championsvgc, 4 threads, n = 1024 | +1.6% | +1.2% [-6.1, +8.3] | 194/349 |
| battle/gen9ou, 1 thread | -0.4% | -0.6% [-4.1, +2.5] | 235/562 |
| gen9singles, 1 thread, n = 16 | -0.6% | -0.3% [-4.3, +2.7] | 559/1,177 |

A small gain, inside the spread of single pairs, but it came out in every one of
the doubles runs (four of championsvgc n = 16: +1.1% to +1.4% median). Singles
runs 0.1% to 0.3% fewer instructions, so its -0.3% to -0.6% is most likely moved
code, but it was not a gain there.

The first version was wrong, and the debug check in `draw_target` caught it in
the view's fuzz tests and the golden replays, not in the engine's own unit
tests: Counter and Mirror Coat (`scripted`) can name a foe, and draw nothing
while it stands. Lesson: run the replays before timing, not only `--lib`.

### 39. Ten hard-to-predict tests of the engine made straight-line: KEPT

Taken from the list of the predictor model made for 38 (119 misses per step of
vec-env-actions/championsvgc before, 100 after):

- `quiet_update` (36): the compiler had made branches of its choice of a speed
  for an empty slot; now added as a bit.
- `next_turn`: `attackedBy` is pruned with one mask of the Pokemon on the field
  for the whole turn; a Pokemon with no move that disables itself, and none
  last used that can't be used twice, is told with one test, not per move.
- `trapped` first asks whether anything could trap at all.
- `draw_target` works out the kind of target and whether the foe still stands,
  and branches on the answer only.
- `run_switch_in` looks up each slot's place in the speed order.
- `TypeSet::contains`, Grassy Glide's priority, the last attackers still on the
  field and the tracker's move slot are compared without stopping early.

Instructions go up a little: battle/championsvgc -15.16% to -14.47% against
main, vec-env-actions/championsvgc -21.04% to -20.60%, vec-env/gen9singles
-17.85% to -17.76%; battle/gen9ou -16.31% to -16.41%. Time against 38:

| | best | med | wins |
|---|--:|--:|--:|
| battle/championsvgc, 1 thread | +3.5% | +4.1% [+1.7, +7.1] | 274/331 |
| battle/gen9ou, 1 thread | +5.6% | +3.0% [-0.1, +8.5] | 275/370 |
| battle/gen9doubles, 1 thread | +4.6% | +4.1% [+2.2, +6.1] | 383/443 |
| championsvgc, 1 thread, n = 16 | +2.9% | +2.9% [+0.3, +6.3] | 529/688 |
| gen9singles, 1 thread, n = 16 | +1.7% | +1.9% [-0.2, +4.3] | 859/1,187 |
| championsvgc, 1 thread, n = 1024 | +3.5% | +1.2% [-2.2, +3.7] | 79/127 |
| championsvgc, 4 threads, n = 1024 | +3.0% | +2.0% [-5.6, +8.6] | 144/256 |

The first of these alone gave +0.6% on env steps and +1.5% on battles. In all
about 0.15% of an env step per miss removed.

### 38. The encoder's flags are looked up: KEPT

**The tool.** The simulated predictor of callgrind misses many branches a real
one learns (see 20), so a better model was made: the superblock trace of
valgrind's lackey, run through a predictor shaped like a recent Intel core's
(path history of 194 taken branches, three tagged tables). Its table sizes were
fitted to changes whose time was known: with 6,000 entries it says 37 is worse
than 36, with 200,000 it gives 36 and 37 the same time per miss removed (about
0.3% of an env step). By that model a step of vec-env-actions/championsvgc
runs 6,675 branches and misses 136 of them.

**What it showed.** On baseline x86-64 `f32::from(u8::from(b))` compiles to a
branch (SSE has no conditional move), so every flag of an observation was one,
and so were the arithmetic versions tried first: the compiler sees through
them. A two-entry table stays a load.

Kept: `encode::flag` reads a table; a side whose conditions are all 0 is
skipped; a missing second type, weather or terrain writes a place that is
written again afterwards; `Tables::move_facts` picks a reference, not each
field. The observation is the same, bit for bit.

Instructions, before and after: vec-env-actions/championsvgc -20.87% to -21.04%
against main, vec-env/gen9singles -17.88% to -17.85%. Battles do not use it.
Time against 37:

| | best | med | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +1.7% | +1.4% [-1.0, +3.8] | 493/744 |
| gen9singles, 1 thread, n = 16 | +2.7% | +2.5% [-2.8, +8.5] | 717/1,092 |
| championsvgc, 1 thread, n = 1024 | +2.7% | +1.8% [-0.2, +4.1] | 139/194 |
| championsvgc, 4 threads, n = 1024 | +1.5% | +1.6% [-2.8, +7.3] | 245/383 |

The machine was noisy; a build that differs by one line (the HP) gave +1.4% to
+1.5% and +2.3% to +2.5% at n = 16 on a second run, 602/900 and 1,006/1,405
pairs. The first n = 1024 run (1 thread) gave +0.5% / -0.4%, 55/112 pairs.

Tried and left out: always writing four move slots for a foe, known or not
(4 misses fewer, but 1,700 instructions more, 600 with a cheaper lookup: no
clear gain), a table of the side conditions' values, and the shown HP without
a branch.

### 37. Residual handlers and tied actions sorted without guessing: KEPT

`speed_sort` compares field by field, and which of two handlers comes first is
hard to predict (its time share was 1.6 times its instruction share).
`speed_sort_by_key` is the same selection sort over one 64-bit key per element:
the best key and the set of elements tied with it are found without a branch,
then come the same swaps and draws. It is used for the residual handlers when
there are 3 to 8 of them and for the action queue when actions tie. Handlers
whose fields would not fit the key take the old sort, and debug builds compare
the two on every residual sort (order and draws).

This is idea 18 again, which was dropped on its instruction counts alone and
never timed. The counts still get worse: battle/championsvgc -15.52% to
-15.16% against main, vec-env-actions/championsvgc -21.09% to -20.87%,
vec-env/gen9singles -18.20% to -17.88%, battle/gen9ou -16.31% after. The time
gets better. Against 36 (best / med [quartiles]):

| | best | med | wins |
|---|--:|--:|--:|
| battle/championsvgc, 1 thread | +1.6% | +1.8% [+1.2, +2.5] | 318/345 |
| battle/gen9doubles, 1 thread | +2.0% | +1.8% [-0.1, +3.3] | 321/432 |
| battle/gen9ou, 1 thread | -0.2% | -0.0% [-0.8, +0.5] | 204/418 |
| championsvgc, 1 thread, n = 16 | +0.7% | +1.2% [+0.1, +2.3] | 550/721 |
| gen9singles, 1 thread, n = 16 | +0.5% | +0.6% [-1.5, +2.9] | 685/1,170 |
| championsvgc, 1 thread, n = 1024 | +1.1% | +1.6% [-2.1, +6.1] | 95/155 |
| championsvgc, 4 threads, n = 1024 | +1.5% | +0.8% [-3.4, +5.6] | 157/267 |

A gain in doubles (outside the quartiles for championsvgc battles and n = 16);
singles do not change. Versions on the way: a 128-bit key for the switch-in
handlers too (battle +1.2%, env +0.8%), and the key for lists of two as well
(battle +1.7%, env +1.1%, gen9ou -0.1 to -0.2%).

### 36. `eachEvent('Update')` is one test, not four in turn: KEPT

It runs 13.7 times per step of battle/championsvgc and nearly always does
nothing. It listed the active Pokemon and their speeds, asked each in turn
whether it could find a handler, then compared the speeds pair by pair, all
with branches that depend on the battle: which slots are empty, who holds a
berry, which speeds are tied (in 7 of the 13.7 calls, the sides playing the
same team). `events::quiet_update` works out the four answers and the number of
tied pairs without a branch, then makes the ties' draws. Only 0.3 calls a step
now reach the general code. Debug builds run that too, on a copy, and compare.

Two versions on the way: one that gave up on a tie or an empty slot was no
better than before (+0.9% instructions; three calls in four gave up), one that
gave up on an empty slot only gained half as much.

The instructions are the same (battle/championsvgc -15.39% to -15.52% against
main, vec-env-actions -21.01% to -21.09%, gen9singles -17.97% to -18.20%): the
gain is in mispredicted branches. Time against 34 (best / med [quartiles]):

| | best | med | wins |
|---|--:|--:|--:|
| battle/championsvgc, 1 thread | +3.1% | +2.1% [+1.4, +2.9] | 315/335 |
| battle/gen9ou, 1 thread | +1.7% | +1.8% [+1.1, +2.5] | 393/420 |
| battle/gen9doubles, 1 thread | +2.1% | +2.1% [+1.4, +2.9] | 423/450 |
| championsvgc, 1 thread, n = 16 | +2.3% | +2.0% [+1.0, +3.1] | 655/721 |
| gen9singles, 1 thread, n = 16 | +0.9% | +1.4% [+0.1, +2.7] | 949/1,222 |
| championsvgc, 1 thread, n = 1024 | +2.6% | +2.1% [-1.2, +4.8] | 104/156 |
| championsvgc, 4 threads, n = 1024 | +1.8% | +1.5% [-0.2, +3.5] | 216/300 |

How it was found: a function's share of the sampled time against its share of
the instructions. Where the first is larger, something other than the number
of instructions costs. That list, not the instruction profile, is now the one
to work from.

### 35. One borrow for the Python step's buffers: DROPPED (not written)

A Python `VecEnv.step` was timed in parts. The call around the Rust step takes
2.9 us at n = 16 (3.2% of the call), 7 us at 64, 19 us at 256 and 36 us at 1024
(0.5%): it grows because the interpreter's own memory is no longer in the cache
after a large step. Of that, borrowing and releasing the 13 arrays is 1.3, 2.3,
4.3 and 5.4 us; `step`'s argument checks are 0.16 us. One array per dtype with
views into it would save about 60% of the borrows: at most 1% of a call at
n = 64 on 4 threads, 0.3% at n = 256, and `bind_buffers` would need both ways.

### 34. The event tracker asks less per line: KEPT

The tracker behind both players' views takes about 7% of a step, and `view/*`
had not moved since main. `use_move` (400 instructions a move) turned out to
be bookkeeping done once each; what could go:

- Pressure is looked for on the foes on the field, not on the foe's team, and
  the rest of the rule is a call made only when one has it.
- The upkeep counts the turns of side conditions only when one is up.
- HP shown as a percentage needs no division to compare.

Rewriting the loops (slots walked once for both masks, a branchless
increment) made it worse: view +2.7%. One row lookup for the two writes of an
HP report changed nothing: the compiler did it already.

Instructions against main: view/championsvgc -3.13% (it was 0),
vec-env-actions/championsvgc -20.84% to -21.01%, vec-env/gen9singles -17.72%
to -17.97%. Time against 33, 1 thread, n = 16 (best / med [quartiles]):
championsvgc +0.6 / +0.8 [-0.3, +2.1] and +0.5 / +0.7 [-0.5, +1.9] (faster in
968 of 1,385 and 960 of 1,442 pairs), gen9singles -0.7 / +0.2 [-0.9, +1.2].

### 33. `MoveId` and `ItemId` whose `Option` is as small as the id: KEPT

`Option<ItemId>` and `Option<MoveId>` took 4 bytes, a flag and an index, so
each comparison was two and a branch. The ids now keep their index plus one
and 0 is `None`. `MonKey::pack_of`, which every quiet event calls, folds to a
load. Breaking: `id.0` is `id.raw()` or `id.index()`. Species and abilities
have no `Option` in the hot code, so they stay as they were.

Two things to know. The internal marker `RECHARGE` was `MoveId(u16::MAX)`,
now `u16::MAX - 2` (never shown to a caller). And the recorded channel digests
hash ids: with a derived `Hash` `golden_channels_replay` failed, so `Hash` is
written by hand, of the index as before. No fixture was touched.

Instructions against 31: battle/championsvgc -1.93% (items alone -1.73%),
vec-env-actions/championsvgc -0.32% (-0.73%), vec-env/gen9singles -0.71%
(-0.73%). Time against 31, 1 thread (best / med [quartiles]):

| | items alone | items and moves |
|---|--:|--:|
| battle/championsvgc | +0.8 / +0.7 [+0.0, +1.2] | +0.6 / +0.7 [+0.1, +1.2] |
| battle/gen9ou | +0.5 / +1.0 [+0.4, +1.6] | +1.0 / +0.6 [+0.1, +1.1] |
| env championsvgc, n = 16 | +0.0 / +0.1 [-0.7, +1.1] | +0.5 / +0.8 [+0.1, +1.5] |
| env gen9singles, n = 16 | -0.2 / +0.0 [-1.2, +1.2] | +0.9 / +0.9 [-0.1, +1.7] |

The kept form, timed again: env championsvgc +0.6 / +0.7 [-0.5, +1.7],
battle/championsvgc +0.4 / +0.5 [-0.2, +1.4], fork +4.0 / +5.0 [+2.9, +8.5]
(a battle is 6,448 bytes, from 6,736). Against main: battle/championsvgc
-15.39%, battle/gen9ou -16.34%, vec-env-actions/championsvgc -20.84%,
vec-env/gen9singles -17.72% instructions.

### 32. A table from a Pokemon's id to its team position: DROPPED

`position_of_mon` compares the ids of the slots. A `[u8; 6]` per side, kept by
the four places that move Pokemon, answers with one load: battle -0.79%,
vec-env-actions -0.49% instructions. Time (best / med [quartiles]):
battle/championsvgc +0.5 / +0.5 [-0.8, +2.1], env +0.2 / +0.1 [-1.3, +1.5],
battle/gen9ou -0.3 / -0.1 [-1.1, +0.9]: inside the spread, and one more thing
to keep in step with the team.

### 31. The player's side of a step: nothing worked out twice: KEPT

A request, an overlay and an own-team update per player and step cost 2,900
instructions, beside the 1,075 of the legal actions.

- `write_active_request` worked out again which moves are disabled, though the
  end of the turn stored it: every disable sets `MoveSlot::disabled`, so only a
  disabled move of the last active Pokémon needs a second look (Imprison's is
  hidden from it). A debug build checks it against the full rule. The moves are
  written in place, without a capacity check each. 1,344 to 963 per step.
- `OwnTeam::observe` skips the Pokémon it knows everything about at once.
- The bench of the legal actions is one pass over the team, without comparing
  each position with the active slots.

Instructions against main, before and after: vec-env-actions/championsvgc
-19.69% to -20.58%, vec-env/gen9singles -15.86% to -17.13%, overlay -23.24% to
-36.34%, legal -17.57% to -20.34%, battle/championsvgc -13.61% to -13.72%.
Time against 30, 1 thread, n = 16 (best / med [quartiles]): championsvgc +1.4 /
+1.5 [-0.9, +3.5], gen9singles +1.1 / +1.0 [-0.1, +2.1]; battle/championsvgc
-0.1 / -0.2 [-1.1, +0.7].

### 30. Volatile state only for the slots on the field: KEPT

`Volatiles` (96 bytes) and `VolatileCounters` (226) were 322 of a
`PokemonState`'s 544 bytes, in all 12 Pokémon of a battle; only the 2 or 4 on
the field ever have any. How much size matters, measured by adding 320 bytes to
every `PokemonState` (3,840 per battle; 1 thread, best / med):

| fork | Battle::new | battle/champ | vec-env n = 16 | vec-env n = 1024 |
|--:|--:|--:|--:|--:|
| -29.2 / -29.8 | -39.3 / -39.1 | -0.1 / -0.1 | +0.1 / -0.3 | -3.5 / -2.5 |

Now the order, durations and data are `SideState::volatile_counters`, one per
active slot; the bits stay in the Pokémon. `PokemonState` 544 to 320 bytes,
`Battle` 8,432 to 6,736. `Mon` / `MonMut` (a Pokémon and its slot's counters)
replace `&PokemonState` where the counters are needed.

The split first cost the engine what the padding table says it can't win back.
Instructions against main (HEAD is commit 17):

| variant | battle/champ | vec-env-actions/champ | fork | construct |
|---|--:|--:|--:|--:|
| HEAD | -13.24% | -19.46% | -7.23% | -11.64% |
| a: bits, order and counters in the slots, a three-pointer `Mon` | -11.52% | -17.98% | -25.33% | -18.83% |
| b: bits back in the Pokémon, a two-pointer `Mon` | -11.96% | -18.33% | -24.20% | -16.76% |
| c: b, plain `team[i]` wherever no counter is read | -12.12% | -18.41% | -24.20% | -16.76% |
| d: c, types and transformed species in the Pokémon too | -11.51% | -18.39% | -23.07% | -16.18% |
| e: d, `SideState` as `repr(C)` with the team first, one loop in `multiturn::end_turn` | **-13.61%** | **-19.69%** | **-23.07%** | **-16.52%** |

What it took: the compiler had moved the counters to the front of `SideState`
(so every access to the team, and `team.len`, needed an offset or another
register), and passing two pointers where one did costs a few instructions at
each of some 500 places per step. (e)'s two changes would have helped before the
split too; they weren't measured alone.

Time against commit 17 (best / med [quartiles]): fork +18.1 / +16.7
[+15.2, +18.2]; Battle::new +13.8 / +13.8 [+12.0, +15.2]; battle/championsvgc
+0.3 / +1.2 [+0.5, +1.8]; battle/gen9ou +0.4 / +0.3 [-0.3, +1.1];
vec-env championsvgc n = 16 +0.9 / +1.0 [-0.2, +2.2]; n = 1024 +2.2 / +2.2
[-1.4, +5.5]; 4 threads, n = 1024 +1.5 / +1.6 [-1.1, +5.2]. Legal lists cost 1%
more instructions than before it (-17.57% against main).

Safety: benched Pokémon must have no volatiles. Debug builds check that after
every action (`bench_is_clean`), which every test and fuzz run went through. A
first version panicked in release when a Pokémon dragged out by Red Card was
still looked up by its old position: reads of a benched Pokémon give new
counters, writes of volatiles do nothing there. The legal lists of 300 battles
in 5 formats are main's.

### 29. Speed ties counted once, without a branch per pair: DROPPED

`eachEvent`'s sort draws on speed ties (half of its calls with the sample teams,
which mirror each other). `speed_sort_by_speed_draws` compared the pairs with an
early exit, then counted them again out of line. Counting them once, with one
branch: battle/championsvgc -13.24% to -13.31% against main, vec-env-actions
-19.46% to -19.50%, but gen9ou -14.10% to -13.80% (two Pokémon now make the
call too); time +0.3% [-3.2, +3.9] in battle/championsvgc and +0.3%
[-3.9, +6.4] in vec-env n = 16 (best: +0.2%, -1.9%).

### 28. Cold code split off, nothing inlined into cold calls: DROPPED

`-C llvm-args=-hot-cold-split=true` and `-inlinecold-threshold=0`, meant for
the 2,000 L1 instruction misses of a step (8a had only the inline thresholds):
vec-env championsvgc n = 16 -0.3% [-4.5, +5.1] and -0.3% [-3.8, +4.8],
battle/championsvgc -0.2% [-3.4, +2.7] and -0.7% [-3.5, +2.4].

### 27. Event masks per slot that need no check: DROPPED

`active_quiet` compares the ability and item with the ones the memo's mask was
made of, some 60 times a step. A mask kept up to date by whatever changes an
ability, an item or a slot (12 places) would need no comparison, but one missed
place would be a wrong battle. The most it could win, measured by leaving the
comparison out (not correct, never committed): instructions of
battle/championsvgc -13.24% to -14.28%, vec-env-actions/championsvgc -19.46% to
-20.09%; time: battle +0.5% [-5.0, +5.8], vec-env n = 16 -0.2% [-8.3, +6.6]. Not
worth a rule nothing enforces.

### 26. Tables instead of the encoder's divisions: DROPPED

The sampler's hits in `encode` pile up right after each `divss`: two per known
move (`pp / max_pp`, `base_power / 200`), about 90 per player. Both have few
inputs, so constant tables (65 x 65 and 256 values) give the same bits. The
encoder's time did not change: 653 ns per step with divisions, 652 with tables
(second pair: 676 and 676); vec-env championsvgc n = 16 -0.1% / +0.2%
[-9.3, +11.9], gen9singles +0.2% / +0.3% [-5.4, +5.9]; encode-basic rose from
-38.74% to -36.62% against main in instructions. The divisions run beside the
rest of the row; the samples only show where the results are waited for.

### 25. Event handlers written where they are kept: DROPPED

In `battle-sets` the sampler shows waits where a `Handler` (48 bytes) is copied
right after its fields were written, and one of 0.33% where `run_located`
returns the relay `run_handlers` has just stored in two parts. Tried (a)
`Sink::slot`, which gives the place to write a handler, with `SpillList` handing
out its own slots, and `run_handlers` returning the relay; (b) only the last.

| against 23, 1 thread, best / med [quartiles] | battle-sets/champ | battle/champ | vec-env champ n = 16 |
|---|--:|--:|--:|
| (a) | -0.1 / +0.1 [-3.0, +3.6] | -0.0 / -0.0 [-2.5, +3.4] | +0.1 / -0.0 [-2.9, +2.5] |
| (b) | -4.0 / -0.6 [-5.9, +5.1] | -3.4 / +0.1 [-1.6, +2.7] | |

Instructions went up a little in both (battle/championsvgc -13.24% to -13.09%
and -13.14% against main). The wait at `run_located` did go away in (b), and
nothing got faster: the time moved to the next instruction that needed the
value. A wait is only worth removing when no other one hides behind it.

### 23. The request is written where the player's view keeps it: KEPT

More of 21's store-forwarding stalls, on the view's side:
`OwnOverlay::refresh` copied each `ActiveRequest` (34 bytes) right after
`active_request` had written its fields, and that one its four moves right after
`StackVec::map` had. `Battle::write_active_request` writes both in the overlay.

Instructions, against main before and after: overlay/championsvgc -15.87% to
-22.37%, request/championsvgc -0.41% to -2.12%, vec-env-actions/championsvgc
-19.26% to -19.46%, vec-env/gen9singles -15.70% to -15.81%. Wall clock against 22
(1 thread):

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, n = 16 | +0.9% | +1.6% [-6.3, +9.6] | 446/771 |
| gen9singles, n = 16 | -2.4% | +0.9% [-5.3, +7.5] | 695/1254 |
| championsvgc, n = 1024 | +0.5% | +0.8% [-8.6, +7.7] | 78/147 |

About 1%, inside the spread; kept for the overlay and because the code is no
longer than before. The sampler sees waits after wide loads go from 3.0% to 2.6%
of a step. Tried on top and dropped: `Battle::emit` inlined, so that an event is
built in the log's buffer (env -0.2%, battle -0.2%).

### 24. A second build for newer CPUs (x86-64-v3): DROPPED

A wheel could hold two builds of the extension, for baseline x86-64 and for
AVX2/BMI2 machines, and choose at import, without `unsafe`. The gain of
`target-cpu=x86-64-v3` would be +1.8% [-2.8, +14.2] in vec-env championsvgc and
+0.2% [-5.9, +3.0] in battle/championsvgc: not worth twice the wheel.

### 22. A battle restarts in place: KEPT

`Battle::new` copied the finished battle (8.4 KB) twice on its way out of the
`Result`, and an episode's start once more into the environment, beside a clone
of both teams. `Battle::restart` (new, public) starts a battle over another one:
its fields are reset where they are, the event log keeps its buffer, and the
teams are borrowed. `Env::restart` and `Env::reset` use it. `Battle::new` itself
is inlined and shares the code (still two copies there: LLVM doesn't join the
stack slots). A nature's multipliers come from a table, and Stat Points turn
into EVs without a branch. Tests: a restarted battle's `Debug` output is that of
a new one, over battles just begun, under way and over.

Instructions, against main before and after: construct/championsvgc 0 (-1.8% at
idea 14) to -11.64%, construct/gen9singles to -10.74%, vec-env-actions -18.61%
to -19.26%, battle/championsvgc -13.04% to -13.24%. Wall clock against 21:

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| Battle::new, championsvgc | +6.6% | +7.2% [+2.0, +13.3] | 1927/2463 |
| championsvgc, 1 thread, n = 16 | -0.3% | -0.1% [-4.7, +4.9] | 251/504 |
| gen9singles, 1 thread, n = 16 | -0.1% | +0.1% [-6.8, +8.0] | 380/755 |
| championsvgc, 1 thread, n = 1024 | -0.4% | +0.1% [-7.3, +3.3] | 43/85 |
| battle/championsvgc, 1 thread | -0.3% | -0.4% [-7.5, +6.0] | 106/232 |

The sampler sees `memmove` go from 0.9% to 0.6% of a vec-env step, which is what
it can give there: an episode starts about every tenth step.

### 22b. Other ways to bring in the observation rows; PGO training with many battles: DROPPED

At n = 1024 on one thread, 12% to 17% of the time is spent reading the rows a
step is about to overwrite (211 lines, about 13 GB/s: the memory's bandwidth for
one core). Tried instead of the read, against 21 (1 thread / 4 threads, med):
filling the rows with zeros -7.0% / -4.0%, one store per line -9.9% / -7.0%, not
touching them -9.4% / -3.1%. The read stays.

The PGO wheel's training never runs `warm` (its environments fit in the
caches). Training with n = 1024 on 1 and 4 threads as well: +0.2% [-2.6, +3.5]
and +0.2% [-5.2, +5.5] at n = 1024, +1.0% [-3.3, +6.0] at n = 16. Not worth a
longer training run.

PGO builds at 21, branch against main: championsvgc n = 16 +28.3% [+23.2, +33.1],
gen9singles n = 16 +25.8% [+22.1, +30.1], battle/championsvgc +17.4% [+12.7,
+22.9], battle/gen9ou +18.9% [+12.9, +21.9] (1 thread).

### 21. Small structs are not copied right after they are written: KEPT

A new way to look, because instruction counts and callgrind's simulations had
stopped pointing at the time: **a wall-clock sampler**. There is no `perf`
here, but a small preloaded C library can set a high-resolution timer
(`timer_create(CLOCK_MONOTONIC)`, `SIGEV_THREAD_ID`, every 97 us) whose signal
handler stores the interrupted instruction's address: 200,000 samples in 20 s,
about one instruction in place. (`samp.c`, `samp.py`, `rep.py`, `stalls.py` in
the scratchpad, about 150 lines in all; easy to write again.)

It showed about 12% of battle/championsvgc and 10% of vec-env on single
instructions right after a load, 7.3% and 5.4% of it on 8 or 16 byte loads.
Those are store-forwarding stalls: a small struct is written field by field
and copied at once with one large load, which has to wait until every small
store has reached the cache (12 to 15 cycles). Callgrind counts such a copy
as two instructions. The places, and what was done:

- `eachEvent`'s list (`active_order`), returned by value: written where the
  caller reads it. (1.0% of the time in battle/championsvgc.)
- Queued actions: `get_action_speed` wrote two fields of a copy, which was
  copied back. It returns them (`ActionSpeed`, one register), and they are set
  in the queue's own slot. (1.5%)
- `Relay`, what an event passes on, was 24 bytes and went through memory even
  when nothing handles the event. It is 8 bytes, one register: the ID of a
  condition is an enum of the 13 IDs a handler asks for, and a boosts object
  stays in the event's context. (1.1%, and 1 point of instructions.)
- `MoveState`, `VolatileCounters`, `AbilityState`, `ItemState`, `MoveSlot` and
  `StatBoosts` take their default from a constant. The derived one was put
  together on the stack and copied. (0.7%)
- `get_move_targets`, `try_primary_hit` and `run_move_effects` add to the
  caller's list instead of returning one, and `add_choices` reads the choices
  where they are. (0.8%)

Instructions, against main before and after: battle/championsvgc -11.67% to
-13.04%, gen9ou -12.59% to -14.02%, gen9doubles -10.70% to -12.18%,
vec-env-actions/championsvgc -17.79% to -18.61%, vec-env/gen9singles -14.50%
to -15.43%. Wall clock against 20:

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| battle/championsvgc, 1 thread | +3.0% | +1.4% [-9.9, +11.8] | 94/166 |
| battle/gen9ou, 1 thread | +5.9% | +4.7% [-9.0, +14.8] | 135/206 |
| battle/gen9doubles, 1 thread | +2.3% | +2.8% [-2.1, +11.7] | 226/342 |
| championsvgc, 1 thread, n = 16 | +1.1% | +1.4% [-5.7, +10.2] | 207/349 |
| gen9singles, 1 thread, n = 16 | +2.1% | +2.7% [-1.8, +6.6] | 426/611 |
| championsvgc, 1 thread, n = 1024 | +0.8% | +0.7% [-5.5, +9.9] | 55/102 |
| championsvgc, 4 threads, n = 1024 | +1.6% | +1.6% [-0.7, +3.5] | 125/184 |

After it, wide loads right after a store take 4.2% (they were 7.3%) of
battle/championsvgc.

### 20. Coin-flip branches replaced by arithmetic: KEPT

After 19, about 360 of the 880 simulated mispredictions per step were on
branches missed at least 28% of the time (the rest are mostly aliasing in the
simulated predictor). The commonest that have a cheap alternative:

- `position_of_mon` (which of the two slots a Pokemon is in: 23 per step of
  battle/championsvgc, half of them wrong) compares both slots and adds up the
  answers. Written with `|` and `then`, the compiler made it a branch on the
  first again; as `first + 2 * second` it stays arithmetic.
- `emergency_exit` first asks whether anything in the battle handles the
  event, which has the same answer all battle long.
- the masks' memo compares a Pokemon's three fields with one branch.
- the own overlay's `reviving` flag comes from a mask made once per side.

Instructions, against main before and after: battle/championsvgc -11.54% to
-11.67%, gen9ou -12.46% to -12.59%, gen9doubles -10.54% to -10.70%,
vec-env-actions/championsvgc -17.67% to -17.79%, vec-env/gen9singles -14.22%
to -14.50%. Wall clock against 19 (same code, several runs):

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| battle/championsvgc, 1 thread | +2.6% | +2.6% [-5.7, +7.1] | 112/176 |
| the same, second run | +3.0% | +2.9% [-3.3, +7.7] | 114/167 |
| the same, third run | +3.6% | +2.1% [-9.2, +8.4] | 148/262 |
| battle/gen9doubles, 1 thread | +2.6% | +2.4% [-4.9, +9.4] | 196/316 |
| battle/gen9ou, 1 thread (three runs) | -0.6 to -1.1% | -0.4 to -0.8% | 308/683 |
| championsvgc, 1 thread, n = 16 | +2.7% | +2.4% [-3.7, +10.7] | 333/522 |
| gen9singles, 1 thread, n = 16 | -0.2% | -0.1% [-7.7, +7.5] | 263/539 |
| championsvgc, 1 thread, n = 1024 | +3.4% | +1.3% [-7.1, +5.6] | 52/92 |
| championsvgc, 4 threads, n = 1024 | +3.7% | +2.7% [-2.2, +6.6] | 114/173 |

A gain in doubles; in singles, where the slot is always 0 and the branch was
free, a loss smaller than the spread. A version with the old branch for
singles only was worse in both (gen9ou -1.5% to -1.9%). Each part alone was
inside the noise of moving code around (about 1.5%).

What this says about the method: the simulated predictor has a short history,
and the real one learns many branches it misses. The gain per simulated
misprediction was much smaller here than in 19, where the branches depended
on which move is used.

### 19. One table says which moves have hooks of their own: KEPT

A new way of looking for ideas: callgrind with branch simulation
(`--branch-sim=yes`, this machine's cache sizes), mispredicted branches added
up by *source line* over all the functions a line is inlined into. The most
expensive kind is `match move_id { ids::A => .., ids::B => .., _ => nothing }`:
the compiler searches the arms by comparing the id with one in the middle,
which goes either way like a coin, though the answer is nearly always "no
arm". 103 such places ran 1,647 instructions and 82 simulated mispredictions
per step of battle/championsvgc, 3,068 and 122 in gen9ou, 1,153 and 70 in
vec-env-actions.

`resolve/own.rs` has a table with a bit per step of a move (`onTry`,
`onTryHit`, `onHit`, `basePowerCallback`, ...) for each move, made at compile
time. A step asks it once and skips all its hooks; for the moves that have
one, they run as before, now out of line. The yes-or-no hooks (`handles`,
`breaks_protect`, `is_two_turn`, ...) are `const fn`s that the table asks for
every move; the others are listed with the moves they name, and a test reads
their source and compares (also that a hook whose default arm calls another
has that one listed). Debug builds run every skipped step on a copy of the
battle and check that it changes nothing.

The first version missed `hazards::on_hit` (Defog, Tidy Up), called from the
default arm of `field::on_hit`: the debug check caught it in 70 golden
replays. The part of the test about default arms was added for it.

Instructions, against main before and after: battle/championsvgc -8.90% to
-11.54%, gen9ou -9.74% to -12.46%, gen9doubles -8.14% to -10.54%, gen9vgc
-8.02% to -10.51%, battle-sets/championsvgc -7.60% to -10.06%,
vec-env-actions/championsvgc -16.00% to -17.67%, vec-env/championsvgc -11.65%
to -13.59%, vec-env/gen9singles -12.93% to -14.22%. Wall clock against 17,
which gains more than the instructions say:

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| battle/championsvgc, 1 thread | +3.2% | +4.6% [-4.6, +11.6] | 155/242 |
| the same, second run | +6.1% | +6.3% [-3.0, +11.5] | 179/249 |
| battle/gen9ou, 1 thread | +9.9% | +7.7% [+0.6, +17.7] | 220/290 |
| championsvgc, 1 thread, n = 16 | +5.8% | +4.8% [-2.9, +14.1] | 321/479 |
| the same, second run | +4.4% | +4.4% [-4.3, +13.3] | 332/500 |
| gen9singles, 1 thread, n = 16 | -0.3% | +3.8% [-4.8, +10.4] | 530/815 |
| championsvgc, 1 thread, n = 1024 | +3.5% | +4.8% [-2.1, +15.1] | 62/86 |
| championsvgc, 4 threads, n = 1024 | +5.8% | +4.2% [-1.2, +9.3] | 103/153 |

### 18. Handlers sorted by one key: DROPPED

`Handler::compare` compares five fields in turn. A sort of up to eight
handlers by one 128-bit key (order, priority, speed, sub-order, effect order),
with the selection sort only for equal keys, was slower: battle/championsvgc
-8.90% to -8.72%, gen9ou -9.74% to -9.57%. The lists are two or three
handlers long, and making the keys costs more than the comparisons.

### 17. Events with no handler skip their handler list: KEPT

`BeforeMove` (before each move), `DisableMove` and `TrapPokemon` (each active
Pokemon, each turn) and `Residual` (each turn) set up a handler list (four
handlers of 48 bytes), ran each module's collector over it, sorted it and ran
it, almost always empty or, for `Residual`, from one or two modules. Each now
first asks for what the collectors look for, at once: one test of the
volatiles (each module exports the constant it tests, `BEFORE_MOVE`,
`RESIDUAL`, ...), the status, Gravity or Fairy Lock, and whether an ability
or item handles the event. `manipulation::end_turn` no longer lists the
active Pokemon when nothing attacked.

Debug builds run the full path next to every short one and compare: no
handler collected, or the same state and generator.

Instructions, against main before and after: battle/championsvgc -5.75% to
-8.90%, gen9ou -5.90% to -9.74%, gen9doubles to -8.14%, gen9vgc to -8.02%,
battle-sets/championsvgc to -7.60%, vec-env-actions/championsvgc -14.12% to
-16.00%, vec-env/championsvgc to -11.65%, vec-env/gen9singles -10.94% to
-12.93%. Wall clock against 15, best / median [quartiles]:

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| battle/championsvgc, 1 thread | +3.1% | +3.2% [-6.7, +14.4] | 152/232 |
| the same, second run | +6.3% | +3.3% [-2.5, +11.5] | 158/236 |
| battle/gen9ou, 1 thread | +1.7% | +3.6% [-10.3, +18.1] | 152/264 |
| championsvgc, 1 thread, n = 16 | +2.5% | +2.2% [-4.0, +11.0] | 301/475 |
| the same, second run | +3.1% | +2.7% [-5.1, +13.7] | 300/478 |
| gen9singles, 1 thread, n = 16 | +1.2% | +0.5% [-10.0, +8.8] | 412/781 |
| championsvgc, 1 thread, n = 1024 | +2.2% | +2.5% [-1.4, +7.7] | 60/92 |
| championsvgc, 4 threads, n = 1024 | +6.2% | +2.9% [-2.6, +7.7] | 92/151 |

A first version skipped `conditions::residual_handlers` (Leech Seed, Perish
Song, ...), which `volatiles::residual_handlers` called on its last line: the
golden replays and seven other tests failed. That is why the debug
comparison is there; no fixture or test changed.

### 16. A loop of its own for the queue's refresh before a move: DROPPED

The queued actions keep their priority and target, so `queue::refresh` wrote
only the speed where nothing could change the rest (no `ModifyPriority`
handler on the user, no draw). battle/championsvgc -5.75% to -5.84%,
vec-env-actions/championsvgc -14.12% to -14.19%, gen9ou -5.90% to -6.36%: the
test costs 70 of the 150 instructions it saves, and in doubles spread and
self-targeting moves draw or take the long way. Not worth 60 lines.

### 8e. More compiler settings: DROPPED

`-C no-vectorize-loops`: same instructions (within 0.1 points), time -0.4% to
+0.3%. `-C no-vectorize-slp`: 0.1 to 0.5 points more instructions, time -0.3%
(battle), -1.4% (env n = 16, both formats). LLVM's
`-sink-insts-to-avoid-spills` (meant for what 14 fixed by hand): 0.1 to 0.4
points fewer instructions, time -0.2%, -0.9%, -1.2%. Medians of 171 to 620
pairs, 1 thread.

### 15. A quiet event compares only the inputs it depends on: KEPT

Whether anything handles an event is told from the memo's masks, after
comparing all their inputs (ability, item, status, volatiles) of the target,
or, for `eachEvent('Update')` after every hit and action, of all four active
Pokemon: 22 instructions each. For one event known at compile time most of
that doesn't matter: the volatiles and statuses that handle it are constants
(usually none), so it is enough that the ability and item are the mask's.
Debug builds compare each answer with fresh masks, as before.

Instructions, against main before and after: battle/championsvgc -4.27% to
-5.75%, gen9ou -4.86% to -5.90%, vec-env-actions/championsvgc -13.20% to
-14.12%, vec-env/gen9singles -9.98% to -10.94%. Wall clock against 14, 1
thread, two runs, median [quartiles]: battle/championsvgc +0.5% [-7.5, +6.2]
and +0.7% [-7.8, +8.4], battle/gen9ou +1.9% [-5.4, +13.1] and +1.3% [-2.5,
+6.3] (355 wins of 551), championsvgc n = 16 +0.5% and +0.9%, gen9singles
n = 16 +1.3% (511 of 862), 4 threads n = 1024 +0.5% (92 of 161). Every median
is a gain, none clear of the spread.

Learned: `iter().all(|x| ...)` over the active Pokemon compiled its closure
out of line, where the event is no constant (+2 points instead of -1.5); a
loop over positions costs 38 instructions a Pokemon for the addresses alone.
Looking at the slots by constant index is what pays.

### 14. Moves without work the compiler hoisted for rare ones: KEPT

A profile by instruction address (runs of straight-line code, with how often
each ran) shows costs that no source line explains. Three were large:

- `begin_move_action` cleared `prankster_boosted` on all 12 Pokemon; the
  loop, of stride 544 bytes, compiled to a vectorised one of 300
  instructions. It now finds the one that has it (about 517 instructions per
  step less).
- `spread_move_hit` was inlined in the hit loop, so that everything in it that
  is the same for every hit (addresses, mostly) was worked out before the
  first: about 300 instructions per move, and most moves hit once. No longer
  inlined (527 per step less).
- `data` was either the dex's or a changed copy (Fling, Parental Bond), so
  that each field's address was computed from whichever it was, on every
  move. The copies now go to the rest of the pipeline as an argument
  (178 per step less).

Instructions, against main before and after: battle/championsvgc -1.56% to
-4.27%, gen9ou -2.54% to -4.86%, gen9doubles -1.69% to -3.85%,
battle-sets/championsvgc -1.30% to -3.50%, vec-env-actions/championsvgc -11.56%
to -13.20%, vec-env/championsvgc -6.60% to -8.48%, vec-env/gen9singles -8.77%
to -9.98%. Wall clock against 13, best / median [quartiles]:

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| battle/championsvgc, 1 thread | +1.1% | +1.9% [-4.0, +9.4] | 145/229 |
| the same, second run | +0.8% | +1.9% [-3.1, +10.2] | 146/225 |
| battle/gen9ou, 1 thread | +1.3% | +2.1% [-5.4, +11.4] | 162/265 |
| championsvgc, 1 thread, n = 16 | +1.1% | +1.8% [-3.3, +8.6] | 297/477 |
| the same, second run | +1.5% | +1.4% [-2.1, +5.2] | 330/520 |
| gen9singles, 1 thread, n = 16 | +1.8% | +0.5% [-2.5, +4.3] | 458/828 |
| championsvgc, 1 thread, n = 1024 | +0.5% | +1.4% [-1.2, +6.9] | 66/100 |
| championsvgc, 4 threads, n = 1024 | +1.5% | +2.1% [-2.8, +9.5] | 114/183 |

Tried with it and dropped: the same for Psycho Shift's copy in
`spread_move_hit`, three ways (the rest of the function called, called with
the first half inlined, or a second copy of it for Psycho Shift): 0.2 to 0.9
points worse on battles, since the helpers of a function with two callers are
no longer inlined, or the extra call costs more than it saves.

### 13. The overlay keeps the engine's request as it is: KEPT

`Battle::active_request` built an `ActiveRequest` that the view converted,
field by field, to an `OwnActive` with the same fields. The view's types are
now aliases of the engine's, the usable moves are found in one pass over the
moves instead of three, and a Pokemon's move list is copied without a loop.

Instructions, against main before and after: overlay/championsvgc 0 to
-15.87%, vec-env-actions/championsvgc -10.64% to -11.56%, vec-env/gen9singles
to -8.77%, vec-env/championsvgc to -6.60%. Wall clock against 12, best /
median [quartiles]: 1 thread gen9singles n = 16 +2.1% / +2.1% [-2.7, +8.8]
(550 wins of 846), championsvgc n = 16 +0.5% / +0.8% [-9.2, +11.0], n = 1024
+1.3% / +0.5% [-5.9, +3.4]; 4 threads n = 1024 -6.8% / +0.4% [-5.3, +6.6]. Only
singles is told from the noise.

A first version failed 32 of 47 recorded channel fixtures: their digests hash
the overlay's fields in declaration order, and `ActiveRequest` declared the
same fields in another. Its order is now the overlay's old one, with a note.
No fixture changed.

Tried with it and dropped: leaving `OwnTeam::observe` early for a Pokemon
already known (-0.01%).

### 12. Queued moves work out their target only when it is read: KEPT

Before each move the queue's speeds and priorities are computed again. For
each queued move that found its target, which only `ModifyPriority`'s event
reads. When nothing in the battle handles that event, only the target's
draws matter: `order::draw_target` tells the cases that draw nothing
(singles, a target still standing, moves on the user) from the types and
one HP check, and debug builds compare its draws with `get_target`'s. The
Pokemon's position is also looked up once instead of twice.

Instructions, against main before and after: battle/championsvgc -0.10% to
-1.58%, gen9ou -0.37% to -2.54%, gen9vgc -1.61% and gen9doubles -1.69%
after, battle-sets/championsvgc -0.43% to -1.30%, vec-env-actions/championsvgc
-9.71% to -10.64%. Wall clock, 1 thread, best / median [quartiles]:
battle/gen9ou +2.6% / +2.9% [-2.0, +10.1], battle/championsvgc +1.1% / -0.6%
[-11.7, +2.3], vec-env n = 16 +0.7% / +0.2% [-8.3, +8.7]: inside the spread
(the machine was noisy), kept for the instructions.

### 10. Legal actions as a bit set: KEPT

A slot's legal actions were a list of up to 40 actions (161 bytes), pushed
one by one, searched to check a choice and walked again to fill the masks.
Now a set: 60 places for moves (slot, target, gimmick, in the order the
lists had), 6 for switches, 1 for the pass. The targets a kind of move
takes come from a table, `check` is a bit test and the masks are filled
from the bits. `Battle` is 290 bytes smaller.

Same lists in the same order: a program outside the repository hashed every
list, mask and shown list (and one joint list and its verdicts in 40) of
300 battles in each of the 8 presets on main and here, 1.75 million lists:
identical.

Instructions against main (which has commits 1 to 3b too): legal/* -18% to
-26%, vec-env-actions/championsvgc -9.7% (-7.8% before), vec-env/gen9singles
-6.6% (-6.1%), battle/* -0.1% to -0.4%. Wall clock against 3b (a noisy hour:
the quartiles include 0, the medians over so many pairs don't move):

| | best | med [quartiles] | wins |
|---|--:|--:|--:|
| championsvgc, 1 thread, n = 16 | +3.1% | +3.2% [-4.0, +9.4] | 1195/1871 |
| gen9singles, 1 thread, n = 16 | +2.4% | +2.2% [-2.7, +7.7] | 2069/3238 |
| championsvgc, 1 thread, n = 1024 | +2.9% | +2.8% [-1.7, +10.2] | 248/354 |
| championsvgc, 4 threads, n = 4096 | +5.3% | +2.5% [-1.0, +5.8] | 284/409 |
| battle/championsvgc, 1 thread | +1.2% | +0.5% [-6.6, +8.2] | 503/908 |

Full gate at this commit (without the baseline and release-config.sh): 758
Rust tests, 681 Python tests; the redirect test known to fail in this
sandbox is the one failure. `docs/python/gen_api.py` isn't in the checkout,
so the gate's API reference step is skipped, as full-gate.sh does. Live
Showdown conformance: 60 battles with traces in each of championsvgc,
championsbss, gen9singles, gen9doubles, gen9vgc and gen9ou, and 60 with
choice probes in championsvgc and gen9vgc (46,590 probes): all pass.

### 8d. BOLT on top of PGO: DROPPED

LLVM BOLT 20 (Ubuntu's package), with a profile from its own
instrumentation (no hardware counters here), on a PGO build of commit 10.
It removes 25% of the taken branches (`-dyno-stats`), and the time doesn't
move: ext-tsp blocks, hfsort functions and splitting against the same PGO
build, best / med: championsvgc n = 16 -1.5% / -0.3%, n = 1024 +1.4% / -0.4%,
4 threads n = 4096 +2.2% / +1.2%, gen9singles +0.4% / +1.0%, battles -1.4% to
-0.4%; cdsort with cdsplit no better. All inside the spread. Code layout
isn't what limits the engine after PGO: only less work is.

### 8c. PGO flags: DROPPED

A PGO build of the wall-clock bench, with the profile of
`tools/pgo_wheel.py`: main's is 7-11% faster than its plain build, and the
branch's gains carry over (at 3, PGO against PGO: championsvgc n = 16
+7%, n = 1024 +26%, 4 threads n = 4096 +23% to +33%).
`-enable-split-machine-functions`, `-enable-ext-tsp-block-placement` and
`-hot-callsite-threshold=6000`: all within 0.6% of the plain PGO build on
env and battle runs (131 to 260 pairs).

### 9. Phase batching: DROPPED

Resolving 4 to 32 battles of a shard, then observing them all: +1.5-2% best
case at n = 16 and n = 1024, inside the spread, for a step split in two halves.
The engine itself got no faster (its own code doesn't fit the L1 instruction
cache, whatever runs in between).

### 8a. Compiler settings: DROPPED

Against the release profile (thin LTO, one codegen unit, O3), best case:

| | env n = 16 | env n = 1024 | battle |
|---|--:|--:|--:|
| fat LTO | +0.8% | -1.0% | -0.6% |
| opt-level 2 | -1.5% | +4.0% (med -0.6%) | -2.4% |
| inline threshold 50 | -1.9% | -2.0% | -2.1% |
| inline threshold 500 | -0.4% | -0.7% | -1.0% |

opt-level s and inline threshold 100 were only timed with the first, noisy
harness: -5 to -12% (s), no clear difference (100).

### 8b. Huge pages: DROPPED

`GLIBC_TUNABLES=glibc.malloc.hugetlb=1` (20 MB of huge pages in use): +0.9% at
n = 1024 on 1 thread, -1.4% on 4, inside the spread.
