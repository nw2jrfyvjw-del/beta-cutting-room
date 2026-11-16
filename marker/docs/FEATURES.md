# Features and where to find them

Scope: BETA Cutting Room 1.0.0. **Experimental** means implemented, with limited
acceptance evidence. A function is not a claim of fit, machine compatibility or
commercial parity. Screen and menu names are the English labels of the app
(Menu → item → tab); `deploy/docs-claims.mjs` checks them against the app's menus.

The app opens in one of two modes (first-visit choice; switch with
View › Small shop mode or, in Small shop, Menu › Factory office):

- **Small shop mode:** phone first, one question per screen. See [Small shop](#small-shop-mode).
- **Factory office:** menu bar (File, Edit, View, Job, Marker, Cutting, Tools,
  Help), explorer, status bar and one job database. The Job menu also opens the
  pattern screen (**Import a pattern (Seamly2D or BETA file)**, with Draft,
  Measurements, Piece, Grading and Seam checks) and **Digitize (A3 board)**; the
  Marker menu opens **Compare with a CAD marker**. The cutting floor screen has
  the tabs Dashboard, Orders and rolls, Spreading, Cut tracking, Re-cuts, Issue
  to sewing and User manual.

## Small shop mode

| Function | Screen or menu |
|---|---|
| Cloth to buy for a standard garment (7 blocks), sizes, quantities and cloth width. | Small shop → Cloth calculator |
| Read paper pattern pieces from a phone photo with an A4 sheet as the scale. | Small shop → Photo of paper pattern (try the sample photo first) |
| Fix an outline before the marker. | Photo of paper pattern → check pieces |
| Two-axis tape gate: one distance along and one across the grain must match the tape (2 mm by default); Rust refuses a marker until it passes. | Photo of paper pattern → tape checks |
| Choose layers for more than 10 garments; the cut planner chooses markers and layers. | Cloth calculator / Photo → layers |
| A4 pages to tape together, a chalk guide, or send with the phone's share sheet. | Result → Print or send |
| Back and Undo on every screen; every change saved on the phone at once; offline after the first visit (https or localhost). | Every Small shop screen |

Evidence: [Small shop mode](SHOP-MODE.md), [Quick Marker API](QUICK-MARKER-API.md).
Real phone photos of measured paper patterns are not yet acceptance-tested.

## Job database and production (Factory office)

| Function | Screen or menu |
|---|---|
| One job database: style, order, markers, cut plan and lays, rolls, stock, bundles, with status, history and search. Saved automatically in the browser or on your server. | Library; explorer; Ctrl+K |
| Order quantities by colour and size, fabric groups, markers, lays and progress (ordered, planned, spread, cut, issued). | Library → order; Job menu |
| Edit an order's fabric: name, width, GSM and price per metre or per kg; the history keeps the old and new values. The lay is locked once markers use the fabric. | Order screen → Fabric groups → Edit… (or right-click: Edit fabric) |
| Fill every screen with an invented factory. | File → Open sample factory; Home → Open sample factory |
| Keep all work in one file and open it again. | File → Save project file (all work) / Open project file |
| Save a marker to an order and fabric group with a naming rule; approve it (locked); a change saves a new version. | Marker → Save marker to job database (Ctrl+Shift+S) |
| Batch markers: many markers in a queue with Quick, Production or Overnight quality; best result so far per marker; stop keeps the best checked result. | Marker → Batch markers |
| Plot dialog: plotter profiles, title block, notches, drill holes and labels on or off, calibration square, page or roll preview, PDF or PLT. | File → Plot and print marker |
| Notch types (slit, V, T, castle, U), drill holes, cutter path order, fractional inches, table length. | Marker and plot outputs; View units |
| Consumption and costing per garment and per dozen: metres, square metres, kilograms and fabric cost from the order's GSM and price (planned use of the marker; the whole order's cost with end allowance is in Compare fabric widths and order cost). A GSM or price nobody typed prints as "Not set", never as 0. | File → Export marker → Excel report, sheet Costing (a marker opened from its order) |
| Tables that sort, filter, resize and export to Excel or CSV; right-click row commands. | All Factory office tables |
| Plan all colours of an order in one action, each with its own checked plan, lays and best-fit stock. It uses the approved markers only; garments their ratios cannot cover are named, to plan with a new marker in Make cut plan. | Cut plan → Plan all colours of the order; Cutting menu |
| Overcut needs an approval per colour and size (who, how many, why; at most 25 % of the ordered quantity of that colour and size, rounded down, and always at least 1 garment). | Cutting → Approve overcut…; Cut plan |
| Reconcile ordered, approved, planned, spread, cut and issued per colour and size. | Order; Cut plan |
| Corrections with a name and a reason, kept in the history: cancel or shorten a lay, cancel an order (what was cut stays), withdraw a marker approval or an overcut approval. Garments planned above the order are shown with the lays that are no longer needed; the floor refuses such a lay unless a person accepts it. | Order screen (notice above the lays, Cancel order); Library → right-click a lay or a marker; Cutting → Approve overcut… |
| Stock: issue a roll to the table, receive its end as a remnant (on hold until inspected), best-fit cloth for a lay, roll and remnant labels with QR codes. | Cutting → Stock: rolls, remnants, colour plans |
| Pattern revisions: approving locks the pattern; markers and cut plans from an older revision are marked **Stale** and cannot be approved, plotted or cut. | Job → Pattern revisions and stale markers; Library shows the Stale tag |
| History import: preview old floor records or a backup, review unclear mappings, import once (a repeat adds nothing). | Job → Pattern revisions and stale markers → History import; File → Import |
| DXF and RUL check: read, list what was not imported, write again and compare every line in mm. | Job → Pattern revisions and stale markers → DXF check; File → Import |

