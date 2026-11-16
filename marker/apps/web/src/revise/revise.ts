import { finishLegacyImport } from '../upgrade';
/** Revisions and imports (round 1.0, roadmap items 4 and 6).
 *
 * Three tabs in the 0.9 production style:
 *  - Pattern revisions: approved snapshots of each style (measurements, grading rules, sewn-sample notes),
 *    what changed in mm, and the markers and cut plans that became stale after a change.
 *  - History import: preview an old floor-records or job-database backup, review unclear mappings and
 *    incomplete garment kits, then import in one step. The same file is never imported twice.
 *  - DXF check: read a DXF-AAMA/ASTM file (and RUL rules), list what was not imported, and check that a
 *    round trip keeps every cut line and mark within a tolerance in mm.
 * Every rule and number comes from Rust (beta-marker-jobdb, beta-marker-dxf). This file only draws and asks. */
import { statusLabel, statusTag } from '../shell/explorer';
import { dateText, localDay, userText } from '../dates';
import { icon } from '../icons';
import { find } from '../screens';
import { jobDb } from '../library/jobdb';
import { createDataTable } from '../table/datatable';
import { downloadFile } from '../transport';
import { repairWidths } from '../upgrade';
import { loadMarkerImportCore, type MarkerImportCore, type Units } from '@beta/marker-wasm';
import type { Command, MigrationMapping, MigrationPreview, Project, RevisionDiff, RevisionHistory, SampleNote } from '../jobdb/contract';
import { importReportHtml, roundTripHtml } from './import-report';
import './revise.css';

export const REVISE_SCREEN = 18;
type Tab = 'revisions' | 'history' | 'dxf';
const TABS: Array<{ key: Tab; label: string }> = [
  { key: 'revisions', label: 'Pattern revisions' }, { key: 'history', label: 'History import' }, { key: 'dxf', label: 'DXF check' },
];
/** Label keys (English words in locales/en.json). */
const TAB_KEY: Record<Tab, string> = { revisions: 'rv_tab_revisions', history: 'rv_tab_history', dxf: 'rv_tab_dxf' };
export interface ReviseHost {
  message(text: string, error?: boolean): void;
  openMarker(id: string): void;
}

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const errorText = (e: unknown): string => e instanceof Error ? e.message : String(e);
// int13 (C13-19): the day in this computer's time zone, shown as "11 Nov 2026".
const day = (ms: number): string => dateText(localDay(ms));
const signed = (v: number | null | undefined, unit = 'mm', digits = 1): string => {
  if (v == null) return '—';
  const s = Math.abs(v).toFixed(digits);
  return Number(s) === 0 ? `0.${'0'.repeat(digits)} ${unit}` : `${v > 0 ? '+' : '−'}${s} ${unit}`;
};
const today = (): string => localDay(Date.now());

/** Read-only query: no refresh and no "saved" message. Writes go through jobDb.execute. */
async function query<T>(command: Command): Promise<T> {
  const db = jobDb.database();
  if (!db) throw new Error('The job database is still starting. Try again in a moment.');
  return await db.execute(command) as T;
}
/** The current project, read without a copy (int13, C13-30: a copy of a large project takes seconds). Read only. */
function project(): Readonly<Project> | null { const db = jobDb.database(); return db ? db.peek?.() ?? db.snapshot() : null; }

