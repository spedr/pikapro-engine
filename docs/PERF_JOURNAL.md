# Performance journal

A log of the performance hunt after 0.3.0, on the branch
`claude/pikapro-engine-perf-g973jd`: the commits it names are that branch's.
"The final code" is `7d55898`; the fixes of the reviews after it aren't
measured here. The newest ideas come first in "Ideas tried".

The maintainer ended the hunt. Its own stopping rule, five ideas in a row under 1% on
every headline workload, was not met: of the last five, 57 gained 1% in battles, 60 14%
on `Battle::new`, and 61 5.8% on `Battle::fork` (dropped, because battles got slower).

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

## Result: main (`bd86e07`) against the final code (`7d55898`)

**Python package** (`pikapro.rl.VecEnv`, plain wheels, both players observed,
`basic` observation, random actions, the sample teams; steps a second, medians;
pairs taking turns on the same seeds):

| format | n | threads | main | branch | med [quartiles] | wins |
|---|--:|--:|--:|--:|--:|--:|
| championsvgc | 64 | 1 | 122,502 | 201,450 | +64.1% [+61.5, +67.7] | 370/371 |
| championsvgc | 256 | 1 | 118,580 | 189,831 | +58.7% [+53.5, +68.3] | 349/354 |
| championsvgc | 1024 | 1 | 86,323 | 156,176 | +81.6% [+73.7, +89.8] | 295/296 |
| championsvgc | 64 | 4 | 355,299 | 539,136 | +51.3% [+47.4, +56.0] | 1029/1030 |
| championsvgc | 256 | 4 | 343,019 | 600,768 | +72.8% [+67.3, +83.0] | 1057/1057 |
| championsvgc | 1024 | 4 | 327,739 | 616,652 | +80.6% [+59.3, +104.5] | 1137/1137 |
| championsvgc | 4096 | 4 | 304,105 | 534,857 | +73.2% [+61.6, +82.3] | 1745/1745 |
| gen9singles | 64 | 1 | 201,705 | 301,001 | +49.4% [+45.6, +53.3] | 589/594 |
| gen9singles | 1024 | 1 | 123,755 | 236,266 | +88.8% [+70.4, +106.7] | 458/458 |
| gen9singles | 1024 | 4 | 577,630 | 913,582 | +60.0% [+37.9, +84.4] | 1918/1922 |

**Rust, plain builds.** Four versions side by side, each linked 16 times with its
functions *and its data tables* in random order (see "Data placement"), timed in turns
on identical work. Percent, `+` is faster: the mean over the 16 orders of the median
pair, with the half width of its 95% interval. The 4-thread VecEnv runs use the Python
package's lasting threads on the branch and main's own threads on main:

