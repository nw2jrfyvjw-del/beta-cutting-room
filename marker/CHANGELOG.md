# Changelog

## 1.0.0 - Street ready

- **First shared-server connection:** On a page delivered by a BETA server, a first-visit network or server error makes the app wait and retry. **Use this browser only** explicitly chooses a separate local factory.

Public release after 0.8.0. It includes all of 0.9 (below), which was not released on its own.

**Fixed before release.** Eight rounds of review of the 1.0 candidate looked for anything that gives wrong numbers,
loses work or makes a public statement false. Every problem they found is fixed, with a regression test, or is listed
as a known limit in the [release notes](docs/RELEASE-1.0.0.md). The main changes:

- **Shared job database on your own server:** people sign in with a name and a password (at least 8 characters,
  stored as a salted PBKDF2 hash) and get one of six roles (Admin, Pattern, Marker, Cutting, Store, Viewer). Every
  change is in the audit log with the person, the time and the old and new values; a change to a record that someone
  else changed first is refused, never lost. Scripts and ERP links use per-user tokens. See
  [SELF-HOSTING](docs/SELF-HOSTING.md).
- **Many people on one server:** up to 4,096 connections (256 per computer); idle connections cannot block others;
  sign-in limits per name and per computer (wrong passwords typed elsewhere cannot lock a person out of the
  computers they normally use); a lost answer is sent again and
  never saved twice. Only the changed records travel (about 1 KB per change), the server keeps a change journal on
  disk, and each browser keeps the job database open in its own engine. Measured on one Windows PC: 30 people on a
  job database of 200 orders (31.6 MB) changing data six times as often as normal, a change took 72 ms (median),
  with no failed request. See [SELF-HOSTING](docs/SELF-HOSTING.md) and the
  [security review](docs/SECURITY-REVIEW-1.0.md).
- **Server safety:** the server refuses requests that a web page on another site could send (Host, Origin,
  Sec-Fetch-Site and body-type checks; CORS off unless `--allow-origin`). Example and weak tokens are refused.
  See [SECURITY.md](SECURITY.md).
- **Corrections with a name and a reason:** cancel or shorten a lay, cancel an order half-way, withdraw a marker
  approval, correct a roll's lot, shade, length or width. A lay that cuts more than its order needs starts, spreads
  or is cut only when a named person accepts it, from every screen and the API.
- **Counts you can trust:** percentages are counted per colour and size and rounded to 0.1 %, but a gap never shows
  as 100 %; garments in no lay are an alert; a computer clock that was wrong does not lock records.
- **Saving:** each change is stored as the records it changed, "Saving…" shows until it is stored, and the page
  asks before it closes while a change is pending. Work of 0.8 and 0.9 opens in 1.0.
- **Cut plan:** approved markers are used first and compared with the plan ("approved marker alone needs ...");
  a plan that needs more fabric is not saved without a reason. Limits come from the approved marker.
- **Planned means every fabric:** an order counts a garment as planned only when its rib and other fabric
  groups also have lays; a missing rib lay is an alert.
- **Graded DXF in the app:** the Open DXF dialog takes a base-size DXF plus its .RUL grade rules.
- **One roll store** for the Rolls screen, the floor and the job database.
- **Order grid** keeps every number at fast typing; status words, dates and quality presets are the same on
  every screen; plotted labels count from 1.
- **Shop mode:** one print per marker, a one-page chalk guide in cm or inches, photos up to 30 MB.
- **Names in other scripts** (Devanagari, Tamil, Arabic, Chinese …) print on every printout, including the
  measurement spec sheet and the production report pack, drawn with the computer's own fonts.
- **First load:** the Factory office opens its home screen before it loads the nesting engines.
- **Stripes, nap and shades reach the table:** the lay sheet names the style, marker and sizes and carries a
  Stripes/Checks block and a one-way Nap block; passes on striped fabric are whole repeats in the cut plan, on the
  lay sheet and on the floor; left and right copies match hand to hand (side seam and sleeve nest together); a lay
  no single shade group can fill is said before the floor and in the floor's refusal; folded and tube lays print
  passes and plies.
- **Fabric price and weight on the order** (Edit fabric); the Costing sheet says "Not set" instead of 0.
- **One set of cutting-room rules for every write:** a new lay starts as planned from an approved marker; a
  cancelled or closed order takes no new lays or plans, through every screen, the API and the imports.
- **Server data safety:** the change journal is checked at start (a damaged or mismatched journal stops the start
  and says what is missing), a second server on the same file is refused, a change resent after a crash is never
  saved twice, and `beta-marker jobdb backup|restore|repair` make, put back and mend consistent backups. Admins can
  clear sign-in pauses; a clock far ahead is said before the first change.
- **User manual for 1.0:** the common jobs step by step, with pictures of the 1.0 app, on the website and in the app
  (Help › User manual, also offline). On phones the Factory office has 44 px touch targets and touch words.
