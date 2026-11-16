# Install BETA Cutting Room 1.0

The packages and their checks are listed in [the release notes](RELEASE-1.0.0.md).
The [factory acceptance checklist](FACTORY-ACCEPTANCE.md) lists the installation and
factory-acceptance checks that are still open. Nothing here installs a service
or publishes a release automatically.

## Browser: no install

Open the [public app](https://sohitqwer-del.github.io/beta-cutting-room/app/).
It computes on your own device, without a Rust server: Small shop mode, the
Factory office with its job database, markers, cut plans, stock, factory files
and the paper-pattern photo reader (the separate board-photo digitizing panel
needs the desktop app or a server). After the first visit it works offline
(it needs https or localhost for that). Save a backup file (File › Save project
file) before you clear browser data. Start with the
[10-minute guides](GETTING-STARTED.md).

## Windows desktop

Use the x64 NSIS installer `BETA-Cutting-Room_1.0.0_x64-setup.exe`. It installs
for the current user. Compare its SHA-256 with the release notes before running
it. The installer is not code-signed yet, so SmartScreen may warn you.

Microsoft Edge WebView2 Runtime must already be installed. The installer skips
the network bootstrap so installation can stay offline. If WebView2 is missing,
an administrator must install Microsoft's standalone offline runtime. Clean-PC
and Windows 10 installs still need acceptance testing.

Start **BETA Cutting Room**, open the sample factory or a demo, check units and
fabric width, and run a short nest. Save a project in your own folder and reopen
it before you use factory data. Keep a separate backup; autosave helps recovery
but is not a complete backup system.

The desktop calls Rust through Tauri IPC. It needs no local HTTP server or cloud
account.

## Windows portable: CLI and browser app

Extract `BETA-Cutting-Room_1.0.0_windows-x64-portable.zip` to a writable folder.
Run `start-server.cmd`, then open `http://127.0.0.1:7878`. Leave the console open;
Ctrl+C stops it. Do not open `web/index.html` directly from disk. The CLI also
runs as `.\beta-marker.exe --help` in PowerShell.

`start-server.cmd` starts the server on loopback **without a token**. Web pages
open in the same PC's browser can send requests to it. Close it when you are not
using it, and set a token (see [self-hosting](SELF-HOSTING.md#api-authentication))
before you share a job database file with it.

## Linux server

Use `BETA-Cutting-Room_1.0.0_linux-x86_64.tar.gz` (x86_64, glibc 2.31 or newer,
for example Ubuntu 20.04+). It holds the CLI and the matching browser app. A
Linux desktop GUI is not part of this release.

```sh
chmod +x ./beta-marker
./beta-marker --help
./beta-marker serve --bind 127.0.0.1 --port 7878 --web-dir ./web
```

Read [self-hosting](SELF-HOSTING.md) for tokens, HTTPS, the shared job database,
roles and the user-service example before you use it on a network.

## Build from source

You need:

- Node.js 22.18 or newer and npm.
- Rust 1.90 or newer with the WASM target: `rustup target add wasm32-unknown-unknown`.
- The wasm-bindgen CLI that matches the `wasm-bindgen` crate in `marker/Cargo.lock`
  and `pattern/Cargo.lock` (0.2.129): `cargo install wasm-bindgen-cli --version 0.2.129 --locked`.
  If it is not on PATH, set `WASM_BINDGEN` to its full path.
- bash (Git Bash on Windows) for the commands below.

The first install needs a network connection or prepared caches. The built
product runs offline. When other work runs on the same computer, keep `CARGO_BUILD_JOBS=3` and set
`CARGO_TARGET_DIR` to a folder with enough space (the steps below use
`target/` in the repository root, which git ignores).

In the repository root (these are the README steps; CI runs the same):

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

- The first `npm test` skips the tests that need the built WASM.
- `npm run build:static -w @beta/marker-web` builds the six WASM files
  (marker, pattern, floor, cutroom and job database) into
  `marker/packages/marker-wasm/pkg/`, then the browser app into
  `marker/out/static-app/`. It takes about 20 minutes the first time.
  Serve that folder over http(s); do not open it from disk.
- The second `npm test` also runs the WASM tests.
- Clippy, as CI runs it: `cargo clippy --workspace --exclude beta-cutting-room --all-targets -- -D warnings`
  in `marker/`, and `cargo clippy --workspace --all-targets -- -D warnings` in `pattern/`.

### Server and desktop builds

For packages you give to other people, use the release wrapper. It removes
Cargo-home and source-tree paths from the binaries, keeps the source timestamp
and checks the final CLI bytes. See [repeatable release builds](RELEASE-BUILDS.md).

```sh
node marker/deploy/release-build.mjs marker-wasm
node marker/deploy/release-build.mjs pattern-wasm
node marker/deploy/release-build.mjs floor-wasm
node marker/deploy/release-build.mjs cutroom-wasm
node marker/deploy/release-build.mjs jobdb-wasm
npm run build -w @beta/marker-web
node marker/deploy/release-build.mjs cli
```

The server then runs from `marker/` with
`beta-marker serve --web-dir apps/web/dist`.

**Windows desktop:** the desktop crate (`beta-cutting-room`) embeds
`marker/apps/web/dist` when it compiles, so run the web build above first. Then
`cargo test -p beta-cutting-room` in `marker/` works too. For the installer,
set `BETA_TOOLS_DIR` to a tool folder that holds
`desktop/node_modules/@tauri-apps/cli` and the cached `tauri-bundler` tools, and
run `node marker/deploy/release-build.mjs desktop`. The installer is written to
`$CARGO_TARGET_DIR/release/bundle/nsis/`. See the
[desktop README](../apps/desktop/README.md) for toolchain and licence limits.

**Linux:** build only the server (`-p beta-marker-cli`, as the wrapper does).
The whole marker workspace also selects the Windows desktop crate and its
platform dependencies.

## Before cutting cloth

Check scale on paper, grain, mirrored pairs, quantities, shrinkage, matching,
roll defects and the independent validator. Generic HPGL and ISO output must be
calibrated for the actual plotter or cutter. Acceptance needs a real device and
a trained operator.