| workload | threads | over main | over `74826a9` | over `a919e77` |
|---|--:|--:|--:|--:|
| VecEnv championsvgc, n = 16 | 1 | +65.5 ± 0.9 | -0.10 ± 0.37 | -0.47 ± 0.23 |
| VecEnv championsvgc, n = 1024 | 1 | +84.3 ± 3.0 | -0.55 ± 0.80 | -0.32 ± 0.53 |
| VecEnv gen9singles, n = 16 | 1 | +45.6 ± 0.4 | +0.02 ± 0.38 | -0.19 ± 0.38 |
| VecEnv championsvgc, n = 64 | 4 | +53.7 ± 0.9 | +0.20 ± 0.29 | -0.36 ± 0.22 |
| VecEnv championsvgc, n = 1024 | 4 | +87.1 ± 4.2 | +0.44 ± 0.34 | -0.18 ± 0.23 |
| VecEnv championsvgc, n = 4096 | 4 | +72.0 ± 4.7 | -0.41 ± 0.88 | -0.01 ± 0.36 |
| battle/championsvgc | 1 | +55.5 ± 0.4 | +0.97 ± 0.21 | -0.29 ± 0.31 |
| battle/gen9vgc | 1 | +47.7 ± 0.5 | +1.00 ± 0.43 | -0.17 ± 0.59 |
| battle/gen9ou | 1 | +45.7 ± 0.5 | +1.01 ± 0.46 | -0.47 ± 0.35 |
| battle/gen9doubles | 1 | +48.7 ± 0.4 | +0.63 ± 0.30 | -0.53 ± 0.31 |
| battle/gen9singles | 1 | +38.3 ± 0.8 | +0.42 ± 0.49 | -0.70 ± 0.54 |
| battle/championsvgc | 4 | +48.3 ± 2.0 | +1.43 ± 0.78 | +0.16 ± 0.89 |
| battle-sets/championsvgc | 1 | +41.1 ± 0.3 | -0.26 ± 0.20 | -0.56 ± 0.16 |
| player view | 1 | +20.4 ± 1.0 | +0.03 ± 1.11 | -0.51 ± 0.84 |
| basic encoder | 1 | +69.5 ± 1.7 | +0.11 ± 0.69 | +1.29 ± 1.39 |
| legal actions | 1 | +183.4 ± 6.8 | +1.89 ± 0.58 | +0.32 ± 0.58 |
| `Battle::fork` | 1 | +28.1 ± 1.9 | +0.17 ± 1.95 | +1.03 ± 1.82 |
| `Battle::new` | 1 | +54.0 ± 1.2 | +16.63 ± 1.14 | -0.54 ± 0.81 |

**What the fixes after `a919e77` cost** (last column): up to about 0.5%. The
clearest are battle-sets, -0.56 ± 0.16%, and VecEnv, -0.47 ± 0.23% at n = 16 and
-0.36 ± 0.22% on 4 threads at n = 64; battles on one thread are -0.17 to -0.70%, two of
the five inside their interval. Instructions differ by at most 0.12% there. Timed
commit by commit in the same way, no single fix stands out: the steps between commits
are -0.44 to +0.37%, none clearly different from 0. The one cost whose cause is known is
the copy of the old battle in `Env::restart` (0.15% of a championsvgc step).

Legal actions gain far more time (1.41 to 0.47 ms a pass) than their instructions
suggest (-18%). It repeats in every order; why was not looked into.

**PGO against PGO** was measured at `74826a9` only (medians over main):

- VecEnv championsvgc, n = 16, 1 thread: +68.1%
- VecEnv championsvgc, n = 1024, 1 thread: +88.2%
- VecEnv gen9singles, n = 16, 1 thread: +46.4%
- VecEnv championsvgc, n = 1024, 4 threads: +57.1%
- battle/championsvgc, 1 thread: +51.5%
- battle/gen9ou, 1 thread: +38.1%
- battle-sets/championsvgc, 1 thread: +37.9%
- `Battle::new` championsvgc, 1 thread: +33.4%
- `Battle::fork` championsvgc, 1 thread: +32.4%

**Instructions** (`cargo bench-insns check`, Ubuntu 24.04, so not comparable with
`benches/insns-baseline.txt`):

