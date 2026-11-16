# BETA Cutting Room

> **Development source update (16 November 2026).** The latest work is on `main`, but final release verification is incomplete. The readiness evidence needs a fresh measurement on this source, and the combined regression suite has not been rerun for this push. See [current verification status](marker/docs/CURRENT-VERIFICATION.md). Existing downloads and the hosted app are separate from this source update.

**Free, open-source cutting-room software for garment factories and small shops.** Patterns, markers, cut plans, rolls, bundles and stock, in your browser. Nothing to install, no account, and your files stay on your device.

Version 1.0.0 · Apache-2.0 · Browser, Windows, Linux server

[**▶ See it in 60 seconds, no install**](https://sohitqwer-del.github.io/beta-cutting-room/app/#/tour) · [Website](https://sohitqwer-del.github.io/beta-cutting-room/) · [Downloads](https://github.com/sohitqwer-del/beta-cutting-room/releases/latest) · [User manual](https://sohitqwer-del.github.io/beta-cutting-room/docs/user-manual.html) · [Features](marker/docs/FEATURES.md) · [FAQ](marker/docs/FAQ.md)

![Factory office: sample order PO-24117 with quantities by colour and size, fabric groups and progress](docs/images/factory-order.png)

> **A fun project, built with the help of modern AI tools.** It is young and not perfect. **We need your help:** try it on one real style and tell us what is wrong, confusing or missing. Start with the [10-minute guides](marker/docs/GETTING-STARTED.md) or the [user manual](https://sohitqwer-del.github.io/beta-cutting-room/docs/user-manual.html).

## Who is it for?

- **Small shops and tailors (Small shop mode):** a phone-first mode with three jobs: a cloth calculator ("Buy N m"), a photo of your paper pattern beside an A4 sheet, and A4 or chalk-guide printouts. One question per screen; it works offline after the first visit.
- **Cutting rooms (Factory office):** one job database links style, order, markers, cut plan and lays, rolls, spreading, cutting, bundles and sewing issue. Open the sample factory to see every screen filled with invented data.
- **Pattern masters:** start from a T-shirt, shirt, trouser, skirt, kurta, polo or track-pant block, or a blank sheet. Draw, grade from a size chart, check seams in every size and print a spec sheet.

## See it

| Small shop mode (phone) | Marker workspace | Pattern and grading |
|---|---|---|
| ![Small shop mode: the cloth calculator answer on a phone](docs/images/shop-calculator.png) | ![Marker workspace with labelled pieces across the fabric](docs/images/marker-workspace.png) | ![Style flow: pattern pieces of a T-shirt block](docs/images/pattern-workspace.png) |

Shared job database on a factory server: [sign-in](docs/images/server-sign-in.png) · [audit log with old and new values](docs/images/server-audit.png)

## What can it do?

### Small shop mode (new in 1.0)
- **Cloth calculator:** choose a garment (7 standard blocks), sizes, quantities and cloth width; get one number to buy.
- **Photo of paper pattern:** photograph the pieces beside an A4 sheet, then check two distances with a tape (one along the grain, one across). BETA refuses to make a marker until both checks pass.
- **Print or send:** A4 pages to tape together, or a chalk guide. Back and Undo on every screen; every change is saved on the phone at once.

### Factory office
- **Job database (new in 1.0):** Library, Order screen (quantities by colour and size, fabric groups, progress), saved and approved markers with versions, project file, and a sample factory.
- **Production tools (new in 1.0):** menu bar, Ctrl+K search, sortable tables with Excel/CSV export, batch markers, plot dialog with title block and plotter profiles, notch types, cutter path order, fractional inches.
- **Stock (new in 1.0):** issue a roll to the table, receive its end back as a remnant, best-fit cloth for a lay, roll and remnant labels with QR codes.
- **All colours in one plan (new in 1.0):** one action plans every colour of an order with its approved markers (sizes they cannot cover are named, to plan with a new marker); overcut needs an approval per colour and size.
- **Corrections (new in 1.0):** cancel or shorten a lay, cancel an order, withdraw a marker or overcut approval, take back a damage record; each with a name and a reason in the history.
- **Shared job database on your own server (new in 1.0):** one job database for the whole factory with sign-in, six roles and an audit log with the old and new values of every change; other people's changes appear after a few seconds. See [self-hosting](marker/docs/SELF-HOSTING.md#shared-job-database-and-roles).
- **Revisions and imports (new in 1.0):** approved pattern revisions; markers made from an old pattern are marked **stale** and cannot be plotted or cut; import old floor records; DXF and RUL round-trip check.

### Pattern and marker
- Seven editable blocks driven by a size chart; curves, darts, pleats, notches, seam allowance, grain and fold lines; seam checks in every size.
- DXF-AAMA/ASTM import, Seamly2D import; experimental graded import from a base-size DXF plus a .rul file in the app and the CLI (`beta-marker import --rules`; check the sizes against your measurements); DXF-AAMA, tiled PDF and plotter export.
- Nesting in Rust (sparrow + jagua-rs) with garment rules: grain, mirror pairs, one-way fabric, gaps, defects, stripes and checks. Open, folded and tube lays. The marker draws itself live; stop at any time and keep the best.
- Files made in the browser: PLT/HPGL, DXF-AAMA, ISO, full-size and tiled PDF, SVG.

See [every feature and where to find it](marker/docs/FEATURES.md) and [what is new in 1.0](marker/docs/RELEASE-1.0.0.md).

## How good is the nesting?

**BETA is behind Lectra on average.** The last full comparison ran on 0.8.0 (28 October 2026): 300 real nesting tasks from Lectra's clients (public dataset, CC BY 4.0), 60 seconds per task, one seed, a shared server. BETA was **1.39 points below Lectra's recorded efficiency on average** (median −1.57), with **77 wins, 12 ties and 211 losses**. Dense markers with 150+ pieces are the weakest.

**1.0 has no new full Lectra run.** 0.9 and 1.0 were measured only against BETA's own earlier versions:

- 0.9 with four cores: +0.52 points on average over the 0.8 engine (100 of the same public tasks, 60 s).
- 1.0 with eight cores: +0.70 points over one core, and +0.98 points over the 0.9 eight-core setting (28 cases, 60 s, two seeds). Against one core, no case got worse by more than 0.01 points.

These gains do not show how 1.0 compares with Lectra. BETA does not claim parity with any commercial CAD. [Method, results and caveats](marker/docs/benchmarks.md).

## Install or build

- **Browser:** use the link above on a PC or phone. After the first visit it works offline. Save a backup file before you clear browser data.
- **Windows:** installer or portable ZIP from [Releases](https://github.com/sohitqwer-del/beta-cutting-room/releases/latest). Check the SHA-256. The installer is not code-signed yet, so SmartScreen may warn you.
- **Linux server:** the `linux-x86_64` archive from Releases (glibc 2.31+). See [self-hosting](marker/docs/SELF-HOSTING.md).

## Build from source

You need Node.js 22.18+ and npm. For the WASM and Rust steps you also need Rust 1.90+ (`rustup target add wasm32-unknown-unknown`) and the matching wasm-bindgen CLI (`cargo install wasm-bindgen-cli --version 0.2.129 --locked`). Run these commands in the repository root with bash (Git Bash on Windows):

```sh
npm ci
npm test
npm run typecheck
export CARGO_TARGET_DIR="$PWD/target"
export RUST_TEST_THREADS=3
npm run build:static -w @beta/marker-web
npm test
(cd marker && cargo test --workspace --exclude beta-cutting-room)
(cd pattern && cargo test --workspace)
```

- The first `npm test` skips the tests that need the built WASM. `build:static` builds all six WASM files and the browser app into `marker/out/static-app` (about 20 minutes the first time). The second `npm test` runs every test.
- The Windows desktop crate (`beta-cutting-room`) needs the web build first; see [installation and source builds](marker/docs/INSTALL.md).
- Three Rust tests run at once. Timed nesting cases share the computer; finish other builds and browser checks before running them.
- [CI](.github/workflows/ci.yml) runs the same steps, plus Clippy and the website build, on every push.

## Privacy

No account, analytics, automatic upload or licence check. Browser work stays in that browser profile; desktop files stay on the PC; a factory server keeps data on your network. The Feedback button never sends anything by itself. Public issues are public: use synthetic examples, not factory patterns. [Privacy and storage](marker/docs/PRIVACY.md).

## Status and limits

- **No real-photo acceptance yet.** Digitizing accuracy comes from rendered test photos. A tape check proves two distances, not the whole outline.
- **No physical acceptance yet.** Sewn samples across sizes, named plotters, label printers and cutters still need trials with factory staff.
- Folded and tube lays can still use more fabric than open lays, especially for small orders.
- English only. History import and DXF interchange were tested with BETA-made files only.

See the [release notes](marker/docs/RELEASE-1.0.0.md), [roadmap](marker/docs/ROADMAP.md) and [FAQ](marker/docs/FAQ.md).

## Help us improve it

- [Report a bug or share feedback](https://github.com/sohitqwer-del/beta-cutting-room/issues/new/choose) · [Discussions](https://github.com/sohitqwer-del/beta-cutting-room/discussions) · [CONTRIBUTING.md](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md)
- Private security reports: [SECURITY.md](SECURITY.md). Contact: sohitqwer@gmail.com.

## Licence and credits

BETA code is [Apache-2.0](LICENSE), including commercial use. Data and third-party assets keep their own licences: see [NOTICE](NOTICE) and [third-party licences](marker/THIRD-PARTY-LICENSES.md).

Thanks to [sparrow](https://github.com/JeroenGar/sparrow) (MIT) and [jagua-rs](https://github.com/JeroenGar/jagua-rs) (MPL-2.0, used unmodified) for the nesting foundations; FreeSewing (MIT), GarmentCodeData and Open+Pattern (CC BY 4.0) for open test patterns; the Lectra dataset by Lallier and colleagues (Zenodo 7030786, CC BY 4.0), used for benchmarks only and not bundled. AI tools helped build BETA; people still review its work.
