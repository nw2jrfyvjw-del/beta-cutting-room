import { icon } from './icons';
import { currentOrderId } from './library/context';
import { headCell, pliesAndPasses, PASS_TIP } from './plies';
import { downloadFile, isDesktop } from './transport';
import { installPatternEditor } from './pattern-editor';
import { loadPatternCore, type Bundle, type CostResponse, type CutPlan, type CuttingReport, type Damage, type DigitizeResponse, type InspectResponse, type Job, type MarkerResult, type PatternCore, type PatternDocument, type PatternGrade, type PatternImportResponse, type PhysicalLay, type PlyRun, type RollRegister, type SpreadingPlan } from '@beta/marker-wasm';
import starter from '../../../packages/marker-wasm/test/fixtures/pattern.doc.json';
import type { Editor } from './features';
import { emptyResult } from './state';
import { acceptedJob, csvRows, inspectionRequest, readPattern, readRollCsv, rollColumns, spreadBundleFields } from './cutting-room-data';
import { carryWarnings, seamlyWarnings, warningsHtml } from './import-warnings';
import { find, findAll, whenIdle } from './screens';
import { onUnit, shortLength } from './units-pref';
import { jobDb } from './library/jobdb';
import { holdRoll, readRollRegister, receiptText, receiveRolls, rollTarget, type Roll, type RollRow } from './rolls-store';
import { DECISIONS, decisionText, nextDefectId, SaveQueue, type DefectAction, type Flaw } from './rolls-defects';
import { dateText } from './dates';
const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const $ = <T extends Element = HTMLElement>(s: string): T => find<T>(s)!;
const text = (id: string): string => $<HTMLInputElement>(`#${id}`).value;
function num(id: string): number { const i = $<HTMLInputElement>(`#${id}`); if (!i.value.trim() || !i.checkValidity() || !Number.isFinite(Number(i.value)))
    throw new Error(`Check ${i.labels?.[0]?.textContent ?? id}.`); return Number(i.value); }
const field = (id: string, label: string, value: string | number, type = 'text', extra = ''): string => `<label>${label}<input id="${id}" type="${type}" value="${esc(value)}" ${extra}></label>`;
const number = (id: string, label: string, value: number, min = 0, step = 'any'): string => field(id, label, value, 'number', `min="${min}" step="${step}" required`);
const table = (caption: string, heads: string[], rows: string[][]): string => `<div class="table-scroll"><table><caption>${esc(caption)}</caption><thead><tr>${heads.map(h => headCell(h, esc)).join('')}</tr></thead><tbody>${rows.map(r => `<tr>${r.map((v, i) => `<${i ? 'td' : 'th scope="row"'}>${v}</${i ? 'td' : 'th'}>`).join('')}</tr>`).join('')}</tbody></table></div>`;
/** A spread lay's shade identity is stored as [lot, dye lot, shade]; show it as "LOT1 / DYE1 / A". */
function shadeText(value: string): string { if (!value.startsWith('[')) return value; try { const parts = JSON.parse(value) as unknown[]; return Array.isArray(parts) ? parts.join(' / ') : value; } catch { return value; } }
function download(value: Blob | string, name: string, mime = 'application/json'): void { void downloadFile(value instanceof Blob ? value : new Blob([value], { type: mime }), name).catch(error => { $('#pattern-status').textContent = String(error); }); }