Evidence: [job database](JOB-DATABASE.md), [production](PRODUCTION-0.9.md),
[platform](PLATFORM-0.9.md), [interchange](INTERCHANGE-1.0.md),
[what is new in 1.0](WHATS-NEW-1.0.md). History import and DXF interchange were
tested with BETA-made files only.

## Pattern

| Function | Screen or menu |
|---|---|
| Start blank or from seven editable garment blocks. | Make a style → Style |
| Name a style and select/edit an example measurement chart. | Make a style → Style / Grade |
| Draw points, lines, cubic curves and arcs with numeric or formula inputs. | Make a style → Pattern; Job → Import a pattern (Seamly2D or BETA file) → Draft |
| Drag points/handles, snap, measure, zoom, pan, select and undo/redo. | Make a style → Pattern |
| Rename pieces and set normal/mirrored quantities, fabric group and grain. | Make a style → Pattern → piece panel |
| Add internal paths, labels, shaped notches, drills, buttons and buttonholes. | Pattern → marks / piece tools |
| Set per-edge seam/hem allowances and supported corner treatments. | Pattern → allowances |
| Mirror, split, join, offset, add/transfer/close darts, pleat and slash/spread. | Pattern → shape tools; Style → Pattern |
| Retain supported linked Style derivatives and re-evaluate them in each size. | Make a style → Pattern; review new allowances/marks |
| Unfold a measurement-graded half pattern from a straight zero-allowance edge. | Job → Import a pattern (Seamly2D or BETA file) → Piece → Piece tools → unfold |
| Place repeated button, buttonhole or drill rows. | Job → Import a pattern (Seamly2D or BETA file) → Piece |
| Trace a background image and export measurement tables. | Job → Import a pattern (Seamly2D or BETA file) → Draft / Measurements |
| Grade by measurement charts and show stacked sizes. | Make a style → Grade; Job → Import a pattern (Seamly2D or BETA file) → Grading |
| Attach relative/incremental point rules and reuse JSON/RUL libraries. | Job → Import a pattern (Seamly2D or BETA file) → Grading → Reuse grade rules; bounded RUL subset is experimental |
| Check connected seam runs across sizes against ease/tolerance, with CSV/JSON. | Job → Import a pattern (Seamly2D or BETA file) → Seam checks |
| Check generated block shapes/seams and export points-of-measure PDF, CSV, XLSX. | Make a style → Grade → block checks / spec sheet |
| Import supported DXF-AAMA/ASTM geometry. | Home → Marker from DXF files; dialect coverage is limited |
| Import a base-size DXF graded by a .rul file (experimental: check the sizes against your measurements). | Marker editor → Open → choose the DXF and its .RUL together, or add the .RUL in the Open DXF dialog; CLI `beta-marker import --rules` |
| Import a supported Seamly2D file subset with warnings. | Job → Import a pattern (Seamly2D or BETA file) |
| Send selected sizes, quantities and fabric group to nesting. | Make a style → Marker; Grading → Send sizes to marker |
| Export patterns as DXF-AAMA, PLT and tiled PDF. | Make a style → Cut; Pattern → output |
| Save/reopen local pattern and Style documents. | Pattern / Make a style → file controls |

Evidence: [Style API](../../pattern/docs/STYLE-API.md),
[production tools](../../pattern/docs/PRODUCTION-TOOLS.md),
[block checks](../../pattern/docs/BLOCK-CHECKS.md). Blocks need sewn samples.

## Marker

