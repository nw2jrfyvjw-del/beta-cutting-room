# One factory project

The Rust crate `beta-marker-jobdb` owns the factory ledger. The browser and HTTP
server call the same commands. TypeScript stores responses and displays them.
It does not calculate production totals or approve state changes.

Each arrow is a link by ID:

```mermaid
flowchart LR
    Style --> Order
    Order --> MO[Marker order]
    MO --> Marker
    Order --> CP[Cut plan]
    CP --> Lay
    Marker --> Lay
    Roll --> Lay
    Lay --> Bundle
    Bundle --> Floor[Issue / sewing event]
```

## Records and units

A project links styles, orders, marker orders, markers, cut plans, lays, rolls,
garment-kit bundles and floor events. IDs are stable strings. Links use IDs,
not positions in an array. Every record has its creator, status and history.
Times are Unix milliseconds. Dates use YYYY-MM-DD. Marker lengths and roll
allocations use metres. Fabric widths use millimetres. Efficiency is 0 to 1.
Price units are per metre or per kilogram. GSM means grams per square metre.

`model.rs` and `apps/web/src/jobdb/contract.ts` define the JSON contract.
`fake.ts` is a UI fixture. It does not enforce production rules.

A lay's `plies` counts physical fabric layers. Open fabric has one layer per
pass; folded and tube fabric have two. Garment totals equal size ratio times
passes. The first fabric group is the main garment fabric. Order progress counts
that group; rib and other components do not count the same garment again.
A job database bundle counts garment kits, not individual cut parts.
The legacy bundle field preserves the old physical-piece record. Do not add
all legacy part quantities together as garments. Floor events record issued
or sewn kit quantities. Sewing cannot exceed issue, issue cannot exceed its
bundle, and bundles cannot exceed cut garments of that size and colour.

Production lays require an approved marker and plan. State changes move
forward through spreading, spread, cut and bundled. Released markers and
production lays are locked. Create a new marker version to change geometry.
Consumed or quarantined stock cannot enter a new lay. Existing cut-history
links remain valid. All linked records are checked before a command commits. Only draft records
can be deleted. The project audit retains their IDs after deletion.

## Browser use

Build with `node apps/web/scripts/build-jobdb-wasm.mjs` from the marker folder.
Set CARGO_TARGET_DIR outside the checkout. The script writes generated WASM
and JS to `packages/marker-wasm/pkg`. Await the generated module's default
initializer before calling its functions.

The Factory office downloads this module before its home screen, so it is built
for size: Cargo profile `wasm-small` (opt-level "s", full LTO, one codegen unit)
and wasm-bindgen without the name section. On 1.0.0 this gives 4.8 MB (1.5 MB
gzip) instead of 8.6 MB (2.3 MB gzip), with the same query times on the sample
factory. Binaryen's `wasm-opt` (Apache-2.0) is not used: it was not available on
the build PC. It can shrink the file further; run it on the generated
`beta_marker_jobdb_bg.wasm` and check the job-database tests again.

```ts
import {createDatabase,indexedStore,wasmEngine,loadJobDbWasm} from './jobdb';
const rust = await loadJobDbWasm();
const db = await createDatabase(wasmEngine(rust), await indexedStore(), {
  onError: error => showStorageError(error.message),
});
await db.execute({op:'open_sample'});
const rows = await db.execute({op:'progress',order_id:'order0'});
const file = await db.saveProject(); // Download as factory.betajob.
await db.openProject(file);
```

Call `snapshot()` to render current records. It returns a copy. Call
`execute({op:'search',filter:{kind:'order',text:'SAMPLE'}})` for search. Filters
also accept status and inclusive update-time limits. Search returns matching
records. Progress returns one row per colour and size with ordered, planned,
spread, cut and issued garment counts. `execute({op:'totals',order_id:'order0'})`
returns the five order totals and the order's production `stage` (see below).
Omit order_id for factory totals. Add
`open_only:true` to exclude complete and archived orders. `statuses` with `kind`
returns the accepted status values. `next_version` with order_id,
fabric_group_id and name returns the next marker version across ratios and widths.
Approval checks the saved job and layout in Rust, including complete counts,
geometry, fabric defects, reported measurements and marker-order compatibility. Screens can use
these Rust results directly for headers and dashboard counters.

