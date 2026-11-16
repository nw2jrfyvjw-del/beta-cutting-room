# Worker allocation study - 1.0 (roadmap item 5)

Measurement window: **2026-11-06, 05:50 to 18:35 UTC**. Every saved layout in this study passed the independent Rust validator (native CLI `validate`), and every locked piece stayed exactly in place.

**Short answer.** Multi-core search was sometimes worse than one worker because each search spent a large share of its time re-checking its own intermediate layouts (on dense jobs the coordinator alone spent 4.6-15.1 s of 60 s), and eight such searches also crowded each other out. Checking is now limited to 5% of search time, and dense jobs (more than 150 pieces) stop the weaker half of the helper searches at 20% and 40% of the time. With these changes, eight cores beat one core on average and on almost every case; the old eight-core pool regressed against one core on 151+ piece jobs. This is a same-machine, same-wall-time study on a shared server. It is not a commercial-parity claim.

## What went wrong in 0.9 (diagnosis)

Four dev cases with 154-616 pieces, seed 1, 60 s, eight-CPU affinity. Search 0 of every pool uses the same seed and order as the one-core search, so its improvement sequence can be matched step by step against the one-core run.

| Finding | Evidence |
|---|---|
| Each improvement was checked in full two or three times. | One-core runs on dense jobs reported 116-226 improvements per minute. The coordinator alone spent 4.6-15.1 s of 60 s checking them, at 0.04-0.09 s each; the search thread checked each one twice more. On the Lectra job `lectra-57991` (125 pieces, outlines with up to 228 points) one check took about 0.6 s, so the 0.9 search spent most of its minute checking. |
| More concurrent searches ran slower each. | Matched steps of search 0 were reached 1.06-1.14 times later with four searches and 1.51-1.68 times later with eight. Eight searches used 314-319 CPU-seconds of a possible 480 on the shared host. |
| The one-core-equivalent search lost its place. | With eight searches, search 0 ranked 7th or 8th of 8 on all four jobs. With four, it ranked 1st to 4th. |
| Cold start was not the problem. | Time to the first checked marker was 0.4-1.2 s for one, four and eight searches alike. Staged start was therefore not pursued. |
| Memory grows with searches. | Peak resident memory on the 616-piece job: 86 MB (1), 307 MB (4), 556 MB (8). |

## What changed

1. **Checking budget (native and browser).** A search checks an intermediate layout only while its checking time stays under 5% of elapsed time. The final layout and the newest skipped one are always checked, so every published layout is still independently valid. Live updates on dense jobs arrive less often. The coordinator uses an unbounded channel (a slow check can no longer block a search) and checks only the shortest new candidate.
2. **Native schedule.** Every core starts one search. Search 0 (the anchor) always runs to the end. On jobs with more than 150 placements, the weaker half of the other searches stops at 20% and 40% of the time; tied searches are never stopped. Smaller jobs keep every search.
3. **Browser schedule.** Unchanged worker count (logical processors minus one, at most eight; phones two). Every worker runs to the end.
4. **Measurement tools.** `PortfolioPlan` options, a coordinator trace, hidden CLI flags `--portfolio` and `--trace`, the `beta-round10-bench` runner, and seed/plan parameters for the browser worker benchmark.

Tried and not adopted: restarting lagging searches from the checked incumbent at 40% (dev mean similar, but 3 of 8 dense trials lost against one core and one dense garment lost); pruning every job (lost against the unpruned pool on small locked and defect garments in the first eval round; see below); staged start (no cold-start problem found); browser pruning (no gain). Diversity of Sparrow settings and refinement around gaps, locks and defects were not tested in the time available.

## Frozen cases

