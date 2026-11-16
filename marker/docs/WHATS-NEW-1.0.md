# What is new in BETA Cutting Room 1.0 (pilot release)

Release notes, downloads and the honest benchmark summary: [RELEASE-1.0.0.md](RELEASE-1.0.0.md).

Version 1.0 had one aim: make BETA useful to the smallest units, a tailor or a five-machine workshop with one phone, paper patterns, a cheap A4 printer and patchy power and internet. It also finishes the software part of roadmap items 1 to 6.

Everything below runs on the user's own device. All rules and numbers come from Rust; the screens only ask and show.

**First shared-server connection.** On a page delivered by a BETA server, a first-visit network or server error makes the app wait and retry. **Use this browser only** explicitly chooses a separate local factory.

## 1. Small shop mode (phone first)

- **First visit asks one question:** Small shop or Factory office. The choice stays on the phone. Each mode can switch to the other.
- **Three jobs, one question per screen:**
  - **Cloth calculator:** pick a garment (7 standard blocks), sizes and quantities, cloth width. The answer is one big number: "Buy N m".
  - **Photo of paper pattern:** photograph the paper pieces beside an A4 sheet, check the pieces, check two distances with a tape, get the cloth to buy and the marker.
  - **Print or send:** A4 pages to tape together, or a one-page chalk guide; send with the phone's share sheet.
- **Back and Undo on every screen.** Every change is saved on the phone at once, so a power cut loses nothing.
- **English only, few words:** short sentences, pictures and big numbers. Numbers use standard grouping (100,000).
- **Light and offline:** Engines load when needed. See the [release readiness measurements](RELEASE-1.0.0.md) for cold-load times, transfer sizes and limits. After a successful cache visit, Shop mode can work offline.

Details: [SHOP-MODE.md](SHOP-MODE.md).

## 2. Paper-pattern digitizing you can check (roadmap 1)

- **Reference sheets:** A4, A3, Letter or the printable BETA calibration sheet. Rust refines the sheet corners, removes lens bend found from the straight sheet edges, and gives a plain verdict on tilt, curl, blur and shadow.
- **Fix what the photo got wrong:** move, add or delete outline points; smooth or straighten a run; snap to the paper edge in the photo; mark notches, drill holes, grain and fold lines. The operator can set the sheet corners by hand when automatic detection fails.
- **Two-axis tape gate:** for each photo, one distance along the grain and one across it must match the tape within the agreed tolerance (2 mm by default). A piece corrected by hand needs one check of its own. Rust refuses to make a marker until the gate passes. Small shop mode asks for the same two checks, one per screen.
- **Where every point came from:** each piece keeps a link to its photo (fingerprint and scale) and marks every point as detected, corrected or approved. This survives save and reopen.
- **Synthetic accuracy (60 rendered phone photos, full-size pieces):** with automatic A4 detection, the mean landmark error fell from 1.56 / 0.92 mm (x / y) in 0.9 to 0.46 / 0.31 mm; 95% of landmarks are now within 2 mm (was 71%); a lens-bent photo improved from a 28.4 mm worst landmark to 0.7 mm. Shadow over the sheet still fails automatic detection; with hand-set corners it is read and then rejected with the shadow reason.

Details: `pattern/crates/beta-pattern-digitize/ACCURACY.md` (1.0 section) and [QUICK-MARKER-API.md](QUICK-MARKER-API.md).

## 3. Stock: returned ends and remnants (roadmap 2)

- New **Stock** screen (Cutting room menu). Issue a roll to the cutting table, then receive its measured end as a new remnant in one Rust transaction: the parent roll closes, flaws move to the remnant's own coordinates, and the movement is recorded.
- An end that was not compared with the shade card and inspected stays **on hold** until someone checks it.
- **Best fit:** for a planned lay, Rust suggests the smallest piece of cloth that holds every pass. The same metres can never be given to two lays.
- **Labels:** each roll and remnant gets a printable label with a QR code.

## 4. All colours in one plan, and approved overcut (roadmap 3)