| workload | main | branch | change |
|---|--:|--:|--:|
| battle/championsvgc | 384,428,185 | 308,415,955 | -19.77% |
| battle/gen9vgc | 343,828,031 | 280,509,618 | -18.42% |
| battle/gen9ou | 791,413,021 | 615,764,745 | -22.19% |
| battle/gen9doubles | 606,960,932 | 494,782,303 | -18.48% |
| battle/gen9singles | 979,802,645 | 793,055,817 | -19.06% |
| battle-events/championsvgc | 198,193,222 | 160,017,020 | -19.26% |
| battle-sets/championsvgc | 251,681,732 | 210,360,749 | -16.42% |
| fork/championsvgc | 10,605,685 | 7,888,283 | -25.62% |
| legal/championsvgc | 2,699,135 | 2,217,070 | -17.86% |
| legal/gen9vgc | 2,907,945 | 2,200,070 | -24.34% |
| legal/gen9ou | 2,116,915 | 1,578,680 | -25.43% |
| legal/gen9doubles | 3,376,845 | 2,462,260 | -27.08% |
| legal/gen9singles | 2,020,755 | 1,456,930 | -27.90% |
| request/championsvgc | 10,294,221 | 10,028,133 | -2.58% |
| render/omniscient | 9,921,016 | 9,921,462 | +0.00% |
| render/p1 | 9,944,893 | 9,945,339 | +0.00% |
| render/spectator | 9,811,932 | 9,812,378 | +0.00% |
| view/championsvgc | 3,296,995 | 3,268,622 | -0.86% |
| encode-basic/championsvgc | 2,449,411 | 1,665,813 | -31.99% |
| vec-env/championsvgc | 285,333,120 | 227,928,846 | -20.12% |
| vec-env/gen9singles | 174,371,848 | 141,381,223 | -18.92% |
| vec-env-actions/championsvgc | 288,214,077 | 223,817,025 | -22.34% |
| overlay/championsvgc | 7,561,532 | 5,052,552 | -33.18% |
| construct/championsvgc | 3,389,758 | 2,588,966 | -23.62% |
| construct/gen9vgc | 3,234,758 | 2,453,966 | -24.14% |
| construct/gen9ou | 3,297,358 | 2,540,966 | -22.94% |
| construct/gen9doubles | 7,601,368 | 6,609,561 | -13.05% |
| construct/gen9singles | 5,099,063 | 4,262,056 | -16.41% |
| import/championsvgc | 23,927,346 | 24,004,111 | +0.32% |

## Data placement: a flaw in the comparisons from 54 on

Those links in random order moved only the functions. The read-only data kept one
place per version: `.rodata` began 32 bytes into a cache line in every link of
`74826a9`, 16 in `a919e77`, 0 in the final code. Two commits whose battle code differed
by 10 bytes in a switch-out then measured 0.3 to 0.6% apart in battles, in two runs.
With the data shuffled too, that is gone (-0.11 ± 0.35 and +0.02 ± 0.29%).

So a difference of half a percent in the entries 54 to 61 can come from this and proves
nothing. What was kept after `74826a9` (57, 59 and 60) was measured again with the data
shuffled, the fixes included (column "over `74826a9`"): `Battle::new` +16.6 ± 1.1%,
legal actions +1.9 ± 0.6%, battles +0.4 to +1.4%, battle-sets -0.26 ± 0.20%, and no
clear change of VecEnv (-0.55 to +0.44%).

For such a comparison link with `-Clink-arg=-fuse-ld=lld` and
`-Clink-arg=-Wl,--shuffle-sections=.text*=N,--shuffle-sections=.rodata*=N,--shuffle-sections=.data*=N`.

## Checks on the final code (`7d55898`)

- rustfmt, clippy (also with the PyO3 layer), the dependency rule, notices, docs: clean.
- Rust, whole workspace: 775 passed, 0 failed, 1 ignored (golden replays, determinism
  and doc tests among them). No fixture, digest or tolerance was changed and no test
  removed. Tests that use a changed API follow it with the same expected values; the one
  expectation that changed is a layout: `volatiles_hold_every_flag` pinned `Volatiles` at
  96 bytes and now pins 16, and 80 for the order (`fd82e0f`).
- Python, editable build and released wheel: 684 passed, 21 skipped, 1 failed each:
  `test_a_redirect_never_sends_the_token_in_clear_to_another_machine`, which fails
  on main too in this sandbox (its proxy). Skipped: tests that need torch,
  stable_baselines3 or poke_env, and those against a real Showdown server.
- The two files with the tests against a real Showdown server, run on their own with
  `--real-showdown`: 46 passed.
- Live Showdown conformance (`tools/showdown-oracle`): 60 battles in each of
  championsvgc, championsbss, gen9singles, gen9doubles, gen9vgc and gen9ou, 46,590
  choice probes, the view and the channel checks: 0 failed.