In the browser the job database is stored in IndexedDB (`beta-jobdb`) with one
entry per record, plus the project's other fields and its audit lines
(`apps/web/src/jobdb/storage.ts`). A change writes only the records it changed,
and its audit lines, in one transaction with strict durability: the change is on
disk before the screen says "Saved". The same transaction checks the stored
revision, so a tab with an older copy cannot overwrite a newer one ("Project
changed in another tab"). A job database stored by an earlier version (one
stored object) is read once and rewritten in the per-record store. A failed save
rejects the edit and keeps the previous state; the screen shows the error, never
"Saved". A full device says so ("Device storage is full"). Keep downloaded
backups: browser users can clear site storage at any time, and the app cannot
prevent that. Saving a project file works even when browser storage is full.

A .betajob file is UTF-8 JSON for the entire project, including source style
files, marker payloads, stock, histories and audit. Version 0 migrates its
schema tag and supplies a missing revision. Version 1 is current. Unknown
versions, invalid links, corrupt JSON and files above 50 MB are rejected.
No existing standalone file is overwritten during import.

## Import

`jobdb_preview(bytes, format, mappingJson)` parses CSV or XLSX order sheets in
Rust. It returns row and column errors before any commit. `jobdb_template`
returns a downloadable CSV or XLSX template. Use one row per PO/style/colour/
size. Style text must match a style record ID. Supply fabric groups explicitly.
Any preview error blocks import. Duplicate quantity cells also block commit.

`jobdb_import(projectJson, kind, bytes, contextJson)` returns a new validated
project. Kinds are style, rolls, cut_plan, orders and floor_record. Review the
result and open it as one transaction. Context includes `now` (Unix milliseconds) and optional `user` (defaults to local).
Rust stamps the imported records and audit at this time. It also supplies IDs and links absent
from standalone files. Style imports preserve beta-pattern.doc/v1; roll
imports use the existing roll register and its validator. Cut plan imports
require beta-marker.cutplan/v2, an order, fabric group and colour. Imported
markers start as drafts. The original v2 payload is preserved.

Floor part bundles need explicit mapping to garment kits. The floor_record
adapter preserves the source event as legacy_record and requires a linked
kit bundle, stage, quantity and date. It does not guess how many complete
garments a collection of physical parts represents.

## Names and approval of planned lays (1.0)

`save_production_plan` names each new lay with the next factory lay number (`L-012`) and each
new marker with the default naming rule (`pique-S1M2L2XL2XXL1-175cm`, next version when the name
exists). New planner markers are saved as **draft**: the separate checker passes their layout at
save, but a person approves them before a lay is spread (`put` from planned, `stock_issue` and the
floor release refuse a lay whose marker is a draft). A lay whose layout equals an approved marker of
the same order uses that marker; an exact copy of an approved marker of the same style on another
order is saved as approved, with `approved-as-copy-of:<id>` in the audit. Projects saved before
this change are migrated on open and on every command: `<plan>:lay:<n>` lays become `L-nnn` with
every reference (bundles, floor links, floor records, stock ledger, audit), and markers named
`<plan>-<n>` get the naming rule.

## Sample

`open_sample` replaces the current project with deterministic synthetic stock.
Sunrise Knits is a fictional sample factory. It has two original BETA block
styles, two orders for 3,600 garments, fictional buyers, PO/style numbers, three
colours, five sizes, two main fabrics and separate rib groups. Its 37 rolls
(inspected rolls and returned ends) include short ends and one defect-bearing
roll. Four returned ends are
remnant records of closed rolls: three checked, one on hold, one with a flaw
moved from its parent. One overcut approval is recorded for order1 Navy M. Eleven named lays
(L-001 to L-011) allocate whole marker passes across rolls; allocation totals exactly equal lay
consumption. Dates span 26 to 29 October 2026. Delivery and short-roll alerts come from Rust. A
Rust test (`sample_facts_match_the_docs`) keeps these numbers true: 2 styles, 2 orders, 6 markers
(4 approved), 11 lays, 37 rolls, 60 bundles.