export function installRevise(parent: HTMLElement, host: ReviseHost): { show(tab: Tab): void } {
  parent.insertAdjacentHTML('beforeend', `<section id="screen-${REVISE_SCREEN}" class="screen rv" hidden aria-labelledby="screen-title">
    <p class="sr-only" data-screen-info>Pattern revisions and stale markers, import of old production records, and DXF round-trip checks.</p>
    <div class="tabbar" role="tablist" aria-label="Revisions and imports">${TABS.map((t, i) => `<button type="button" role="tab" id="rv-tab-${t.key}" aria-controls="rv-panel-${t.key}" aria-selected="${i === 0}" tabindex="${i ? -1 : 0}" data-rv-tab="${t.key}"><span data-floor-label="${TAB_KEY[t.key]}">${t.label}</span><span class="tab-count" id="rv-count-${t.key}"></span></button>`).join('')}</div>
    <div id="rv-panel-revisions" role="tabpanel" aria-labelledby="rv-tab-revisions" class="rv-panel">
      <div class="rv-split"><div class="rv-list" id="rv-styles"></div><div class="rv-detail" id="rv-detail" aria-live="polite"></div></div>
    </div>
    <div id="rv-panel-history" role="tabpanel" aria-labelledby="rv-tab-history" class="rv-panel" hidden>
      <div class="rv-toolbar" role="toolbar" aria-label="History import">
        <button type="button" id="hi-choose" class="primary">${icon('upload')}<span data-floor-label="rv_choose_backup">Choose old backup file…</span></button><input id="hi-file" type="file" accept=".json,.betajob,application/json" hidden>
        <span class="rv-steps" aria-label="Steps"><span data-step="1" class="on" data-floor-label="rv_step1">1 Choose file</span>${icon('chevron-right')}<span data-step="2" data-floor-label="rv_step2">2 Review</span>${icon('chevron-right')}<span data-step="3" data-floor-label="rv_step3">3 Import</span></span>
        <span class="rv-push"></span><span id="hi-file-name" class="rv-muted"></span>
      </div>
      <p class="rv-intro">Use a project file (File › Save project file), a job database backup (<code>.betajob</code>) or an old floor records backup (<code>beta-floor-v1.json</code>). Orders, markers, lays and bundles are added; lay numbers already used here get the next free numbers. Nothing changes until you press Import. The production history in the file is kept in the job database without changes. Importing the same production again adds nothing. A garment is counted only when every part of its kit is present.</p>
      <div id="hi-review" hidden></div>
      <section class="rv-block" aria-labelledby="hi-batches-h"><h3 id="hi-batches-h" data-floor-label="rv_imported_files">Imported files</h3><div id="hi-batches"></div></section>
    </div>
    <div id="rv-panel-dxf" role="tabpanel" aria-labelledby="rv-tab-dxf" class="rv-panel" hidden>
      <div class="rv-toolbar" role="toolbar" aria-label="DXF check">
        <button type="button" id="dx-choose" class="primary">${icon('open')}<span data-floor-label="rv_choose_dxf">Choose DXF…</span></button><input id="dx-file" type="file" accept=".dxf" hidden>
        <button type="button" id="dx-rules">${icon('grade')}<span data-floor-label="rv_rules">Rule table (RUL)…</span></button><input id="dx-rul" type="file" accept=".rul,.txt" hidden>
        <label class="rv-field"><span data-floor-label="units">Units</span><select id="dx-units"><option value="auto">From file</option><option value="mm">mm</option><option value="cm">cm</option><option value="inch">inch</option></select></label>
        <label class="rv-field"><span data-floor-label="rv_tolerance">Tolerance</span><input id="dx-tol" type="number" min="0.001" max="5" step="0.001" value="0.01" inputmode="decimal"><span>mm</span></label>
        <button type="button" id="dx-run" disabled>${icon('check')}<span data-floor-label="rv_check_again">Check again</span></button>
        <span class="rv-push"></span><span id="dx-names" class="rv-muted"></span>
      </div>
      <p class="rv-intro" data-floor-label="rv_dxf_intro">The check reads the file in Rust, writes it again in the same units, reads that copy and compares every cut line, grain line, notch, drill hole, internal line and sew line in millimetres. A file that only opens is not enough.</p>
      <div id="dx-out"></div>
    </div>
    <dialog id="rv-approve" class="rv-dialog" aria-labelledby="rv-approve-h"><form method="dialog" class="dialog-body">
      <h2 id="rv-approve-h" data-floor-label="rv_approve_title">Approve pattern revision</h2>
      <p id="rv-approve-what" class="rv-muted"></p>
      <label><span data-floor-label="rv_change_why">What changed and why</span><textarea id="rv-change" rows="3" required placeholder="Body length +12 mm after the fit sample"></textarea></label>
      <fieldset class="rv-note"><legend data-floor-label="rv_sample_note_opt">Sewn sample note (optional)</legend>
        <div class="fields"><label>Date<input id="rv-n-date" type="date"></label><label>Size<select id="rv-n-size"></select></label><label>Checked by<input id="rv-n-by" autocomplete="name"></label>
        <label>Fit<select id="rv-n-fit"><option value="">Not stated</option><option value="ok">Fits</option><option value="change">Needs a change</option></select></label></div>
        <label>Note<textarea id="rv-n-text" rows="2"></textarea></label></fieldset>
      <p id="rv-approve-error" class="error-text" role="alert"></p>
      <div class="dialog-actions"><button type="submit" value="cancel" formnovalidate>Cancel</button><button type="submit" value="ok" class="primary">${icon('check-circle')}<span data-floor-label="rv_approve">Approve revision</span></button></div></form></dialog>
    <dialog id="rv-note" class="rv-dialog" aria-labelledby="rv-note-h"><form method="dialog" class="dialog-body">
      <h2 id="rv-note-h" data-floor-label="rv_note_title">Add sewn sample note</h2><p class="rv-muted">Notes stay with the approved revision. They never change the pattern.</p>
      <div class="fields"><label>Date<input id="rv-m-date" type="date" required></label><label>Size<select id="rv-m-size"></select></label><label>Checked by<input id="rv-m-by" required autocomplete="name"></label>
      <label>Fit<select id="rv-m-fit"><option value="">Not stated</option><option value="ok">Fits</option><option value="change">Needs a change</option></select></label></div>
      <label>Note<textarea id="rv-m-text" rows="3" required></textarea></label>
      <p id="rv-note-error" class="error-text" role="alert"></p>
      <div class="dialog-actions"><button type="submit" value="cancel" formnovalidate>Cancel</button><button type="submit" value="ok" class="primary" data-floor-label="rv_add_note">Add note</button></div></form></dialog>
  </section>`);
  const root = find<HTMLElement>(`#screen-${REVISE_SCREEN}`)!;
  const $ = <T extends HTMLElement = HTMLElement>(sel: string): T => root.querySelector<T>(sel)!;
  let tab: Tab = 'revisions';

  // ---------------- Tabs ----------------
  function showTab(next: Tab): void {
    tab = next;
    for (const t of TABS) {
      const b = $<HTMLButtonElement>(`#rv-tab-${t.key}`);
      b.setAttribute('aria-selected', String(t.key === next)); b.tabIndex = t.key === next ? 0 : -1;
      $(`#rv-panel-${t.key}`).hidden = t.key !== next;
    }
    if (next === 'revisions') renderStyles();
    if (next === 'history') renderBatches();
  }
  root.querySelector('.tabbar')!.addEventListener('click', e => { const b = (e.target as Element).closest<HTMLElement>('[data-rv-tab]'); if (b) showTab(b.dataset.rvTab as Tab); });
  root.querySelector('.tabbar')!.addEventListener('keydown', e => {
    const k = (e as KeyboardEvent).key; if (k !== 'ArrowRight' && k !== 'ArrowLeft') return;
    const i = TABS.findIndex(t => t.key === tab), n = TABS[(i + (k === 'ArrowRight' ? 1 : TABS.length - 1)) % TABS.length]!.key;
    showTab(n); $<HTMLButtonElement>(`#rv-tab-${n}`).focus(); e.preventDefault();
  });

  // ---------------- Pattern revisions ----------------
  let styleId: string | null = null;
  let hist: RevisionHistory | null = null;
  let diff: RevisionDiff | null = null;
  let diffError = '';
  let loadSeq = 0;
  let compare = { from: '', to: '' };
  /** True after the user picks versions in From/To; otherwise the comparison follows the state. */
  let chosen = false;
  interface StyleRow { id: string; name: string; revision: string; working: string; stale: number; markers: number }
  const styleTable = createDataTable<StyleRow>({
    id: 'rv-style-table', caption: 'Styles', exportName: 'pattern-revisions', rowKey: r => r.id, empty: 'No styles. Make a style or open the sample factory.',
    columns: [
      { key: 'name', label: 'Style', value: r => r.name, html: r => `<strong>${esc(r.name)}</strong>` },
      { key: 'rev', label: 'Approved', value: r => r.revision },
      { key: 'working', label: 'Working copy', value: r => r.working, html: r => r.working === 'Changed' ? `<span class="st-tag warn">Changed</span>` : r.working === 'Matches' ? `<span class="st-tag ok">Matches</span>` : `<span class="rv-muted">${esc(r.working)}</span>` },
      { key: 'stale', label: 'Stale', value: r => r.stale, html: r => r.stale ? `<span class="st-tag bad">${r.stale}</span>` : '0', align: 'right' },
      { key: 'markers', label: 'Markers', value: r => r.markers, align: 'right', wide: true },
    ],
    onOpen: r => { void openStyle(r.id); },
  });
  $('#rv-styles').append(styleTable.element);
  styleTable.element.addEventListener('click', e => { const tr = (e.target as Element).closest<HTMLElement>('tbody tr[data-key]'); if (tr) void openStyle(tr.dataset.key!); });

  function styleRows(): StyleRow[] {
    const p = project(); if (!p) return [];
    const revs = Object.values(p.records).filter(r => r.kind === 'pattern_revision');
    return Object.values(p.records).filter(r => r.kind === 'style').map(s => {
      const own = revs.filter(r => r.kind === 'pattern_revision' && r.data.style_id === s.id);
      const latest = own.find(r => r.status === 'approved');
      const basis = Object.entries(p.pattern_basis ?? {}).filter(([, b]) => b.style_id === s.id);
      const stale = Object.values(p.stale ?? {}).filter(x => x.style_id === s.id).length;
      const changed = latest && latest.kind === 'pattern_revision' && s.kind === 'style' ? JSON.stringify(latest.data.style_file) !== JSON.stringify(s.data.style_file) : false;
      return {
        id: s.id, name: s.kind === 'style' ? s.data.name : s.id,
        revision: latest && latest.kind === 'pattern_revision' ? `Revision ${latest.data.number}` : 'None yet',
        working: !latest ? 'Not approved' : changed ? 'Changed' : 'Matches', stale,
        markers: basis.filter(([id]) => p.records[id]?.kind === 'marker').length,
      };
    });
  }
  function renderStyles(): void {
    const rows = styleRows();
    styleTable.setRows(rows);
    const stale = rows.reduce((a, r) => a + r.stale, 0);
    $('#rv-count-revisions').textContent = stale ? String(stale) : '';
    $('#rv-count-revisions').classList.toggle('bad', stale > 0);
    // C14-48: a remembered style that is not in this database (another project, a reload) falls back to the first row;
    // "No styles yet" only when the table is empty too.
    if (styleId && !rows.some(r => r.id === styleId)) styleId = null;
    if (!styleId && rows[0]) void openStyle(rows[0].id);
    else if (styleId) void openStyle(styleId, true);
    else $('#rv-detail').innerHTML = `<p class="rv-empty">No styles yet. Make a style (Style and pattern), or open the sample factory from File.</p>`;
  }
  async function openStyle(id: string, keepCompare = false): Promise<void> {
    if (styleId !== id) { keepCompare = false; chosen = false; }
    styleId = id;
    // Mark the row without moving focus (a refresh must not steal the keyboard).
    styleTable.element.querySelectorAll('tbody tr[data-key]').forEach(tr => tr.setAttribute('aria-selected', String((tr as HTMLElement).dataset.key === id)));
    const seq = ++loadSeq;
    try {
      const h = await query<RevisionHistory>({ op: 'revision_history', style_id: id });
      if (seq !== loadSeq) return;
      hist = h;
      if (!chosen) {
        const latest = [...hist.revisions].reverse().find(r => r.status === 'approved');
        const previous = hist.revisions.length > 1 ? hist.revisions[hist.revisions.length - 2] : null;
        // Changed working copy: latest revision -> working copy. Otherwise: previous -> latest revision.
        compare = hist.working.changed_since_latest ? { from: latest!.id, to: '' } : previous && latest ? { from: previous.id, to: latest.id } : { from: '', to: '' };
      }
      diffError = '';
      if (compare.from || compare.to) {
        // Grading every size of both versions takes a moment: show the history first.
        const same = diff && diff.from === (compare.from ? `Revision ${hist.revisions.find(x => x.id === compare.from)?.number}` : diff.from);
        if (!keepCompare || !diff || !same) { diff = null; renderDetail(true); }
        let d: RevisionDiff | null = null;
        try { d = await query<RevisionDiff>({ op: 'compare_revisions', style_id: id, from: compare.from || null, to: compare.to || null }); }
        catch (e) { diffError = errorText(e); }
        if (seq !== loadSeq) return;
        diff = d;
      } else diff = null;
    } catch (e) { if (seq !== loadSeq) return; hist = null; diff = null; host.message(errorText(e), true); }
    renderDetail();
  }
  let comparing = false;
  function renderDetail(loading = false): void {
    comparing = loading;
    const box = $('#rv-detail');
    if (!hist) { box.innerHTML = ''; return; }
    const h = hist, latest = [...h.revisions].reverse().find(r => r.status === 'approved');
    const chips = [
      latest ? `<span class="st-tag ok">${icon('check-circle')}Revision ${latest.number} approved ${esc(day(latest.at))}</span>` : `<span class="st-tag warn">No approved revision</span>`,
      h.working.changed_since_latest ? `<span class="st-tag warn">${icon('alert')}Working copy changed since revision ${latest?.number}</span>` : '',
      h.stale_count ? `<span class="st-tag bad">${icon('alert')}${h.stale_count} stale marker${h.stale_count === 1 ? '' : 's'} or plan${h.stale_count === 1 ? '' : 's'}</span>` : '',
      !h.working.has_pattern ? `<span class="st-tag">No BETA pattern: changes cannot be measured</span>` : '',
    ].join('');
    const options = (sel: string, withWorking: boolean) => `${withWorking ? `<option value=""${sel === '' ? ' selected' : ''}>Working copy</option>` : ''}${h.revisions.map(r => `<option value="${esc(r.id)}"${r.id === sel ? ' selected' : ''}>Revision ${r.number}${r.status === 'superseded' ? ' (old)' : ''}</option>`).join('')}`;
    box.innerHTML = `<div class="rv-head"><div><h2>${esc(h.style.name)}</h2><div class="rv-chips">${chips}</div></div>
      <div class="rv-actions" role="toolbar" aria-label="Pattern revision">
        <button type="button" id="rv-approve-btn" class="primary"${latest && !h.working.changed_since_latest ? ' disabled title="The pattern has not changed since the last approved revision"' : ''}>${icon('check-circle')}Approve revision ${(h.revisions.at(-1)?.number ?? 0) + 1}…</button>
        <button type="button" id="rv-note-btn"${latest ? '' : ' disabled'}>${icon('text')}Add sample note…</button>
      </div></div>
      ${h.stale_count ? `<p class="notice error rv-stale-note">${icon('alert')}<span><strong>The pattern changed after ${h.stale_count === 1 ? 'one marker or plan was' : `${h.stale_count} markers or plans were`} made.</strong> They cannot be approved, plotted or used for a new lay. Make new marker versions from the current pattern.</span></p>` : ''}
      <section class="rv-block" aria-labelledby="rv-changes-h"><div class="rv-block-head"><h3 id="rv-changes-h">What changed</h3>
        ${h.revisions.length ? `<label class="rv-field">From<select id="rv-from">${options(compare.from, false)}</select></label><label class="rv-field">To<select id="rv-to">${options(compare.to, true)}</select></label>` : ''}</div>
        ${diffHtml()}</section>
      <section class="rv-block" aria-labelledby="rv-hist-h"><h3 id="rv-hist-h">Revision history</h3>${historyHtml()}</section>
      <section class="rv-block" aria-labelledby="rv-dep-h"><h3 id="rv-dep-h">Markers and cut plans made from this pattern (${h.dependents.length})</h3>${dependentsHtml()}</section>`;
    box.querySelector('#rv-approve-btn')?.addEventListener('click', () => openApprove());
    box.querySelector('#rv-note-btn')?.addEventListener('click', () => openNote());
    for (const id of ['#rv-from', '#rv-to']) box.querySelector<HTMLSelectElement>(id)?.addEventListener('change', () => {
      compare = { from: box.querySelector<HTMLSelectElement>('#rv-from')!.value, to: box.querySelector<HTMLSelectElement>('#rv-to')!.value };
      chosen = true;
      void openStyle(styleId!, true);
    });
    box.querySelectorAll<HTMLElement>('[data-open-marker]').forEach(b => b.addEventListener('click', () => host.openMarker(b.dataset.openMarker!)));
  }
  function diffHtml(): string {
    if (!hist?.revisions.length) return `<p class="rv-empty">No approved revision yet. Approve the current pattern as revision 1. Later changes are then measured against it.</p>`;
    if (comparing) return `<p class="rv-empty" role="status">Comparing every size in Rust…</p>`;
    if (diffError) return `<p class="notice error" role="alert">The comparison failed: ${esc(diffError)}</p>`;
    if (!diff) return hist.working.matches_revision && !hist.working.changed_since_latest
      ? `<p class="rv-empty">The working copy matches revision ${hist.working.matches_revision}. Changes show here, in mm, after the pattern is edited.</p>`
      : `<p class="rv-empty">Choose two versions to compare.</p>`;
    const d = diff;
    const head = `<p class="rv-compare-line"><strong>${esc(d.from)}</strong> ${icon('arrow-right')} <strong>${esc(d.to)}</strong>${d.geometry_changed ? ` · cut lines move up to <strong>${(d.max_shift_mm ?? 0).toFixed(1)} mm</strong>` : ' · <span class="st-tag ok">No pattern change</span>'}</p>`;
    const summary = `<ul class="rv-summary">${d.summary.map(s => `<li>${esc(s)}</li>`).join('')}</ul>`;
    const meas = d.measurements.length ? `<details class="rv-sub" open><summary>Measurements (${d.measurements.length})</summary><div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col">Measurement</th><th scope="col">Size</th><th scope="col" class="num">Before</th><th scope="col" class="num">After</th><th scope="col" class="num">Change</th></tr></thead><tbody>${d.measurements.map(m => `<tr><td>${esc(m.name)}</td><td>${esc(m.size)}</td><td class="num">${m.from_mm == null ? '—' : `${m.from_mm.toFixed(1)} mm`}</td><td class="num">${m.to_mm == null ? '—' : `${m.to_mm.toFixed(1)} mm`}</td><td class="num"><strong>${signed(m.delta_mm)}</strong></td></tr>`).join('')}</tbody></table></div></details>` : '';
    const rows = d.pieces.flatMap(p => p.change === 'changed' ? (p.sizes ?? []).map(s => ({ ...s, change: 'changed' })) : [{ piece: p.piece, name: p.name, size: '', change: p.change } as never]);
    const pieces = d.pieces.length ? `<details class="rv-sub" open><summary>Cut pieces by size (${rows.length})</summary><div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col">Piece</th><th scope="col">Size</th><th scope="col" class="num">Cut line moves</th><th scope="col" class="num">Length</th><th scope="col" class="num">Width</th><th scope="col" class="num">Seam length</th><th scope="col" class="num">Seam allowance</th><th scope="col" class="num">Area</th><th scope="col" class="num">Notches</th><th scope="col" class="num">Drills</th></tr></thead><tbody>${rows.map((r: { name: string; size: string; change: string; shift_mm?: number; length_mm?: number; width_mm?: number; seam_mm?: number; allowance_mm?: number | null; area_cm2?: number; notches?: number; drills?: number }) => r.change !== 'changed'
      ? `<tr><th scope="row">${esc(r.name)}</th><td colspan="9"><span class="st-tag ${r.change === 'added' ? 'ok' : 'bad'}">${esc(statusLabel(r.change))}</span></td></tr>`
      : `<tr><th scope="row">${esc(r.name)}</th><td>${esc(r.size)}</td><td class="num"><strong>${(r.shift_mm ?? 0).toFixed(1)} mm</strong></td><td class="num">${signed(r.length_mm)}</td><td class="num">${signed(r.width_mm)}</td><td class="num">${signed(r.seam_mm)}</td><td class="num">${r.allowance_mm == null ? '—' : signed(r.allowance_mm)}</td><td class="num">${signed(r.area_cm2, 'cm²')}</td><td class="num">${r.notches ? (r.notches > 0 ? `+${r.notches}` : r.notches) : '0'}</td><td class="num">${r.drills ? (r.drills > 0 ? `+${r.drills}` : r.drills) : '0'}</td></tr>`).join('')}</tbody></table></div></details>` : '';
    const rules = d.rules.length ? `<details class="rv-sub"><summary>Grading rules (${d.rules.length})</summary><div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col">Rule</th><th scope="col">Size</th><th scope="col" class="num">Before x, y</th><th scope="col" class="num">After x, y</th><th scope="col" class="num">Moves</th></tr></thead><tbody>${d.rules.map(r => `<tr><td>${esc(r.rule)}</td><td>${esc(r.size)}</td><td class="num">${r.from.map(v => v.toFixed(1)).join(', ')}</td><td class="num">${r.to.map(v => v.toFixed(1)).join(', ')}</td><td class="num">${r.shift_mm.toFixed(1)} mm</td></tr>`).join('')}</tbody></table></div></details>` : '';
    return head + summary + meas + pieces + rules;
  }
  function historyHtml(): string {
    const h = hist!;
    if (!h.revisions.length) return `<p class="rv-empty">No revisions yet.</p>`;
    return `<div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col" class="num">#</th><th scope="col">Status</th><th scope="col">Date</th><th scope="col">By</th><th scope="col">What changed</th><th scope="col" class="num">Measurements</th><th scope="col" class="num">Rules</th><th scope="col">Sewn sample notes</th></tr></thead><tbody>${[...h.revisions].reverse().map(r => `<tr><td class="num"><strong>${r.number}</strong></td><td><span class="st-tag ${r.status === 'approved' ? 'ok' : ''}">${esc(statusLabel(r.status))}</span></td><td>${esc(day(r.at))}</td><td>${esc(userText(r.user))}</td>
      <td><strong>${esc(r.change_note)}</strong>${r.changes.length ? `<ul class="rv-mini">${r.changes.slice(0, 4).map(c => `<li>${esc(c)}</li>`).join('')}${r.changes.length > 4 ? `<li class="rv-muted">${r.changes.length - 4} more</li>` : ''}</ul>` : ''}</td>
      <td class="num">${r.measurement_count}</td><td class="num">${r.rule_count}</td>
      <td>${r.sample_notes.length ? `<ul class="rv-mini">${r.sample_notes.map(n => `<li>${n.fit_ok === true ? '<span class="st-tag ok">Fits</span> ' : n.fit_ok === false ? '<span class="st-tag warn">Change</span> ' : ''}${esc(dateText(n.date))} · ${esc(n.size)} · ${esc(userText(n.by))}: ${esc(n.text)}</li>`).join('')}</ul>` : '<span class="rv-muted">None</span>'}</td></tr>`).join('')}</tbody></table></div>`;
  }
  /** C14-48: the order a marker or cut plan belongs to (two orders of one style give two rows with the same name). */
  function orderOf(id: string): string {
    const p = project(); if (!p) return '';
    const r = p.records[id];
    const orderId = r?.kind === 'marker' ? (p.records[r.data.marker_order_id]?.kind === 'marker_order' ? (p.records[r.data.marker_order_id] as { data: { order_id: string } }).data.order_id : '') : r?.kind === 'cut_plan' ? r.data.order_id : '';
    const o = orderId ? p.records[orderId] : undefined;
    return o?.kind === 'order' ? o.data.po_number : '';
  }
  function dependentsHtml(): string {
    const h = hist!;
    if (!h.dependents.length) return `<p class="rv-empty">No markers or cut plans for this style yet.</p>`;
    const rows = [...h.dependents].sort((a, b) => Number(!!b.stale) - Number(!!a.stale));
    return `<div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col">Marker or plan</th><th scope="col">Order</th><th scope="col">Kind</th><th scope="col">Status</th><th scope="col">Made from</th><th scope="col">Pattern check</th></tr></thead><tbody>${rows.map(d => `<tr class="${d.stale ? 'bad' : ''}">
      <th scope="row">${d.kind === 'marker' ? `<button type="button" class="link" data-open-marker="${esc(d.id)}">${esc(d.name)}</button>` : esc(d.name)}</th><td>${esc(orderOf(d.id)) || '<span class="rv-muted">—</span>'}</td><td>${d.kind === 'marker' ? 'Marker' : 'Cut plan'}</td><td>${statusTag(d.status)}</td>
      <td>${d.revision ? `Revision ${d.revision}` : '<span class="rv-muted">Before revisions</span>'}</td>
      <td>${d.stale ? `<span class="st-tag bad">Stale</span> ${esc(d.stale.reason)}${d.stale.changes.length ? `<ul class="rv-mini">${d.stale.changes.slice(0, 3).map(c => `<li>${esc(c)}</li>`).join('')}</ul>` : ''}` : '<span class="st-tag ok">Current</span>'}</td></tr>`).join('')}</tbody></table></div>`;
  }
  function sizes(): string[] {
    const p = project(), s = styleId ? p?.records[styleId] : undefined;
    const file = s?.kind === 'style' ? s.data.style_file as { sizes?: string[] } : undefined;
    return Array.isArray(file?.sizes) ? file!.sizes! : [];
  }
  function fillSizes(select: HTMLSelectElement): void { select.innerHTML = sizes().map(s => `<option>${esc(s)}</option>`).join('') || '<option value="">—</option>'; }
  function readNote(prefix: string): SampleNote | null {
    const v = (id: string) => $<HTMLInputElement>(`#${prefix}-${id}`).value.trim();
    if (!v('text')) return null;
    const fit = v('fit');
    return { date: v('date') || today(), size: v('size'), by: v('by') || 'local', text: v('text'), fit_ok: fit === 'ok' ? true : fit === 'change' ? false : null };
  }
  function openApprove(): void {
    const d = $<HTMLDialogElement>('#rv-approve');
    $('#rv-approve-what').textContent = `${hist?.style.name ?? ''}: the current pattern, its measurements and grading rules become revision ${(hist?.revisions.at(-1)?.number ?? 0) + 1}. Markers made later depend on it.`;
    $<HTMLTextAreaElement>('#rv-change').value = '';
    $<HTMLInputElement>('#rv-n-date').value = today(); fillSizes($<HTMLSelectElement>('#rv-n-size'));
    for (const id of ['#rv-n-by', '#rv-n-text']) $<HTMLInputElement>(id).value = '';
    $('#rv-approve-error').textContent = '';
    d.showModal(); $<HTMLTextAreaElement>('#rv-change').focus();
  }
  $<HTMLDialogElement>('#rv-approve').addEventListener('close', async () => {
    const d = $<HTMLDialogElement>('#rv-approve');
    if (d.returnValue !== 'ok' || !styleId) return;
    const note = readNote('rv-n');
    try {
      const r = await jobDb.execute({ op: 'approve_pattern_revision', style_id: styleId, change_note: $<HTMLTextAreaElement>('#rv-change').value, sample_notes: note ? [note] : [] }) as { number: number };
      host.message(`Revision ${r.number} approved.`);
      compare = { from: '', to: '' };
      chosen = false;
      renderStyles();
    } catch (e) { $('#rv-approve-error').textContent = errorText(e); d.showModal(); }
  });
  function openNote(): void {
    $<HTMLInputElement>('#rv-m-date').value = today(); fillSizes($<HTMLSelectElement>('#rv-m-size'));
    for (const id of ['#rv-m-by', '#rv-m-text']) $<HTMLInputElement>(id).value = '';
    $('#rv-note-error').textContent = '';
    $<HTMLDialogElement>('#rv-note').showModal();
  }
  $<HTMLDialogElement>('#rv-note').addEventListener('close', async () => {
    const d = $<HTMLDialogElement>('#rv-note');
    const latest = hist && [...hist.revisions].reverse().find(r => r.status === 'approved');
    if (d.returnValue !== 'ok' || !latest) return;
    const note = readNote('rv-m');
    if (!note) { $('#rv-note-error').textContent = 'Write the note.'; d.showModal(); return; }
    try { await jobDb.execute({ op: 'add_sample_note', revision_id: latest.id, note }); host.message('Sample note added.'); renderStyles(); }
    catch (e) { $('#rv-note-error').textContent = errorText(e); d.showModal(); }
  });

  // ---------------- History import ----------------
  let source: unknown = null, fileName = '';
  let legacyBrowserSource = false;
  let mapping: MigrationMapping = {};
  let preview: MigrationPreview | null = null;
  /** Why the chosen file cannot be imported, shown in the review area (C13-14: it used to vanish). */
  let previewError = '';
  const fileInput = $<HTMLInputElement>('#hi-file');
  $('#hi-choose').addEventListener('click', () => fileInput.click());
  fileInput.addEventListener('change', async () => {
    const f = fileInput.files?.[0]; fileInput.value = ''; if (!f) return;
    try {
      if (f.size > 50_000_000) throw new Error('Choose a file smaller than 50 MB.');
      // fix14b (C14-16): an 0.8 file with widths ten times too large: offer the corrected widths first.
      const fixed = await repairWidths(JSON.parse(await f.text()) as unknown, f.name);
      if (fixed === null) { host.message(`${f.name}: nothing was imported. Correct the roll widths in the file, or choose the file again and use the corrected widths.`, true); return; }
      source = fixed; fileName = f.name; mapping = {}; legacyBrowserSource = false;
      $('#hi-file-name').textContent = f.name;
      await runPreview();
    } catch (e) { previewError = `This file cannot be read: ${errorText(e)}`; preview = null; renderReview(); host.message(previewError, true); }
  });
  // fix14b (C14-59): work an 0.8 build kept in this browser, handed over by the first-start offer (upgrade.ts).
  window.addEventListener('beta-history-source', event => {
    const d = (event as CustomEvent<{ source: unknown; fileName: string }>).detail;
    source = d.source; fileName = d.fileName; mapping = {}; legacyBrowserSource = true;
    $('#hi-file-name').textContent = fileName;
    void runPreview();
  });
  function steps(n: number): void { root.querySelectorAll<HTMLElement>('.rv-steps [data-step]').forEach(s => s.classList.toggle('on', Number(s.dataset.step) <= n)); }
  async function runPreview(): Promise<void> {
    if (source == null) return;
    previewError = '';
    try { preview = await query<MigrationPreview>({ op: 'migration_preview', source, mapping, file_name: fileName }); }
    catch (e) { preview = null; previewError = `${fileName}: ${errorText(e)}`; host.message(previewError, true); }
    steps(preview ? 2 : 1);
    renderReview();
  }
  function counter(label: string, value: number | string, tone = ''): string { return `<div class="rv-counter ${tone}"><strong>${value}</strong><span>${esc(label)}</span></div>`; }
  function renderReview(): void {
    const box = $('#hi-review');
    box.hidden = !preview && !previewError;
    if (!preview) { box.innerHTML = previewError ? `<p class="notice error" role="alert" id="hi-error">${icon('alert')}${esc(previewError)}</p>` : ''; return; }
    const v = preview, c = v.counts, n = c.new ?? {};
    const needsFabric = v.blocking.some(b => b.includes('GSM'));
    // The fabric form above resolves the GSM rows; the table lists the rest.
    const reviewRows = v.items.filter(i => (i.action === 'review' || i.action === 'conflict') && !(i.kind === 'order' && /GSM/.test(i.message)));
    box.innerHTML = `
      ${v.already_imported ? `<p class="notice">${icon('check-circle')}This file was imported on ${esc(day(v.already_imported.at))} by ${esc(userText(v.already_imported.user))} (${v.already_imported.records} records). Importing it again changes nothing.</p>` : ''}
      <div class="rv-counters" role="list">
        ${counter('New orders', n.order ?? 0)}${counter('New lays', n.lay ?? 0)}${counter('Garments counted', c.garments, 'ok')}${counter('Garments issued', c.issued_garments)}
        ${counter('Kits not counted', c.uncounted_kits, c.uncounted_kits ? 'warn' : '')}${counter('Physical parts (not garments)', c.physical_parts, 'muted')}${counter('Already in database', c.already, 'muted')}
      </div>
      ${v.blocking.length ? `<div class="notice error" role="alert"><strong>${v.blocking.length} item${v.blocking.length === 1 ? '' : 's'} to resolve before import</strong><ul>${v.blocking.map(b => `<li>${esc(b)}</li>`).join('')}</ul></div>` : v.can_commit ? `<p class="notice ok-note">${icon('check-circle')}Ready. Import adds ${Object.values(n).reduce((a, b) => a + b, 0)} records in one step. If anything fails, nothing is changed.</p>` : ''}
      ${needsFabric || mapping.fabric ? `<fieldset class="rv-fabric"><legend>Fabric for new orders</legend><p class="rv-muted">Old floor backups have no fabric weight or price. Width and lay type come from the old lays.</p>
        <div class="fields"><label>Fabric name<input id="hi-f-name" value="${esc(mapping.fabric?.name ?? '')}" placeholder="Single jersey"></label><label>GSM<input id="hi-f-gsm" type="number" min="1" step="1" inputmode="numeric" value="${mapping.fabric?.gsm ?? ''}" required></label>
        <label>Price<input id="hi-f-price" type="number" min="0" step="0.01" inputmode="decimal" value="${mapping.fabric?.price ?? 0}"></label><label>Per<select id="hi-f-unit"><option value="per_m"${mapping.fabric?.price_unit !== 'per_kg' ? ' selected' : ''}>metre</option><option value="per_kg"${mapping.fabric?.price_unit === 'per_kg' ? ' selected' : ''}>kg</option></select></label></div></fieldset>` : ''}
      ${reviewRows.length ? `<section class="rv-block"><h3>Choose a mapping (${reviewRows.length})</h3><div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col">Kind</th><th scope="col">Old value</th><th scope="col">Problem</th><th scope="col">Choice</th></tr></thead><tbody>${reviewRows.map((i, k) => `<tr class="bad"><td>${esc(i.kind)}</td><th scope="row">${esc(i.source)}</th><td>${esc(i.message)}</td><td>${i.choices.length ? `<select data-map="${k}" aria-label="Choice for ${esc(i.source)}"><option value="">Choose…</option>${i.choices.map(ch => `<option value="${esc(ch)}">${esc(choiceLabel(ch))}</option>`).join('')}</select>` : '<span class="rv-muted">Fix the old file</span>'}</td></tr>`).join('')}</tbody></table></div></section>` : ''}
      ${v.kits.length ? `<section class="rv-block"><h3>Garment kits by lay and size</h3><p class="rv-muted">A kit is one garment: one size and sticker number with every part. Only complete kits are counted. Others stay in the original file as history.</p><div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col">Lay</th><th scope="col">Size</th><th scope="col" class="num">Complete (garments)</th><th scope="col" class="num">Incomplete</th><th scope="col" class="num">Unclear</th><th scope="col" class="num">Issued</th><th scope="col" class="num">Physical parts</th><th scope="col">Notes</th></tr></thead><tbody>${v.kits.map(k => `<tr class="${k.incomplete + k.unclear ? 'warn' : ''}"><th scope="row">${esc(k.lay)}</th><td>${esc(k.size)}</td><td class="num"><strong>${k.complete}</strong></td><td class="num">${k.incomplete || ''}</td><td class="num">${k.unclear || ''}</td><td class="num">${k.issued}</td><td class="num rv-muted">${k.physical_parts}</td><td>${esc(k.notes.join(' '))}</td></tr>`).join('')}</tbody></table></div>
        ${c.uncounted_kits ? `<label class="rv-check"><input type="checkbox" id="hi-accept"${mapping.accept_uncounted_kits ? ' checked' : ''}> Keep the ${c.uncounted_kits} incomplete or unclear kits as history only. They are not counted as garments.</label>` : ''}</section>` : ''}
      <details class="rv-block"><summary>All rows (${v.items.length})</summary><div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col">Kind</th><th scope="col">Old value</th><th scope="col">Action</th><th scope="col">Job database record</th><th scope="col">Note</th></tr></thead><tbody>${v.items.map(i => `<tr><td>${esc(i.kind)}</td><th scope="row">${esc(i.source)}</th><td><span class="st-tag ${{ add: 'ok', link: 'ok', already: '', skip: '', review: 'bad', conflict: 'bad' }[i.action]}">${esc(statusLabel(i.action))}</span></td><td>${esc(i.target ?? '—')}</td><td>${esc(i.message)}</td></tr>`).join('')}</tbody></table></div></details>
      <div class="rv-commit"><button type="button" id="hi-check">${icon('check')}Check again</button><button type="button" id="hi-import" class="primary"${v.can_commit ? '' : ' disabled'}>${icon('upload')}Import</button><span class="rv-muted">${v.can_commit ? 'One step. If anything fails, nothing is changed.' : v.already_imported ? 'Already imported.' : 'Resolve the items above first.'}</span></div>`;
    box.querySelectorAll<HTMLSelectElement>('[data-map]').forEach(sel => sel.addEventListener('change', () => {
      const item = reviewRows[Number(sel.dataset.map)]!; if (!sel.value) return;
      const key = item.kind === 'style' ? 'styles' : item.kind === 'order' ? 'orders' : 'lays';
      const source = item.kind === 'lay' ? item.source.split(' / ').pop()! : item.kind === 'record' ? item.source : item.source;
      mapping = { ...mapping, [key]: { ...(mapping[key] ?? {}), [source]: sel.value } };
      void runPreview();
    }));
    box.querySelector('#hi-accept')?.addEventListener('change', e => { mapping = { ...mapping, accept_uncounted_kits: (e.target as HTMLInputElement).checked }; void runPreview(); });
    box.querySelector('#hi-check')!.addEventListener('click', () => { readFabric(); void runPreview(); });
    box.querySelector('#hi-import')!.addEventListener('click', () => { void commit(); });
    box.querySelectorAll<HTMLInputElement | HTMLSelectElement>('.rv-fabric input, .rv-fabric select').forEach(i => i.addEventListener('change', () => { readFabric(); void runPreview(); }));
  }
  function choiceLabel(ch: string): string {
    if (ch === 'skip') return 'Skip (keep in the original file only)';
    if (ch === 'new') return 'Make a new record';
    if (ch === 'add') return 'Add anyway (keep both)';
    const r = project()?.records[ch];
    if (r?.kind === 'style') return `Style ${r.data.name}`;
    if (r?.kind === 'order') return `Order ${r.data.po_number} (${ch})`;
    return ch;
  }
  function readFabric(): void {
    const gsm = Number(root.querySelector<HTMLInputElement>('#hi-f-gsm')?.value);
    if (!root.querySelector('#hi-f-gsm')) return;
    mapping = { ...mapping, fabric: Number.isFinite(gsm) && gsm > 0 ? { name: root.querySelector<HTMLInputElement>('#hi-f-name')!.value.trim(), gsm, price: Number(root.querySelector<HTMLInputElement>('#hi-f-price')!.value) || 0, price_unit: root.querySelector<HTMLSelectElement>('#hi-f-unit')!.value as 'per_m' | 'per_kg' } : null };
  }
  async function commit(): Promise<void> {
    if (!preview?.can_commit || source == null) return;
    const btn = root.querySelector<HTMLButtonElement>('#hi-import')!; btn.disabled = true;
    try {
      const r = await jobDb.execute({ op: 'migration_commit', source, mapping, file_name: fileName, preview_key: preview.key }) as { batch?: string; added: number };
      steps(3);
      if (legacyBrowserSource) finishLegacyImport();
      host.message(`Imported ${r.added} records from ${fileName} in one step.`);
      await runPreview();
      renderBatches();
    } catch (e) { host.message(`Import stopped. Nothing was changed. ${errorText(e)}`, true); btn.disabled = false; }
  }
  function renderBatches(): void {
    const list = project()?.imports ?? [];
    $('#rv-count-history').textContent = list.length ? String(list.length) : '';
    $('#hi-batches').innerHTML = list.length ? `<div class="ir-scroll"><table class="ir-table"><thead><tr><th scope="col">File</th><th scope="col">Kind</th><th scope="col">Date</th><th scope="col">By</th><th scope="col" class="num">Records</th><th scope="col" class="num">Garments</th><th scope="col"><span class="sr-only">Original</span></th></tr></thead><tbody>${list.map((b, i) => `<tr><th scope="row">${esc(b.file_name || b.id)}</th><td>${b.source_kind === 'floor_backup' ? 'Floor records' : 'Job database'}</td><td>${esc(day(b.at))}</td><td>${esc(userText(b.user))}</td><td class="num">${b.record_ids.length}</td><td class="num">${b.summary?.garments ?? '—'}</td><td><button type="button" class="small" data-original="${i}">${icon('download')}Original file</button></td></tr>`).join('')}</tbody></table></div>` : `<p class="rv-empty">No old files imported yet.</p>`;
    $('#hi-batches').querySelectorAll<HTMLElement>('[data-original]').forEach(b => b.addEventListener('click', () => {
      const batch = list[Number(b.dataset.original)]!;
      void downloadFile(new Blob([JSON.stringify(batch.source, null, 1)], { type: 'application/json' }), batch.file_name || `${batch.id}.json`);
    }));
  }

  // ---------------- DXF check ----------------
  let dxf: { name: string; bytes: Uint8Array } | null = null, rul: { name: string; text: string } | null = null;
  let core: Promise<MarkerImportCore> | null = null;
  const dxfInput = $<HTMLInputElement>('#dx-file'), rulInput = $<HTMLInputElement>('#dx-rul');
  $('#dx-choose').addEventListener('click', () => dxfInput.click());
  $('#dx-rules').addEventListener('click', () => rulInput.click());
  dxfInput.addEventListener('change', async () => { const f = dxfInput.files?.[0]; dxfInput.value = ''; if (!f) return; dxf = { name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) }; await runCheck(); });
  rulInput.addEventListener('change', async () => { const f = rulInput.files?.[0]; rulInput.value = ''; if (!f) return; rul = { name: f.name, text: await f.text() }; if (dxf) await runCheck(); else names(); });
  $('#dx-run').addEventListener('click', () => { void runCheck(); });
  for (const id of ['#dx-units', '#dx-tol']) $(id).addEventListener('change', () => { if (dxf) void runCheck(); });
  function names(): void { $('#dx-names').textContent = [dxf?.name, rul?.name].filter(Boolean).join(' + '); $<HTMLButtonElement>('#dx-run').disabled = !dxf; }
  async function runCheck(): Promise<void> {
    names();
    if (!dxf) return;
    const out = $('#dx-out');
    out.innerHTML = `<p class="rv-muted" role="status">Checking ${esc(dxf.name)}…</p>`;
    try {
      core ??= loadMarkerImportCore().catch(e => { core = null; throw e; });
      const c = await core;
      if (!c.roundTrip) throw new Error('This app build has no round-trip check yet. Reload after updating the app.');
      const units = $<HTMLSelectElement>('#dx-units').value as Units;
      const tol = Math.max(0.001, Number($<HTMLInputElement>('#dx-tol').value) || 0.01);
      const rt = c.roundTrip(dxf.bytes, { units, pairs: true }, rul?.text, tol);
      out.innerHTML = `<section class="rv-block" aria-labelledby="dx-rep-h"><h3 id="dx-rep-h">Import report</h3>${importReportHtml(rt.report, dxf.name)}</section>
        <section class="rv-block" aria-labelledby="dx-rt-h"><h3 id="dx-rt-h">Round trip: read, write again in ${esc(rt.units)}, read again</h3>${roundTripHtml(rt)}</section>`;
      $('#rv-count-dxf').textContent = rt.ok ? '' : '!';
    } catch (e) { out.innerHTML = `<p class="notice error" role="alert">${esc(errorText(e))}</p>`; }
  }

  // ---------------- Activation ----------------
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === REVISE_SCREEN) { showTab(tab); } });
  jobDb.onChange(() => { if (!root.hidden && tab === 'revisions') renderStyles(); if (!root.hidden && tab === 'history') renderBatches(); });
  // Test browsers only: lets headless QA change a style's pattern without driving the whole Style flow.
  if (navigator.webdriver) (window as Window & { __betaJobDb?: typeof jobDb }).__betaJobDb = jobDb;
  return { show: showTab };
}