Cases were frozen before any trial ([case list and hashes](2026-11-06-nest10-cases.json)). The Lectra tasks come from the 0.9 frozen 100-task sample, ranked by SHA-256 of `round10-nest10:<id>` inside each piece-count group: eval 2 / 3 / 6 / 8 tasks for 1-25 / 26-75 / 76-150 / 151+ pieces, then dev 4 / 4 for 76-150 / 151+. Garments: dense BETA blocks at S2 M3 L3 XL2 (T-shirt S3 M4 L4 XL3) on 1500 mm (750 mm folded), open/folded, with a 20 mm start defect plus a 40 mm hole where marked; three FreeSewing jobs and one BETA polo from the 0.9 study; two lock cases that fix the three largest placements of a 0.9 layout. Eval: 19 Lectra + 9 garments = 28 cases. Dev: 8 Lectra + 4 garments = 12 cases. Dev cases chose the candidates; eval cases measured them.

## Main result: frozen eval, final default (E2)

28 eval cases x 2 new seeds (23, 24), 60 s, 224 trials, all valid, locks kept. Final binary `4654155`. Paired by case and seed against the new one-core search; ties within 0.1 pp of useful yield; "cases" uses the mean of the two seeds.

| Condition | Valid | Mean vs one core (pp) | Median | W / T / L trials | W / T / L cases | Worst case (pp) | vs Lectra mean / median (pp) |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1.0 one core | 56/56 | 0 | 0 | - | - | - | -1.81 / -2.26 |
| 0.9 eight cores (before) | 56/56 | -0.29 | +0.10 | 28 / 12 / 16 | 16 / 3 / 9 | -9.67 | -2.81 / -2.46 |
| **1.0 eight cores (default)** | 56/56 | **+0.70** | **+0.31** | **38 / 16 / 2** | **22 / 6 / 0** | **-0.01** | -1.38 / -2.23 |
| 1.0 four cores (default) | 56/56 | +0.62 | +0.16 | 33 / 19 / 4 | 21 / 6 / 1 | -0.65 | -1.45 / -2.27 |

Mean change against one core by case group (W / T / L trials):

| Condition | Lectra 1-25 | Lectra 26-75 | Lectra 76-150 | Lectra 151+ | Garment open | Garment dense | Garment folded | Folded + defect | Defect | Lock |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 0.9 eight cores | +0.14 (2/2/0) | +0.61 (3/2/1) | -2.10 (5/1/6) | -1.05 (5/3/8) | +0.32 (1/1/0) | +0.37 (2/0/0) | +0.32 (2/0/0) | +0.74 (3/2/1) | +2.52 (2/0/0) | +2.57 (3/1/0) |
| 1.0 eight cores | +0.18 (2/2/0) | +0.79 (5/1/0) | +0.52 (9/3/0) | +0.30 (9/7/0) | +0.32 (1/1/0) | +0.36 (2/0/0) | +0.04 (1/1/0) | +0.73 (3/1/2) | +2.06 (2/0/0) | +3.16 (4/0/0) |
| 1.0 four cores | +0.15 (2/2/0) | +0.68 (4/2/0) | +0.44 (9/3/0) | +0.24 (7/7/2) | +0.36 (1/1/0) | +0.05 (1/1/0) | +0.19 (1/1/0) | +0.34 (2/2/2) | +2.08 (2/0/0) | +3.36 (4/0/0) |

Against the 0.9 eight-core pool (the shipped "before" at the same eight CPUs and 60 s), the default gained **+0.98 pp** on average (median +0.04; cases 12 / 12 / 4). The four case losses were small: dense kurta with a hole -0.46, Titan with locks -0.45, dense folded shirt -0.28, `lectra-53658` -0.12 pp. Four cores against the 0.9 eight-core pool: +0.90 pp mean (cases 10 / 12 / 6, worst -1.25).

| Condition | First checked marker, s (151+) | Last improvement, s | Wall s mean / max | CPU-seconds | Peak RSS MB mean / max |
|---|---:|---:|---:|---:|---:|
| 1.0 one core | 0.47 (0.66) | 49.4 | 58.3 / 62.1 | 57 | 36 / 148 |
| 0.9 eight cores | 0.49 (0.70) | 49.7 | 58.3 / 61.9 | 433 | 180 / 522 |
| 1.0 eight cores | 0.47 (0.67) | 49.6 | 58.4 / 62.1 | 375 | 191 / 711 |
| 1.0 four cores | 0.46 (0.64) | 49.1 | 58.3 / 62.3 | 204 | 103 / 427 |