| Function | Screen or menu |
|---|---|
| Set width and open, folded or tube fabric. | Make a style → Lay; Marker editor → Fabric |
| Record lay face, physical plies and spread-end allowances. | Make a style → Lay; Cut plan |
| Enforce grain, rotation, nap, mirror and garment-direction rules. | Make a style → Lay; Marker editor → Fabric / Rules |
| Set piece gaps, edge gaps, piece buffers and fusing margins. | Make a style → Gaps; Marker editor → Rules |
| Apply measured shrinkage, defects, shade and matching restrictions. | Cutting → Rolls; Marker editor → Fabric / Rules |
| Set stripe/check repeats and match points with overlays and rule reports. | Make a style → Stripes / Marker |
| Show graded-size and previous-version geometry overlays. | Make a style → Pattern / Marker |
| Nest locally in Rust/WASM and show complete valid best-so-far layouts. | Make a style → Marker; Marker from files → Nest marker |
| Show piece names/sizes, zoom, length, footprint, useful yield and unused cut copies. | Marker results / Make a style → Cut |
| Validate overlap, quantity, clearances and garment rules independently. | Marker → Marker editor → Checks |
| Move, rotate, flip, lock, select groups and place missing copies. | Marker canvas, toolbar and piece tray |
| Bump to contact, compact, fill gaps and swap selected pieces. | Marker toolbar |
| Set hard cut sections and a marker/table-end limit. | Marker → Marker editor → toolbar (sections, table end) |
| Undo/redo edits and reuse compatible saved marker layouts. | Edit → Undo / Redo; Marker → Open a saved marker… |
| Compare an imported PLT reference with a BETA marker. | Marker → Compare with a CAD marker |
| Keep a previous valid shorter marker after fresh search. | Marker / Style → Nest; experimental |
| Retain compatible browser search state across rounds and checked recovery on Stop. | Browser Nest; experimental |
| Compare mixed half/full-cut allocations for folded/tube jobs. | Nest with folded/tube fabric; experimental |
| Try stronger checked candidates around eligible defects/locks. | Nest; experimental, no guaranteed saving |
| Preview a bounded area improvement, Apply once and Undo. | Marker editor → Improve area; experimental, 32 movable pieces / 1000 placements maximum |
| Try an optional native search strategy, off by default. | Marker editor → Compare search methods, desktop/server with at least 12 seconds; CLI `nest --adaptive`; experimental, excludes matching/shade jobs |

Evidence: [browser exports](BROWSER-EXPORT-API.md),
[folded results](../crates/beta-marker-nest/FOLD7_RESULTS.md),
[benchmarks](benchmarks.md).

## Cutting room and files

| Function | Screen or menu |
|---|---|
| Export SVG, DXF, PLT/HPGL, roll PDF, A4/A3 tiles and generic ISO locally. | Marker export / Make a style → Cut |
| Export marker text/XLSX reports, mini-marker PDF and labels. | Tools → Reports / File → Export marker |
| Plan integer lays from quantities, ratios, limits and overcut. On striped fabric every pass takes whole stripe repeats, as on the lay sheet. A planned lay that no single shade group of its colour can fill is an alert (one lay takes one shade group). | Cutting → Cut plan |
| Stop browser planning and retain a checked partial plan for review. | Cut plan → Stop; inspect shortages before release |
| Compare offered widths/prices, ratio menus and eligible stock with measured plans. | Cut plan → Compare fabric widths, ratios and order cost; experimental, open fabric only |
| Download comparison JSON and use complete final-checked alternatives. | Same comparison panel; experimental |
| Record rolls, four-point inspection scores, shade groups and measured shrinkage. Lengths are metres: a knit roll invoiced in kilograms is converted by hand (the form gives the rule). | Cutting → Rolls |
| Allocate inspected rolls and prepare spreading work. | Cutting → Rolls / Spreading |
| Preview, map and validate original order/roll CSV/XLSX templates before import. | Tools → Order and roll import |
| Send reviewed purchase-order quantities to planning. | Tools → Order and roll import |
| Reserve rolls, specify safe splice zones and print the lay sheet: order, style, marker and version, size ratio and garments per size, a Stripes/Checks block (repeat, first stripe from the table head, match pairs) and a one-way Nap block; folded and tube lays say passes and plies. | Cutting → Spreading |
| Export generic spreader CSV/JSON and ply sticker order. | Cutting → Spreading → Release files |
| Make physical-layer bundles, A4 or US Letter QR tickets and 100×50 mm stickers. | Cutting → Bundles and tickets; Cutting → Spreading → Release files |
| Record spread/cut/bundled status and measured issue/returns. | Cutting → Cut tracking |
| Select exact damaged parts or a whole lost bundle, schedule replacement jobs and track replacement; take back a damage record typed by mistake. | Cutting → Re-cuts |
| Issue registered bundles with keyboard/USB QR input and duplicate/conflict checks. | Cutting → Issue to sewing |
| Show a daily dashboard and export consumption and part-based WIP. | Cutting → Floor dashboard / Issue to sewing |
| Generate measured reports, estimates and report packs. | Bundles / Reports; richer buyer/monthly configuration is CLI/library-only |
| Read, print or download the user manual: the common jobs step by step with pictures (the same manual as on the website; also offline). | Help → User manual; also a tab of the Cutting floor screen |