interface Planning {
    plan: CutPlan | undefined;
    job: Job | undefined;
    endAllowance: number;
}
interface Saved {
    document: PatternDocument;
    register: RollRegister;
    bundles: Bundle[];
    ledger: Damage[];
    bundleSource?: {
        job: Job;
        result: MarkerResult;
        lay: PhysicalLay;
    };
}
/** Offline cutting-room panels. All garment calculations call Rust. */
export function installCuttingRoom(editor: Editor, screen: (index: number) => void, planning: () => Planning) {
    // C11-13: `register` mirrors the job database (one roll store) for the chosen order. `legacy` is an old browser-only
    // register that waits to move into the job database once. With no order chosen, rolls go to `scratch`, a list for
    // this session only (never saved), so a DXF-to-cut job without orders still works; they move into an order later.
    let doc = readPattern(JSON.stringify(starter)), register: RollRegister = { rolls: [] }, legacy: RollRegister = { rolls: [] }, scratch: RollRegister = { rolls: [] }, rollRows: RollRow[] = [], bundles: Bundle[] = [], ledger: Damage[] = [];
    let patternUI: ReturnType<typeof installPatternEditor> | undefined;
    let patternSaved = true, patternReady = false;
    let projectGeneration = 0;
    let core: PatternCore | undefined, scan: DigitizeResponse | undefined, inspection: InspectResponse | undefined, spread: SpreadingPlan | undefined;
    let spreadSources: ReturnType<typeof spreadSource> = [];
    let importedSpread: {job:Job;result:MarkerResult;lay:PhysicalLay} | undefined;
    let bundleSource: Saved['bundleSource'], spreadKey = '', inspectionKey = '', working = false;
    let movePreview = '';
    try {
        const raw = localStorage.getItem('beta-cutting-room-v1');
        if (raw) {
            const s = JSON.parse(raw) as Saved;
            doc = readPattern(JSON.stringify(s.document));
            if (Array.isArray(s.register?.rolls))
                legacy = s.register;
            if (Array.isArray(s.bundles))
                bundles = s.bundles;
            if (Array.isArray(s.ledger))
                ledger = s.ledger;
            bundleSource = s.bundleSource;
        }
    }
    catch {
        editor.message('Saved draft could not be read. Open your project file (File menu) to restore it.', true);
    }
    function persist(): boolean { try {
        localStorage.setItem('beta-cutting-room-v1', JSON.stringify({ document: doc, register: legacy, bundles, ledger, bundleSource } satisfies Saved));
        return true;
    }
    catch {
        if (!isDesktop()) editor.message('Browser storage is full or blocked. Save a project file (File menu) to keep your work.', true);
        return false;
    } }
    async function json<T>(path: string, body: unknown): Promise<T> { return await (await editor.api(path, JSON.stringify(body))).json() as T; }
    async function task(status: string, action: () => Promise<void>): Promise<void> { if (working || editor.busy()) {
        // fix13a (C13-09): never drop a click without a word.
        const p = find<HTMLElement>(status); if (p) { p.textContent = 'Please wait: the last action is still saving. Try again in a moment.'; p.classList.add('error-text'); }
        return;
    } working = true; const p = $(status); p.textContent = 'Working locally...'; p.classList.remove('error-text'); p.setAttribute('aria-busy', 'true'); findAll<HTMLButtonElement>('.floor-screen button[data-action]').forEach(b => b.disabled = true); try {
        await action();
    }
    catch (e) {
        p.textContent = e instanceof Error ? e.message : String(e);
        p.classList.add('error-text');
    }
    finally {
        working = false;
        p.removeAttribute('aria-busy');
        findAll<HTMLButtonElement>('.floor-screen button[data-action]').forEach(b => b.disabled = false);
    } }
    const panel = (id: number, title: string, description: string, body: string) => `<section id="screen-${id}" class="screen floor-screen" hidden aria-labelledby="floor-title-${id}"><div class="floor-heading"><div><span class="eyebrow">BETA CUTTING ROOM</span><h1 id="floor-title-${id}" tabindex="-1">${title}</h1><p>${description}</p></div><span class="tag">Offline &middot; on this computer</span></div>${body}</section>`;
    $('.workspace').insertAdjacentHTML('afterend', panel(4, 'Pattern import', 'Import a Seamly2D or BETA pattern, check measurements and grading, then send the pieces to the marker. To draft a pattern, use Make a style.', `
    <div class="floor-actions"><label>Open pattern (BETA or Seamly2D file)<input id="pattern-file" type="file" accept=".json,.betapattern,.sm2d,.val"></label><label>Seamly measurements (optional)<input id="pattern-measurements-file" type="file" accept=".smis,.vit,.smms,.vst"></label><button data-action id="pattern-starter">Open the teaching bodice</button><button data-action id="pattern-save">Save pattern file</button></div><p id="pattern-status" role="status" aria-live="polite">Loading pattern engine | </p>
    <section id="pattern-warnings" class="notice warn" aria-labelledby="pattern-warnings-heading" hidden></section>
    <div id="pattern-workbench"></div>`) +
        panel(5, 'Digitize', 'Recover paper patterns from a PNG or JPEG on the BETA A3 target.', `<div class="floor-grid"><section class="floor-card"><h2>1. Print and check</h2><p>Print A3 landscape at 100%. Disable fit to page. Ten checker cells must measure 50 mm in both directions, within 0.2 mm.</p><button data-action id="digitize-target">Print target PDF</button><h2>2. Photograph</h2><p>Use dark matte backing. Leave the outer 36 mm clear and at least four codes visible. Separate pieces by 3 mm. Draw grain lines and notch ticks.</p><label>PNG/JPEG photo, up to 30 MB<input id="digitize-photo" type="file" accept="image/png,image/jpeg"></label><p id="digitize-status" role="status" aria-live="polite">Choose a photo. Processing stays on this computer.</p><div id="digitize-warnings"></div></section><section class="floor-card"><h2>3. Review and accept</h2><img id="digitize-overlay" class="scan-overlay" alt="Scan overlay: green outlines, blue grain, orange notches and red drill candidates" hidden><p class="hint">Check scale, outlines, grain and marks. Size, material and pairs are not inferred.</p><div id="digitize-pieces"></div>${field('digitize-size', 'Size for accepted pieces', 'M')}<label class="check"><input id="digitize-confirm" type="checkbox">I checked the overlay and scale.</label><div class="floor-actions"><button data-action id="digitize-pattern">Accept to Pattern</button><button data-action id="digitize-marker" class="primary">Accept to Marker</button></div></section></div>`) +
        panel(6, 'Rolls', 'Inspect cloth, keep shade and shrinkage groups separate, and allocate rolls.', `<section id="roll-move" class="notice roll-move" aria-labelledby="roll-move-title" hidden></section><div class="floor-actions"><label>Import roll list (CSV or BETA roll file)<input id="roll-file" type="file" accept=".csv,.json"></label><button data-action id="roll-template">Download CSV template</button><button data-action id="roll-save">Save roll list</button></div><details class="floor-card" open><summary>Add or update a roll</summary><form id="roll-form"><div class="fields">${field('roll-id', 'Roll id', '', 'text', 'required placeholder="RF-101"')}${field('roll-lot', 'Lot', '', 'text', 'placeholder="L-2401"')}${field('roll-dye', 'Dye lot', '', 'text', 'placeholder="D-17"')}${field('roll-shade', 'Shade group', '', 'text', 'placeholder="A"')}${field('roll-ticket', 'Ticket length (m)', '', 'number', 'min=".001" step="any" required')}${field('roll-length', 'Measured length (m)', '', 'number', 'min=".001" step="any" required')}${field('roll-width', 'Usable width (mm)', '', 'number', 'min="1" step="any" required')}${number('roll-shrink-length', 'Length shrinkage (%)', 0, -99)}${number('roll-shrink-width', 'Width shrinkage (%)', 0, -99)}</div><p class="hint roll-kg-hint">Lengths are in metres. A knit roll labelled in kilograms: metres = kg ÷ (GSM ÷ 1000 × laid-flat width in metres × layers), with 2 layers for tube or folded fabric. Example: 25 kg of 160 GSM tube, 56 cm laid flat: 25 ÷ (0.160 × 0.56 × 2) = 139.5 m.</p><button data-action type="submit">Save roll</button></form></details><div id="roll-table"></div><div class="floor-grid"><section class="floor-card"><h2>Four-point inspection</h2><p class="hint">Enter each scored observation. BETA caps points per yard and uses the buyer policy.</p><form id="defect-form"><div class="fields"><label>Roll<select id="defect-roll"></select></label>${field('defect-id', 'Observation id', '', 'text', 'placeholder="D1"')}${field('defect-along', 'Along roll (m)', '', 'number', 'min="0" step="any" required placeholder="12.5"')}${field('defect-across', 'Across width (mm)', '', 'number', 'min="0" step="any" required placeholder="300"')}${field('defect-length', 'Defect length (mm)', '', 'number', 'min="0.01" step="any" required placeholder="40"')}${field('defect-width', 'Defect width (mm)', '', 'number', 'min="0.01" step="any" required placeholder="10"')}<label>Penalty points<select id="defect-points"><option>1</option><option>2</option><option>3</option><option>4</option></select></label>${field('defect-type', 'Defect type', '', 'text', 'placeholder="Hole, slub, stain…"')}<label>At spreading<select id="defect-action">${DECISIONS.map(d => `<option value="${d.value}">${d.label}</option>`).join('')}</select></label></div><button type="submit">Add observation</button><p class="hint">Each observation is saved in turn; you can type the next one at once.</p></form><div id="defect-table"></div><form id="decision-form" class="decision-form"><h3>Decide on a flaw</h3><p class="hint">The cutting floor skips a flaw that is cut out (the cloth it loses is planned) and spreads over a flaw that is accepted. Record who decided and why.</p><div class="fields"><label>Observation<select id="decision-defect"></select></label><label>Decision<select id="decision-action">${DECISIONS.map(d => `<option value="${d.value}">${d.label}</option>`).join('')}</select></label>${field('decision-by', 'Decided by', '', 'text', 'required maxlength="80" placeholder="Name"')}${field('decision-note', 'Reason', '', 'text', 'maxlength="300" placeholder="Buyer accepts 1-point slubs"')}</div><button type="submit">Save decision</button></form><div class="fields">${number('inspection-limit', 'Buyer limit', 40)}<label>Score unit<select id="inspection-unit"><option value="per100_square_yards">Per 100 square yards</option><option value="per100_square_metres">Per 100 square metres</option></select></label>${number('shrink-band', 'Shrinkage band step (%)', 2, .01)}</div><button data-action id="inspect-rolls" class="primary">Inspect and group rolls</button><p id="roll-status" role="status" aria-live="polite"></p><div id="inspection-result"></div></section><section class="floor-card"><h2>Spreading plan</h2><p id="spread-source">Make a cut plan, or use the current valid marker.</p><div class="fields"><label>Source<select id="spread-source-select"><option value="plan">Current cut plan</option><option value="marker">Current editor marker</option></select></label>${field('spread-plies', 'Passes for current marker', '', 'number', 'min="1" step="1" required placeholder="20"')}<label>Compatible stock group<select id="spread-group"><option value="">Inspect rolls first</option></select></label></div><label class="check"><input type="checkbox" id="failed-stock">Include failed rolls after buyer approval</label><p class="hint">Whole passes only. ${PASS_TIP} Splicing needs reviewed safe zones. Allocation does not repair defects.</p><button data-action id="spread-rolls" class="primary">Allocate rolls</button><p id="spread-status" role="status" aria-live="polite"></p><div id="spread-result"></div></section></div>`) +
        panel(7, 'Bundles', 'Number cut parts, print tickets, record damage and reconcile fabric use.', `<section class="floor-card"><h2>Prepare a lay</h2><div class="fields"><label>Lay to bundle<select id="bundle-source"><option value="marker">Current editor marker (enter the lay by hand)</option></select></label>${field('bundle-lay', 'Lay id', 'LAY-01')}${field('bundle-order', 'Order id', 'ORDER-01')}${field('bundle-colour', 'Colour', 'Blue')}${number('bundle-plies', 'Passes', 20, 1, '1')}${number('bundle-size', 'Pieces per bundle', 20, 1, '1')}${number('bundle-first', 'First floor bundle number', 1, 1, '1')}</div><label>Shade runs, one per line: first pass, last pass, shade (for example 1,20,A)<textarea id="bundle-runs" rows="3">1,20,A</textarea></label><p class="hint bundle-locked-note" id="bundle-locked-note" hidden>Lay, order, colour, passes and shade runs come from the spreading record. To type them by hand, choose the editor marker above.</p><p class="hint">Verify runs against actual spreading. Folded markers expand into physical parts. The marker must pass checks and have garment identities.</p><button data-action id="make-bundles" class="primary">Make bundles</button><p id="bundle-status" role="status" aria-live="polite"></p></section><div class="floor-actions"><label>Paper<select id="ticket-paper"><option value="a4">A4: ten 100 x 50 mm labels</option><option value="letter">US Letter: ten 100 x 50 mm labels</option><option value="label100x50">Label printer: 100 x 50 mm</option></select></label><button data-action id="bundle-tickets">Print tickets PDF</button><button data-action id="bundle-stickers">Print stickers PDF</button><button data-action id="bundle-save">Save bundles file</button></div><p class="hint">Print at 100%. QR codes carry offline sewing WIP identities: order, lay, bundle. Marker garment ids and floor bundle numbers differ.</p><div id="bundle-table"></div><div class="floor-grid"><section class="floor-card"><h2>Re-cut entry</h2><form id="recut-form"><label>Physical piece<select id="recut-piece"></select></label>${field('recut-reason', 'Reason', 'Knife damage')}<button data-action type="submit">Record damaged piece</button></form><div id="recut-ledger"></div></section><section class="floor-card"><h2>Cost estimate</h2><p class="hint">Uses the editor job. The early geometry estimate excludes end allowances and roll losses.</p><div class="fields">${number('cost-garments', 'Garments in current marker', 2, 1, '1')}${number('cost-price', 'Fabric price (INR per metre)', 150)}</div><button data-action id="cost-estimate">Estimate fabric per garment</button><div id="cost-result"></div></section></div><section class="floor-card"><h2>Cutting report</h2><p class="hint">Uses the saved bundle lay. Include replacements consistently in the count and area.</p><form id="report-form"><div class="fields">${number('report-issued', 'Fabric issued (mm)', 0)}${number('report-end', 'End bits returned (mm)', 0)}${number('report-pieces', 'Actual physical pieces cut', 0, 0, '1')}${number('report-area', 'Actual outline area cut (mm²)', 0)}${number('report-allowance', 'Head + tail allowance per pass (mm)', 0)}</div><button data-action type="submit">Reconcile cutting report</button></form><div id="report-result"></div></section>`));
    async function evaluate(next: PatternDocument): Promise<PatternGrade> { return core ? core.grade(next) : json<PatternGrade>('pattern/grade', { document: next }); }
    async function acceptPattern(next: PatternDocument): Promise<void> { const generation = projectGeneration; await evaluate(next); if (generation !== projectGeneration) return; patternReady = true; doc = next; patternSaved = persist(); renderPattern(); $('#pattern-status').textContent = `${doc.sizes.length} size${doc.sizes.length === 1 ? '' : 's'} checked ${core || isDesktop() ? 'on this computer' : 'by the BETA server'}. ${patternSaved ? 'Draft saved on this computer.' : isDesktop() ? 'Waiting for native autosave.' : 'Browser storage is full. Save the pattern file now.'}`; }
    function renderPattern(): void { patternUI?.sync(doc); renderImportWarnings(); }
    /** QA-004: read the warnings from the document every time, so they stay through edits, saves, reloads and exports. */
    function renderImportWarnings(): void {
        const warnings = seamlyWarnings(doc.meta), panel = $('#pattern-warnings');
        panel.hidden = !warnings.length;
        panel.innerHTML = warningsHtml(warnings, 'These notes come from the Seamly2D import. They stay with this pattern through edits, saves and exports, and go with it to the Marker editor. Check each one before cutting.', 'pattern-warnings-heading', esc);
    }
    $('#pattern-file').addEventListener('change', () => void task('#pattern-status', async () => { const file = $<HTMLInputElement>('#pattern-file').files?.[0]; if (!file)
        return; if (file.size > 16 * 1024 * 1024)
        throw new Error('Pattern file exceeds 16 MB.'); let next: PatternDocument, warnings: string[] = []; if (/\.(json|betapattern)$/i.test(file.name))
        next = readPattern(await file.text());
    else {
        const m = $<HTMLInputElement>('#pattern-measurements-file').files?.[0];
        if (m && m.size > 16 * 1024 * 1024)
            throw new Error('Measurement file exceeds 16 MB.');
        const patternXml = await file.text(), measurementXml = m ? await m.text() : undefined;
        const response = core ? core.import_seamly(patternXml, measurementXml, 'M') : await json<PatternImportResponse>('pattern/import', { pattern: patternXml, measurements: measurementXml, size: 'M' });
        next = readPattern(JSON.stringify(response.document));
        warnings = response.warnings;
    } await acceptPattern(next); if (warnings.length)
        $('#pattern-status').textContent += ` Import notes: ${warnings.join(' ')}`; $<HTMLInputElement>('#pattern-file').value = ''; }));
    $('#pattern-starter').onclick = () => void task('#pattern-status', () => acceptPattern(readPattern(JSON.stringify(starter))));
    $('#pattern-save').onclick = () => download(JSON.stringify(doc, null, 2), 'pattern.doc.json');
    async function exportPatternDxf(): Promise<void> {
        if(core) download(core.export_dxf(doc), 'pattern.dxf', 'application/dxf');
        else download(await (await editor.api('pattern/export-dxf',JSON.stringify({document:doc}))).blob(),'pattern.dxf');
        const open = seamlyWarnings(doc.meta).length;
        $('#pattern-status').textContent=`DXF downloaded with all sizes and BETA grade-rule comments.${open ? ` ${open} Seamly2D import warning${open === 1 ? ' is' : 's are'} still open (see the panel).` : ''}`;
    }
    async function sendPattern(ratio: Record<string,number>): Promise<void> {
        const made=core?core.to_job(doc,editor.get().job.fabric,ratio):await json<Job>('pattern/to-job',{document:doc,fabric:editor.get().job.fabric,ratio});
        const job=carryWarnings(made,doc.meta,doc.name);
        editor.open({job,result:emptyResult(job)});screen(0);editor.message('Pattern sent to Editor. Nest the pieces, then make a cut plan.');
    }
    $('#digitize-target').onclick = () => void task('#digitize-status', async () => { download(await (await editor.api('digitize/target', '{}')).blob(), 'beta-a3-target.pdf'); $('#digitize-status').textContent = 'Print A3 landscape at 100%, then check the 50 mm scale.'; });
    $('#digitize-photo').addEventListener('change', () => void task('#digitize-status', async () => { scan = undefined; $<HTMLInputElement>('#digitize-confirm').checked = false; $('#digitize-overlay').hidden = true; $('#digitize-pieces').innerHTML = ''; const file = $<HTMLInputElement>('#digitize-photo').files?.[0]; if (!file)
        return; if (file.size > 30 * 1024 * 1024)
        throw new Error('Choose a photo no larger than 30 MB.'); const next = await (await editor.api('digitize', file)).json() as DigitizeResponse; if (!next.overlay_png.startsWith('data:image/png;base64,'))
        throw new Error('Scan did not return an overlay PNG.'); scan = next; $<HTMLImageElement>('#digitize-overlay').src = scan.overlay_png; $('#digitize-overlay').hidden = false; $('#digitize-warnings').innerHTML = `<ul>${scan.report.warnings.map(w => `<li>${esc(w)}</li>`).join('')}</ul>`; $('#digitize-pieces').innerHTML = scan.pieces.map((p, i) => `<label class="check"><input type="checkbox" data-scan-piece="${i}" checked>${esc(p.name)}  |  ${p.outline.length} outline points  |  ${p.grain ? 'grain found' : 'review missing grain'}</label>`).join(''); $('#digitize-status').textContent = `${scan.pieces.length} pieces; ${scan.report.detected_markers} codes. Review the overlay before accepting.`; }));
    function scanJob(): Job { if (!scan || !$<HTMLInputElement>('#digitize-confirm').checked)
        throw new Error('Review the overlay and check the acceptance box first.'); return acceptedJob(Array.from(findAll<HTMLInputElement>('[data-scan-piece]:checked'), i => scan!.pieces[Number(i.dataset.scanPiece)]!), text('digitize-size'), editor.get().job.fabric); }
    $('#digitize-pattern').onclick = () => void task('#digitize-status', async () => { const job = scanJob(); await acceptPattern(core ? core.from_job(job) : await json<PatternDocument>('pattern/from-job', job)); screen(4); $('#digitize-status').textContent = 'Accepted pieces sent to Pattern.'; });
    $('#digitize-marker').onclick = () => void task('#digitize-status', async () => { const job = scanJob(); editor.open({ job, result: emptyResult(job) }); screen(0); editor.message('Paper pieces sent to Editor. Check grain and quantities before nesting.'); });
    function invalidateRolls(): void { inspection = undefined; inspectionKey = ''; spread = undefined; spreadKey = ''; $('#inspection-result').innerHTML = ''; $('#spread-result').innerHTML = ''; $('#spread-group').innerHTML = '<option value="">Inspect rolls first</option>'; persist(); renderRolls(); }
    function renderRolls(): void {
        // Widths in the unit chosen for the whole app (the form above uses it too); saved files keep millimetres.
        const info = new Map(rollRows.map(r => [r.id, r]));
        const caption = orderChosen() ? `Rolls of ${jobDb.order(currentOrderId() ?? '')!.po} in the job database` : 'Rolls for this session only (no order chosen)';
        $('#roll-table').innerHTML = register.rolls.length ? table(caption, ['Roll', 'Colour', 'Lot / dye lot', 'Shade', 'Ticket / measured (m)', 'Width', 'Shrinkage L / W (%)', ''], register.rolls.map((r, i) => { const row = info.get(r.id); return [`${esc(r.id)}${row?.status === 'reserved' ? ' <span class="tag roll-in-lay">In a lay</span>' : ''}`, esc(row?.colour ?? ''), `${esc(r.lot)} / ${esc(r.dye_lot)}`, esc(r.shade_group), `${r.ticket_length_m} / ${r.measured_length_m}`, `<span data-sort="${r.usable_width_mm}">${esc(shortLength(r.usable_width_mm))}</span>`, `${r.shrinkage.length_pct ?? 0} / ${r.shrinkage.width_pct ?? 0}`, `<span class="row-actions"><button type="button" class="icon-btn small" data-edit-roll="${i}" aria-label="Edit roll ${esc(r.id)}" title="Edit">${icon('edit')}</button>${!row ? `<button type="button" class="icon-btn small" data-hold-roll="${i}" aria-label="Remove roll ${esc(r.id)} from this session’s list" title="Remove">${icon('trash')}</button>` : row.status === 'available' ? `<button type="button" class="icon-btn small" data-hold-roll="${i}" aria-label="Hold roll ${esc(r.id)} back from cutting" title="Hold back from cutting">${icon('trash')}</button>` : ''}</span>`]; }))
            : `<p class="empty-note">${orderChosen() ? 'No rolls of this order in the job database yet. Add a roll above or import a roll list.' : 'No order chosen. Choose an order to see its rolls, or add rolls for this session only.'}</p>`;
        const selected = text('defect-roll');
        $('#defect-roll').innerHTML = register.rolls.map(r => `<option ${selected === r.id ? 'selected' : ''}>${esc(r.id)}</option>`).join('');
        renderDefects();
    }
    function renderDefects(): void { const r = register.rolls.find(r => r.id === text('defect-roll')); $('#defect-table').innerHTML = r ? table(`Observations for ${r.id} (${r.defects.length})`, ['Id', 'Position (m / mm)', 'Points', 'Type', 'At spreading', ''], r.defects.map((d, i) => [esc(d.id), `${d.along_m} / ${d.across_mm}`, String(d.points), esc(d.defect_type), esc(decisionText(d as Flaw, dateText)), `<button data-delete-observation="${i}">Delete</button>`])) : '';
        const chosen = text('decision-defect'); $('#decision-defect').innerHTML = (r?.defects ?? []).map(d => `<option value="${esc(d.id)}" ${d.id === chosen ? 'selected' : ''}>${esc(d.id)} · ${esc(d.defect_type)} at ${d.along_m} m (${d.points} pt)</option>`).join(''); $<HTMLButtonElement>('#decision-form button[type="submit"]').disabled = !r?.defects.length; }
    $('#defect-roll').addEventListener('change', renderDefects);
    $('#roll-form').addEventListener('submit', event => { event.preventDefault(); void task('#roll-status', async () => { const id = text('roll-id').trim(); if (!id)
        throw new Error('Enter a roll id.'); const existing = register.rolls.find(r => r.id === id), roll = { id, lot: text('roll-lot').trim(), dye_lot: text('roll-dye').trim(), shade_group: text('roll-shade').trim(), ticket_length_m: num('roll-ticket'), measured_length_m: num('roll-length'), usable_width_mm: num('roll-width'), shrinkage: { length_pct: num('roll-shrink-length'), width_pct: num('roll-shrink-width') }, defects: existing?.defects ?? [] }; const candidate = { rolls: [...register.rolls.filter(r => r.id !== id), roll] }; await json('roll/inspect', { register: candidate }); const said = await putRolls([roll]); $('#roll-status').textContent = `Roll ${id} saved. ${said} Inspect again before spreading.`; }); });
    $('#roll-table').addEventListener('click', event => { const b = (event.target as Element).closest<HTMLButtonElement>('button'); if (!b || working)
        return; const r = register.rolls[Number(b.dataset.editRoll ?? b.dataset.holdRoll)]; if (!r)
        return; if (b.dataset.holdRoll !== undefined && !orderChosen()) {
        scratch = { rolls: scratch.rolls.filter(x => x.id !== r.id) }; register = scratch; invalidateRolls(); renderMove();
        $('#roll-status').textContent = `Roll ${r.id} removed from this session’s list.`;
        return;
    } if (b.dataset.holdRoll !== undefined) {
        if (b.dataset.armed !== 'true') { b.dataset.armed = 'true'; b.classList.add('danger'); b.title = 'Click again to hold back'; $('#roll-status').textContent = `Hold roll ${r.id} back from cutting? It stays in the job database as quarantined. Click the button again to confirm.`; setTimeout(() => { delete b.dataset.armed; b.classList.remove('danger'); b.title = 'Hold back from cutting'; }, 6000); return; }
        void task('#roll-status', async () => { await holdRoll(r.id); await loadRolls(true); $('#roll-status').textContent = `Roll ${r.id} is held back (quarantined) and no longer goes to the cutting table.`; });
        return;
    } for (const [id, v] of Object.entries({ 'roll-id': r.id, 'roll-lot': r.lot, 'roll-dye': r.dye_lot, 'roll-shade': r.shade_group, 'roll-ticket': r.ticket_length_m, 'roll-length': r.measured_length_m, 'roll-width': r.usable_width_mm, 'roll-shrink-length': r.shrinkage.length_pct ?? 0, 'roll-shrink-width': r.shrinkage.width_pct ?? 0 }))
        $<HTMLInputElement>(`#${id}`).value = String(v); $('#roll-id').focus(); });
    // fix13a (C13-09): each observation is read from the form at once and queued; Rust appends it to the roll, so a
    // quick second entry never overwrites the first. The status line counts what is saved and what is waiting.
    type Observation = { rollId: string; defect: Flaw };
    const observations = new SaveQueue<Observation>(async o => {
        if (orderChosen() && rollRows.some(r => r.id === o.rollId)) {
            const reply = await jobDb.execute({ op: 'roll_add_defect', roll_id: o.rollId, defect: o.defect } as never) as { defect_id?: string; observations?: number } | undefined;
            await loadRolls(true);
            return `Observation ${reply?.defect_id ?? o.defect.id} saved on ${o.rollId} (${reply?.observations ?? '?'} on this roll).`;
        }
        const roll = scratch.rolls.find(r => r.id === o.rollId); if (!roll) throw new Error(`Roll ${o.rollId} is not in this session's list.`);
        const d = { ...o.defect, id: o.defect.id || nextDefectId(roll.defects) };
        if (roll.defects.some(x => x.id === d.id)) throw new Error(`Observation ${d.id} is already on roll ${o.rollId}. Leave the ID empty for the next number.`);
        const next = { rolls: scratch.rolls.map(r => r.id === o.rollId ? { ...r, defects: [...r.defects, d] } : r) };
        await json('roll/inspect', { register: next }); scratch = next; register = scratch; invalidateRolls();
        return `Observation ${d.id} kept on ${o.rollId} for this session (${roll.defects.length + 1} on this roll).`;
    }, s => {
        const p = $('#roll-status'); p.classList.toggle('error-text', !!s.error);
        const left = s.waiting ? ` ${s.waiting} more waiting to save…` : '';
        p.textContent = s.error ? `Observation at ${s.item?.defect.along_m} m on ${s.item?.rollId} not saved: ${s.error}${left}` : s.done ? `${s.done}${left}${s.waiting ? '' : ' Inspect again to update pass/fail.'}` : `Saving ${s.waiting} observation${s.waiting === 1 ? '' : 's'}…`;
    });
    $('#defect-form').addEventListener('submit', event => { event.preventDefault(); try {
        const rollId = text('defect-roll'); if (!rollId || !register.rolls.some(r => r.id === rollId)) throw new Error('Add a roll first.');
        if (!text('defect-type').trim()) throw new Error('Enter the defect type (for example hole, slub or stain).');
        const defect: Flaw = { id: text('defect-id').trim(), along_m: num('defect-along'), across_mm: num('defect-across'), length_mm: num('defect-length'), width_mm: num('defect-width'), points: num('defect-points'), defect_type: text('defect-type').trim(), action: text('defect-action') as DefectAction };
        observations.push({ rollId, defect });
        // Ready for the next one: the position and ID change, the rest usually stays.
        $<HTMLInputElement>('#defect-id').value = ''; $<HTMLInputElement>('#defect-along').value = ''; $<HTMLInputElement>('#defect-along').focus();
    } catch (e) { const p = $('#roll-status'); p.textContent = e instanceof Error ? e.message : String(e); p.classList.add('error-text'); } });
    // fix13a (C13-04): accept a flaw or cut it out at spreading, with who decided and why (Rust records it).
    $('#decision-form').addEventListener('submit', event => { event.preventDefault(); void task('#roll-status', async () => {
        const rollId = text('defect-roll'), defectId = text('decision-defect'), action = text('decision-action') as DefectAction, by = text('decision-by').trim(), note = text('decision-note').trim();
        if (!defectId) throw new Error('Choose an observation first.'); if (!by) throw new Error('Enter who decided.');
        const d = new Date(), date = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
        if (orderChosen() && rollRows.some(r => r.id === rollId)) { await jobDb.execute({ op: 'roll_defect_decision', roll_id: rollId, defect_id: defectId, action, by, date, note } as never); await loadRolls(true); }
        else { scratch = { rolls: scratch.rolls.map(r => r.id === rollId ? { ...r, defects: r.defects.map(x => x.id === defectId ? { ...x, action, decision: { by, date, note } } as Flaw : x) } : r) }; register = scratch; invalidateRolls(); }
        $('#roll-status').textContent = `${defectId} on ${rollId}: ${action === 'ignore' ? 'accepted in the cloth' : 'cut out at spreading'} (decided by ${by}). Prepare the lay again to use it.`;
    }); });
    $('#defect-table').addEventListener('click', event => { const b = (event.target as Element).closest<HTMLButtonElement>('[data-delete-observation]'); if (!b || working)
        return; void task('#roll-status', async () => { const roll = structuredClone(register.rolls.find(r => r.id === text('defect-roll'))); if (!roll) return; roll.defects.splice(Number(b.dataset.deleteObservation), 1); const said = await putRolls([roll]); $('#roll-status').textContent = `Observation deleted. ${said} Inspect again to update pass/fail.`; }); });
    $('#roll-file').addEventListener('change', () => void task('#roll-status', async () => { const file = $<HTMLInputElement>('#roll-file').files?.[0]; if (!file)
        return; if (file.size > 10 * 1024 * 1024)
        throw new Error('Roll register exceeds 10 MB.'); const next = /\.json$/i.test(file.name) ? JSON.parse(await file.text()) as RollRegister : readRollCsv(await file.text()); $<HTMLInputElement>('#roll-file').value = ''; await json('roll/inspect', { register: next }); const said = await putRolls(next.rolls); $('#roll-status').textContent = `${next.rolls.length} roll${next.rolls.length === 1 ? '' : 's'} read from ${file.name}. ${said} Inspect before spreading.`; }));
    $('#roll-template').onclick = () => download(`${rollColumns.join(',')}\nR1,LOT1,DYE1,A,100,100,1500,0,0\n`, 'rolls.csv', 'text/csv');
    $('#roll-save').onclick = () => download(JSON.stringify(register, null, 2), 'roll-register.json');
    const currentInspectionRequest = () => inspectionRequest(register, num('inspection-limit'), text('inspection-unit'), num('shrink-band'));
    for (const id of ['inspection-limit', 'inspection-unit', 'shrink-band']) {
        $(`#${id}`).addEventListener('input', () => { invalidateRolls(); $('#roll-status').textContent = 'Inspection settings changed. Inspect rolls again before spreading.'; });
    }
    $('#inspect-rolls').onclick = () => void task('#roll-status', async () => { if (!register.rolls.length)
        throw new Error('Add or import rolls first.'); const request = currentInspectionRequest(); const key = JSON.stringify(request); const next = await json<InspectResponse>('roll/inspect', request); if (key !== JSON.stringify(currentInspectionRequest())) throw new Error('Inspection settings changed. Inspect rolls again.'); inspection = next; inspectionKey = key; $('#inspection-result').innerHTML = table('Inspection results', ['Roll', 'Raw / capped', 'Per 100 yd2', 'Per 100 m2', 'Result'], inspection.inspection.rolls.map(r => [esc(r.roll_id), `${r.score.raw_points} / ${r.score.scored_points}`, r.score.points_per_100_sq_yd.toFixed(2), r.score.points_per_100_m2.toFixed(2), `<strong class="${r.score.passed ? '' : 'error-text'}">${r.score.passed ? 'PASS' : 'FAIL'}</strong>`])) + table('Shade / shrinkage groups', ['Lot / dye lot / shade', 'Rolls', 'Mean shrinkage L / W (%)', 'Use'], inspection.groups.map((g, i) => [`${esc(g.lot)} / ${esc(g.dye_lot)} / ${esc(g.shade_group)}`, g.roll_ids.map(esc).join(', '), `${g.average_shrinkage.length_pct?.toFixed(2)} / ${g.average_shrinkage.width_pct?.toFixed(2)}`, `<button data-group-to-marker="${i}">Apply shrinkage to marker</button>`])); $('#spread-group').innerHTML = inspection.groups.map((g, i) => `<option value="${i}">${esc(g.lot)} / ${esc(g.dye_lot)} / ${esc(g.shade_group)}  |  ${g.roll_ids.length} rolls</option>`).join(''); $('#roll-status').textContent = 'Inspection ready. Select one compatible group for spreading.'; });
    $('#inspection-result').addEventListener('click', event => { const b = (event.target as Element).closest<HTMLButtonElement>('[data-group-to-marker]'), g = inspection?.groups[Number(b?.dataset.groupToMarker)]; if (!b || !g || working)
        return; const next = structuredClone(editor.get()); next.job.fabric.shrinkage = g.average_shrinkage; next.result = emptyResult(next.job); editor.open(next); screen(0); editor.message('Group shrinkage applied. Nest again and remake the cut plan.'); });
    function spreadSource(): {
        id: string;
        job: Job;
        result: MarkerResult;
        plies: number;
        end_allowance_mm: number;
    }[] { const p = planning(); if (text('spread-source-select') === 'plan')
        return (p.plan?.lays ?? []).flatMap((l, i) => l.result && p.job ? [{ id: `LAY-${String(i + 1).padStart(2, '0')}`, job: { ...structuredClone(p.job), order: { sizes: l.ratio } }, result: l.result, plies: l.passes ?? l.plies, end_allowance_mm: p.endAllowance }] : []); const s = editor.get(); return [{ id: 'LAY-01', job: s.job, result: s.result, plies: num('spread-plies'), end_allowance_mm: 0 }]; }
    $('#spread-rolls').onclick = () => void task('#spread-status', async () => {
        if (!inspection || inspectionKey !== JSON.stringify(currentInspectionRequest()))
            throw new Error('Inspect the current roll register first.');
        const g = inspection.groups[Number(text('spread-group'))];
        if (!g)
            throw new Error('Choose a compatible stock group.');
        const passed = inspection.inspection.rolls.filter(r => r.score.passed || $<HTMLInputElement>('#failed-stock').checked).map(r => r.roll_id), ids = g.roll_ids.filter(id => passed.includes(id));
        if (!ids.length)
            throw new Error('This group has no approved rolls.');
        const source = spreadSource();
        if (!source.length)
            throw new Error('Make a cut plan with saved markers, or choose the current marker.');
        for (const s of source) {
            const sh = s.job.fabric.shrinkage;
            if (Math.abs((sh?.length_pct ?? 0) - (g.average_shrinkage.length_pct ?? 0)) > 1e-6 || Math.abs((sh?.width_pct ?? 0) - (g.average_shrinkage.width_pct ?? 0)) > 1e-6)
                throw new Error('Apply group shrinkage to the marker, then nest and remake the cut plan.');
            if (!(await json<{
                ok: boolean;
            }>('validate', { job: s.job, result: s.result })).ok)
                throw new Error(`${s.id} marker must pass validation.`);
        }
        spread = await json<SpreadingPlan>('roll/spread', { register, markers: source, shade_rule: { mode: 'required', identity: { lot: g.lot, dye_lot: g.dye_lot, shade_group: g.shade_group } }, eligible_roll_ids: ids });
        spreadSources = structuredClone(source);
        spreadKey = JSON.stringify(source);
        renderSpread();
        $('#spread-status').textContent = spread.complete ? 'All passes allocated. Review defects and actual shade runs before cutting.' : 'Stock shortage: partial allocation. Do not spread an incomplete lay.';
    });
    function renderSpread(): void { if (!spread)
        return; $('#spread-result').innerHTML = `<p class="${spread.complete ? '' : 'error-text'}"><strong>${spread.complete ? 'COMPLETE' : 'PARTIAL'}</strong>  |  used ${spread.total_used_m.toFixed(3)} m  |  end bits ${spread.total_end_bits_m.toFixed(3)} m</p>` + table('Rolls for each lay', ['Lay', 'Roll', 'Passes', 'Used (m)', 'End bit (m)', 'Shade'], spread.lays.flatMap(l => l.allocations.map(a => [esc(l.lay.id), esc(a.roll_id), String(a.plies), a.used_m.toFixed(3), a.end_bit_m.toFixed(3), esc(a.shade_group)]))) + `<div class="floor-actions">${spread.lays.map(l => `<button data-spread-bundles="${esc(l.lay.id)}">Send ${esc(l.lay.id)} to Bundles</button>`).join('')}</div>` + table('Remaining stock', ['Roll', 'Opened', 'Remaining (m)'], spread.rolls.map(r => [esc(r.roll_id), r.opened ? 'Yes' : 'No', r.remaining_m.toFixed(3)])) + `<ul>${spread.warnings.map(w => `<li>${esc(w)}</li>`).join('')}</ul>`; }
    $('#spread-result').addEventListener('click', event => {
        const button = (event.target as Element).closest<HTMLButtonElement>('[data-spread-bundles]');
        if (!button) return;
        void task('#spread-status', async () => {
            if (!spread || spreadKey !== JSON.stringify(spreadSource()) || inspectionKey !== JSON.stringify(currentInspectionRequest())) throw new Error('The source changed. Allocate rolls again.');
            const source = spreadSources.find(s => s.id === button.dataset.spreadBundles);
            if (!source) throw new Error('Source marker is unavailable. Allocate rolls again.');
            const lay = await json<PhysicalLay>('cutroom/from-spread', {job:source.job,result:source.result,register,spread,lay_id:source.id,order:text('bundle-order').trim(),colour:text('bundle-colour').trim()});
            importedSpread = {job:source.job,result:source.result,lay};
            screen(7);
            $<HTMLSelectElement>('#bundle-source').value = 'spread'; lockBundleFields();
            applySpreadBundleFields(lay);
            $('#bundle-status').textContent = 'Actual allocated shade identities loaded from the audited spread. Review them before bundling.';
        });
    });
    function markerSource(): {
        job: Job;
        result: MarkerResult;
        plies: number;
    } | undefined { const choice = text('bundle-source'); if (choice === 'spread') return importedSpread ? {...importedSpread,plies:importedSpread.lay.plies.at(-1)!.last} : undefined; if (choice === 'marker')
        return { ...editor.get(), plies: num('bundle-plies') }; const p = planning(), l = p.plan?.lays[Number(choice)]; return l?.result && p.job ? { job: { ...structuredClone(p.job), order: { sizes: l.ratio } }, result: l.result, plies: l.passes ?? l.plies } : undefined; }
    function shadeRuns(): PlyRun[] { return csvRows(text('bundle-runs')).map(row => { if (row.length !== 3)
        throw new Error('Use first,last,shade_group for each shade run.'); return { first: Number(row[0]), last: Number(row[1]), shade_group: row[2]!.trim() }; }); }
    function applySpreadBundleFields(lay: PhysicalLay): void {
        const fields = spreadBundleFields(lay);
        $<HTMLInputElement>('#bundle-lay').value = fields.id;
        $<HTMLInputElement>('#bundle-plies').value = String(fields.plies);
        $<HTMLTextAreaElement>('#bundle-runs').value = fields.runs;
    }
    /** QA9-08: a lay that came from Spreading keeps its audited identity; the fields show it read-only. */
    function lockBundleFields(): void {
        const locked = text('bundle-source') === 'spread' && !!importedSpread;
        for (const id of ['bundle-lay', 'bundle-order', 'bundle-colour', 'bundle-plies', 'bundle-runs']) { const e = find<HTMLInputElement>(`#${id}`); if (e) e.readOnly = locked; }
        const note = find<HTMLElement>('#bundle-locked-note'); if (note) note.hidden = !locked;
    }
    $('#bundle-source').addEventListener('change', lockBundleFields);
    $('#bundle-source').addEventListener('change', () => { const s = markerSource(); if (!s)
        return; if (text('bundle-source') === 'spread' && importedSpread) { applySpreadBundleFields(importedSpread.lay); return; }
        $<HTMLInputElement>('#bundle-plies').value = String(s.plies); const i = text('bundle-source'); if (i !== 'marker')
        $<HTMLInputElement>('#bundle-lay').value = `LAY-${String(Number(i) + 1).padStart(2, '0')}`; });
    $('#make-bundles').onclick = () => void task('#bundle-status', async () => { if(currentOrderId()&&!find<HTMLDetailsElement>('#manual-bundles')?.open){find('#order-bundles')?.scrollIntoView({block:'start'});editor.message('This order’s lays and bundles are listed at the top. A lay gets bundles when it is cut: use its Next step. For a marker without an order, open “Bundles for a marker without an order”.');return;} const s = markerSource(); if (!s)
        throw new Error('Choose a marker with a saved result.'); const runs = shadeRuns(); if (runs.at(-1)?.last !== num('bundle-plies'))
        throw new Error('Shade runs must end at the entered pass count.'); if (text('bundle-source') !== 'marker' && s.plies !== num('bundle-plies'))
        throw new Error('Pass count must match the cut-plan lay.'); if(text('bundle-source') === 'spread' && (text('bundle-lay') !== importedSpread?.lay.id || JSON.stringify(runs) !== JSON.stringify(importedSpread?.lay.plies))) throw new Error('Keep the audited spread identity and shade runs, or choose a manual marker source.'); const lay = text('bundle-source') === 'spread' ? structuredClone(importedSpread!.lay) : await json<PhysicalLay>('cutroom/lay', { job: s.job, result: s.result, id: text('bundle-lay').trim(), order: text('bundle-order').trim(), colour: text('bundle-colour').trim(), plies: runs }); lay.order=text('bundle-order').trim(); lay.colour=text('bundle-colour').trim(); const next = await json<Bundle[]>('cutroom/bundles', { lay, rules: { pieces_per_bundle: num('bundle-size'), first_bundle: num('bundle-first'), sticker_offset: 0 } }); bundles = next; bundleSource = { job: s.job, result: s.result, lay }; persist(); renderBundles(); $('#bundle-status').textContent = `${bundles.length} bundles ready. Review shade, identifiers and print scale.`; });
    for (const [id, route] of [['bundle-tickets', 'tickets'], ['bundle-stickers', 'stickers']])
        $(`#${id}`).onclick = () => void task('#bundle-status', async () => { if (!bundles.length)
            throw new Error('Make bundles first.'); download(await (await editor.api(`cutroom/${route}`, JSON.stringify({ bundles, paper: text('ticket-paper') }))).blob(), `bundle-${route}.pdf`); $('#bundle-status').textContent = `${route} downloaded. Print at 100% scale.`; });
    $('#bundle-save').onclick = () => download(JSON.stringify({ bundles, ledger, source: bundleSource }, null, 2), 'bundles-and-recuts.json');
    function renderBundles(): void { $('#bundle-table').innerHTML = table('Sewing-floor bundles', ['Bundle', 'Lay', 'Size', 'Part', 'Hand', 'Shade', 'Passes', 'Quantity'], bundles.map(b => [String(b.number), esc(b.lay), esc(b.size), esc(b.piece_id), b.stickers[0]?.piece.mirrored ? 'Mirrored' : 'Normal', esc(shadeText(b.shade_group)), b.plies.join(' to '), String(b.stickers.length)])); $('#recut-piece').innerHTML = bundles.flatMap((b, i) => b.stickers.map((s, j) => `<option value="${i}:${j}">Bundle ${b.number}  |  ${esc(b.size)} ${esc(b.piece_id)}  |  ply ${s.piece.ply}  |  garment ${s.piece.garment + 1}  |  slot ${s.piece.slot + 1}${s.piece.mirrored ? ' mirrored' : ''}</option>`)).join(''); renderLedger(); }
    function renderLedger(): void { $('#recut-ledger').innerHTML = table('Replacement ledger', ['Id', 'Order / lay', 'Bundle', 'Part / pass', 'Reason', 'Status'], ledger.map(d => [esc(d.id), `${esc(d.order)} / ${esc(d.lay)}`, String(d.bundle), `${esc(d.piece.piece_id)} / ${d.piece.ply}`, esc(d.reason), esc(d.status)])); }
    $('#recut-form').addEventListener('submit', event => { event.preventDefault(); void task('#bundle-status', async () => { const [bi, si] = text('recut-piece').split(':').map(Number), bundle = bundles[bi!], piece = bundle?.stickers[si!]?.piece; if (!bundle || !piece)
        throw new Error('Choose a bundled physical piece.'); if (ledger.some(d => d.order === bundle.order && d.lay === bundle.lay && d.bundle === bundle.number && JSON.stringify(d.piece) === JSON.stringify(piece)))
        throw new Error('Damage is already recorded for this physical piece.'); ledger.push(await json<Damage>('cutroom/recut', { id: crypto.randomUUID(), bundle, piece, reason: text('recut-reason').trim() })); persist(); renderLedger(); $('#bundle-status').textContent = 'Damage recorded. Save the ledger for replacement tracking.'; }); });
    $('#cost-estimate').onclick = () => void task('#bundle-status', async () => { const c = await json<CostResponse>('cutroom/cost', { job: editor.get().job, garments: num('cost-garments'), price_per_m: num('cost-price') }); $('#cost-result').innerHTML = `<p class="floor-number">${(c.estimate.fabric_per_garment_mm / 1000).toFixed(3)} m / garment</p><p>INR ${c.fabric_cost_per_garment.toFixed(2)} fabric per garment  |  ${(c.estimate.expected_efficiency * 100).toFixed(1)}% estimated efficiency</p><ul>${c.estimate.warnings.map(w => `<li>${esc(w)}</li>`).join('')}</ul>`; $('#bundle-status').textContent = 'Geometry estimate ready. Review limits before quoting.'; });
    $('#report-form').addEventListener('submit', event => { event.preventDefault(); void task('#bundle-status', async () => { if (!bundleSource)
        throw new Error('Make bundles to save the source marker and lay.'); const s = bundleSource, input = { source: { job: s.job, result: s.result, id: s.lay.id, order: s.lay.order, colour: s.lay.colour, plies: s.lay.plies }, end_allowance_per_ply_mm: num('report-allowance'), actual_piece_area_mm2: num('report-area'), actual_pieces: num('report-pieces'), recut_count: ledger.filter(d => d.order === s.lay.order && d.lay === s.lay.id).length, issued_mm: num('report-issued'), end_bits_mm: num('report-end') }; const r = await json<CuttingReport>('cutroom/report-marker', input); $('#report-result').innerHTML = table(`Cutting report  |  ${r.id}`, ['Planned (m)', 'Actual (m)', 'Variance (m)', 'Pieces planned / cut', 'Re-cuts', 'Cut efficiency'], [[(r.planned_mm / 1000).toFixed(3), (r.actual_mm / 1000).toFixed(3), (r.variance_mm / 1000).toFixed(3), `${r.planned_pieces} / ${r.pieces_cut}`, String(r.recut_count), r.cutting_efficiency_pct == null ? 'No fabric issued' : `${r.cutting_efficiency_pct.toFixed(2)}%`]]); $('#bundle-status').textContent = 'Cutting report reconciled.'; }); });
    // fix16c (C16-37): the 0.4 "Day in the cutting room" walkthrough left Help; Help now shows the 1.0 user manual.
    function activate(index: number): void { if (index >= 4 && index <= 7) void loadPattern(); if (index === 4)
        { patternUI?.activate(); } if (index === 6) {
        const p = planning();
        $('#spread-source').textContent = p.plan ? `${p.plan.lays.length} lays in ${p.plan.order_name}. Uses saved marker lengths.` : 'Make a cut plan, or choose the current valid editor marker.';
        try {
            if (spread && spreadKey !== JSON.stringify(spreadSource()))
                $('#spread-status').textContent = 'Marker or cut plan changed. Allocate rolls again.';
        }
        catch {
            $('#spread-status').textContent = 'Check the pass count.';
        }
    } if (index === 7) {
        const old = text('bundle-source');
        $('#bundle-source').innerHTML = '<option value="marker">Current editor marker</option>' + (importedSpread ? '<option value="spread">Audited spreading lay</option>' : '') + (planning().plan?.lays ?? []).map((l, i) => `<option value="${i}">Cut plan lay ${i + 1}  |  ${pliesAndPasses(l.plies, l.passes)}</option>`).join('');
        $<HTMLSelectElement>('#bundle-source').value = old || 'marker';
    } }
    patternUI = installPatternEditor($('#pattern-workbench'), { get: () => doc, core: () => core, accept: acceptPattern, call: json, download, screen, exportDxf: exportPatternDxf, sendMarker: sendPattern, saved: () => patternSaved, ready: () => patternReady });
    renderPattern();
    renderRolls();
    renderBundles();
    // The pattern engine (5 MB) loads when a screen that needs it opens, or when the browser is idle after the first screen.
    let patternLoading: Promise<void> | undefined;
    const loadPattern = (): Promise<void> => patternLoading ??= loadPatternCore().then(async (loaded) => { core = loaded; await acceptPattern(doc); }).catch(async () => { try {
        await acceptPattern(doc);
        $('#pattern-status').textContent += ' WASM unavailable; local server evaluation active.';
    }
    catch {
        $('#pattern-status').textContent = 'Pattern engine unavailable. Build WASM assets or start the local server.';
    } });
    whenIdle(() => void loadPattern());
    // Roll widths follow the app unit (cm or inch).
    onUnit(() => renderRolls());
    /** Read the register from the job database. Inspection and allocation are kept while the rolls stay the same. */
    function orderChosen(): boolean { return !!jobDb.order(currentOrderId() ?? ''); }
    async function loadRolls(changed = false): Promise<void> {
        const next = orderChosen() ? await readRollRegister().catch(() => null) : { register: scratch, rows: [] as RollRow[] }; if (!next) return;
        const same = JSON.stringify(next.register) === JSON.stringify(register);
        register = next.register; rollRows = next.rows;
        if (!same || changed) invalidateRolls(); else renderRolls();
        renderMove();
    }
    /** Save rolls: into the job database for the chosen order, else to this session's list. Says what happened. */
    async function putRolls(rolls: Roll[]): Promise<string> {
        if (orderChosen()) { const receipt = await receiveRolls(rolls, rollRows, rollTarget()); await loadRolls(true); return `Job database: ${receiptText(receipt)}`; }
        const ids = new Set(rolls.map(r => r.id));
        scratch = { rolls: [...scratch.rolls.filter(r => !ids.has(r.id)), ...structuredClone(rolls)] }; register = scratch; rollRows = [];
        invalidateRolls(); renderMove();
        return 'Kept for this session only: no order is chosen. Choose an order to keep rolls in the job database.';
    }
    // Rolls are read only while a screen that uses them is open (Cut plan, Rolls, Cutting floor); other job-database
    // changes mark them stale. Reads that overlap become one. (Reading on every change made a marker save wait behind
    // eight roll reads: 0.8 s became 4 s.)
    const ROLL_SCREENS = new Set(['1', '6', '8']);
    let rollsStale = true, rollsLoading: Promise<void> | null = null, rollsAgain = false;
    function refreshRolls(screenNow?: string): void {
        if (!ROLL_SCREENS.has(screenNow ?? document.querySelector<HTMLElement>('#app')?.dataset.activeScreen ?? '')) { rollsStale = true; return; }
        if (rollsLoading) { rollsAgain = true; return; }
        rollsStale = false;
        rollsLoading = loadRolls().finally(() => { rollsLoading = null; if (rollsAgain) { rollsAgain = false; refreshRolls(); } });
    }
    jobDb.onChange(() => refreshRolls());
    window.addEventListener('beta-jobdb', () => refreshRolls());
    window.addEventListener('beta-order', () => refreshRolls());
    window.addEventListener('beta-screen', event => { const s = String((event as CustomEvent<number>).detail); if (ROLL_SCREENS.has(s) && rollsStale) refreshRolls(s); });
    /** C11-13: an old browser-only roll register moves into the job database once (preview first), then its copy here
     * is deleted. Rolls Rust does not take (already in a lay, or used) stay listed until the user saves or discards them. */
    /** Old and session rolls, one entry per roll id (the session copy is newer). */
    function moving(): Roll[] { const ids = new Set(scratch.rolls.map(r => r.id)); return [...legacy.rolls.filter(r => !ids.has(r.id)), ...scratch.rolls]; }
    function renderMove(): void {
        const waiting = moving(), n = waiting.length, old = legacy.rolls.length, session = n - old;
        // Session rolls are offered once an order is chosen; old rolls are offered at once (they need an order too).
        const box = $('#roll-move'); box.hidden = !jobDb.source().ready || !(old || (session && orderChosen())); if (box.hidden) return;
        const target = rollTarget();
        const from = [old ? `${old} from the old roll register on this device` : '', session ? `${session} added this session without an order` : ''].filter(Boolean).join(' and ');
        box.innerHTML = `<h2 id="roll-move-title">${n} roll${n === 1 ? ' is' : 's are'} not in the job database yet</h2>
          <p>${from[0]!.toUpperCase() + from.slice(1)}. BETA keeps every roll in the job database, so the cut plan, the floor and stock see the same rolls. Move them into ${typeof target === 'string' ? 'an order' : `<strong>${esc(jobDb.order(target.orderId)?.po ?? '')}</strong> (the fabric and colour chosen above)`}; rolls already in the job database keep their own fabric and colour.</p>
          ${typeof target === 'string' ? `<p class="warn-text">${esc(target)}</p>` : ''}${movePreview ? `<p role="status">${esc(movePreview)}</p>` : ''}
          <div class="floor-actions"><button type="button" data-move="check" ${typeof target === 'string' ? 'disabled' : ''}>Check the move</button><button type="button" class="primary" data-move="go" ${typeof target === 'string' || !movePreview.startsWith('Check:') ? 'disabled' : ''}>Move ${n} roll${n === 1 ? '' : 's'}</button><button type="button" data-move="save">Save a copy (JSON)</button><button type="button" class="ghost" data-move="discard">Discard ${n === 1 ? 'it' : 'them'}</button></div>`;
    }
    $('#roll-move').addEventListener('click', event => {
        const b = (event.target as Element).closest<HTMLButtonElement>('[data-move]'); if (!b || working) return;
        const act = b.dataset.move;
        if (act === 'save') { download(JSON.stringify({ rolls: moving() }, null, 2), 'rolls-not-in-job-database.json'); return; }
        if (act === 'discard') {
            if (b.dataset.armed !== 'true') { b.dataset.armed = 'true'; b.textContent = 'Click again to discard'; return; }
            legacy = { rolls: [] }; scratch = { rolls: [] }; movePreview = ''; persist(); renderMove(); void loadRolls(true); $('#roll-status').textContent = 'Discarded. Those rolls are no longer kept on this computer.'; return;
        }
        void task('#roll-status', async () => {
            const receipt = await receiveRolls(moving(), rollRows, rollTarget(), act === 'check');
            if (act === 'check') { movePreview = `Check: ${receiptText(receipt, true)}`; renderMove(); $('#roll-status').textContent = movePreview; return; }
            const stay = new Set(receipt.conflicts.map(c => c.split(':')[0]));
            legacy = { rolls: legacy.rolls.filter(r => stay.has(r.id)) }; scratch = { rolls: scratch.rolls.filter(r => stay.has(r.id)) };
            // What Rust refused stays on show, so the user can give those rolls new IDs, save a copy or discard them.
            movePreview = receipt.conflicts.length ? `Not moved: ${receipt.conflicts.join(' ')}` : '';
            persist(); await loadRolls(true);
            $('#roll-status').textContent = `Moved into the job database: ${receiptText(receipt)}${legacy.rolls.length ? ' The rolls not moved stay listed at the top.' : ' Nothing is kept outside the job database now.'}`;
        });
    });
    window.addEventListener('beta-roll-target', () => { movePreview = ''; renderMove(); });
    const api = {
        busy: () => working, activate,
        floorRegister: () => structuredClone(register),
        /** Rolls received on the floor go into the job database (new rolls to the order fabric and colour chosen on Rolls). */
        floorReceive: async (incoming: RollRegister): Promise<string> => {
            if (working) throw new Error('Wait for the current Rolls operation before receiving rolls.');
            return await putRolls(incoming.rolls as Roll[]);
        },
        desktopSnapshot: () => ({ document: doc, register: legacy, bundles, ledger, bundleSource } satisfies Saved),
        desktopSaved: () => { patternSaved = true; renderPattern(); },
        desktopRestore: (value: unknown) => {
            const saved = value as Saved;
            const restored = readPattern(JSON.stringify(saved.document));
            projectGeneration++; doc = restored;
            // A project file from before round 1.1 carries its own roll register: it waits to move into the job database.
            legacy = Array.isArray(saved.register?.rolls) ? saved.register : { rolls: [] }; movePreview = '';
            bundles = Array.isArray(saved.bundles) ? saved.bundles : [];
            ledger = Array.isArray(saved.ledger) ? saved.ledger : [];
            bundleSource = saved.bundleSource;
            patternReady = false; patternSaved = false;
            renderPattern(); renderRolls(); renderMove(); renderBundles();
            void acceptPattern(doc).catch(error => { $('#pattern-status').textContent = String(error); });
        },
    };
    return api;
}
