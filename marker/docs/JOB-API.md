# Factory job API

Set BETA_JOB_FILE to a local .betajob path before `beta-marker serve`.
Since 1.0 the server needs `--token`/`BETA_TOKEN` or BETA_JOB_USERS with a job
file; without one it does not start, so no other program or web page can change
the file. Use one server process for that file. The server creates it on the first write.
Without this setting, POST requests run as portable stateless operations.

The existing Authorization: Bearer token still protects the API. For job users,
set BETA_JOB_USERS to a local JSON file:

```json
{"users":[{"name":"cutting-manager","role":"cutting","token":"<output of openssl rand -hex 32>"}]}
```

Use a different random token for each user. The sample value contains spaces,
so the server rejects it until you replace it. People who use the app sign in
with a name and password instead: an admin adds them in the app (status bar › your name › Users),
which writes a salted PBKDF2-SHA256 hash as `"password"`; the file never holds a
plain password. A missing or empty users file starts first-run setup: the server
prints a one-time setup code, and the first person who types it in the app
becomes the admin. A users file with a bad entry stops the server at start with
the entry named; a bad edit while it runs is logged, shown on the admin's Users screen, and the last good list is kept.
A users file with users but no admin who can sign in prints a recovery code instead: the
person who types it in the app with a name and password becomes an admin.

With BETA_JOB_USERS every API route needs a signed-in user (a session token from
sign-in, or a per-user API token), except `/api/health` and the sign-in, setup and
session routes; outside the job database the shared token also works. So the
server may listen on the factory network without a shared token. Every API route,
also sign-in, setup and the session check, refuses a public Host name that was not
given with `--allow-host` (DNS rebinding) and a request from another site's page. Admin can change every job
record and replace the project. Pattern can change styles. Marker can change
marker orders and markers. Cutting can change plans, lays, bundles and floor
events. Store can change rolls. Viewer can only read. Only admin can delete.
In per-user mode the signed-in user and the server time are recorded: a `by` the
caller sends for a flaw decision, an overcut approval or a sample note is replaced
by the signed-in user (a different name is kept as "On behalf of …"), and their
dates must be today. In legacy token mode the caller provides the operator label.

## Commands

POST /api/jobdb/request accepts the Request in jobdb/contract.ts. It returns
{project,data}. Send the last project revision you loaded with every write. A
write made on an older revision is applied to the latest project unless it
changes or names a record (or floor lay, remnant) that someone else changed since
that revision; then it is refused with HTTP 409 and a sentence that says who
changed what. Commands that replace the whole project need the latest revision.
After a whole replacement, older writes must reload even when they add a new
record. The recent log keeps this barrier and request ID without listing every record.
Read commands use the current server file.
Commands: put, delete, search, progress, totals, overview, validate, open_sample, open_project.
`progress` rows also give `planned_complete` (garments with every needed fabric group
planned: the main fabric and each group with a marker order) and `planned_by_group`.
`plan_markers` (`order_id`, `fabric_group_id`) lists the order's approved markers for
the cut planner; `save_production_plan` refuses a plan that needs more fabric than an
approved marker alone unless `keep_reason` is given.
`roll_register` (optional `order_id`, `fabric_group_id`, `colour`, `all`) returns the
rolls in the floor register format; `receive_rolls` (`order_id`, `fabric_group_id`,
`colour`, `register`, optional `dry_run`) adds a roll list. The job database is the
only roll store.
`roll_add_defect` (`roll_id`, `defect`) adds one four-point observation to a roll.
Rust appends it to the roll's list, so quick entries are never lost; an empty
`defect.id` gets the next free `D<n>`. It returns `{roll_id, defect_id, observations}`.
`roll_defect_decision` (`roll_id`, `defect_id`, `action`, `date`, optional `by` and
`note`) records what to do with one flaw: `ignore` accepts it in the cloth and
`cut_out` makes the spreader skip it (the lost cloth is planned and listed on the lay
sheet). It keeps who decided, the date (YYYY-MM-DD) and why; an empty `by` uses the
signed-in user. Both refuse a roll that is used up or already in a floor lay. Store and
Admin may send them.
`set_order_quantity` accepts `order_id`, `colour`, `size`, and integer `quantity`.
It updates one existing cell against the latest project, preserving other cells
and the normal order write validation/history. Like an order Put, it requires
Admin permission. Use it for grid edits instead of sending stale whole orders.
Totals accepts an optional order_id; omitting it returns factory totals.
Overview returns `{orders: {id: {rows, totals}}, totals}` for every order and
the factory in one read. It uses the same Rust progress and totals rules and
does not change the project or revision. Large views should use this instead
of serializing the whole project twice for every order. Viewer may read it.
open_project takes the UTF-8 project file in its json field: a `.betajob`, or the
app's own project file (File › Save project file), whose job database it uses. It checks schema,
migrates supported versions and validates every link before replacing anything.
Errors use a JSON error string and a non-2xx HTTP status. A validation error
never commits a partial project. File recovery is documented in JOB-DATABASE.md.

