# BETA Cutting Room

**Open-source garment cutting-room software. Self-hosted. Version 1.0.0.**

BETA helps a factory or a small shop turn patterns into checked markers and
cutting-room work. BETA Pattern covers drafting, grading and photo digitizing.
BETA Marker covers nesting, marker editing, cut planning, rolls, stock,
spreading, bundles and floor tracking, all linked in one job database.
A marker is the arrangement of pattern pieces across a fabric width; shorter
markers use less fabric for the same pieces.

Use the local browser edition without a server, run the Windows desktop app
offline, or host the app and Rust API on your factory server. No account is needed. BETA sends no data
to an external service. You control files, access and backups.

## From scratch to cut

Start with the [user manual](https://sohitqwer-del.github.io/beta-cutting-room/docs/user-manual.html) (also in the app: Help › User manual), the
[four 10-minute starts](docs/GETTING-STARTED.md), the [feature map](docs/FEATURES.md), [FAQ](docs/FAQ.md) or [roadmap](docs/ROADMAP.md).
The [1.0.0 release notes](docs/RELEASE-1.0.0.md) list what is new and what is
not yet proven.

The app has two modes. **Small shop mode** is phone-first: a cloth calculator,
a photo of paper patterns with two tape checks, and A4 or chalk-guide printouts
([Small shop mode](docs/SHOP-MODE.md)). The **Factory office** has a menu bar,
a job database (style, order, markers, cut plan and lays, rolls, stock,
bundles), a sample factory, batch markers, a plot dialog, pattern revisions and
history import ([job database](docs/JOB-DATABASE.md)).

The Style flow takes a style from a blank sheet or one of seven editable basic
blocks through pattern, grading and the marker. Review fit with a pattern master before production. Grade from
a size chart, check seams, set fabric and gaps, and inspect the stripe/check
match report before preparing cutting files.

## In the browser

The browser edition runs the Rust engine (six WASM files) on your own
device: Small shop mode with the paper-pattern photo reader, the job database,
plotter PLT/HPGL, DXF-AAMA, full-size and tiled PDF, ISO and SVG files; DXF
import; cut plans, rolls, stock, spreading, bundles and tickets, floor tracking
and reports. Work stays in the browser; save a project file before you clear
browser data.

## From pattern to cutting floor

```text
Draft / grade / digitize / import DXF
                  |
                  v
       Set fabric and garment rules
                  |
                  v
        Nest -> edit -> validate -> plot / print / cutter file
                  |
                  v
      Cut plan -> inspected rolls -> spreading -> bundles
                  |
                  v
        Actual use -> re-cuts -> sewing issue ledger
```

All geometry and production calculations run in Rust. The browser uses local
WASM or the factory's Rust server. The desktop uses native Rust through Tauri.
Nesting uses **sparrow 0.3.0** (MIT) on **jagua-rs 1.0.0** (MPL-2.0, unmodified),
with BETA's garment rules and an independent validator.

Features include grain/nap and mirrored-copy rules, folded/tubular fabric,
defects, shrinkage, matching rules, manual marker tools, physical-layer bundles,
QR tickets, reviewed order/roll intake and measured consumption reports.
Some advanced workflows remain CLI-only or need operator verification. This is
not a claim of complete commercial PDS, ERP or machine-controller parity.
Read the [release notes](docs/RELEASE-1.0.0.md) and the
[factory acceptance checklist](docs/FACTORY-ACCEPTANCE.md) before factory acceptance.

## Install

- **Windows desktop:** current-user x64 NSIS installer. WebView2 is a separate
  offline prerequisite. The installer is unsigned; clean-PC and Windows 10
  acceptance remain open.
- **Windows portable:** CLI, browser assets and a local-server launcher in a ZIP.
- **Linux self-hosting:** release CLI plus matching static browser assets;
  systemd user-unit and Caddy/nginx examples are provided.

See the [1.0.0 release notes](docs/RELEASE-1.0.0.md) for packages and known limits. See
[installation and source builds](docs/INSTALL.md),
[self-hosting](docs/SELF-HOSTING.md) and the
[factory acceptance checklist](docs/FACTORY-ACCEPTANCE.md).

## Quick start

Desktop: open the app, load an open demo, check units and fabric width, then run
a short nest. Review validation before export and save a project.

Portable: extract the ZIP, run `start-server.cmd`, and open
`http://127.0.0.1:7878`. Stop the console with Ctrl+C.

From a source build, run these commands inside `marker/`. Create `out/` first.
The input is an original public test pattern. These commands assume the CLI is
on PATH; otherwise use its full build path. In a portable Windows PowerShell
session, use `.\beta-marker.exe` from the extracted folder.

```sh
beta-marker import testdata/dxf/shirt-aama-mm.dxf --width 1500 -o out/job.json
beta-marker nest out/job.json --time 5 --workers 2 -o out/result.json
beta-marker validate out/job.json out/result.json
beta-marker export out/job.json out/result.json --format plt -o out/marker.plt
beta-marker serve --web-dir apps/web/dist
```

Use `beta-marker --help` for all commands. Search time excludes setup and
validation. Verify scale and machine profiles on real hardware before cutting
cloth. The server defaults to loopback. Network binding requires per-user
sign-in or a bearer token; HTTPS needs a reverse proxy. A server can keep one
shared job database for the factory (`BETA_JOB_FILE`) with sign-in, six roles
and an audit log (`BETA_JOB_USERS`); see [self-hosting](docs/SELF-HOSTING.md#shared-job-database-and-roles).

## Screenshots

Captured from the 1.0 browser app with the built-in sample factory and the
T-shirt block. All names and numbers are invented; no factory data is shown.

![Marker workspace with a checked sample marker](../docs/images/marker-workspace.png)

[Factory office: order](../docs/images/factory-order.png) ·
[Small shop mode](../docs/images/shop-calculator.png) ·
[Pattern and grading](../docs/images/pattern-workspace.png) ·
[Shared server: sign-in](../docs/images/server-sign-in.png) ·
[Shared server: audit log](../docs/images/server-audit.png)

## What the benchmarks show

**BETA is behind Lectra on average.** The newest full public comparison ran on
0.8.0 (28 October 2026): 300 tasks from Lectra's public client dataset, 60
seconds per task, one seed, a shared server. BETA was **1.39 points below**
Lectra's recorded efficiency on average (median 1.57 below), with **77 wins,
12 ties and 211 losses**.

**1.0 has no new full Lectra run.** 0.9 and 1.0 were measured only against
BETA's own earlier versions: 0.9 with four cores gained 0.52 points over the
0.8 engine on 100 of the same tasks; 1.0 with eight cores gained 0.70 points
over one core and 0.98 points over the 0.9 eight-core setting on a 28-case set.
These gains do not show how 1.0 compares with Lectra.

Lectra's hardware, engine version and worker count are unknown, and equal time
does not mean equal compute. BETA does not claim to beat or match Lectra,
Tukatech, Gerber or Optitex. Matched public comparisons with Tukatech, Gerber
and Optitex have not been run. See [the full method and results](docs/benchmarks.md).

## Privacy

Patterns and production records stay on the PC or factory server you choose.
BETA adds no analytics or runtime download. Browser drafts belong to the local
browser profile unless you run a server with a shared job database
(`BETA_JOB_FILE`). Export and back up work before clearing browser data. See [privacy and storage](docs/PRIVACY.md).

## Contribute

Use public or synthetic inputs. Never commit private factory data, vendor file
specifications or unlicensed samples. Keep computation in Rust, preserve the
independent validator, and use plain English and accessible UI controls.
Follow the [contribution guide](../CONTRIBUTING.md), [specification](SPEC.md)
and ownership rules before changing a shared contract.

Run Rust tests and Clippy in `marker/` and `pattern/`, plus
`npm test` at the repository root. Rebuild the WASM modules
(`npm run build:static -w @beta/marker-web`) when their Rust source changes. See the [changelog](CHANGELOG.md) and
[factory acceptance checklist](docs/FACTORY-ACCEPTANCE.md) for current limits.

## Credits and licences

BETA code is **Apache-2.0**. Sparrow is MIT; jagua-rs 1.0.0 is MPL-2.0 and is
used unmodified. The desktop preserves two original Apache-2.0 compatibility
adapters for otherwise MPL-only helper crates. See [NOTICE](NOTICE) and the
[full third-party inventory](THIRD-PARTY-LICENSES.md).

Open fixtures carry their own notices: FreeSewing (MIT), GarmentCodeData and
Open+Pattern (CC BY 4.0). The Lectra dataset by Lallier and colleagues
(Zenodo 7030786, CC BY 4.0) is benchmark-only and is not bundled. Seamly files
and interoperability fixtures have their own source notices; their presence
does not mean BETA incorporates Seamly's application code.
