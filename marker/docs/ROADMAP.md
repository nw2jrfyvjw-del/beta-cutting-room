# Improvement roadmap after 1.0

Source review: 2026-11-02 (0.9), updated for 1.0. These are priorities, not delivery promises. This review uses the current source and existing acceptance evidence; it does not add factory, printer or cutter acceptance results.

## Status at 1.0 (2026-11-07)

1.0 finished the **software part** of items 1 to 6. What remains for each needs real factory inputs, people or hardware, not more code first. Summary of 1.0: [WHATS-NEW-1.0.md](WHATS-NEW-1.0.md).

| Item | Status | What remains |
|---|---|---|
| 1. Paper-pattern digitizing | **Done in software** | Real phone photos of measured paper patterns, an agreed factory tolerance, sewn fit |
| 2. Returned fabric and remnants | **Done** | Trial on a real cutting floor with store staff |
| 3. Multi-colour plans and overcut | **Done** | Trial with real multi-colour orders |
| 4. Reviewed historical import | **Done in software** | Real old backups from a factory (kept private) |
| 5. Consistent dense nesting | **Done for worker allocation** | Production/Overnight allowances, more seeds and hosts, refinement around gaps/locks/defects, slow browser search on very large jobs |
| 6. Pattern revisions and interchange | **Done in software** | Physical sample checks with pattern makers; DXF/RUL files from other CAD systems |
| 7. Hardware and installation | Open | Unchanged in 1.0 |
| 8. Operator readiness | Open; Small shop mode added; English only | Operator trials on target phones and PCs, with a check that the English words are clear on the floor |

## 1. Reliable paper-pattern digitizing — done in software (1.0)

**Current:** reference-based photo scanning, operator review, grain and cut counts, tape checks and reusable pattern sets exist. Real-camera accuracy and sewn fit remain unverified. One passing distance cannot prove both axes, curves or notches are correct.

**Improve:** expose reference-corner correction where supported by the Rust reader; add outline-point/curve repair, explicit notch/drill marking and two independent measurement checks. Preserve a clear link to the source capture and distinguish detected, corrected and approved geometry. Validate camera orientation, lighting, shadows, curl and repeated captures with measured paper patterns. Never infer stretch or fit from GSM.

**Acceptance:** record errors at multiple landmarks in both directions against an agreed factory tolerance, and demonstrate correction and save/reopen without losing grain, marks, scale or size. Use permission-cleared fixtures and keep private originals out of public evidence.

**1.0 status (software side done; real photos still open):** A4/A3/Letter/BETA calibration sheet references with refined corners, operator corner correction, lens correction from the sheet edges and plain tilt/curl/blur/shadow/shape verdicts; Rust outline repair (move, add, delete, smooth, straighten, snap to photo edge) and explicit notch, drill, grain and fold marking; a two-axis tape gate (length and width per photo within the agreed tolerance, errors shown in mm) that Rust enforces before a marker; provenance (photo fingerprint and scale, detected/corrected/approved geometry) kept through save and reopen. Synthetic evidence: `pattern/crates/beta-pattern-digitize/ACCURACY.md` (1.0 section). Acceptance on real factory photos and measured paper patterns is still required.

## 2. Returned fabric and remnant stock — done (1.0)