### Every command

Each request has an `op` field. "Write" commands change the project and need the
last revision; the others only read it. The fields are in `jobdb/contract.ts` and
`stock/contract.ts`; Rust (`beta-marker-jobdb` `model.rs`) checks every one.

| `op` | Kind | What it does |
| --- | --- | --- |
| `put` | Write | Add or change one record with its status. Kinds and roles are listed below. |
| `delete` | Write | Delete one record that nothing links to (Admin only). |
| `search` | Read | Records by text, kind, status or change date. |
| `progress` | Read | Ordered, planned, spread, cut and issued per colour and size, sizes in garment order. |
| `totals` | Read | The same totals for one order (with its production `stage`) or the factory. |
| `overview` | Read | Progress, totals and production `stage` of every order in one read. |
| `alerts` | Read | Home alerts for a date: delivery due or late, garments or fabrics not in a lay, short spreads, short or failed rolls. |
| `statuses` | Read | The statuses a record kind accepts. |
| `next_version` | Read | The next free marker name and version for an order and fabric group. |
| `validate` | Read | Check every record and link. |
| `set_order_quantity` | Write | Change one colour and size of an order. |
| `save_style` | Write | Save a style made in the app, or from a DXF file or photo. |
| `import_orders` | Write | Save checked order lines from the Cutting floor import. |
| `plan_markers` | Read | The order's approved markers for the cut planner. |
| `save_production_plan` | Write | Save a checked cut plan and its lays. |
| `plan_colours` | Write | Plan several colours of an order at once, each against its own stock. |
| `roll_register` | Read | Rolls in the floor register format. |
| `receive_rolls` | Write | Add a roll list. |
| `roll_add_defect` | Write | Add one four-point observation to a roll. |
| `roll_defect_decision` | Write | Accept a flaw or cut it out at spreading, with who, when and why. |
| `correct_roll` | Write | Correct the lot, dye lot or shade of a roll already in a started lay, with the reason (an ordinary edit is refused there). Admin only on a server. |
| `stock_list` | Read | Rolls and remnants with free cloth, holds and parents. |
| `stock_suggest` | Read | Best-fit stock for a lay. |
| `stock_ticket` | Read | Label data and QR for one roll or remnant. |
| `stock_issue` | Write | Issue a roll to the cutting table for one or more lays. |
| `stock_return` | Write | Receive a measured end from the table as a remnant. |
| `stock_verify` | Write | Check a held remnant's shade and flaws, then release it. |
| `stock_allocate` | Write | Replace the stock of one planned lay. |
| `approve_overcut` | Write | Approve extra garments for one colour and size: how many, why and `by` whom (25 % of the ordered quantity, rounded down, at least 1). |
| `reconcile` | Read | Ordered, approved overcut, planned, spread, cut and issued per colour and size. |
| `order_surplus` | Read | Garments planned above the order (and approved overcut) per colour and size, and the lays the order no longer needs, latest unstarted lays first. |
| `cancel_lay` | Write | Cancel a lay with a `reason` and `by` whom. A planned or prepared lay frees its rolls; a spread lay keeps the cloth it used; a cut lay cannot be cancelled. |
| `shorten_lay` | Admin, Cutting | `lay_id`, `plies`, `reason`, optional `by` and `reverse_cut` (default false). Shorten planned lays, correct actual plies after cutting, or reverse an unissued cut. See the limits below. |
| `cancel_order` | Write | Cancel an order half-way with a `reason` and `by` whom: lays not cut are cancelled, cut lays stay in its history. The status `cancelled` is set only here. |
| `withdraw_approval` | Write | Take back a marker approval with a `reason` and `by` whom. Lays not spread yet cannot use the marker until it is approved again. |
| `floor` | Write | One cutting-floor action (`floor_op` and its `data`): prepare a lay, record spreading, cutting, bundles, issue and re-cuts. |
| `migrate_floor` | Write | Move an older browser floor ledger into the job database. |
| `approve_pattern_revision` | Write | Save the style's pattern as the next approved revision. |
| `add_sample_note` | Write | Add a sewn-sample note to a revision. |
| `revision_history` | Read | Revisions, working copy and the markers that depend on them. |
| `compare_revisions` | Read | What changed between two revisions, in millimetres. |
| `migration_preview` | Read | Check an old backup or history file without changing anything. |
| `migration_commit` | Write | Import a checked preview in one step. |
| `open_sample` | Write | Replace the project with the sample factory. |
| `open_project` | Write | Replace the project with a project file. |