- **Plan all colours:** one action makes a separate checked plan, lays and best-fit stock for each colour of an order, with the approved markers only. Planning again adds nothing.
- The **Cut plan** screen now offers "Plan all colours" on an order with several colours, instead of stopping with an error.
- **Overcut needs an approval** per colour and size: who, how many and why, at most 25% of that cell. Plans refuse anything above it with a plain message.
- **Reconcile** shows ordered, approved, planned, spread, cut and issued per colour and size.

## 5. Pattern revisions, old records and DXF checks (roadmaps 4 and 6)

- **Pattern revisions:** approving a revision locks the pattern, measurements, grading rules and sewn-sample notes. When the pattern changes, every marker and cut plan made from the old one is marked **stale** with a plain reason and the main changes in mm. Rust refuses to approve, plot or cut a stale marker, to start its planned lays (also from the Stock screen), or to reuse its exact layout.
- **History import:** preview an old floor-records or job-database backup, review unclear mappings and incomplete garment kits, then import in one step. Importing the same production again adds nothing. A garment counts only when every part of its kit is there.
- **DXF and RUL check:** read a DXF-AAMA/ASTM file, list what was not imported, write it again and compare every cut line, grain line, notch, drill hole, internal line and sew line in mm. The shared test files round-trip within 0.001 mm. Details: [INTERCHANGE-1.0.md](INTERCHANGE-1.0.md).

## 6. More consistent nesting on many cores (roadmap 5)

In 0.9, eight cores sometimes made dense markers worse than one core. Two causes were found and fixed: each search re-checked its own small improvements, which on dense jobs took the coordinator alone 4.6 to 15.1 s of every 60 s, and eight searches slowed each other down. Checking now uses at most 5% of the search time, and on jobs with more than 150 pieces the weaker helper searches stop early.

Frozen test set: 28 cases (19 public Lectra tasks and 9 garments with folds, defects and locks), two seeds, 60 seconds, eight CPUs of a shared server. Every layout passed independent validation.

| Same 60 s | Mean useful yield vs one core | Cases better / same / worse | Worst case |
|---|---:|---:|---:|
| 0.9, eight cores | -0.29 points | 16 / 3 / 9 | -9.67 points |
| **1.0, eight cores** | **+0.70 points** | **22 / 6 / 0** | **-0.01 points** |
| 1.0, four cores | +0.62 points | 21 / 6 / 1 | -0.65 points |

Against the 0.9 eight-core default at the same time, 1.0 gained 0.98 points on average. In the browser, seven workers gained 0.67 points over one worker (a pilot: one seed, 11 cases). More cores still use more memory (up to 711 MB on a 668-piece job). Details: [the 1.0 worker study](../bench/results/2026-11-06-nest10-workers.md).

## 7. Factory office changes

- New screens: **Stock** (`#/stock`) and **Revisions and imports** (`#/revisions`, with History import and DXF check tabs).
- Cutting menu: issue a roll, return an end, plan all colours, approve overcut. File › Import: old floor records or backup, DXF or RUL check.
- Library: stale markers show a **Stale** tag.
- **English only.** The language switch, the draft Hindi and Tamil labels and the draft Shop languages are gone. An old saved language choice is ignored.

## 8. Checked again before release

Before release the whole day was tested again, starting from an empty database. These changes followed:

- **First order from scratch:** a style made in Make a style is saved in the job database by itself, so File › New order can use it at once. New order says plainly when there is no style and offers Make a style, or the marker open in the editor as a style. The Style flow's last step has **Save to an order**.
- **Short names everywhere:** cut plans name lays with the next factory number (L-012) and markers with the naming rule (pique-S1M2L2XL2XXL1-175cm), on screen, in files and on bundle tickets. Older projects are renamed when they open.
- **Approval stays with a person:** markers made by the cut plan are drafts until approved (Approve draft markers on the order); a lay cannot start before its marker is approved.
- **One meaning of planned:** Planned, Spread, Cut and Issued count the main fabric; **Every fabric** shows garments with rib, lining and other fabrics in a lay too, and alerts name each fabric and colour without a lay.
- **The plot title block is in the files** (PLT, PDF, DXF, SVG), inside the fabric width, and files are named after the marker.
- **The Cutting floor uses the one roll store** and offers only rolls of the lay's colour, fabric and width; its order import makes job orders.
- **Small shop:** asks the length of the cutting table and never plans a longer marker.
- The Style-flow marker survives a reload; sample markers carry the plain piece labels; ticket, CSV and sticker printouts are plainer and smaller.