The four approved layouts are stored output from BETA's release WASM nester,
then checked by the separate validator on load and approval. Main markers use
1:1:1:1:1; rib uses 2:2:2:2:2 on separate 720/850 mm open-width rib stock. Garment
progress has one basis: Planned, Spread, Cut and Issued count the main fabric;
"Every fabric" (`planned_complete`) counts garments with every needed fabric group in
a lay, and alerts name each fabric group and colour that has no lay. The sample has 60 garment-kit bundles
and three days of issue/sewing events. Each order plans 1,800 garments, cuts 600
and issues 300. Sample opening runs no nesting and is deterministic.

| Marker | Previous sample | Checked nested sample | Length | Recorded runtime |
| --- | ---: | ---: | ---: | ---: |
| T-shirt main | 49.9% | 84.93% | 3.062 m | 120.26 s |
| Polo main | 55.5% | 86.10% | 3.087 m | 120.37 s |
| T-shirt rib | missing | 85.28% | 0.325 m | 41.18 s |
| Polo rib | missing | 86.43% | 0.950 m | 42.69 s |

These are sample improvements, not a controlled engine benchmark: rib has also
been separated from shell. Runtime is the engine's measured time, including
preparation; the allowance was 120 s with seed 24117. A simple rib job may finish
early. Regenerate with `node crates/beta-marker-jobdb/examples/nest_sample.mjs`
from the marker workspace after building the six WASM files. All calculations
run in Rust. The native equivalent is `cargo run --release -p beta-marker-jobdb
--example nest_sample`; the initial debug attempt hit an upstream Sparrow debug
assertion and produced no shipped fixture. Search scheduling can change output;
the shipped checked snapshot is fixed.

## Server and ERP