**Current (1.0):** implemented. The Stock screen (`#/stock`) issues a roll to the table and receives its measured end as a new remnant in one Rust transaction: parent closed, flaws moved to remnant coordinates, movement and audit recorded. An end without a shade-card and inspection check stays on hold. Best-fit stock (smallest piece that holds the lay), labels with QR, filters and movements are in place. Rules and evidence: [JOB-DATABASE.md](JOB-DATABASE.md#stock-remnants-and-colour-plans-10).

**Before 1.0:** the Floor engine prevented reuse of reserved rolls and asked operators to receive verified returns under new remnant IDs by hand.

**Improve:** add a guided return-to-stock operation with parent roll, measured remaining length, shade, inspection state and correctly transferred defect coordinates. Rust should commit the return and stock movement atomically and keep an audit history.

**Acceptance:** issue fabric, return a measured usable end, allocate it to a second lay, reopen the project and prove the same cloth cannot be allocated twice. A returned length must never inherit an unverified inspection or shade identity.

## 3. Multi-colour plans and authorized overcut — done (1.0)

**Current (1.0):** implemented. `plan_colours` plans all colours of an order in one transaction, each with its own checked plan, lays and best-fit stock of that colour. Overcut needs a recorded approval per colour and size (who, how much, why; at most 25% of the cell); plans refuse anything above it with a plain message. `reconcile` reports ordered, approved, planned, spread, cut and issued per colour and size.

**Before 1.0:** the canonical production bridge refused all overcut and took one colour per saved plan.

**Integration (1.0):** the Cut plan screen offers "Plan all colours" on an order with several colours instead of stopping with the one-colour error. Stock writes pass the pattern checks of item 6: a colour plan cannot reuse a stale marker, and issuing cloth cannot start a lay of a stale marker.

**Improve:** a multi-colour order workflow that produces separate shade/colour-safe lays, plus explicit overcut authorization by colour and size. Preserve all existing marker, quantity, stock and kit checks in Rust.

**Acceptance:** plan several colours against separate stock, record bounded approved overcut, reject excess quantities and reconcile ordered/planned/cut/issued counts across repeated and concurrent actions.

## 4. Reviewed import of historical production — done in software (1.0)

**Current:** old Floor records are preserved and readable. Unmatched history is not guessed into canonical garment totals.

**Improve:** a migration preview that maps old purchase orders, styles, fabric groups and lays to canonical records. Show ambiguous or incomplete garment-kit identities for review, preserve original records and support an idempotent commit with recovery on failure.

**Acceptance:** import the same backup twice without doubling production; reject ambiguous mappings; preserve existing state when validation or the final write fails. Summing all physical part quantities as garments is never an acceptable shortcut.

**Status in 1.0:** done in software. Revisions and imports > History import previews old floor and job-database backups, lists unclear mappings and incomplete or unclear kits, and commits in one transaction. Tests cover a second import of the same file and of a re-saved file, ambiguous style/PO refusal, and rollback on final-validation and final-write failure. See [JOB-DATABASE.md](JOB-DATABASE.md). Still open: trial with real old backups from a factory (kept private).

## 5. More consistent nesting on dense and constrained jobs — worker allocation done (1.0)

**Current:** browser/native portfolios, presets, live checked results and Stop retention are implemented. The completed benchmark shows that increasing worker count can regress some dense jobs. The recorded vendor references are not a controlled same-machine comparison.

**1.0:** the regression came from repeated full checks of every small improvement and from searches crowding each other. Checks now use at most 5% of search time, and dense jobs (151+ pieces) stop the weaker helper searches at 20% and 40% of the time. On 28 frozen cases x 2 seeds at 60 s, eight cores gained 0.70 points over one core with no case losses (0.9 eight cores: -0.29, 9 case losses). Open: Production/Overnight allowances, more seeds and hosts, refinement around gaps/locks/defects, and the slow browser search on very large jobs. See [the study](../bench/results/2026-11-06-nest10-workers.md).

**Improve:** benchmark worker allocation, search diversity and refinement around gaps/locks/defects under fixed wall-time and resource caps. Keep the better valid incumbent. Select defaults from broad evidence rather than one attractive example.

**Acceptance:** freeze the cases before experimentation; include multiple seeds, dense garments, folds, defects and locks; report regressions, useful yield, time to first valid marker, CPU/memory and actual wall time. All saved layouts must pass independent validation.

## 6. Approved pattern revisions and trustworthy interchange — done in software (1.0)

**Current:** pattern/style libraries, grading and marker approval exist. A reusable approved grading-rule workflow and physical fit acceptance are not established by the present acceptance report. Import/export support does not prove full vendor compatibility.

**Improve:** link approved measurements, grading rules and sewn-sample notes to pattern revisions; mark dependent markers and plans stale after a relevant change. Expand DXF/RUL regression fixtures with explicit treatment of unsupported geometry, units, grain, notches and seam allowances.

**Acceptance:** a changed pattern cannot silently reuse a prior approval. Round-trip legally shareable fixtures and compare actual geometry and marks, not only whether a file opens. Verify physical samples across selected sizes with pattern makers.

**Status in 1.0:** software part done. Approved revisions snapshot pattern, measurements, grading rules and sewn-sample notes; a pattern change marks dependent markers and plans stale and Rust refuses to reuse their approval. Revisions and imports shows history and a compare in mm. DXF/RUL round-trip fixtures (CC BY 4.0) compare geometry and marks within 0.001 mm and list unsupported content; see [INTERCHANGE-1.0.md](INTERCHANGE-1.0.md). Still open: physical sample checks with pattern makers, and files from other CAD systems (no shareable ones yet).

## 7. Hardware and installation acceptance

**Current:** plotter profiles, calibration controls, machine-path output, PDFs and label tickets exist. Factory machine and clean-PC acceptance remain separate requirements.

**Improve:** complete named plotter/label-printer profiles with physical scale checks; verify line types, notches, drill marks and paper feeds. Test clean Windows installation, WebView/runtime availability, upgrade and backup recovery. Validate cutter adapters through approved dry runs.

**Acceptance:** measure printed calibration geometry and cut samples on the named hardware, retaining operator sign-off and tested settings. Passing software tests alone does not establish machine suitability.

## 8. Operator readiness and deployment resilience

**Current:** roles, audit, stale-write checks, journalling and offline operation exist. The app is in English only. Independent deployment/security and real operator acceptance remain open.

**Improve:** a wording review of the complete production journey with operators, task-based onboarding and actionable messages. Test server role boundaries, concurrent operators, interrupted writes, backup recovery and large, complex real-world inputs on target factory PCs.

**Acceptance:** operators complete a full order without developer help; unauthorized actions fail; a restore drill returns a complete consistent project. Measure responsiveness on actual target devices and retain unresolved failures.

## Recommended next implementation round

1.0 did the software part of items 1 to 6 (see the status table). The next steps need the field more than the editor:

1. **Real-world acceptance:** real phone photos of measured paper patterns (item 1), old factory backups (item 4), sewn samples across sizes and DXF/RUL files from other CAD systems (item 6), all kept private where needed.
2. **People:** task-based trials with a tailor, a small workshop and a cutting room (item 8).
3. **Hardware and installation** (item 7): named plotters, label printers and cutters; clean-PC install and restore drills.
4. **Nesting** (item 5): Production/Overnight allowances, more seeds and hosts, refinement around gaps, locks and defects, and faster browser search on very large jobs.
5. **Job database size:** a command that moves finished orders (with their markers, lays and bundles) into an archive file and back, and smaller saved markers. Today a job database holds about 20 orders of 1,300 garments with 14 markers each within the 50 MB limit; see [JOB-DATABASE.md](JOB-DATABASE.md#how-big-a-job-database-can-grow-10).

## Already implemented: do not reopen old findings as missing features

- Linked production write-back and garment-kit progress, including duplicate ticket protection.
- Immediate marker autosave and pending-write recovery.
- Bulk job-database overview and atomic order-quantity edits.
- Native and browser multi-core search, quality presets and Stop retention.
- Marker library, versioning/approval, batch screen and plot controls.
- Completed native benchmark evidence and the combined software gates.
- 1.0: Small shop mode, digitizing with the two-axis tape gate, stock and remnants, multi-colour plans with approved overcut, pattern revisions with stale markers, reviewed history import, DXF/RUL round-trip checks, worker allocation defaults.

Use [PLATFORM-0.9.md](PLATFORM-0.9.md) and the current source when deciding what remains.
