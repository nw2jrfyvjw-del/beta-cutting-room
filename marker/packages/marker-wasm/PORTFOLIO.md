# Browser nesting pool

`createMarkerNester(config)` and `nest(job, options, onProgress)` keep their existing signatures.
All geometry and validation run in Rust. The host selects the shortest result already checked by Rust.
No SharedArrayBuffer or COOP/COEP headers are needed.

```ts
const nester = createMarkerNester({ cores: 4 });
await nester.ready;
const result = await nester.nest(job, { preset: 'production', seed: 42 }, draw);
// nester.stop() retains the best checked marker; nester.dispose() releases memory.
```

- `config.cores` caps the preloaded pool. All workers load before `ready` resolves.
- `options.cores` caps active searches for that job. It cannot exceed the preloaded pool.
- Both accept integers 1 through 8. Device limits can reduce the actual count.
- Default: hardwareConcurrency minus one, at most eight. Phones use at most two. Reported memory at most 2 GB limits the pool to one; at most 4 GB limits it to two.
- Workers remain loaded until `dispose`, so repeated jobs work offline. Idle workers still retain their WASM heap.
- Quick, Production and Overnight allocate 30, 120 and 900 seconds. An explicit `time_limit_s` overrides the preset. Overnight is bounded, not an unlimited search.
- Each active worker receives a different seed. Wall-clock stopping and scheduling prevent exact replay despite a fixed seed.
- `result.search` records `{ preset, time_limit_s, cores }`, including streamed results. The optional field is also persisted by the native Rust result type; older files can omit it.
- `progress.result` is the global best checked layout. Only the final pool event has `done: true`. `seconds` uses one pool clock; `memory_bytes` sums heaps reported by active workers, not whole-browser memory or idle heaps.
- Stop reaches every active worker. A five-second watchdog retains an available checked checkpoint. No checkpoint means rejection. Initialization has a separate 30-second watchdog.
- A closed instance must be disposed and recreated. A throwing progress callback rejects the job and closes the workers.

## Measuring real workers

Build WASM first. Supply a JSON array of public `{ id, job }` cases. Use separate output directories for each condition:

```sh
node scripts/wasm-benchmark.mjs cases.json out/one 2 1 60
node scripts/wasm-benchmark.mjs cases.json out/pool 2 8 60
```

Run from this package directory. The last three arguments are round seconds, requested cores and total search seconds. Check `cores_used` in each row: device limits may reduce eight. The tool uses headless Chromium, independent Rust validation, and a host watchdog. Worker mode has no CPU throttle. Omitting the cores argument preserves the old, different renderer-thread study.

Several workers use more CPU and memory than one. In the 1.0 browser study (11 frozen public cases, one seed, 60 s, eight-CPU Linux host), seven workers gained 0.67 percentage points of useful yield over one worker on average (5 wins, 5 ties, 1 loss of 0.10 points); two and four workers gained 0.28 and 0.52. Stopping the weaker half of the workers at 20% and 40% of the time gave the same mean, so the browser default keeps every worker running. An optional `portfolio: { prune_at, prune_keep }` option exists for measurements. Seven workers used up to 192 MB of WASM memory on a 668-piece job. See [the results](../../bench/results/2026-11-06-nest10-workers.md). The native pool is described below.

## Native desktop, CLI and server

Native `/api/nest` options accept `preset`, `cores` and `time_limit_s` with the same meaning and result metadata as the browser. Omitted time uses the selected preset. An explicit time wins. Native default search count is physical cores minus one (at least one), bounded by process CPU availability. An explicit `cores` count can use all available physical cores. The browser's eight-worker/device-memory limits still apply only in the browser.

`options.cores` is the native independent-search count. Legacy HTTP `workers` and `runs` fields are accepted, but do not configure this pool. Each search uses one Sparrow separator worker. Recorded native portfolio seeds are normalized to JavaScript-safe integers for lossless browser/project round trips. Seeds differ, and unconstrained searches rotate input, reversed and shuffled construction orders. The coordinator publishes only independently checked global improvements.

### Schedule (1.0)

Every core starts one search. Search 0, the anchor, uses the base seed and the source order, like a one-core search. At 20% and 40% of the allowance the coordinator stops the weaker half of the other (helper) searches, ranked by their best length. The anchor and the stronger helpers then finish on free cores. Stopped helpers keep their checked layouts; the best checked layout always wins. This default (`PortfolioPlan::recommended`) was chosen from the 1.0 study: see [the results](../../bench/results/2026-11-06-nest10-workers.md).

Each search checks its own intermediate layouts within 5% of its time. Dense markers report hundreds of small improvements per minute; checking every one took up to half of a search thread in 0.9. The final layout and the newest unchecked improvement are always checked, so live updates on dense jobs arrive less often but are still independently valid. The coordinator checks only the shortest new candidate.

Benchmarks can override the schedule with an optional `portfolio` object in the options JSON (`anchor_threads`, `threads`, `max_searches`, `staged_start`, `restart_at`, `restart_gap`, `diverse`, `prune_at`, `prune_keep`). Unknown fields are rejected. The CLI accepts it as the hidden `--portfolio` flag; `--trace` writes the coordinator record.

`POST /api/nest/cancel` requests cooperative server Stop and returns the current status, including its last checked result. `GET /api/nest/status` continues to work while compute capacity is occupied. The original nest request resolves with the best checked result after workers finish stopping. If no checked layout exists, the search returns an error. Construction/current geometry operations and final validation can add Stop and deadline overhead. Desktop Stop kills its owned solver process and returns its last streamed checked result.

CLI:

```sh
beta-marker nest job.json --preset production --cores 8 --seed 1 -o result.json
beta-marker nest job.json --preset overnight --progress-json -o result.json
```

Ctrl+C requests Stop and saves the best checked result. `--progress-json` emits checked best layouts as JSON Lines on stderr. For benchmark compatibility, an explicit positive `--runs` selects the legacy scheduler. In that mode `--workers` keeps its old separator meaning; otherwise it is an alias for `--cores`.

The native Rust bridge is `beta_marker_nest::production::nest_with_engine`. Matching hosts pass their existing rule-aware engine into this coordinator. `ProductionOptions` leaves the older `NestOptions` Rust API unchanged. `MarkerResult.search` is optional; new Rust result literals need `search: None` when no search metadata applies. Batch hosts must divide the core budget if they run several portfolios concurrently.

Desktop fresh settings use physical cores minus one (within the existing 1..64 setting range). Saved worker-thread settings remain the desktop CPU cap. A per-job core request can lower that cap; change the saved setting to raise it. Existing saved caps are not silently discarded during upgrade.