Reading the table:

- **Never worse than one core, in practice.** At eight cores no case was worse than the one-core search by more than the 0.1 pp tie band (worst -0.01). Two of 56 trials were worse by more than 0.1 pp. At four cores one case was worse: Teagan folded with a defect, -0.65 pp (mean of two seeds). This is measured behaviour, not a guarantee: the anchor search shares the machine with the others.
- **Dense jobs no longer regress.** On 151+ pieces the 0.9 pool lost 8 of 16 trials against one core (-1.05 pp); the default won 9 and lost none (+0.30 pp).
- **Fabric.** Mean useful yield rose by 0.70 pp over one core and by 0.98 pp over the 0.9 eight-core pool at the same wall time. The Lectra gap column uses recorded Lectra results from other hardware and longer time limits, on this eval cohort only; do not compare it with the 0.9 report's 100-task cohort.
- **Cost.** The default used 375 CPU-seconds per minute of search on eight CPUs (the 0.9 pool used 433), and up to 711 MB on the 668-piece job. Time to the first checked marker did not change.

## First eval round (E1): checking budget plus pruning on every job

28 cases x 2 seeds (21, 22), 60 s, 280 trials, all valid. Paired by case and seed against the new one-core search. Ties are within 0.1 percentage points (pp) of useful yield. "Cases" uses the mean over the two seeds.

| Condition | Valid | Mean vs one core (pp) | Median | W / T / L trials | W / T / L cases | Worst case (pp) | vs Lectra mean / median (pp) |
|---|---:|---:|---:|---:|---:|---:|---:|
| 0.9 one core | 56/56 | -1.03 | -0.04 | 6 / 28 / 22 | 2 / 14 / 12 | -9.60 | -3.35 / -2.96 |
| 1.0 one core | 56/56 | 0 | 0 | - | - | - | -2.03 / -2.70 |
| 0.9 eight cores | 56/56 | -0.47 | +0.09 | 28 / 11 / 17 | 14 / 6 / 8 | -9.89 | -3.09 / -2.67 |
| 1.0 eight cores, prune all | 56/56 | +0.44 | +0.31 | 37 / 15 / 4 | 21 / 6 / 1 | -2.61 | -1.51 / -1.97 |
| 1.0 four cores, prune all | 56/56 | +0.36 | +0.18 | 32 / 22 / 2 | 20 / 8 / 0 | -0.05 | -1.69 / -2.24 |

Mean change against one core by case group (W / T / L trials):

| Condition | Lectra 1-25 | Lectra 26-75 | Lectra 76-150 | Lectra 151+ | Garment open | Garment dense | Garment folded | Folded + defect | Defect | Lock |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 0.9 one core | -0.02 (0/4/0) | -0.23 (1/4/1) | -2.52 (1/2/9) | -1.16 (1/8/7) | -0.04 (1/0/1) | +0.01 (0/2/0) | -0.17 (0/0/2) | -0.01 (0/6/0) | -1.91 (0/1/1) | -0.84 (2/1/1) |
| 0.9 eight cores | +0.03 (1/3/0) | +0.29 (3/2/1) | -2.18 (5/1/6) | -1.00 (4/3/9) | +0.22 (2/0/0) | +0.93 (2/0/0) | +0.65 (2/0/0) | +0.82 (5/1/0) | -0.74 (0/1/1) | +1.70 (4/0/0) |
| 1.0 eight cores, prune all | +0.03 (0/4/0) | +0.66 (5/0/1) | +0.82 (10/2/0) | +0.36 (9/5/2) | +0.32 (2/0/0) | +0.92 (2/0/0) | +0.67 (2/0/0) | +0.61 (3/3/0) | -2.61 (0/1/1) | +0.62 (4/0/0) |
| 1.0 four cores, prune all | +0.01 (0/4/0) | +0.30 (4/2/0) | +0.56 (9/3/0) | +0.26 (7/7/2) | +0.20 (2/0/0) | +0.79 (2/0/0) | +0.50 (1/1/0) | +0.48 (4/2/0) | +0.01 (0/2/0) | +0.34 (3/1/0) |