- **Repository:** versions 1.0.0 everywhere, a clean-clone check, CI that runs the README build steps,
  `cargo fmt` and Clippy clean.

- **Small shop mode** for a tailor or a small workshop with one phone: a cloth calculator, a photo of paper patterns beside an A4 sheet with a two-distance tape check, and A4 or chalk-guide printouts. Back and Undo on every screen; every change is saved at once; offline after the first visit. The first visit asks: Small shop or Factory office.
- **Digitizing you can check:** A4, A3, Letter or a BETA calibration sheet; lens-bend correction; tilt, curl, blur and shadow verdicts; outline editing; every point keeps its source (detected, corrected, approved). On 60 rendered test photos the mean landmark error fell from 1.56 / 0.92 mm (x / y) to 0.46 / 0.31 mm. Real phone photos are not yet tested.
- **Stock:** issue a roll, receive its end as a remnant in one step, best-fit cloth for a lay, roll and remnant labels with QR codes.
- **All colours in one plan** and **overcut approval** per colour and size (at most 25% of a cell).
- **Pattern revisions:** markers and cut plans made from an older pattern are marked stale; Rust refuses to approve, plot or cut them. **History import** of old floor records and backups. **DXF and RUL round-trip check.**
- **Nesting on many cores:** at 60 s on a 28-case set, eight cores now gain +0.70 points over one core (0.9: -0.29) and no case falls more than 0.01 points below one core. No new full Lectra run was made for 1.0; the last one (0.8.0) is -1.39 points on average.
- English only: the draft Hindi and Tamil labels and the language switch are removed.
- Limits: no real-photo, sewn-sample or physical plotter/cutter acceptance yet; history import and DXF interchange were tested with BETA-made files only. See the [release notes](docs/RELEASE-1.0.0.md).

## 0.9.0 - Industrial level (not released separately; part of 1.0.0)

- **One production layout:** menu bar, explorer, status bar, Ctrl+K search, keyboard shortcuts, dense tables with sort, filter and Excel/CSV export. Phones keep a simple layout.
- **One job database** in the browser or on your own server: style, order, markers, cut plan and lays, rolls, bundles, with status, history and a project file. Library and Order screens. Markers are saved as drafts, approved and locked; a change makes a new version.
- **Sample factory:** File > Open sample factory fills every screen with invented orders, markers, lays, rolls and bundles.
- **Production tools:** batch markers (Quick, Production, Overnight), plot dialog with title block and plotter profiles, calibration, notch types, drill holes, cutter path order, fractional inches, costing.
- **Server:** shared job file (`BETA_JOB_FILE`), per-user tokens with six roles (`BETA_JOB_USERS`), audit history, read-only ERP views.
- **Nesting on several cores:** 0.9 with four cores gained +0.52 points on average over the 0.8 engine on 100 public Lectra tasks at 60 s; eight cores sometimes made dense markers worse (fixed in 1.0).

## 0.8.0 - Cutting Room launch

- Paired 300-task / 60-second benchmark: 0.8 vs Lectra mean -1.39 pp, median -1.57 pp, 77/12/211 wins/ties/losses. The same run's 0.7: -1.37 pp, -1.62 pp, 77/13/210. Ordinary open jobs are essentially tied with 0.7 (mean -0.02 pp, median -0.0004 pp, 47/187/66). Three open/start-defect garment jobs gain mean +15.52 pp, median +14.46 pp, 3/0/0; Titan falls from 9.55 m to 7.17 m. Three Simon folded/tube cases regress slightly. One seed, three workers per task, shared load: no broad win claim. See the 28 October report.

- Stronger nesting on damaged and constrained jobs. Mixed folded layers can use full cuts for some pieces and fold halves for others. Results vary by job.
- Keep a shorter valid marker. Improve one area with Preview, Apply and Undo.
- Compare order cost across widths, metre and kilogram prices, GSM and allowances.
- Paper-pattern sets have a tape check and separate fabric groups with GSM.
- A file-free 60-second tour, loading screen, new website, share cards and launch videos.
- New FEATURES, FAQ, ROADMAP, GETTING-STARTED, CONTRIBUTING and CODE_OF_CONDUCT guides.
- Folded small orders still trail open lays. Blocks need sewn samples. Real photo accuracy and physical plotter/cutter output remain untested. Installers are unsigned. Hindi and Tamil are drafts. Strategy comparison is experimental and off by default.

## 0.7.0 - Make it good

- More room to work. The menu has five jobs (Home, Make a style, Photo to
  marker, Marker from files, Cutting floor) and More tools. Only the open
  screen is in the page. One cm/inch switch sets every screen. The phone
  Back button now goes back inside the app.
- The marker draws live while the search runs. Pieces show their name and
  size. Zoom in and tap a piece for its details.
