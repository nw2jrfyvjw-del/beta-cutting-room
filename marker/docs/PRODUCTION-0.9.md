# Production marker tools, 0.9

All calculations run in Rust. Browser calls use the same writers as native calls.
No UI screens are changed by this package.

## Browser contract

Import `loadProductionTools` from `@beta/marker-wasm`.
The contract is `packages/marker-wasm/src/production.ts`.
Build the marker WASM module before loading these new functions.

- `markerName` expands a template such as `{style}-{fabric}-{sizes}-{width}`.
  Pass the values as strings. Unknown fields are errors. The result is a safe
  filename stem. Add the selected extension after this call.
- `parseLength` returns millimetres. It accepts `25 mm`, `2.5 cm`, `1.25 in`,
  `1 1/8 in`, and signed values. A suffix overrides the default unit.
- `formatLength` formats decimal mm, cm or inches with 0 to 6 decimal places.
- `formatInches` rounds to 1/8, 1/16 or 1/32 inch and reduces the fraction.
- `notch` returns a piece mark. Choose slit, V, T, castle/box or U.
  Supply an inward direction, depth and width in millimetres.
- `drill` returns a piece mark with a centre offset and radius.
  Its second point records the radius. Old one-point drills still work.
  Output uses a closed 64-segment ring for an explicit radius.
- `plotPreview` reports the exact full-size PDF tile count, origins, page sizes
  and total paper feed. It includes the title area and 5 mm page margins.

## Title block

Put `MarkerTitle` in `job.meta.beta_title` to enable the production title block.
Legacy jobs without this object retain their compact basic title. Fields are style, order, fabric,
sizes (including ratio), plies, date, units and version. Dates are explicit;
output dates do not depend on the current clock. Ratio, mm units and BETA build version
come from the actual job and build. Style falls back to piece data.
Other missing fields say `unspecified`.
The title also shows the marker name, measured width and length, recomputed
area efficiency and placement count. PDF, tiled PDF, SVG, DXF and PLT share
this title. ISO and HPGL cutter paths do not cut title text.

## Batch orders

`BrowserBatch` stores complete jobs, nesting options and results. Jobs already
carry pieces, ratios, width, lay and rules. The nester options carry the budget
and quality settings supported by the nesting engine.

`batchStep` owns state changes in Rust. Add, begin, finish, fail, retry, approve,
pause, resume, recover and remove are explicit commands. Remove accepts only queued
items; running, failed, completed and approved items are protected. Finish and approve validate
the exact job and result. `batchRows` recomputes result-table metrics in Rust.

`createProductionBatch` is a thin worker host. Supply a nester factory and an
async snapshot save function. It saves a start before launching the worker.
It runs one job at a time and reuses the pool. A closed pool is replaced.
The pool is disposed when the batch finishes, pauses or fails. Stop pauses the queue and
asks the active worker to return its last valid marker. Resume starts queued
items. Retry applies to failures. A completed result returned after Stop stays
available for review; it is not automatically approved.

Call `batchStep(state, {kind:'recover'})` when reopening a saved batch. This
pauses the batch and returns interrupted items to queued. The host must provide
atomic storage and single-writer ownership across tabs. Do not write from two
tabs at once. The adapter does not supply a database or a lock service.

An optional fifth `createProductionBatch` argument is `onProgress(id, progress)`.
It receives a cloned `NestProgress` for the running item. Show
`progress.result.length` (mm) and `progress.result.efficiency` (fraction) as the
live checked best. These are transient updates, not saved results or approvals.
Use `change({kind:'remove', id})` to persist removal of queued work. Existing
four-argument callers keep working. Finish pending commands before choosing the
next item, so a removed order cannot start from a stale queue snapshot.

Native `beta-marker-queue` already provides durable batch, restart, pause,
resume and retry. New `Queue::approve` stores the operator, time and exact
validated checkpoint. `Queue::approval` reads it. Only completed jobs qualify.
A desktop/server transport still needs to expose these two methods.
The native pipeline stamps each output with its actual order, ratio and plies.

## Cutter travel

ISO keeps marks and internal cuts before outer contours. Explicit notch paths
are cut as strokes; legacy notches retain the postprocessor notch command.
A nearest-neighbour route gets up to two 2-opt improvement sweeps for 256 or
fewer strokes. Larger sets use nearest neighbour. The route never exceeds its
input route length. ISO first chooses nearby start corners on closed paths.