What E1 showed:

- **The checking budget is the largest single gain.** The new one-core search beat the 0.9 one-core search by 1.03 pp on average (median +0.04; 12 case wins, 2 losses, worst loss -0.13 pp). The gain sits in dense Lectra jobs with detailed outlines: `lectra-57991` (125 pieces) rose from 57.3-57.7% to 66.4-67.7% useful yield and `lectra-85363` (668 pieces) from 53.1-54.3% to 60.8-61.5%, at the same 60 s (two seeds each).
- **The 0.9 regression reproduced.** The old eight-core pool lost to the new one-core search on 9 of 16 trials of 151+ pieces and on 6 of 12 trials of 76-150 pieces.
- **Pruning every job was wrong for small garments.** Against the old eight-core pool it lost on the two lock cases (-1.08 pp) and on the dense kurta with a hole (-1.87 pp). Traces showed why: on constrained jobs all helpers often had the same construction length at 20% of the time, so the ranking was a tie, and on small jobs the early ranking did not predict the final one. One kurta trial ended 5.3 pp below one core because the anchor's clean-suffix stage got less CPU. Dev data had already shown pruning helping only the 151+ group. The default was changed to prune only jobs above 150 placements and never on ties, and E2 re-measured it on new seeds.

## Dev screening (S1)

12 dev cases x 2 seeds (11, 12), 60 s, 144 trials, all valid. Against the new one-core search:

| Condition | Mean (pp) | Median | W / T / L trials | W / T / L cases | Worst case | CPU-seconds |
|---|---:|---:|---:|---:|---:|---:|
| 0.9 one core | -0.23 | -0.16 | 2 / 8 / 14 | 1 / 3 / 8 | -1.03 | 64 |
| 0.9 eight cores | +0.17 | +0.03 | 11 / 4 / 9 | 6 / 1 / 5 | -1.26 | 321 |
| 1.0 eight cores, no schedule | +0.61 | +0.39 | 15 / 6 / 3 | 9 / 2 / 1 | -0.11 | 313 |
| 1.0 eight cores, prune all | +0.63 | +0.51 | 17 / 6 / 1 | 9 / 2 / 1 | -0.22 | 215 |
| 1.0 eight cores, restart at 40% | +0.67 | +0.57 | 16 / 4 / 4 | 9 / 2 / 1 | -0.23 | 316 |

On the 151+ dev group the means were +0.06 (no schedule), +0.31 (prune) and +0.03 (restart); 0.9 eight cores was -0.75 there.

## Resources and timing (E1, 60 s allowance)

| Condition | First checked marker, s (151+) | Last improvement, s | Wall s mean / max | CPU-seconds | Peak RSS MB mean / max |
|---|---:|---:|---:|---:|---:|
| 0.9 one core | 0.48 (0.68) | 48.6 | 58.2 / 61.5 | 64 | 31 / 78 |
| 1.0 one core | 0.48 (0.69) | 48.8 | 58.3 / 62.3 | 57 | 35 / 155 |
| 0.9 eight cores | 0.49 (0.70) | 49.5 | 58.4 / 61.9 | 440 | 176 / 481 |
| 1.0 eight cores, prune all | 0.49 (0.71) | 48.6 | 58.4 / 63.2 | 251 | 175 / 699 |
| 1.0 four cores, prune all | 0.47 (0.70) | 49.3 | 58.3 / 62.6 | 149 | 94 / 374 |