- The browser edition now does everything except the board-photo digitizer:
  plotter PLT/HPGL, DXF-AAMA, full-size and tiled PDF, ISO and SVG files
  (46/46 byte-identical with the desktop app), DXF import with .rul grading,
  cut plans with "Stop and keep the best plan", rolls, spreading, bundles and
  tickets, floor tracking, reports, Compare, and local storage with a backup
  file (33/33 identical with the desktop app).
- One meaning of plies: a ply is one fabric layer, a pass is one length laid
  from the roll. Cut order and cut plan files are now format v2; v1 files
  keep their old meaning.
- Folded and tube lays show real yield and copies cut but not used.
  Symmetric pieces serve both layers and fold halves stay on the fold. On the
  worst test (shirt, folded) fabric fell from 3.34 to 1.68 m per garment.
  Folded fabric is still behind open fabric.
- Trouser, track pant and shirt yoke blocks were redrafted (the 0.6.0
  trousers could not be sewn). 10,806 block checks pass. New spec sheet
  (points of measure per size) as PDF, CSV or Excel.
- Fixed: a dart made a second production front; typed units such as "58 in"
  on a cm screen were ignored; DXF "Cut 2" made two same-hand pieces; folded
  lays were halved twice in the cut plan.
- Engine search notes now sit under a closed "Technical details". The lay
  cost tile shows only when a cost is entered. Rolls, Bundles and Floor
  table headers follow the chosen language (drafts).

Folded lays still use more fabric than open lays. Blocks need sewn samples
and a pattern master's fit review. Browser cut planning runs on one thread,
about 2 seconds per marker. The Windows installer is unsigned. Hindi and Tamil
are drafts. See [the release record](docs/RELEASE-0.7.0.md).

## 0.6.0 - From scratch to cut

- Start a style with a blank sheet or one of seven editable basic blocks.
  Follow eight steps: Style, Pattern, Grade, Lay, Gaps, Stripes, Marker and Cut.
- Draw and edit patterns on a canvas. Grade from a size chart, view sizes
  together, and check seam lengths before making a marker.
- Set fabric lay, cutting gaps and stripe or check repeats. See the overlay
  and each match rule's measured error in millimetres.
- Rust now handles edge picking, line and curve offsets, line-to-line extend
  and trim, linked-piece grading, and missing fold marks. Browser workers
  can nest jobs with matching rules. Servers accept `/api/pattern/style`.
- The video tools support local Kokoro narration and recording your own voice.
  The website keeps its existing demo until a voice is chosen.
- Browser status is clearer and the service worker follows the app version.

Basic blocks need a fit review by a pattern master. Extend and trim currently
work between straight lines. In the browser, marker PLT, full-size PDF and DXF
need the desktop app or a server; tiled PDF works locally. Browser nesting is
weaker on big jobs. Quick Marker real-photo accuracy is untested. Hindi and
Tamil drafts need native review. The Windows installer is unsigned.


## 0.5.0 - 21 October 2026

- Redesigned the app screens, navigation and welcome. Added feedback on every screen, a new logo, and a new website. Desktop feedback links use a scoped opener.
- Added graded seam checks, RUL/JSON rule libraries, mirror and unfold tools, button and drill rows, and fold guides to Pattern.
- Improved folded-fabric nesting and physical-layer allocation. The public Teagan test rose from 42.8% to 62.9% useful yield. Folded layouts still trail open fabric.
- Added Quick Marker: review paper patterns from a photo with A4 or a BETA target, then make a marker. Export tiled print pages, a chalk guide or a calibrated projector layout. Real-photo accuracy has not been tested.
- Added local browser nesting in a WASM worker, an offline PWA, and a static app that needs no Rust server. Browser nesting is best for small jobs; desktop search is much stronger on large markers.
- Fixed audit findings in validation, imports, exports and production workflows. Added a repeatable demo video pipeline.
- Preserved exact locked coordinates across JSON round trips, including long decimal values.
- Remapped build paths, refreshed third-party notices and added a combined website/app build for GitHub Pages.

See [the release record](docs/RELEASE-0.5.0.md) for checks, artifacts and known limits. This is a fun project created with the help of modern AI tools.


Versions below describe development milestones. They do not imply that 0.1-0.3
were publicly shipped. Linked reports distinguish executed checks from limits.

## After 0.4.0 (released in 0.5.0)

- Re-inspect rolls after inspection-policy/grouping changes, including changes
  made during a request. Preserve audited lay identity when switching bundle sources.
- Name cut-plan shortfalls instead of declaring incomplete orders ready.
- Reject duplicate roll CSV columns, accept uppercase JSON filenames, protect
  spreadsheet CSV text, and explain missing benchmark load evidence.