`hpglCutter` exports cutting strokes only. It validates the marker, removes
labels and guides, then orders internal strokes before contours. Its report
compares complete pen-up travel, including the move from internal cuts to
contours. The baseline keeps input order within the required two stages.
Fold-edge HPGL cutter output is rejected; use the existing ISO fold handling.
Machine commands still require the correct controller postprocessor.

## Plotter profiles

Save `PlotterProfile` as JSON in the job library or a local file. It includes
paper width, origin, X/Y scale, three pen assignments, rotation and PDF tile
size. `plotterHpgl` applies origin, calibration and pens and checks paper fit.
Oversize plots are rejected; use a wider profile or the PDF tile option.

`calibrationSquare(100)` makes an uncalibrated 100 mm HPGL square. Measure both
axes. Call `calibrate({}, 100, [measuredX, measuredY])` for a fresh profile.
For a square printed through an existing calibrated profile, pass that profile.
Do not apply calibration twice. PDF tiling uses `profile.pdf_tile_mm` passed as
an export option; the PDF writer keeps true millimetres.

## Consumption and costing

The existing validated report engine is now exposed through the shared API:

- `/api/production/report`: JSON report pack plus `marker_efficiency` (fraction or null).
- `/api/production/report/pdf`: PDF bytes.
- `/api/production/report/xlsx`: Excel workbook bytes.
- `/api/production/report/csv`: JSON map from file name to CSV text.

Use `loadCutRoomCore().request` in the browser. Send `ProductionReportInput`.
Weighted marker efficiency is also printed in the report notes in every format.
It excludes end allowance and weights markers by net area across physical plies.
The input includes order/style/colour/fabric metadata, job, cut plan, GSM, currency,
price per metre, lay cost and purchase wastage percentage. The cut plan holds
end allowance. Existing Rust reports calculate metres, kilograms, per-garment
consumption, efficiency, planned waste and total costs. Optional measured stock
and actuals remain available through Rust `ReportInput`. Planned values are
never labelled as measured use. No GSM or price is guessed. Automatic XLSX creation/modification properties
are fixed to a reproducible epoch; the visible report date stays as supplied.

## Examples and checks

Run `cargo run -p beta-marker-export --example production -- <output-directory>`
from the marker workspace. It writes synthetic PDF, tiled PDF, SVG, DXF, PLT,
ISO, a tile-preview JSON file, a profile and a calibration square.

Unit tests cover names, fractional round trips, calibration, travel and batch
state. Export tests cover title fields, page counts and all shaped marks.
WASM binding tests compare exact native bytes for every factory format.
Worker tests check persistence ordering and failure handling.

For synthetic costing files, run `cargo run -p beta-marker-api --example
production_reports -- <output-directory>`. Use the same folder after running
the factory example. The quote reads its exact job and result.

## 0.9 continuation checks

The synthetic production example includes all five notch shapes and a drill.
Its HPGL cutter travel is 2974.181561 mm before ordering and 2384.920159 mm
after ordering, including the transition between internal and outer cuts.
The four-stop routing fixture is 270 mm before and 100 mm after.
These are synthetic examples, not a factory benchmark.

The real-WASM production parity runner checks 16 cases, including queued
removal and exact production PDF/PLT/DXF/SVG/ISO, costing PDF/XLSX/CSV bytes.
The existing export matrix checks 46 files and six DXF import reports;
the cutting-room runner checks 33 results (its legacy XLSX check excludes
creation time, while production XLSX parity compares complete bytes).

Continuation validation: full marker workspace `cargo test --workspace
--no-fail-fast` recorded 504 passes, one time-limit failure and nine declared
ignores. The existing absolute shade-band matching test passed alone, yielding
505 effective passes. Pattern workspace: 127 passes. Vitest: 537 passes.
Strict workspace/all-target Clippy passed with `-D warnings` after replacing
manual divisibility and moving test modules to the ends of the production files.
The export suite passed 38 tests after the formatter fix. Package and web
TypeScript checks and both production WASM release builds passed.
Browser smokes on the static build: Style 14/14, cutting-room journey 16/16,
phone tour 12/12. An initial Style QA-server mount mismatch was corrected in
the untracked QA helper; application screens were unchanged.
