> Historical browser-only pilot from the start of the 0.9 work. The current native study is recorded in [the main 0.9 report](2026-10-30-public-0.9.md). Implementation and test limitations below describe the pilot at that time.

# 0.9 browser portfolio pilot - 30 October 2026

**Partial report. The native/server 0.9 benchmark matrix has not been run.** This report covers the browser worker pool only. It is not a replacement for the 300-task native 0.8 comparison.

Code revision: `e08fb9cc5e4936047e26c2d596f73cf9b9f7cb16`. No Rust engine source, Sparrow or jagua-rs was changed.

## Measured browser results

| Public job | Pieces | 1 worker efficiency | 8 workers efficiency | Change (pp) | Length 1 / 8 (mm) | Wall time 1 / 8 (s) |
|---|---:|---:|---:|---:|---:|---:|
| freesewing-teagan-M | 4 | 79.8015% | 79.8015% | -0.0001 | 719.65 / 719.65 | 57.61 / 60.65 |
| lectra-33718 | 508 | 71.6496% | 72.4708% | +0.8213 | 6349.34 / 6277.38 | 65.01 / 65.00 |

Teagan M was effectively tied. The dense job improved by 0.8213 percentage points and used 71.95 mm less length. Both dense runs reached the 65-second watchdog (60-second allowance plus five seconds) and retained a checked checkpoint. Four of four saved layouts passed validation again in a fresh Rust WASM instance.

**Eight workers use more CPU and memory than one.** This is a quality comparison at the same wall-time allowance, not at equal total CPU effort. No general nesting gain can be inferred from two jobs and one seed.

| Group (pilot only) | Valid | Mean pp | Median pp | Win / tie / loss |
|---|---:|---:|---:|---:|
| pilot only | 2 | +0.4106 | +0.4106 | 1 / 1 / 0 |
| 1-25 pieces | 1 | -0.0001 | -0.0001 | 0 / 1 / 0 |
| 151+ pieces | 1 | +0.8213 | +0.8213 | 1 / 0 / 0 |

Ties use an absolute difference of at most 0.01 percentage points. Each piece-count group contains only one job. These are development observations, not a representative benchmark.

The dense job's recorded Lectra efficiency is 84.5928% at 305 seconds on different hardware. The eight-worker browser result is 12.1219 points below that record. This is not a controlled vendor comparison.

## Method

- Headless Chrome/156.0.8078.79 on the shared Windows laptop; no CPU throttling. The browser reported 16 hardware threads and 32 GB device memory.
- Actual workers: one or eight, confirmed in each result. Separate WASM heaps; no SharedArrayBuffer or isolation headers.
- Base seed 1, two-second rounds, 60-second allowance. Worker seeds are distinct. The explicit allowance overrides the Quick preset default.
- Fixed inputs chosen before measurement: FreeSewing Teagan M and the first 151+ piece job in the local public sample (33718, 508 pieces). No geometry or constraints were changed.
- Trial order: garment one/eight, then dense eight/one. All trials ran sequentially, without another build or test of this work running alongside them. Other activity on the laptop was not controlled.
- Teagan WASM memory reported: 3.50 / 28.94 MiB; dense: 11.81 / 103.31 MiB (one/eight). This is reported linear memory, not total browser memory.
- Source attribution and eligibility policy: [public dataset audit](../lectra/README.md); FreeSewing fixture provenance remains with the repository fixtures.
- Local source sample SHA-256: `d93776b94277eb3095d93d08978407e1fcdce62a360adb6b0e750a96bb5347b0`. It differs from the frozen 0.8 input hash; do not merge these results into that 300-task matrix.

Raw rows preserve the existing browser runner JSONL structure: [results](2026-10-30-public-0.9-browser.jsonl). The [pilot summary](2026-10-30-browser-portfolio-summary.json) has a distinct schema so it cannot be mistaken for the native paired-release summary.

## Implementation and validation

The pool preserves `createMarkerNester` and `nest` signatures. `config.cores` caps preloaded heaps; `options.cores` caps active searches. Device caps reduce the requested count. Presets are Quick 30 s, Production 120 s and Overnight 900 s; explicit time overrides win. `result.search` records preset, allowance and actual configured workers. Every progress result is the global best checked layout. Stop broadcasts to all workers and retains the best. Workers cancelled before construction stay loaded for the next offline job. Timeouts and worker failures close the affected worker.

See the [worker contract](../../packages/marker-wasm/PORTFOLIO.md). The latest worker implementation is `e08fb9c`; consumers should use the whole branch history through that commit. API updates were appended to the shared round requests file.

- Full Vitest: **530 passed, five skipped**; one test worker and a 30-second test timeout on a busy laptop. Initial run had a missing generated WASM module and a five-second kit timeout; rebuilding WASM and rerunning resolved them.
- Worker tests: **20 passed**. Package TypeScript check passed.
- Headless worker smoke: **13 passed** (offline, live layouts, Stop including eight workers, watchdog, folded/defect/locked rules). The cold-search fixture allowance is now 10 seconds; its improvement-round assertion remains.
- Fresh saved-layout validation: **4/4 passed**.
- Rust workspace excluding desktop: **459 passed, 2 failed, 9 ignored**, using `--no-fail-fast -- --test-threads=1`. This gate is **not green**.

The two unresolved Rust failures are:

1. `beta-marker-match/tests/style_flow.rs::tshirt_edit_grade_fold_match_nest_30_seconds_validate_and_export`: the matching allowance expired before a complete marker.
2. `beta-marker-nest/src/v02/layers.rs::mixed_tests::useful_full_body_and_folded_small_panels_can_mix_without_surplus`: surplus was one instead of zero within its 0.2-second allowance. It passed one isolated rerun but failed the final serial suite.

No Rust source was changed by nest9. These failures remain open; passing isolated runs do not erase the final failures. Desktop and standalone pattern suites, and the full style/journey/tour/app-offline smokes were not run.

## Remaining 0.9 work

- Native desktop, CLI and serve defaults using physical cores, user caps, quality presets and result metadata. The current serve path has no Stop route.
- Native cancellation must preserve Sparrow quality; the existing cancellation entry point uses bounded packing. The public Sparrow Terminator trait permits wrapping without a fork.
- Same-server 0.8 one-worker / 0.9 four-worker / eight-worker 60-second matrix and Production 120-second matrix; all FreeSewing and BETA block open/folded/defect suites.
- Paired dense-marker heuristic experiments, strategy diversity and optional cross-worker warm starts. 0.9 adds independent seeds only.
- Rust persistence of optional browser `result.search` metadata and UI integration in the screens that use it.
- Resolve the two Rust failures and run the remaining release smokes.

The native results are in [benchmarks](../../docs/benchmarks.md#09-native-portfolio-30-october).
