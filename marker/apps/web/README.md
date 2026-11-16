# BETA Cutting Room web app

This folder is the app people use: in a web browser, inside the Windows desktop
app, and served by `beta-marker serve` on a factory server. It has two modes:

- **Small shop mode** (`src/shop/`): phone first, one question per screen, a
  cloth calculator, a photo of a paper pattern and A4 or chalk prints.
- **Factory office**: a menu bar (File, Edit, View, Job, Marker, Cutting, Tools,
  Help), an explorer, a status bar and one job database for orders, styles,
  markers, cut plans, lays, rolls, stock and bundles.

The app is in English. Geometry, nesting, checks, plans, the job database and
every file it writes are computed in Rust (six WASM files, or the native
server and desktop app). TypeScript draws the screens and passes data between
them. How to use the app: the [user manual](../../docs/USER-MANUAL.html). What it
does: [features](../../docs/FEATURES.md).

## Build

Follow **Build from source** in the repository README. In short, from the
repository root with bash:

```sh
npm ci
export CARGO_TARGET_DIR="$PWD/target"
npm run build:static -w @beta/marker-web
```

`build:static` builds the six WASM files and then the app into
`marker/out/static-app`, a folder you can copy to any static web host or open
through `beta-marker serve`. It takes about 20 minutes the first time. To build
the app again without the WASM modules (when no Rust code changed), set
`BETA_SKIP_WASM_BUILD=1`.

You need Node.js 22.18+, Rust with the `wasm32-unknown-unknown` target and the
matching wasm-bindgen CLI (see the repository README). When other work runs on
the same computer, limit Rust with `CARGO_BUILD_JOBS`.

## Run

- **Static copy:** serve `marker/out/static-app` from any web server. On
  `https://` or `http://localhost` the app keeps an offline copy after the first
  visit (`public/sw.js`, file list `precache.json`).
- **Local server:** `npm run build -w @beta/marker-web` writes `apps/web/dist`.
  Then, from `marker/`, run `cargo run --release -p beta-marker-cli -- serve` and
  open the address it prints. The server listens on `127.0.0.1` only. For a
  factory network with sign-in, roles and one shared job database, see
  [self-hosting](../../docs/SELF-HOSTING.md).
- **Development:** `npm run dev -w @beta/marker-web` starts Vite. It sends `/api`
  requests to `http://127.0.0.1:7878` (or `BETA_MARKER_API_URL`).

## Test

From the repository root:

```sh
npm test
npm run typecheck
```

Vitest runs every `*.test.ts` file. Tests that need the built WASM modules are
skipped until `build:static` has run. Browser checks that drive the built app
with a headless Chrome are in `marker/deploy/checks/` (see its README).

## Source map

| Folder or file | What it holds |
|---|---|
| `src/main.ts`, `src/factory.ts` | Start: the mode choice, then Small shop or the Factory office |
| `src/shop/` | Small shop mode (its own small bundle and offline file set) |
| `src/shell.ts`, `src/shell/` | Menu bar, explorer, command palette, keyboard keys, status bar, autosave |
| `src/home.ts`, `src/library/` | Home, Library and the order screen, on the job database |
| `src/jobdb/` | The job database in the browser: a Web Worker runs the Rust engine; IndexedDB keeps one entry per record |
| `src/server/` | Shared server mode: sign-in, roles, audit log, other people's changes |
| `src/style/` | Make a style (block to cut-ready marker in steps) |
| `src/quick/` | Photo to marker (paper patterns) |
| `src/editor-*.ts`, `src/batch/`, `src/plot/` | Marker editor, batch markers, plot and print |
| `src/cutting-room.ts`, `src/floor-*.ts`, `src/stock/`, `src/revise/` | Cut plan, rolls, bundles, cutting floor, stock and remnants, pattern revisions |
| `src/table/` | The data table used by every list (sort, filter, resize, export, row menu) |
| `src/tour/` | The 60-second sample tour |
| `src/manual.ts` | The user manual in Help and on the Cutting floor (`marker/docs/USER-MANUAL.html`) |
| `src/style.css`, `src/shell/shell.css` | Design tokens and shared components |

## Design rules

- Dense and calm on a PC; one column with big buttons on a phone.
- On a touch screen every button, menu entry and select is at least 44 px high;
  words follow the pointer ("Double-click" with a mouse, "Tap" on a phone).
- Light or dark follows the computer's setting until the user chooses a theme
  (View menu).
- Keyboard first: menus, tables and dialogs work without a mouse; `?` lists the
  keys. Text meets WCAG AA contrast.
- No web fonts, CDN files, trackers or remote requests. The only network
  requests go to the same server the app came from.

## Server API

`beta-marker serve` answers the app on `/api/…`: job database (`/api/jobdb/…`,
documented in [JOB-API.md](../../docs/JOB-API.md) and
[job-api.openapi.json](../../docs/job-api.openapi.json)), nesting, checks,
exports, patterns, rolls and cutting-room files. The routes and their limits are
in `crates/beta-marker-cli/src/cmd/serve.rs`. The static app does not need the
server: it runs the same Rust code as WASM in the browser.
