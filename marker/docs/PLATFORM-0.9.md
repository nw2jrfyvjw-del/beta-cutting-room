# BETA Cutting Room: integrated 0.9 development platform

This development branch brings the cutting-room tools into one linked workflow. The combined branch has passed its software checks and completed its native benchmark. It remains unpublished; factory acceptance is a separate step.

## What is included

- **Patterns:** seven editable garment blocks, measurement charts, grading, drawing and formulas, seam checks, grain, mirrored parts, fabric groups, notches and drills. Paper-photo digitizing includes a scale reference, operator review and tape checks. DXF/PLT interchange has documented limits.
- **Job database:** styles, purchase orders, colour/size quantities, fabric groups, marker orders, versioned markers, lays, rolls and production records. Searchable tables, status filters, a resizable explorer, command palette, shortcuts and dense desktop controls connect these records.
- **Markers:** piece bank, large canvas, properties, locks, defects, folded/tubular layouts, one-way constraints, repeat matching, region improvement with preview/undo, and independent validation. Quality presets are Quick, Production and Overnight. Browser workers and native portfolios use distinct seeds and preserve checked results. Native Stop and presets are connected to the workspace.
- **Production:** batch markers, plot preview/title blocks, shaped notches and drills, cutter ordering, plotter profiles/calibration, order cut planning, fabric/ratio/cost comparison, roll inspection, spreading, cutting, recuts, bundle tickets and sewing issue.
- **Connected actuals:** new linked plans and Floor operations update order progress atomically. Complete garment kits are counted rather than adding unrelated physical parts. Duplicate ticket scans do not issue garments twice. A linked order uses the audited Floor tickets rather than manually generating another set.
- **Durability:** local job database, journalled writes, project backup/restore, stale-window checks, atomic quantity edits, and immediate marker autosave with a synchronous recovery copy when leaving before a durable write completes. Offline browser operation uses local WASM. The server has roles, audit and integration APIs.
- **Demonstration:** a synthetic sample factory fills the libraries and order screens. Four independently checked sample markers have approximately 84.9–86.4% efficiency. They demonstrate those fixtures, not a general efficiency promise.

## Evidence and limits

The flow9 synthetic production journey recorded 333 planned / 50 spread / 50 cut / 50 issued garments in the canonical order. Its 50-order, 200-roll, 5,000-bundle stress fixture opened Home in 1.275 seconds and Library in 1.322 seconds, with a 159.9 ms maximum frame gap. These are measurements on the development machine, not service guarantees. See `JOB-DATABASE.md` for detailed acceptance evidence.

The completed native study validated all 520 layouts. On 100 public tasks, four workers at 60 seconds gained 0.5169 percentage points on average over a fresh 0.8 one-worker/60-second baseline; eight workers gained 0.3214 points. Production at eight workers/120 seconds gained 1.2589 points on its matched 60-task subset (49 wins, 11 ties, zero losses). More workers use more CPU; eight workers at 60 seconds regressed by 0.1010 points on average on the 151+ piece group. Production remained 1.1842 points below the recorded Lectra efficiency on its subset, using different hardware/time conditions. See the [complete report and evidence](../bench/results/2026-10-30-public-0.9.md). No general commercial-parity claim follows from this study. The earlier browser pilot remains separately archived.

Old unmatched Floor history is preserved, but requires reviewed mapping before adding its totals to canonical orders. Linked production currently refuses overcut and requires one colour per plan. An opened roll needs a verified remnant identity before reuse. Factory pattern accuracy, fit, machine adapters, printer scale, real hardware and factory acceptance still require operator validation. No certification is claimed.

## Questions people will ask

**Can this replace commercial CAD immediately?** It covers a broad 2D pattern-to-cut workflow, but production suitability must be established with the factory's own controlled trials. There is no claim of full format compatibility or 3D fit simulation.

**Does the best efficiency mean the best marker?** No. Counts, grain, pairs, matching, defects, clearances and actual fabric use must also pass. Search results are independently checked.

**Does my data leave the factory?** The browser calculations run locally; desktop and self-hosted server options use the chosen machine. Exporting or sharing files is an operator action. Keep backups and protect server access.

**What does GSM do?** It records fabric weight and supports costing where configured. It cannot determine stretch, shrinkage or fit; those need measured inputs.

**What can I say publicly?** “An open-source, offline-first garment pattern and cutting-room platform, built with modern AI tools. We are testing linked production workflows and welcome factory trials and contributors.” Avoid “industrial certified”, “fully compatible” or “beats Lectra/Gerber”.

## Short launch draft

I’m building BETA Cutting Room: an open-source platform that connects garment patterns, markers, orders, rolls, lays and bundle tracking.

The latest development version replaces disconnected forms with a shared job database, a denser marker workspace, batch nesting, plot tools, multi-core search and order progress from actual cutting-room work. It also helps small factories start from their existing paper patterns.

This is a young project built with modern AI tools. We publish test results and limitations, and we need real factory trials to make it better. Pattern makers, cutting-room teams, developers and open-source contributors are welcome.

Use the existing public repository/app links with the released version clearly identified; do not present this development branch as an already deployed release.

## Final integration gates

The combined branch passed 556 native Marker tests (9 declared ignores), 127 Pattern tests, 593 JavaScript tests, all workspace typechecks, the rebuilt five-module static app, and all five headless browser journeys. The first native run exposed two strict contract-test assertions for the added native core/preset options. The tests now verify all original fields and the new defaults separately; the complete native rerun passed.