- Compared with main by hash, all eight formats, everything identical:
  - events and results of random battles: 100,000 a format with sets drawn from every
    ability, item and move; 60,000 with those that touch the queue and the speeds;
    30,000 with moves that reorder the queue;
  - lists of legal actions, masks and results of 3,000 battles a format;
  - everything `VecEnv.step` returns in Python (observations, masks, rewards and the
    rest, 17 GB) over 600 steps of 256 battles a format, on 1 and 4 threads.

**Not possible here, to be run by the maintainer:** `cargo bench-insns update` on
Ubuntu 22.04 (every improved workload is outside the baseline's 2%), timings on
Apple Silicon and ARM64 (nothing here was measured on either), PGO wheels from
Python (`tools/pgo_wheel.py`), `docs/python/gen_api.py --check` (the script isn't in
this checkout), and the Python tests that need torch, stable_baselines3 or poke_env.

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

## Profile of the final code (`7d55898`, championsvgc, both players observed)

ns per battle step, 1 thread, by phase; both versions in one run, mean over 8 links in
random order (a slower hour than the starting profile's):

|    n | | engine | view | overlay | encode | masks | other | total |
|-----:|-|-------:|-----:|--------:|-------:|------:|------:|------:|
|   16 | main | 5036 | 537 | 400 | 1293 | 185 | 194 | 7646 |
|   16 | branch | 3092 | 428 | 228 | 626 | 112 | 142 | 4630 |
| 1024 | main | 7250 | 982 | 719 | 2977 | 227 | 106 | 12263 |
| 1024 | branch | 3456 | 483 | 257 | 556 | 193 | 68 | 5024 |

(At n = 1024 the phases leave out the read-ahead, which the total has.)

Time by function (sampled every 97 us):

- VecEnv n = 16: the encoder 10.8%, `run_queue` 6.3%, libc (`memset`, `memcpy`) 5.5%,
  `each_update` 3.6%, `spread_move_hit` 3.4%, the tracker's `apply` 3.3%, `use_move`
  2.9%, `resolve_action_parts` 2.6%, then nothing above 2%.
- VecEnv n = 1024: the step's own loop with the read-ahead 23.3%, the encoder 6.6%, libc
  5.4%, `run_queue` 4.6%, then nothing above 3%.
- battle/championsvgc: `run_queue` 9.6%, `each_update` 6.0%, `spread_move_hit` 5.2%,
  `resolve_action_parts` 4.0%, `use_move` 3.9%, then nothing above about 3%.

At `74826a9`: an IPC near 3, some 56 mispredicted branches a step (119 before idea 38;
spread thin; by a branch model calibrated on this CPU), 8% of the time on instructions
right after a load.

**What was looked at and not tried, each worth half a percent or less by its
share of the profile:** an accuracy step with one event mask (0.4% of the
instructions), a "plain move" flag for `run_move_effects` (0.2 to 0.5%), a move's
target stored resolved (0.25%), one copy less of `MoveData` (0.4%), the two side
rows of an observation written once for both players (0.3%; nothing else in the two
observations is the same), teams prepared for `set_teams` (0.8% of
battle-sets only).

**What would need a decision:** see "Proposals" below.

## Ideas 54 to 58 measured again, and what was wrong

54 to 58 were dropped at first as "under 1% on every headline workload", from single
binaries and mostly single runs. One binary can't show that: where the linker puts
the code moves `Battle::new` by up to 3% and most others by 1%. So all five and the
unchanged code were linked 16 times each with the functions in random order (lld's
`--shuffle-sections`, seeds 1 to 16, all counted) and timed side by side. Percent,
`+` is faster; mean over the 16 orders with the half width of its 95% interval:

| workload | threads | 54 | 55 | 56 | 57 | 58 |
|---|--:|--:|--:|--:|--:|--:|
| VecEnv championsvgc, n = 16 | 1 | -0.29 ± 0.46 | +0.19 ± 0.29 | -0.27 ± 0.47 | +0.24 ± 0.41 | +0.18 ± 0.30 |
| VecEnv championsvgc, n = 1024 | 1 | -0.18 ± 0.64 | +0.20 ± 1.07 | -0.87 ± 0.83 | -0.13 ± 0.98 | +0.06 ± 0.64 |
| VecEnv gen9singles, n = 16 | 1 | +0.09 ± 0.67 | +0.19 ± 0.56 | -0.61 ± 0.43 | +0.00 ± 0.40 | -0.46 ± 0.41 |
| VecEnv championsvgc, n = 64 | 4 | -0.20 ± 0.31 | -0.27 ± 0.35 | -0.01 ± 0.39 | +0.21 ± 0.43 | -0.20 ± 0.26 |
| VecEnv championsvgc, n = 1024 | 4 | -0.19 ± 0.54 | -0.08 ± 0.78 | +0.19 ± 0.74 | +0.47 ± 0.79 | -0.08 ± 0.52 |
| VecEnv championsvgc, n = 4096 | 4 | -0.10 ± 0.70 | +0.03 ± 0.87 | -0.57 ± 0.83 | +0.61 ± 0.55 | -0.27 ± 0.64 |
| battle/championsvgc | 1 | +0.00 ± 0.49 | +0.22 ± 0.54 | **+1.08** ± 0.64 | +0.58 ± 0.67 | +0.22 ± 0.56 |
| battle/gen9vgc | 1 | -0.15 ± 0.59 | -0.30 ± 0.43 | +0.24 ± 0.73 | +0.62 ± 0.39 | -0.38 ± 0.32 |
| battle/gen9ou | 1 | -0.13 ± 1.19 | -0.16 ± 0.52 | +0.47 ± 0.40 | +0.92 ± 0.58 | -0.13 ± 0.70 |
| battle/gen9doubles | 1 | -0.08 ± 0.50 | +0.52 ± 0.66 | +0.73 ± 0.92 | +0.95 ± 0.71 | -0.02 ± 0.36 |
| battle/gen9singles | 1 | +0.41 ± 0.50 | -0.18 ± 1.27 | +0.31 ± 0.55 | +0.56 ± 0.46 | +0.04 ± 0.89 |
| battle/championsvgc | 4 | -0.43 ± 0.58 | +0.50 ± 0.95 | +0.09 ± 0.95 | +0.67 ± 0.81 | +0.11 ± 0.65 |
| battle-sets/championsvgc | 1 | +0.19 ± 0.44 | -0.02 ± 0.42 | +0.32 ± 0.48 | -0.55 ± 0.41 | +0.05 ± 0.47 |
| player view | 1 | -0.10 ± 0.44 | +0.40 ± 0.95 | +0.92 ± 0.91 | +0.76 ± 1.08 | +0.24 ± 0.84 |
| basic encoder | 1 | -0.30 ± 0.67 | -0.44 ± 0.92 | -0.33 ± 0.71 | +0.24 ± 0.52 | **+1.16** ± 0.78 |
| legal actions | 1 | +0.07 ± 0.32 | +0.01 ± 0.35 | **+1.30** ± 0.37 | +0.03 ± 0.30 | -0.24 ± 0.44 |
| `Battle::fork` | 1 | -0.00 ± 2.12 | +0.67 ± 1.42 | **+1.03** ± 1.96 | +0.67 ± 1.76 | +0.91 ± 1.57 |
| `Battle::new` | 1 | -0.56 ± 1.19 | -0.26 ± 1.15 | -0.89 ± 1.42 | -1.67 ± 1.15 | +0.37 ± 1.09 |

**56 is over 1% and should not have counted as a failure** (59 is the version that
was kept): legal actions +1.30%,
battle/championsvgc +1.08%. It loses on the environment (-0.87% at n = 1024, -0.61%
in gen9singles), so as it was it is still not worth keeping, but the stopping
condition was not met. 57 is a real gain in whole battles (+0.6 to +0.9% in all five
formats), which single runs had shown as "both sides of 0".

**Learned:** gains near 1% need shuffled links. From here on ideas are judged by this
grid, not by one binary.

## The review's findings

Two reviews of main..`74826a9` found six things. All six were right.

| | finding | fix |
|---|---|---|
| a | A panic while an environment starts its next episode left a half-built battle beside the old sheets, episode and seed. | `7224e7f`: `Env::restart` keeps a copy of the old battle and puts it back on an error or a panic, so the old episode is whole, as on main. Costs 7 ± 1 ns of a championsvgc step (0.15%). |
| b | `transformed_into` and `own_species` weren't reset when a Transform ended. | `888d97e`: reset in `clear_volatile_state`, the only way it ends. The other moved fields had kept their reset. |
| c | `Battle.state()` in Python had changed without a note, and showed "Bulbasaur" for a Pokemon that isn't transformed. | `c2bd0a8`: both are an `Option`, `None` in Python; entries in both changelogs. No size or speed changed. |
| d | `update_idle_when_well` repeated a list of abilities by hand. | `a46c174`: one list (`cures_status`), and a test over every ability and item. It found one disagreement, harmless in play: berries of old generations. |
| e | `DRAWS` listed the move targets by hand. | `110dd05`: built from the list that is checked at compile time. |
| f | `end_turn` repeated `manipulation::on_field`. | `693670c`: uses the helper, no slower (-0.13 to +0.01% instructions). |

## What can change a queued action (the check of `a919e77`)

While every queued action is marked, `queue::refresh` doesn't work out priorities and
speeds again. So whatever changes them must clear the mark or be seen by the refresh.
**One case did neither, and it was a real bug:** Color Change re-aims its holder's
queued Curse, and the mark stayed. A release build could then draw a target that
Showdown doesn't. Over 60,000 random battles in each format `a919e77` differed from
main in gen9doubles and gen9randomdoublesbattle. Fixed, with a test that fails without
the fix.

| what changes | by what | why the skip is safe |
|---|---|---|
| the move or target of a queued action | Trick-or-Treat and Color Change (a queued Curse) | `Queue::change` clears the mark |
| | Champions' Encore | takes the action out and adds a new one, unmarked |
| | `resolve_target_loc`, `set_original_target` | only while the action is worked out, before it is marked |
| order in the queue | After You, Round, Instruct, Pledge moves | `Queue::insert` clears the mark |
| | Quash | `Queue::change` clears the mark |
| | `retain`, `shift` | order kept, nothing worked out changes |
| slot | switches, drags, Baton Pass, Revival Blessing | `switch_in` forgets the Pokemon that leaves and the one that enters |
| | Ally Switch | forgets both |
| | team preview | no moves are queued yet |
| | a Pokemon revived in its slot, a stale switch | the refresh sees the queue's flags and does it all |
| priority | abilities and items with `ModifyPriority` | such an action is never marked, and a new handler is seen at each refresh |
| | Grassy Glide (terrain, grounded or not) | asked again at each refresh |
| speed | stats, stages, status, items, abilities, Tailwind, Trick Room, Transform, formes | each refresh reads the speeds just worked out by `update_speed` |
| | `FractionalPriority` (Quick Claw and the like) | drawn once, while the action is worked out |
| target draw | a foe faints, comes in or is commanding | who stands is read at each refresh |
| | moves whose target depends on more than that | never marked |
| a request in mid-turn | the queue is put aside and back | nothing moves in between |

The rule is now kept by the queue, not by its callers: only the code that has just
worked out an action's speed marks it, and what other modules insert, push or change
has no mark (`as_mut_slice` is private). Debug builds still do the full refresh on a
copy each time and compare.

**The same comparison found a second difference from main**, unrelated to the queue:
an earlier change (`90eac3f`) made Snipe Shot the only move that ignores redirection
and forgot Sky Drop. No legal team of these formats has Sky Drop. Fixed in `7d55898`,
with a test over every move.

**Learned:** the recorded fixtures and the project's random teams reach neither bug.
Random battles whose sets draw from *every* ability, item and move, compared with main,
found both within minutes. That comparison should have been part of the checks from the
first commit on.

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

### 61. `attackedBy` kept per active slot, not per Pokemon: DROPPED (reverted, was in progress)

The list of who hit a Pokemon is 50 of its 304 bytes and only one on the field
has one. Moved to the slot's `VolatileCounters`, a Pokemon is 256 bytes and a
battle 6,064 instead of 6,448. Over 16 shuffled links, against `a919e77`:
`Battle::fork` +5.8 ± 1.4%, `Battle::new` +4.0 ± 0.8%, VecEnv n = 4096 on 4
threads +0.99 ± 0.66%, but all battles slower (-0.28 to -0.70%) and VecEnv
n = 16 too (-0.21 ± 0.14%). A second version: battles -0.40 to -0.57%, fork +5.0%.
The headline workloads come first, so it went.

Learned:
- The size of the Pokemon isn't what costs. Padded back to 304 bytes, battles were as
  slow (+0.04 ± 0.24% against the small one). Today's code with 50 bytes more of
  counters lost 0.26 ± 0.23% of it; the rest is the changed code in `run_queue`
  (+0.2 to +0.5% instructions).
- Whatever moves into `VolatileCounters` is copied by Baton Pass. The prototype
  passed the list on, which Showdown doesn't, and the tests didn't notice: only a
  comparison with main over random battles with Baton Pass and Metal Burst did.

### 60. New battles copied from a blank one: KEPT (`1aea0e4`)

`BattleState::blank()` copies a state built once instead of writing each default, and
`Battle::new` sets the battle up where its caller keeps it (one 6 KB copy less).
Over 16 shuffled links: `Battle::new` +14.29 ± 0.65%, battles +0.07 to +0.39%,
VecEnv ± 0.1%.

### 59. `PokemonState` in the order of use, without 56's loss: KEPT (`fb75043`)

56 lost in the environment because the new layout made the compiler turn the
overlay's choice between "fainted" and a status into a branch that is hard to
predict. With a `black_box` mask there, against 60 over 16 shuffled links:
championsvgc battles +0.28 ± 0.22%, gen9vgc +0.43 ± 0.42%, gen9ou +0.46 ± 0.47%,
gen9doubles +0.08 ± 0.30%, gen9singles +0.38 ± 0.32%, legal actions +1.05 ± 1.24%,
VecEnv n = 16 -0.01 ± 0.19%, n = 1024 -0.20 ± 0.20%. Small, but it costs nothing.

### 58. The action masks asked place by place, without a loop over the listed moves: DROPPED

`fill_slot_mask_by` (1.0% of the time at n = 16) walks the listed moves bit by
bit, and how many there are is hard to predict. Asked instead for every action
of a move at once (16 bytes against a table of bits, a few SSE2 instructions):
no such branch left, but more instructions (522 to 867 a step,
vec-env-actions/championsvgc +0.67%, vec-env/gen9singles +0.49%). Time:
championsvgc n = 16 +0.4/+0.2% (best/med, 799 wins of 1,562), gen9singles n = 16
-0.3/-0.5%.

### 57. The refresh of the queue before a move, skipped when nothing changed: KEPT in the end (`a919e77`)

*Dropped first (the text below), then measured again over 16 shuffled links: a gain
in every format of whole battles. On top of 59 and 60: championsvgc +0.47%, gen9vgc
+0.72%, gen9ou +0.85%, gen9doubles +0.71%, gen9singles +0.67%, VecEnv n = 16
+0.35 ± 0.19%. Its cost, `Battle::new` -2.6%, came from writing 24 default actions;
with a constant empty queue `Battle::new` gains 2.34 ± 0.87% instead, and
championsvgc battles 1.07 ± 0.24%. It is also the
riskiest change of the branch: see "What can change a queued action".*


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

### 56. `PokemonState` in the order of use: DROPPED (59 is the version that works)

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
