# Checks you can run yourself

These small Node.js scripts check a running BETA Cutting Room server or a built browser app. They need Node.js 22 or later and, for the browser checks, Google Chrome or Microsoft Edge. They never call the internet.

| Script | What it checks | How to run it |
|---|---|---|
| `csrf-check.mjs` | A web page on another site cannot change a running `beta-marker serve` (cross-site requests are refused). | `node deploy/checks/csrf-check.mjs http://127.0.0.1:7878 [token]` — it must print `PASS`. |
| `load.mjs` | First visit on a slow link (1.6 Mbit/s, CPU slowed 4 times, fresh browser profile): time until the screen is usable and the bytes downloaded. | `node deploy/checks/load.mjs <built static app folder> <output folder> factory` (or `shop`). |
| `load-repeat.mjs` | Five fresh-profile readiness runs, median and range. Finish builds first; other programs can affect the result. | `node deploy/checks/load-repeat.mjs <built static app folder> <output folder> factory` (or `shop`). |
| `load-readiness.mjs` | Rejects a missing database engine and its unsaved fallback, then requires a healthy persistent database and working search. These are correctness checks, not benchmark timings. | `node deploy/checks/load-readiness.mjs <built static app folder> <new output folder>` |
| `keyboard.mjs` | Complete Tab cycles, visible focus and live accessibility-tree checks on every main screen in both modes at 360, 768, 1280 and 1920 px. Uses bundled synthetic sample data in fresh profiles. | `node deploy/checks/keyboard.mjs <built static app folder> <output folder>` |
| `serve.mjs` | Serves a built static app folder on `127.0.0.1` for the other checks (with an optional slow link). | `node deploy/checks/serve.mjs <folder> 8771 /beta-cutting-room/app/` |
| `cdp2.mjs` | The small headless-browser driver that `load.mjs` uses. | (library) |

The built static app is `marker/out/static-app` after `npm run build:static -w @beta/marker-web`.

`load-profiles.mjs <app> <out>` records five runs for each mode on the slow link, unthrottled localhost and a restarted, offline-warmed profile. `screen-switch.mjs <app> <out>` records first and repeat screen navigation using the synthetic ledger. `offline-update.mjs <out>` checks that incomplete updates retain the old complete build and that old pages can still load deferred assets after an update. These checks use fresh headless profiles. The static build fails if either Brotli or gzip transfer bytes in the Factory startup graph exceed 900,000.

Keyboard and accessibility-tree checks are automated. They do not replace acceptance testing with NVDA, TalkBack or another screen reader.

Readiness evidence records the tested source fingerprint, raw runs and measured asset hashes. Source changes require new measurements. Different compiler or Node versions can produce different bytes from the same source; normal CI checks the recorded measurements without requiring another platform to reproduce those byte hashes. For an exact-artifact verification on the measured toolchain, set `BETA_VERIFY_MEASURED_ARTIFACTS=1` when running `docs-claims.mjs`. The byte-budget build check runs on every builder's actual output. Set `BETA_SCREEN_SETTLED=1` for a second screen-navigation run that visits Marker with live checks before the repeat; keep the default immediate-repeat run too, so first-use background work remains visible in the evidence.


Accessibility regression (headless Chromium, dev-only MPL-2.0 `axe-core`):

```
node marker/deploy/checks/accessibility.mjs marker/out/static-app qa/a11y
node marker/deploy/checks/commands-accessibility.mjs marker/out/static-app qa/dialogs 0 1 .
```

The first command checks Factory and Shop routes at 360 and 1280 px with axe and Chrome's accessible names. Set `BETA_A11Y_WIDTH=360` for a second command-dialog pass at phone width. The dialog runner checks the command inventory, including unknown-query palettes and dialogs it opens. Pass a tools folder containing `node_modules/axe-core` as its last argument. Keep output and browser profiles in a local QA folder. These tools are never imported by the app.

After the final source build, record `load-profiles.mjs`, then run `publish-readiness.mjs ROOT SUMMARY`. The publisher requires the same source and measured asset hashes as that build. It regenerates the binding, complete raw evidence and published table together. `publish-test-counts.mjs ROOT LOGS` derives release totals from the four completed logs checked by `docs-claims.mjs --tests LOGS`. CI verifies those logs from its web and Rust jobs.