Wall time includes process start and result output (some easy jobs stop early at a proven bound). No trial reached the outer ceiling (allowance + 180 s). CPU-seconds are user + system time of the process; the 0.9 pool used more CPU mostly for checking.

## Browser workers (B1)

11 eval cases without locks (2 Lectra 151+, 2 Lectra 76-150, 7 garments), seed 1, 60 s, real Web Workers in headless Chromium on the same eight-CPU affinity, round time 2 s. All 77 layouts passed native replay with the independent validator. Paired against the new one-worker browser search:

| Condition | Mean (pp) | Median | W / T / L | Worst | Wall s mean / max | Watchdog retained | WASM memory MB mean / max |
|---|---:|---:|---:|---:|---:|---:|---:|
| 0.9, 1 worker | -0.19 | 0.00 | 2 / 6 / 3 | -2.05 | 61.0 / 65.0 | 0 | 11 / 28 |
| 0.9, 7 workers | +0.30 | 0.00 | 4 / 2 / 5 | -0.64 | 61.3 / 65.0 | 1 | 51 / 192 |
| 1.0, 2 workers | +0.28 | 0.00 | 4 / 5 / 2 | -0.98 | 60.9 / 65.0 | 1 | 19 / 57 |
| 1.0, 4 workers | +0.52 | +0.02 | 4 / 6 / 1 | -0.66 | 61.3 / 65.0 | 1 | 36 / 110 |
| 1.0, 7 workers | +0.67 | +0.07 | 5 / 5 / 1 | -0.10 | 61.2 / 65.0 | 1 | 59 / 192 |
| 1.0, 7 workers, prune | +0.67 | +0.36 | 7 / 3 / 1 | -0.49 | 61.1 / 65.0 | 1 | 58 / 179 |

The single watchdog row in each condition is the 668-piece Lectra job, which overran the 60 s allowance by more than five seconds in every condition except 0.9 one worker; the host kept its last checked checkpoint. In the browser this job barely improved beyond its first layout (51.7-51.8% in every condition), against 60.8-61.5% for the native one-core search. One seed only: treat the browser numbers as a pilot. Defaults chosen: worker count unchanged, no pruning.

## Defaults chosen

| Host | Default | Evidence |
|---|---|---|
| Native (desktop, CLI, server) | Physical cores minus one searches; prune the weaker helper half at 20% and 40% only above 150 placements; 5% checking budget | E2, E1, S1 |
| Browser | Logical processors minus one workers (at most eight; phones two; memory caps unchanged); no pruning; 5% checking budget | B1 |

## Method and provenance

- Host: AMD Ryzen 9 9900X3D (12 cores, 2 L3 domains), shared with other services (load average about 5-10 on 24 logical CPUs during the study). Every trial ran on CPUs 0-7 at nice 10, one trial at a time. CPUs 0-7 are not exclusive: other services and SMT siblings shared them, which is why eight searches got about 5.3 cores in the diagnosis. Condition order rotates by case; seeds and cases are paired.
- Binaries were built on the host from `git archive` snapshots: 0.9 = `b09645e` (`cd1271a9...`), E1 candidate = working tree `12b5986` (`15d85ca3...`, equal to commit `cad40a1`), final = `4654155` (`f82b0820...`). The browser study used WASM built from nest sources of `87e707f` (new) and `b09645e` (0.9).
- Runner: `bench/public/round10.rs` (`prepare`, `run`, `summarize`). It records validity, locks kept, useful yield, efficiency, Lectra reference gap, first and last checked improvement, wall time, CPU-seconds and peak resident memory (polled from `/proc`). Raw rows: [summary JSON](2026-11-06-nest10-summary.json).
- Recorded Lectra efficiency comes from different hardware and time limits. The gap column is for orientation only.
- Limits: two seeds per eval case; 28 eval cases; one host; one 60-second allowance (Production 120 s and Overnight were not re-measured); browser one seed. A short validation replay overlapped the first E2 trial.