- Open explicit desktop feedback links with the official Tauri opener, scoped
  to the BETA repository and maintainer email. Copy the link when opening fails.
- Release build wrappers remap source/Cargo paths and scan the CLI executable.
  Older-glibc and repeatability gates are documented.

## 0.4.0

- BETA Cutting Room desktop for Windows: native Rust operations, projects,
  autosave/recovery, file associations, progress, cancellation and NSIS packaging.
  See the [desktop README](apps/desktop/README.md).
- Marker editing: bump/slide, grouping, local compaction, swapping, reinsert,
  rulers, shortcuts and a local marker library. General region optimization and
  shared approvals remain incomplete. [Editor](crates/beta-marker-edit/README.md).
- Drafting/grading tools, reviewed Seamly import/export, photo digitizing,
  actual-size PDF and plotter output. Seamly compatibility is a supported subset.
  See the [pattern README](../pattern/README.md).
- Cutting-floor intake, roll receiving, spreading sheets, measured actuals,
  bundles, exact re-cut identity and sewing scan ledger. ERP exchange is reviewed
  CSV/XLSX/JSON, without live SAP/Tally posting or sewing receipt integration.
  [Module audit](docs/CUTTING-ROOM-STATUS.md).
- Persistent queues, time tiers, report packs and fabric-width/cost trials.
  See the [planner README](crates/beta-marker-plan/README.md).
- Experimental cluster, learned-guidance and GPU work stays opt-in research.
  The production default remains CPU nesting with independent validation.
- Self-hosting: explicit IP bind address and bearer-token authentication.
  Non-loopback binding requires a token. HTTPS remains a reverse-proxy duty.
- Replaced the HTTP transport with bounded Hyper: early oversized-length
  rejection, streaming body limits, header/upload/write deadlines and connection
  and compute caps. Rejected bodies no longer use `tiny_http` cleanup.
- Install, privacy, self-hosting and licence documentation; portable Windows
  package tooling and Linux user-service examples.
- Deadline checks for locked-piece and folded-fabric nesting. Searches retain a
  complete checked marker on timeout or cancellation. Sparrow 0.3.0 and Jagua
  1.0.0 remain unchanged.
- QA fixes: pending recovery preservation, local-only academic fixtures and
  grading-cache refresh on pattern changes. The QA report records remaining
  import-warning and partial re-nest limits. QA notes (internal).

## 0.3 - cutting-room workflows and benchmark review

- Pattern/digitizer engines, roll inspection/shade/shrinkage, spreading,
  physical-layer bundles, labels, re-cuts and measured cutting reports.
- Browser screens and HTTP adapters for the expanded workflow.
- More faithful Lectra orientation conversion, transparent exclusions, matched
  time comparisons and independent validation. Comparisons remain conditional
  on source-data assumptions; they do not establish commercial parity.
  [Benchmark protocol](docs/benchmarks.md).
- Planning/pipeline integration and queue/report work.

## 0.2 - garment rules and planning

- Folded/tubular layouts, face flips and tilt, locked placements, warm starts,
  seeded runs, defects, shrinkage and fusing blocks.
- Stripe/check matching, shade bands, garment identities and one-way bundles.
- Cut-order planning, batch/width trials, HPGL marker comparison and grading.
- Marker DXF, generic ISO, XLSX and label exports.
  [Version 0.2 contract](SPEC.md#7-version-02-full-cutting-room-features).

## 0.1 - end-to-end marker planner

- DXF-AAMA/ASTM import into the Rust job contract.
- Sparrow on unmodified jagua-rs, garment orientation/copy rules and an
  independent geometry validator.
- SVG, HPGL and actual-size PDF output, browser editing, WASM bindings and a
  loopback HTTP API.
- Open test inputs and a reproducible benchmark workflow.

## Cutting counts and recovery checks

In Orders, Lays, right-click the lay. Admin can choose **Correct actual plies…** to correct its count, or **Correct cut lay…** to return a mistaken cut record to spread. Enter who and why. Issued bundles, damage and recuts must be resolved first. Measured cloth use stays recorded. Print new tickets and stickers after changing actual plies.

If confirmed journal changes are missing or damaged, the server and `jobdb check` refuse to start. Keep the job file and its sidecars together. Restore a checked backup with `jobdb restore`, or use `jobdb repair` only after reviewing its stated loss. After a restore or repair, open pages show a notice and must reload before more work.

Once a lay starts, its marker ratio and production geometry are locked. Stock, spreading and costing use the same repeat-aware pass length, including both end allowances. Small shop buying lengths round upward to the next centimetre.

**Offline updates:** a page opened on the first visit can offer Reload now for a later update. Switching modes within one version does not show an update notice.

**Native search recovery:** if the optimizer stops unexpectedly, BETA keeps only an independently checked complete marker. If none passed the check, it returns a clear error. An invalid search request is still refused; a partial marker is never released.