See JOB-API.md. The same adapter can call `httpEngine(base, token)`. The desktop generic Rust
API dispatcher also accepts POST /api/jobdb/request. A native host can inject
that call as the Engine; it uses the same validation and persistence contract.
With BETA_JOB_FILE set, the server owns the shared project and checks conflicts
per record: a change made on an older screen is applied unless someone changed
the same record since (then it is refused with their name, HTTP 409). Use one
server process per project file: the server locks it at start
(`<project>.lock`) and a second one is refused. Each confirmed change is first
appended to the change journal (`<project>.wal`, one line per change with a
checksum and the request id, flushed to disk before the answer); the server
writes the whole project in one step (temporary file, then rename) after 400
changes, after a minute with changes, and when the project is replaced. At start
the server checks the journal: it applies it, cuts off a part-written last line,
or refuses to start and names `beta-marker jobdb repair` when a line cannot be
read or the journal belongs to another version of the project. Back up with
`beta-marker jobdb backup` or the app's Download a backup (one consistent file),
not by copying the project and its .wal by hand; see
[SELF-HOSTING.md](SELF-HOSTING.md#backup-and-restore). Cells of one order merge, and a refusal names the
person (or "you", for your own change on another screen); see JOB-API.md.

With BETA_JOB_USERS, people sign in from the app (name and password) or use a
per-user bearer token, with admin, pattern, marker, cutting, store and viewer
roles; every change goes into the audit log with the old and new values. They
are local credentials; there is no cloud account. Keep
the user config outside the repository and restrict access to it. Tokens are
secrets stored in that local file. Use a reverse proxy for TLS on a factory LAN.
The old single-token mode still works when BETA_JOB_USERS is unset.

## Checks and measured size

The checked sample has 185 records and is about 450 kB as compact JSON (1.0.0).
Its 33 rolls include 24 main-fabric rolls and nine rib rolls (three of them for
the PO-24117 rib lays), plus four returned remnants. All sample rolls are tested
at 0 % shrinkage, so the floor does not refuse a sample lay for shrinkage (a test prepares L-004). The direct WASM
smoke has 22 checks, including the new queries and four saved marker payloads.
The Rust sample test also checks all four layouts and exact lay allocations.
At 0.9 the Rust workspaces, the TypeScript checks, the jobdb WASM build, the
static build and the headless smokes all passed. The test counts of the current
release are in the [release notes](RELEASE-1.0.0.md#tests).
Five 1600x900 screenshots cover Home, Order, Marker, Rolls and Floor. The initial
phone tour driver missed a transient loading card; the local QA driver now
accepts loading or an already-ready pattern and still checks the drawn pattern.
An old folded quantity test fixture was updated to contain validated folded
geometry while preserving its 300-cut-garment assertion. A final uninterrupted
workspace rerun also clears stale doctest metadata seen during overlapping builds.
The adapter has Vitest tests, including real IndexedDB transactions through
a test implementation.
The static app builds with the new WASM module in the offline asset list.
Headless checks pass for the tour (12 steps), style flow (14 steps), the cutting
room journey and the offline scan/export flow. These use synthetic public data.

### How big a job database can grow (1.0)

Every command sends the whole job database to the Rust engine, and a request or
an opened file may be at most 50 MB. Measured on the third review's test order
(1,334 shirts in 5 colours, 14 markers, 30 lays): the job database was 2.4 MB, of
which the markers were 1.6 MB (each marker keeps its job and its checked layout,
so it can be re-checked and plotted later). That is room for about 20 such
orders. A smaller order with fewer markers takes far less.

Near the limit, or when the device storage is full, a change is refused with a
plain message, the edited value is put back and the status bar says
"Not saved" until a save succeeds. Nothing already saved is lost.

The project file (File › Save project file) is written as one line of JSON
since 1.0: the same order made an 8.4 MB pretty-printed file and makes a
2.8 MB file now.

To keep a job database small today, save a project file at the end of each
season, keep it, and start the next season from a new browser profile, a new
`BETA_JOB_FILE` on a server, or the desktop app's new project. History import
(below) brings an old season's orders and lays back when they are needed. A
command that moves finished orders into an archive file is on the
[roadmap](ROADMAP.md); it is not in 1.0.

Run the Rust performance fixture from the marker folder:

```text
cargo run -p beta-marker-jobdb --example performance
```

The fixture validates 50 orders, 200 rolls and 10,000 garment-kit bundles.
Before the 0.9 sample refresh, its JSON file was 7,083,651 bytes. That baseline run on a busy Windows laptop measured
51.97 ms to validate and save, 221.29 ms to parse and validate, and 31.34 ms
to search all records (200 matches). This is the development profile, with
optimised dependencies. These times exclude disk and IndexedDB I/O. They
are a reproducible check, not a factory throughput guarantee.

## Floor ledger boundary

Historical note: flow9 closes this storage boundary below in Production transactions.

Before flow9, the Floor screen read `FloorStore` (`beta-floor` browser storage), not
job-database lays. Its `advance` command freezes measured roll issue/returns and
actual passes in the floor engine. Job-database lays have marker, plan, colour,
plies and roll allocations, but no scheduled date, cutting table or measured
actuals. The sample's job-database bundles count garment kits; floor bundles count
physical parts. Copying one ledger into the other would count different units.

Remaining work is explicit: add scheduled date/table and a Rust command to store
actual passes, issued and returned metres on a linked job-database lay; adapt the
Floor dashboard to query those lays by date; use the jobdb lay ID on every floor
transition; commit the floor transition and database actuals atomically; map
physical-part bundles to garment kits before issuing sewing quantities. Existing
`floor_record` import requires that explicit kit mapping. No cut-actual writeback
or dashboard linkage is claimed by this change. The sample Floor screenshot shows
the current separate floor ledger, not the sample job-database lays.

## Production transactions (flow9)

`save_production_plan` stores the plan and its approved checked marker versions
and planned lays in one journal commit. Supply a stable plan ID, order, fabric
group, one colour, source job and v2 plan. Replaying the ID returns the existing
plan; a different payload is refused. Rust checks the saved geometry, links,
stock and quantities. New plans cannot reserve the same main-fabric demand twice.
The current bridge refuses overcut; plan overcut tolerance is not an authorization
to add untracked production.

`floor {floor_op,data}` executes the existing floor Rust command against
`project.floor`. It stores that snapshot and canonical lay, kit bundle and issue
records atomically. `project.floor_links` maps physical release IDs to planned lay
IDs. Release must match a saved planned lay's order, colour, ratio, passes and
checked layout. Floor retains dates, tables, measured issued/returned metres,
actual passes, operator history and re-cuts. The Floor screen reads that project
snapshot; `beta-floor-v1` is only a migration source, never a new write target.
Actual passes affect Spread/Cut, while Planned retains the original reservation.

Each size/sticker number identifies one garment kit. Required physical bundle
numbers come from the independently reconstructed floor bundles. A kit becomes
issued only after every part ticket containing it is issued. Scanning one front
bundle cannot issue every garment; scanning it twice cannot add quantity. Damage
and replacement records remain exact physical-piece history and add no new demand.

`migrate_floor {state}` validates and preserves an old floor snapshot once. Old
unmatched lays remain readable and exportable, but changes need explicit order
links; the adapter does not guess garment totals for old production. Projects
without floor fields remain version 1 and open normally. Do not delete old backups.
Linked orders use Floor's audited bundle/ticket actions. The old manual Bundles
screen refuses new linked production rather than bypassing cut actuals.

`overview` accepts an optional ISO `date` and also returns `open_totals`, `statuses`
and `alerts`. Each order in it has a `stage`.

**Production stage and order status (1.0).** An order has two different
words. Its **status** (`draft`, `confirmed`, `in_production`, `complete`,
`archived`) is what a person sets. Its **stage** is worked out in Rust
(`engine::production_stage`) from its lays and floor records: `not_planned`,
`part_planned` (some garments or fabrics not in a lay), `planned`, `cutting` (a lay
is being spread or cut), `cut` (every garment cut) and `sent_to_sewing` (every
garment issued). The screens show the stage as **Production** next to the
**Order status**, so an order with cut lays never reads "Draft". The stage never
changes the status. The UI uses one query for its initial view. Browser requests run in
a local worker so Rust validation and JSON conversion do not block drawing.

An empty project can still run the old standalone floor workflow. Those physical
records are saved in `project.floor`, including every bundle and issue, but they
have no order demand and cannot contribute to order progress. Once a project has
orders, new production requires a saved linked plan. The bridge never invents an
order quantity from a physical lay just to make a progress counter look complete.

Floor keeps its conservative stock rule: an opened roll belongs to one physical
lay. Receive verified reusable returns under a new remnant ID before reuse.
The optimizer's roll allocation is a proposal until the linked floor release
records the actual reserved stock. This change does not add a stock-return UI.

### Checks at 0.9

At 0.9 the combined Marker and Pattern workspaces passed with zero failures
(current counts: [release notes](RELEASE-1.0.0.md#tests)). The Jobdb tests covered atomic
plan replay, checked geometry, actual-pass reduction, complete-kit issue,
repeat scans, reopening, migration and standalone project preservation. Vitest
and all workspace typechecks passed. All five original engine builds
and the final static app build pass.

The final headless synthetic linked journey plans 333 garments in 14 lays,
executes one 50-garment lay and issues all 20 physical tickets. The order report
shows Planned 333 / Spread 50 / Cut 50 / Issued 50. Its canonical ledger has
50 garment-kit bundles and 50 issue records. The separate actual-reduction test
preserves Planned 10 while reporting Spread/Cut/Issued 5.

The refreshed stress fixture contains 50 orders, 200 rolls and 5,000 bundles,
5,482,336 bytes. Rust WASM validation takes 249.5 ms and opening 259.4 ms.
Home is ready in 1,275 ms; Library in 1,322 ms; worst observed frame gap is
159.9 ms. The combined two-document run including a screenshot is 2,727 ms,
not under two seconds combined. Both individual loads meet the two-second target.
These were measured on a laptop with other work running; they are not a throughput guarantee.

Headless gates: Tour 12/12 at both widths; Style 14/14; standalone Journey 16/16;
Offline 7/7; Flow 16/16; Evidence 15/15. The 16-screen desktop and phone audits
report no page errors or external requests. No compute server or publishing was
used. QA9-P5-06 (immediate marker reload before its autosave debounce) remains
outside this production-ledger change.

## Stock, remnants and colour plans (1.0)

`stock.rs` adds a stock ledger to the project (`project.stock`). Older files have
no ledger and open unchanged. Rust owns every rule below; the Stock screen
(`#/stock`) only collects input and draws the answers.

### Issue and return

`stock_issue {id, roll_id, lay_ids}` puts a whole roll on the cutting table for
lays that already allocate it. The roll becomes `reserved`. A planned lay that
receives cloth becomes `spreading`. A roll on the table cannot be issued again.

`stock_return {id, roll_id, length_m, width_mm?, start_m?, shade_verified,
shade_group?, inspected, new_defects?, remnant_id?}` closes the issued roll and
receives its measured usable end as a new roll record (default ID
`<parent>-R<n>`). One journal commit stores the closed parent (`consumed`), the
remnant record, the remnant ledger entry and the movement. Rust refuses:

- an end longer than the parent minus the cloth its lays use;
- an end longer than the returned metres the cutting floor recorded;
- a return while another planned lay still counts on the roll and has not
  received it;
- a second return of the same roll.

Length 0 closes the roll as waste with no remnant. An end below 0.1 m is waste.

Flaws move with the cloth. A parent flaw that overlaps the end keeps its ID; its
`along_m` becomes the distance from the end's start, and its length and width
are clipped to the end. Flaws in the used cloth are listed as dropped. New
flaws found at return are added.

A remnant never inherits an unchecked shade or inspection. It is `available`
only when the person returning it compared it with the shade card and inspected
it. Otherwise it is `quarantined` with shade `UNCHECKED`, and
`stock_verify {id, roll_id, shade_group, defects?}` releases it after the check.
The validator refuses a record edit that releases an unchecked remnant, reopens
a returned parent, or makes a remnant longer than the received length.

### Allocation and best fit

`stock_allocate {id, lay_id, allocations}` replaces a planned lay's stock. Rust
checks colour, fabric group, width, holds, free cloth on each piece and one
shade identity (lot, dye lot, shade group) per lay. `stock_suggest {lay_id}`
returns whole-pass stock: the smallest single piece that holds every pass
(best fit), or else the shade with the least free cloth that still holds the
lay, smallest pieces first. A piece's free cloth is its measured length minus
all lay allocations; the same metres cannot be allocated twice.

`stock_list` returns rolls and remnants with free, allocated, on-table and hold
state, free metres per colour and fabric, and the latest movements.
`stock_ticket {roll_id}` returns label data and a QR code SVG made in Rust.

### Overcut approval

`approve_overcut {id, order_id, colour, size, quantity, reason}` records who,
how much and why. One approval may allow at most 25% of the ordered quantity of
that cell (at least one garment). The latest approval for a cell is current. It
cannot fall below the overcut already planned. Only the admin role may approve
on a shared server. `save_production_plan` and `plan_colours` refuse any
garments above ordered plus approved overcut with a plain message that names
the colour, size and missing approval.

`reconcile {order_id}` returns ordered, approved overcut, allowed, planned,
spread, cut and issued per colour and size, colour and order totals, overcut
planned and cut, every approval, and plain problem lines.

### Multi-colour plans

`plan_colours {id, order_id, fabric_group_id, marker_ids, max_plies, colours?,
passes?, use_stock?, dry_run?}` plans several colours in one transaction. The
markers must be approved markers of the order's style; a marker from an earlier
order of the same style is allowed when its width and lay type fit the fabric
group. For each colour Rust picks whole passes per marker: first the most
garments up to the order, then the least fabric, never more than ordered plus
approved overcut. Lays above the ply limit are split. Each colour gets its own
checked plan, markers and lays through the same path as `save_production_plan`,
then best-fit stock of that colour only. `dry_run` returns the same answer
without saving. Replaying an ID returns the saved answer; a reused ID with other
choices is refused; a second plan finds nothing left to plan.

### Two tabs and repeated actions

Every write carries an action ID. A replay returns the saved result with no new
revision. Two tabs share one browser store; a write from a tab that holds an
older revision fails ("Project changed in another tab"), and after a reload the
Rust state refuses a second issue or return of the same roll. A shared server
uses the same revision check.

### Stock checks (1.0)

Rust: `stock_tests.rs` has 8 acceptance tests (issue, measured return,
allocation to a second lay, save and reopen, no double allocation by command
or record edit; held remnants; flaw transfer; returns need every planned lay;
three colours with bounded overcut; single-colour overcut; two tabs on a
shared server file; old projects). Vitest has two-tab tests with the real WASM
job database on one IndexedDB. Current test counts: [release notes](RELEASE-1.0.0.md#tests). `apps/web/scripts/stock-smoke.mjs` checks the WASM commands.

The headless stock journey (sample factory, 1600x900 and 390x844) passes 32
checks: issue RF-26-009 to L-003; a 115 m end is refused (110.41 m left); a
100 m end becomes RF-26-009-R1 with a QR label; a new order of 194 garments in
three colours; a 6-garment overcut on a 20-garment cell is refused (limit 5);
three approvals of 2; one planning action makes 3 lays (Navy 110, Red 50,
Grey 40; 122.50 m) with best-fit stock (RF-26-004-R1, RF-26-009-R1,
RF-26-014); planning again adds nothing; after a reload RF-26-009-R1 has
69.38 m free; a second Red lay asking for 76.5 m of it is refused; a second
tab cannot issue or return the same roll; reconcile shows ordered 219,
approved 6, planned 225, over order 6. No page errors or external requests.
## Pattern revisions and stale approvals (1.0)

A pattern revision is a locked snapshot of one style: its pattern file, the
measurement chart, the grading rules and sewn-sample notes. Rust makes it with
`approve_pattern_revision {style_id, change_note, sample_notes}`. The previous
approved revision becomes `superseded`. Approval grades every size first; a
pattern that does not make valid pieces cannot be approved. Approving an
unchanged pattern is refused: add a note with `add_sample_note` instead. Notes
never change geometry. Revisions cannot be edited with `put` or deleted.

Each new marker and cut plan records the pattern it was made from in
`project.pattern_basis` (style, latest approved revision, pattern hash). The
hash covers sizes, base size, measurements, formulas, drawing, pieces and
grading rules, not names or labels. Records made before 1.0 get the pattern
current at their first write. When revision 1 is approved, records made from
exactly that pattern are linked to it. The hash streams the canonical JSON and
is computed once per style per command; on the sample factory a marker save
takes about the same time as before (0.35-0.6 s in WASM on a busy laptop).

When a `put` changes a style's pattern hash, Rust compares the old and the new
pattern in mm, piece by piece and size by size (`revisions::affected`). A marker
gets a stale mark in `project.stale` only when it cuts a piece in a size that
moved (cut line, notches, drills or grain), a removed piece or size, or a piece
whose cut quantity or fabric changed. A cut plan is stale when one of its lays
uses such a marker (a plan without lays: when a changed size is in its order).
So a change to the chest of size L leaves an XXL-only marker and the rib marker
usable; a change in every size still makes every marker stale. A new
piece, a file that is not a BETA pattern, or a grading error counts as a change
to every piece. Markers that did not change take the new pattern hash. The mark
holds a plain reason, the main changes in mm, the time and the user, and it
stays. Then Rust refuses to:

- approve, plot or cut a stale marker;
- approve a stale cut plan;
- start a planned lay (planned to spreading) whose own marker is stale (a
  marker with no recorded pattern follows its plan), also through the floor
  release;
- save a new marker, including `save_production_plan`, with the exact layout
  of a stale marker.

Lays already spreading, spread, cut or bundled continue: the cloth is on the
table. Make a new marker version from the current pattern for new lays. Every
marker and lay list (order, Library, Home, Reports, cutting floor) shows a
"Stale" tag with the reason, and a stale planned lay shows no Prepare button.

`revision_history {style_id}` returns the revisions, whether the working copy
matches one, and every dependent marker and plan with its stale reason.
`compare_revisions {style_id, from?, to?}` compares two revisions, or the latest
approved revision with the working copy. It grades both versions in every
common size and reports, in mm: measurement changes, grading-rule movement,
and for each piece and size the largest cut-line movement (two-way distance),
length, width, seam length, seam allowance, area, notch, drill and grain
changes. A summary lists the main changes in plain English.

Limits: a new marker built from old geometry in an open editor tab, before the
style changed, is recorded against the new pattern. Physical fit still needs a
sewn sample: the notes record that check, the software does not replace it.

## Reviewed import of historical production (1.0)

`migration_preview {source, mapping, file_name}` reads a BETA project file
(File › Save project file: its `job_database`, or for old files its floor
records), a job-database backup (`.betajob`, also one with a floor ledger) or an
old floor-records backup (`beta-floor-v1.json`, or an object with it under
`state`/`floor`), and changes nothing. A job database is recognised before a
floor ledger (a `.betajob` with a floor ledger used to be read as a floor
backup and imported nothing). Any other file is refused with a plain reason,
shown on the History import screen. A job database from another factory keeps
its record IDs, but its lays get the next free `L-nnn` numbers when their
numbers are taken here; bundles, links and history follow, and the review table
lists each new number. The batch keeps the job-database part of a project file,
not the browser's drafts. It returns the
records it would add, a review table, garment-kit rows, counts, the blocking
items and a `key`. `migration_commit` repeats the preview, checks that the key
still matches (same file, same choices, same project revision), refuses any
blocking item and adds all records in one transaction. If validation or the
final write fails, nothing changes.

Floor backups map to canonical records:

- Old style text links to one existing style (same ID, same name, or a name
  starting with the style number). More than one match needs a choice. No
  match makes a draft legacy style from the pieces of the old lays.
- Old PO lines become one order per PO and style. An existing order with the
  same PO and style is linked and keeps its quantities. Any other existing PO
  needs a choice. A PO with lines for two styles, or lays without order lines,
  needs a choice. Fabric GSM and price come from the reviewer; width and lay
  type come from the old lays and rolls.
- Each old lay becomes a marker order, an approved marker (it must pass
  today's independent checks), a lay under one "Imported history" cut plan per
  order, and its opened rolls. Plies use the measured passes.
- A garment kit is one size and sticker number. It is counted only when it has
  every part of that size's kit, no part twice and no unreplaced damage. Kits
  above ratio x passes are unclear. Incomplete and unclear kits stay in the
  original file as history; the reviewer must confirm that before import.
  Issued kits are those whose every part bundle was issued. Physical part
  counts are shown for reference and are never added up as garments.
- An existing lay with the same order, colour, layout and passes is a likely
  duplicate and needs "skip" or "add".

Old job-database backups merge record by record. Records keep their IDs and
history (an import entry is added). A linked floor lay uses its measured
passes. An order with an existing PO under another ID needs a choice.

Idempotence: record IDs come from the source (`legacy:<PO>:<lay>`,
`legacy-order:<PO>:<style>`, the old record IDs). A record already present
with the same content is skipped; different content is a conflict. A file
already imported (same content hash) commits nothing and reports the earlier
import. So the same production is never added twice, also from a re-saved or
newer backup that repeats old lays.

`project.imports` keeps each committed batch: file name, hash, time, user, the
records it added, its counts and the original file content, unchanged. The
browser can download the original again.

Tests: `tests_revise.rs` (8 tests): revision snapshot and notes; stale marks,
mm comparison and refusals; planned-lay start refusal; preview counts, commit,
second import of the same file and of a re-saved file, a later backup with one
more lay; ambiguous style, PO and mixed-style refusals; rollback on a failed
final write and on final validation (over-allocated roll); project backup merge;
server roles.
