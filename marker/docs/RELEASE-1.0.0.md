# BETA Cutting Room 1.0.0 release notes

1.0.0 is the first public release after 0.8.0. It combines the cutting-room work from 0.9 with the Small shop workflows from 1.0. Treat this as a pilot release. BETA is a fun project built with the help of modern AI tools. People review its work, but it is young: try it on one style before you trust it with an order.

<!-- RELEASE: the maintainer fills the download table (size, SHA-256) and the release date when the packages are built. Search this file for "RELEASE:". -->

## In one minute

- **Two ways to work.** The first visit asks one question: **Small shop** (a phone, paper patterns, one question per screen) or **Factory office** (menu bar, job database, dense tables). You can switch at any time.
- **Small shop mode:** a cloth calculator ("Buy N m") whose markers fit your cutting table, with several garments in each marker, a photo of paper patterns beside an A4 sheet with two tape checks, and A4 or chalk-guide printouts. It works offline after the first visit.
- **Factory office:** one job database links style, order, markers, cut plan and lays, rolls, spreading, cutting, bundles and sewing issue. New in 1.0: **Stock** (returned ends and remnants), **all colours in one plan**, **overcut approval**, **pattern revisions with stale markers**, **history import** and a **DXF/RUL round-trip check**.
- **Corrections with a name and a reason:** cancel or shorten a lay, cancel an order, withdraw a marker or overcut approval, take back a damage record. Garments planned above the order are shown with the lays that are no longer needed.
- **Factory server:** one shared job database for the whole factory, with sign-in, six roles and an audit log with the old and new values of every change. Other people's changes appear after a few seconds; without a connection changes are refused, nothing is queued ([self-hosting](SELF-HOSTING.md#shared-job-database-and-roles)).
- **To the cutting table:** the lay sheet names the order, style, marker and sizes and carries the stripe repeat, where the first stripe sits and the match pairs, or the one-way nap; on striped fabric every pass is a whole number of repeats, in the cut plan and on the floor; one lay takes one shade group, and a lay no shade group can fill is said before the floor. Fabric price and GSM are typed on the order (Edit fabric).
- **Backups on a factory server:** `beta-marker jobdb backup` (or Download a backup in the app) makes one consistent file while people work; `jobdb restore` puts it back; the server checks its change journal at start and refuses a second server on the same file ([backup and restore](SELF-HOSTING.md#backup-and-restore)).
- **Open the sample factory** (File › Open sample factory) to see every screen filled with invented data.

How to use it: the [user manual](https://sohitqwer-del.github.io/beta-cutting-room/docs/user-manual.html) (in the app: Help › User manual). Details: [what is new in 0.9](WHATS-NEW-0.9.md), [what is new in 1.0](WHATS-NEW-1.0.md), [Small shop mode](SHOP-MODE.md), [job database](JOB-DATABASE.md), [every feature](FEATURES.md).

## Nesting: where BETA stands

**BETA is behind Lectra on average.** The last full public comparison ran on **0.8.0** (28 October 2026): 300 tasks from Lectra's public client dataset, 60 seconds per task, one seed, a shared server. BETA was **1.39 points below** Lectra's recorded efficiency on average (median −1.57), with **77 wins, 12 ties and 211 losses**.

**1.0 has no new full Lectra run.** The 0.9 and 1.0 nesting changes were measured only against BETA's own earlier versions:

| Change | Test set | Result |
|---|---|---|
| 0.9, four cores vs the 0.8 engine | 100 public Lectra tasks, 60 s | +0.52 points on average (65 better, 28 same, 7 worse) |
| 1.0, eight cores vs one core | 28 cases (19 Lectra tasks, 9 garments), 60 s, two seeds | +0.70 points (22 / 6 / 0 cases); worst case −0.01 |
| 1.0 vs the 0.9 eight-core setting | same 28 cases | +0.98 points on average (12 / 12 / 4 cases); worst case −0.46 |

These are gains over BETA itself. They do not show how 1.0 compares with Lectra, and BETA does not claim parity with any commercial CAD. Method and full tables: [benchmarks](benchmarks.md).

## Honest limits

- **No real-photo acceptance yet.** Digitizing numbers come from 60 rendered test photos. A tape check proves two distances, not the whole outline.
- **No physical acceptance yet.** Sewn samples across sizes, named plotters, label printers and cutters still need trials with factory staff.
- **Folded and tube lays** can still use more fabric than open lays, especially for small orders.
- **Short tables.** When one garment alone needs more than half the table (a kurta on a 2 m table), each marker still holds one garment. Split orders need more search work; no real-phone planning time is established.
- **History import and DXF interchange** were tested with BETA-made files only.
- **Rolls in metres.** A knit roll invoiced in kilograms is converted by hand (the Rolls form gives the rule); there is no kilogram field yet.
- **Job database size.** One job database holds up to 50 MB: about 20 orders of 1,300 garments with 14 markers each. There is no archive command yet; save a project file per season ([details](JOB-DATABASE.md#how-big-a-job-database-can-grow-10)).
- **English only.** Screens, printouts and the manual are in English. Names typed in other scripts (Devanagari, Tamil, Arabic, Chinese …) print correctly on tickets, stickers, lay sheets, marker PDFs, the measurement spec sheet and the production report pack: the app draws each name with the computer's own fonts. A name this computer has no font for, and printouts made with the command line, show it as Unicode code points (for example U+0915), and the app says so; CSV and Excel files keep the names as typed.
- **Shared server:** other people's changes arrive by asking the server every 3 seconds, not instantly. There is no offline mode on a shared server: without a connection nothing is saved.
- **First load:** Factory office's required database engine makes a cold visit heavy. See the [measured readiness times](#first-load-measurements). These are throttled desktop results, not real-phone measurements.
- The Windows installer is not code-signed. No independent security audit is complete; see [SECURITY.md](../SECURITY.md).

**First shared-server connection.** On a page delivered by a BETA server, a first-visit network or server error makes the app wait and retry. **Use this browser only** explicitly chooses a separate local factory.

## First-load measurements

Five sequential profiles per mode and condition. These are browser-only starts with an empty local ledger. Shared-server sign-in and record downloads need separate measurements. The slow-link profile uses a shared **1.6 Mbit/s** response-body pipe, **150 ms** latency per response and Chrome's **4x CPU-throttle setting**. The new build serves Brotli; the earlier build served gzip. These are measured configurations, so the comparison includes compression and startup restructuring together.

Factory office is usable when the welcome is dismissed, Home is visible, the persistent job database is ready and command search opens with input focus. The unsaved fallback is rejected. Small shop is usable when its calculator garment chooser opens. This endpoint does not claim that every tool or the complete offline copy is ready.

<!-- measured-readiness:start -->
| Mode | Profile | Before bytes | Before median (range) | After bytes | After median (range) |
|---|---|---:|---|---:|---|
| Factory office | Cold, 1.6 Mbit/s / 150 ms / CPU 4x | 2,175,194 | 17.632 s (17.301–17.973) | 646,819 | 5.464 s (5.392–5.499) |
| Factory office | Cold, unthrottled localhost / CPU 1x | 2,175,194 | 1.319 s (0.999–1.378) | 646,819 | 0.739 s (0.704–0.839) |
| Factory office | Second visit, warmed profile / CPU 4x | 0 | 1.775 s (1.735–1.953) | 0 | 1.283 s (1.246–1.321) |
| Small shop | Cold, 1.6 Mbit/s / 150 ms / CPU 4x | 50,813–54,941 | 1.797 s (1.750–1.824) | 46,522 | 1.715 s (1.611–1.886) |
| Small shop | Cold, unthrottled localhost / CPU 1x | 2,678,555 | 0.686 s (0.679–0.747) | 1,886,003 | 0.727 s (0.720–0.939) |
| Small shop | Second visit, warmed profile / CPU 4x | 0 | 1.025 s (0.981–1.133) | 0 | 1.010 s (0.988–1.045) |
<!-- measured-readiness:end -->

Host: 11th Gen Intel(R) Core(TM) i9-11900H @ 2.50GHz, 16 logical CPUs, 32 GiB RAM, win32 10.0.26200; Chrome/157.0.8103.39. Own builds and other test runs had finished before recording. Other host activity is uncontrolled; per-probe host CPU busy readings ranged from 15.4% to 39.3%.

“Unthrottled localhost” is a desktop execution and local-transfer measurement, not a WAN or real-phone prediction. Second visits restart the browser with the same profile after the complete offline copy has finished, then apply the slow-link profile again. Bytes are response bodies actually sent by the endpoint, including partial transfers, excluding headers and TLS. Zero bytes on a second visit means that the service worker served the requests. Background prefetch can finish before the checkpoint on a fast local link, so bytes at readiness can differ by profile. The complete offline copy is a separate download.

Home, explorer, search and the real ledger now load first. Complete database tools, editor/plot/batch/digitize screens, geometry and nesting engines load on demand. The complete app caches in the background: keep the page open until **Ready offline** before relying on it. Interrupted updates retain the previous complete offline build. The startup build enforces a 900,000-byte limit for both Brotli and gzip. Nesting retains release optimization level 3. A trial with Binaryen 132 `wasm-opt -Oz` increased the compressed startup module, so it was not shipped.

All raw runs, request traces, host readings and measured build hashes: [readiness data](readiness-1.0.0.json). Repeat with `marker/deploy/checks/load-profiles.mjs`; use `load-readiness.mjs` to reject a missing engine and `load-budget.mjs` for the per-request byte/time budget. No matched real-phone or production-factory first-load time is established.

## Upgrading from 0.8

On the first start, 1.0 offers to bring the work 0.8 kept in the browser into the job database (History import; you check it first). A roll width that 0.8 kept ten times too large (typed in mm in its cm field) is shown with the corrected width to accept. Project files from 0.8 and 0.9 open with File › Open project file. The offline copy updates itself; reload once when BETA says it was updated.

## Downloads

| Package | File | Size | SHA-256 |
|---|---|---|---|
| Windows installer | `BETA-Cutting-Room_1.0.0_x64-setup.exe` | <!-- RELEASE: size --> not built yet | <!-- RELEASE: hash --> not built yet |
| Windows portable | `BETA-Cutting-Room_1.0.0_windows-x64-portable.zip` | <!-- RELEASE: size --> not built yet | <!-- RELEASE: hash --> not built yet |
| Linux server | `BETA-Cutting-Room_1.0.0_linux-x86_64.tar.gz` | <!-- RELEASE: size --> not built yet | <!-- RELEASE: hash --> not built yet |

The browser app needs no download: [open it here](https://sohitqwer-del.github.io/beta-cutting-room/app/).

## Tests

All counts are the tests of this public repository. They come from a fresh export of the public tree, made and run by `marker/deploy/clean-clone-check.sh --full` on the 1.0.0 source (it printed PASS), so they are the tests a visitor runs. `marker/deploy/docs-claims.mjs` checks that this table matches that run.

| Check | How it was counted | Result |
|---|---|---|
| Vitest | `npm test` in the public tree after `build:static` (public `vitest.config.mts`: `marker/packages` and `marker/apps` only) | 561 passed in 84 files, 1 skipped |
| Vitest before the WASM build | the first `npm test` of the README | 550 passed, 12 skipped (they need the built WASM) |
| Rust, marker workspace | `cargo test --workspace --exclude beta-cutting-room` in `marker/` on Windows | 801 passed, 12 declared ignores |
| Rust, Windows desktop crate | `cargo test -p beta-cutting-room` on Windows (CI job `windows-desktop`) | not in the count above |
| Rust, pattern workspace | `cargo test --workspace` in `pattern/` on Windows | 162 passed |
| TypeScript | `npm run typecheck` | clean |
| Static app and website builds | `npm run build:static -w @beta/marker-web`, `npm run build -w @beta/marker-site` | passed |
| Clippy, pattern | `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| Clippy, marker | `cargo clippy --workspace --exclude beta-cutting-room --all-targets -- -D warnings` | clean (also clean with the desktop crate on Windows) |
| Formatting | `cargo fmt --all -- --check` in `marker/` and `pattern/` (CI) | clean |
| Locked install | `npm ci` with the generated `package-lock.json` | passed |

## Build from source

See [INSTALL.md](INSTALL.md#build-from-source). The public README's build block is run, line by line, by `marker/deploy/clean-clone-check.sh` and by [CI](../../.github/workflows/ci.yml).