## Honest limits

- **No real-photo acceptance yet.** The digitizing numbers come from rendered photos. Real phone photos of measured paper patterns, with an agreed factory tolerance, are still needed. A tape check proves two distances, not the whole outline.
- **No physical fit or hardware acceptance.** Sewn samples across sizes, named plotters, label printers and cutters still need trials with pattern makers and operators.
- **English only.** Screens, printouts and the manual are in English. Operators who read little English may need help with the first jobs.
- **Nesting numbers are from one shared server,** 60 seconds and two seeds. Recorded Lectra results use other hardware and time limits; this is not a commercial-parity claim. Very large jobs are still slow in the browser.
- **History import and DXF interchange** were tested with BETA-made files only. Old backups from a real factory and DXF files from other CAD systems have not been tried yet.
- **Shop mode limits:** calculator garments are standard blocks, not the shop's own pattern. A long marker printed at full size needs many A4 pages; the chalk guide is usually the better choice. Offline use needs https or localhost.

## Tests behind this release

Run on the final 1.0.0 integration build (11 November 2026), on one laptop with other work running:

| Check | Result |
|---|---|
| Rust, marker and pattern workspaces | all passed; the counts are in [the release notes' test table](RELEASE-1.0.0.md#tests) (one set of counts, from a fresh public tree) |
| Clippy (`-D warnings`) and `cargo fmt --check`, marker and pattern | clean |
| TypeScript typecheck | clean |
| Vitest (web, WASM, Shop, stock, revisions) | all passed; the count is in [the release notes' test table](RELEASE-1.0.0.md#tests) |
| Factory smokes: tour (390 and 1366), Style flow, cutting-room journey, offline | 12/12, 12/12, 14/14, 16/16, 7/7 |
| Audits (1600, 390, 1366), factory flow, interaction evidence | no errors, 16/16, 15/15 |
| Small shop walks (360 and 390 wide) and Shop offline | 2 x 37/37, 6/6 |
| Stock journey (returns, best fit, overcut, colour plans, two tabs) | 32/32 |
| Revisions walkthrough (stale markers, history import, DXF check) | 16/16 |
| Digitizing smoke with the real photo engine (390 and 1366) | 24/24 and 24/24 |
| Integration probe (Plan all colours, Stock commands, English labels, no language switch) | 20/20 |
| Review checks: welcome never covers the tour (1600 and 390), order grid at 80 and 50 ms per key, server refuses cross-site requests | all PASS |

Every check made no external network request.

English only made the browser app smaller: JavaScript fell from 519.5 KB to 387.7 KB compressed (-25%), the factory chunk from 405.8 KB to 321.8 KB, and the files Shop mode keeps offline (JavaScript and CSS) from 115.7 KB to 65.5 KB.

## Cutting counts and recovery checks

In Orders, Lays, right-click the lay. Admin can choose **Correct actual plies…** to correct its count, or **Correct cut lay…** to return a mistaken cut record to spread. Enter who and why. Issued bundles, damage and recuts must be resolved first. Measured cloth use stays recorded. Print new tickets and stickers after changing actual plies.

If confirmed journal changes are missing or damaged, the server and `jobdb check` refuse to start. Keep the job file and its sidecars together. Restore a checked backup with `jobdb restore`, or use `jobdb repair` only after reviewing its stated loss. After a restore or repair, open pages show a notice and must reload before more work.

Once a lay starts, its marker ratio and production geometry are locked. Stock, spreading and costing use the same repeat-aware pass length, including both end allowances. Small shop buying lengths round upward to the next centimetre.

**Offline updates:** a page opened on the first visit can offer Reload now for a later update. Switching modes within one version does not show an update notice.

**Native search recovery:** if the optimizer stops unexpectedly, BETA keeps only an independently checked complete marker. If none passed the check, it returns a clear error. An invalid search request is still refused; a partial marker is never released.
