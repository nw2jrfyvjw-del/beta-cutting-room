# Upgrade fixtures (fix14b)

Data made by older BETA builds, to check that 1.0 opens it (tests: `crates/beta-marker-jobdb/src/tests_upgrade.rs`,
browser check: `deploy/critic/r4/fix14b-upgrade.mjs`). All content is invented test data. Files are gzipped JSON.

| File | Made by | What it holds |
|---|---|---|
| `v0.8.0-project-file.json.gz` | the published 0.8.0 browser app, File › Save project file | A shirt style UP-08, order PO-UP08, rolls UPR-1..3 and the cut lay UP08-LAY4 with bundles. The roll width was typed as 1550 in 0.8's "Usable width (cm)" field, so the file holds 15500 mm: the 0.8 data that 1.0 used to call damaged (C14-16). The `local` part is everything 0.8 kept in the browser (localStorage) and `records` its IndexedDB records, so the file is also the 0.8 browser data. |
| `v0.9-project-file.json.gz` | the 0.9 browser app (b09645e), File › Save project file | The sample factory, PO-24117 Navy S changed from 120 to 137 in the order grid, and a new order PO-UPG-09 made with New order. |
| `v0.9-browser-storage.json.gz` | the same 0.9 session | What 0.9 left in the browser: `local` (localStorage) and `indexeddb` (the `beta-jobdb` project snapshot and the `beta-cutting-room` records). |

The 0.9 files are made again with `node deploy/critic/r4/fix14b-make-v09-fixture.mjs <0.9 static app> <out>`.