Known limits: rolls are received in metres (no kilogram field yet); generic spreader and cutter files need a dry
run on the real machine.

Evidence: [browser cutting room](BROWSER-CUTROOM-API.md), [plies](PLIES.md),
and source
[floor controls](../apps/web/src/floor-ui.ts),
[marker controls](../apps/web/src/factory.ts). Generic files need a real-device dry run.

## Paper patterns and local operation

| Function | Screen or menu |
|---|---|
| Extract paper outlines from a phone photo with an A4 reference. | Home → Photo to marker (Factory office); Small shop → Photo of paper pattern |
| Review names, photographed size, copies, pairs and grain. | Photo to marker → piece review |
| Suggest labels and fold/grain hints for operator confirmation. | Photo to marker → review; experimental assist with low measured naming accuracy |
| Print tiled markers/chalk guides, plot or open the marker editor. | Photo to marker → Use |
| Calibrate projector display with a physical ruler. | Photo to marker → projector; experimental, check at the working surface |
| Save/open reusable paper sets without photos, restarting review. | Photo to marker → Save/Open pattern set; experimental |
| Inventory parts by size/fabric and keep width/layout/GSM profiles per group. | Photo to marker → pattern set / fabrics; experimental |
| Check outline-point distance against a paper tape measurement before nesting. | Photo to marker → tape check; experimental |
| Digitize a supported board-target photo into editable patterns. | Job → Digitize (A3 board); desktop/server only, camera accuracy experimental |
| Work offline after successful browser caching, or use native desktop/CLI. | Browser / Windows desktop; initial downloads need connectivity |
| Save/restore browser backup files and local projects. | Browser notice → Save/Restore backup; project file controls |
| Switch cm/inch and light/dark/system theme. | Status bar and View menu; the app is in English |
| Prepare feedback for review without automatic sending. | Feedback button |
| Run a factory server with one shared job database: sign-in (name and password of at least 8 characters, or a per-user token), six roles, controls a role may not use greyed out with the reason, an audit log with old and new values, other people's changes within a few seconds, no changes without a connection, read-only ERP views. | CLI `serve` with `BETA_JOB_FILE` and `BETA_JOB_USERS`; status bar › your name › Users, Audit log or Download a backup; CLI `beta-marker jobdb backup`, `restore` and `repair`; see [self-hosting](SELF-HOSTING.md#shared-job-database-and-roles) |
| Batch jobs and persistent queues without the UI. | CLI `batch`, `queue`; in the app use Marker → Batch markers |

Evidence: [paper sets](PAPER-PATTERNS-MSME-2026-10-26.md),
[Quick Marker API](QUICK-MARKER-API.md), [install](INSTALL.md),
[self-hosting](SELF-HOSTING.md), [privacy](PRIVACY.md).
No automatic photo grading, 3D fit or live ERP connector is included. Real-photo accuracy and production hardware acceptance remain open.

## Developer and research tools outside the app menu

These are included for completeness. They are not production UI features or
claims of improved default nesting.

| Function | Access and limits |
|---|---|
| Validate, import/export, nest and run pipelines without the UI. | `beta-marker` CLI; command help and [Marker quick start](../README.md#quick-start) |
| Run frozen public benchmark protocols and export aggregate evidence. | [Public benchmark runner](../bench/public/README.md); external inputs and explicit environment |
| Generate richer production, buyer/monthly and measured report packs. | CLI/library; no complete configuration screen |
| Generate conservative GPU/CPU raster proposals and bounded gap-fill candidates. | [GPU experiment](../crates/beta-marker-gpu/README.md); research crate outside the workspace, not used by the app; unsupported rules rejected; production remains CPU |
| Estimate recorded Lectra efficiency/length with an offline learned model. | [Learn API/tool](../crates/beta-marker-learn/README.md); research crate, not used by the app; plain zero-gap open jobs only, never a feasible marker or packing bound |
| Try pair clusters, aggregate, restart, gap-fill, two-stage and race strategies. | [Cluster library](../crates/beta-marker-cluster/README.md); research crate, not used by the app; Auto remains plain nesting |

Source review for the feature map used the screen handlers in
`apps/web/src/style/ui.ts`, `pattern-editor.ts`, `quick/ui.ts`, `factory.ts`, `shell.ts`,
`shop/`, `stock/`, `revise/`, `batch/`, `plot/`, `library/`, `floor-ui.ts` and their
Rust/WASM contracts. The release reports establish
tested scope; this document does not claim a fresh app acceptance run.