For `put`, the command's `entity.kind` uses these exact names. Admin may write every kind;
the other roles are listed here. Viewer cannot write records.

| Record kind | Other role allowed |
|---|---|
| `style` | Pattern |
| `order` | None (Admin only) |
| `marker_order` | Marker |
| `marker` | Marker |
| `cut_plan` | Cutting |
| `lay` | Cutting |
| `roll` | Store |
| `bundle` | Cutting |
| `floor_record` | Cutting |

The production rules also apply to `put`. A role is not permission to bypass a
locked production record or a flaw decision.


`overview` and `totals` (for one order) give `stage`: where the order is in
production, worked out from its lays and floor records (`not_planned`,
`part_planned`, `planned`, `cutting`, `cut`, `sent_to_sewing`). The order's own
status (`draft`, `confirmed`, `in_production`, `complete`, `archived`) is the one
people set; `stage` never changes it.

## App routes (shared job database)

The app uses these when it is opened from a server with BETA_JOB_FILE. All
answer JSON; errors are `{"error": "<sentence>"}`.

| Route | Who | What it does |
| --- | --- | --- |
| `GET /api/jobdb/session` | anyone | `{shared, users, setup, recovery, revision}`; when signed in also the user, role, permissions and read-only commands, and for admins `problem` when the change journal was repaired at a start in the last week. |
| `POST /api/jobdb/sign-in` | anyone | `{name, password, remember}` (or `{token}`) → `{token, user, permissions}` and the sign-in cookie. Wrong passwords: 429 after five for one name on one computer (one minute, then the count starts again), after 20 from one computer in 10 minutes (except for names that signed in on that computer before, which have 10 of their own), and, for computers the name never signed in from, after 30 for the name in 15 minutes. 503 when many people sign in at the same moment (try again). A sign-in lasts 7 days with `remember`, otherwise 12 hours. |
| `POST /api/jobdb/setup` | anyone, once | `{code, name, password}` with the code the server printed → the first admin (or, with a recovery code, an admin again), signed in. |
| `POST /api/jobdb/sign-out` | signed in | Ends this sign-in and removes the cookie. |
| `POST /api/jobdb/password` | signed in | `{current, password}`: change your own password. Your other sign-ins end; the answer has your new sign-in. |
| `GET /api/jobdb/revision` | signed in | `{revision, user, at, state}` of the last change, for polling. `state` is the hash of that version: a page at the same revision with another `state` (a restored backup) loads the project again. |
| `GET /api/jobdb/changes?since=<rev>` | signed in | What changed since that revision: `{revision, unchanged: true}`, `{revision, delta}`, or (only when the server cannot tell, for example after a restart with an older change log) `{revision, project}`. |
| `GET /api/jobdb/project?known=<rev>` | signed in | The whole project, or `{unchanged: true}` when you have that revision. Only admins get the audit log (`audit` is empty for the other roles). |
| `POST /api/jobdb/command` | signed in | `{command, base_revision, request_id, client_id}` → `{data, revision, delta?, repeat?}`. `delta` is what changed since `base_revision` (your change and other people's). A resend with the same `request_id` gets the first answer with `repeat: true` and saves nothing again, also after a server restart. 403 when the role may not, 409 on a conflict, 507 when the disk refuses a write. If cutting back the failed write or flushing the final directory change fails, its save outcome is unknown: reload and check the latest data, and resend only with the original `request_id`. |
| `GET /api/jobdb/request-status?id=<request_id>` | signed in | `{known, saved_in?, data?, running?, revision}`: was your request with that id saved (it is still being saved when `running`)? For a page that lost an answer. |
| `GET /api/jobdb/backup` | admin | One consistent backup: the whole job database at one revision with the audit log, as a `.betajob` file (`Content-Disposition` names it; `X-Beta-Revision` and `X-Beta-Sha256`). Restore it with `beta-marker jobdb restore` (SELF-HOSTING.md). |
| `GET /api/jobdb/users`, `POST /api/jobdb/users` | admin | List users with the list `revision`, a users-file `problem`, if any, and `paused: {computers, names}` (sign-in pauses now); `{action: add|role|password|disable|enable|remove, name, ..., revision}`, or `{action: clear_pauses}` to end every sign-in pause. With the `revision` the list showed, a change made after another admin's change is refused (409) with the new list. At least one admin stays. Each change is in the audit log with the old and new values. |

A `delta` is `{from, to, records, parts, audit, audit_from}`: `records` holds every
changed or new record (`null` = deleted), `parts` every changed top-level part of the
project (`floor`, `stock`, `floor_links`, `pattern_basis`, `stale`, `imports`,
`name`; `null` = removed), and for admins `audit` the audit entries added since,
starting at index `audit_from` (`null` for the other roles). Apply it only to the
project at revision `from`; otherwise load `changes` or `project` again. `check` is
`{revision, state, records}`: after applying the delta your copy must be at
`revision`, and `records` is a hash of the changed records as the server holds them
(the steps are in `crates/beta-marker-jobdb/src/check.rs` and the app's
`apps/web/src/server/check.ts`). When your copy's hash differs, load the project
again.

**Sign-in in the browser.** The answer to sign-in and setup sets the cookie
`beta_session` (HttpOnly, SameSite=Strict, Path=/api/, Secure behind an HTTPS proxy
started with `--trust-proxy`); the app keeps no token in browser storage. A change
sent with the cookie must have the header `X-Beta-Request: 1` (the app sends it).
Scripts and ERP links send `Authorization: Bearer <token>` instead.

Every write adds an audit entry with the user, the time and, field by field, what
changed (`changes`: record, field, old, new; up to 200 per entry, the last line says
how many more). A command that writes several entries (cancel an order and its lays)
puts each record's changes on the entry that names it.

## ERP read routes

GET /api/jobdb/orders returns linked order records, quantities and fabric prices.
GET /api/jobdb/consumption returns one row per order and fabric group. It includes
allocated_m, allocated_kg and allocated_cost. These are allocations, not measured
actual consumption. Weight uses flat fabric width, layer count and GSM. Cost uses
the order fabric price per metre or per kilogram. gsm_set and price_set are false when
the fabric group has no GSM or price yet (set them on the order screen, Fabric groups,
Edit): allocated_kg or allocated_cost is then 0 and is not a real weight or cost.
GET /api/jobdb/cut-status returns progress per order, colour and size, plus the
five order totals. Bundle lay_id links to the lay and its cut plan. Use the
read-only search command with kind lay or cut_plan to resolve these links.
The response project contains the full linked snapshot.
GET /api/jobdb/bundles returns garment-kit bundle records and legacy part links.

All routes require the same bearer authentication as job commands. These reads
do not change records. For audit history, use search or read a project snapshot.
Machine-readable route documentation: job-api.openapi.json.

### Lay corrections (`shorten_lay`)

`reason` is required (3–300 characters after trimming). `by` is optional, at most
80 characters after trimming. Shared servers record the signed-in person; offline callers must
name the person. `plies` is an unsigned 32-bit integer and is required, including
when `reverse_cut` is true. That path ignores its value and accepts zero.
A whole pass has one ply for flat fabric and two for folded fabric.

- Planned: choose fewer plies, at least one whole pass, in whole passes. Assigned
  rolls are cleared so they can be chosen again. Spreading or spread lays cannot
  be shortened this way; record actual passes on the floor instead.
- Cut or bundled: choose a different actual ply count, 1–10,000 and in whole
  passes. The minimum is one whole pass. A floor-linked lay cannot exceed its
  released count. Bundles must still be `created`, with no issue records. Floor
  issues, damage and recuts must be resolved first. Job bundle records are removed; linked floor bundles are rebuilt. The
  lay becomes `cut`; increases also run the overcut acceptance check.
- `reverse_cut: true`: only cut or bundled lays qualify. All bundles must remain
  unissued (`created`), with no issue records, floor issues, damage or recuts.
  The lay returns to `spread`, its job bundles are removed and floor bundles are
  rebuilt. `plies` does not change the count on this path.

Both correction paths record the person and reason in history and validate the
result. Shared-server access requires Admin or Cutting.

## Journal refusal and page recovery

If confirmed journal changes are missing or damaged, the server and `jobdb check` refuse to start. Keep the job file and its sidecars together. Restore a checked backup with `jobdb restore`, or use `jobdb repair` only after reviewing its stated loss. After a restore or repair, open pages show a notice and must reload before more work.

## Started production records

Started orders keep their production basis in the reserved, read-only marker-order
rules key `beta_production_main_fabric`. It refers to an existing fabric and stays
consistent across marker orders for that order. Legacy opaque rules are retained
under `beta_legacy_rules` with `beta_legacy_rules_wrapped` when wrapping is needed.
Import replay ignores only this derived basis metadata.

Once production starts, the order's style, used colour/size identities, existing
fabric identities and sequence, and used fabric facts (including width, layout,
GSM and price) stay fixed.
Name-only edits, fabric additions at the end, and quantity edits under the existing
correction and overcut rules remain possible. Replacing a project also checks these
started-parent restrictions.
