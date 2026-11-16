/** Stock screen (stock10): rolls and remnants, guided return of measured ends, issue to a lay, best-fit stock for a
 * lay, remnant labels, multi-colour plans and authorized overcut.
 *
 * Every rule runs in Rust (beta-marker-jobdb stock.rs): free cloth, holds, shade, flaw transfer, best fit, overcut
 * limits, plan quantities and reconciliation. This module only collects input and draws the Rust answers.
 * Each dialog keeps one action ID while it is open, so a double tap or a retry after a lost reply is a replay in
 * Rust and never counts twice. Another tab's newer save makes this tab's write fail (revision check). */
import { localDateTimeText, userText } from '../dates';
import { acceptOverOrder, askDecision, isOverOrder } from '../library/corrections';
import { shortLength } from '../units-pref';
import { bySize } from '../sizes';
import { icon } from '../icons';
import './stock.css';
import { find } from '../screens';
import { changesPending, fabricShort, jobDb, type Order } from '../library/jobdb';
import { defaultPlanMarkers, MAX_PLAN_MARKERS, planMarkers } from './plan-markers';
import { END_ALLOWANCE_MM } from '../plan-defaults';
import { currentOrderId, setCurrentOrder } from '../library/context';
import { statusLabel, statusTag } from '../shell/explorer';
import { createDataTable, type DataTable } from '../table/datatable';
import type { Command } from '../jobdb/contract';
import type {
  PlanColourRow, PlanColoursInput, PlanColoursResult, Reconcile, ReconcileRow, ReturnResult, StockDefect, StockList, StockMovementRow, StockRow, Suggestion, Ticket,
} from './contract';

export const STOCK_SCREEN = 16;
/** Stock words a store keeper uses: on table, on hold, closed. */
// One label set in sentence case (C11-08); the unknown status is escaped (C11-60 note).
const STOCK_STATE: Record<string, [string, string]> = { available: ['In stock', 'ok'], reserved: ['On the table', 'info'], quarantined: ['On hold', 'bad'], consumed: ['Closed', ''] };
// fix13a (C13-23): a roll that failed four-point inspection is not "In stock": its cloth is not free.
const stockTag = (r: { status: string; inspection_failed?: boolean }): string => { const [text, tone] = r.status === 'available' && r.inspection_failed ? ['Failed inspection', 'bad'] : STOCK_STATE[r.status] ?? [statusLabel(r.status), '']; return `<span class="st-tag ${tone}">${esc(text)}</span>`; };
export interface StockHost { message(text: string, error?: boolean): void; go(index: number): void; openOrder(id: string): void }

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const m = (v: number) => `${(Math.round(v * 100) / 100).toFixed(2)} m`;
const n = (v: number) => v.toLocaleString('en-US');
const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e)).replace(/^Error:\s*/, '');
let seq = 0;
const newId = (kind: string) => `${kind}-${typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID().slice(0, 8) : `${Date.now().toString(36)}${++seq}`}`;
// int13 (C13-19): times in this computer's own time zone, not UTC.
const day = (ms: number | null) => localDateTimeText(ms);
/** The approver's name is remembered on this computer for the next approval. */
const APPROVER_KEY = 'beta-overcut-approver';
const savedApprover = (): string => { try { return localStorage.getItem(APPROVER_KEY) ?? ''; } catch { return ''; } };

/** Read-only Rust queries go straight to the database (no view refresh). Writes refresh every screen. */
async function read<T>(command: Command): Promise<T> {
  const db = jobDb.database();
  if (!db) throw new Error('The job database is still starting. Try again in a moment.');
  return await db.execute(command) as T;
}
const write = <T>(command: Command): Promise<T> => jobDb.execute(command) as Promise<T>;

type Tab = 'stock' | 'moves' | 'plan' | 'overcut';
const TABS: Array<{ key: Tab; label: string }> = [{ key: 'stock', label: 'Rolls and remnants' }, { key: 'moves', label: 'Movements' }, { key: 'plan', label: 'Colour plan' }, { key: 'overcut', label: 'Overcut and totals' }];
/** Label keys (English words in locales/en.json). */
const TAB_KEY: Record<Tab, string> = { stock: 'sk_tab_stock', moves: 'sk_tab_moves', plan: 'sk_tab_plan', overcut: 'sk_tab_overcut' };

export function installStock(parent: HTMLElement, host: StockHost) {
  parent.insertAdjacentHTML('beforeend', `<section id="screen-${STOCK_SCREEN}" class="screen stock" hidden aria-labelledby="screen-title">
    <p class="sr-only" data-screen-info>Rolls and remnants in stock: issue cloth to a lay, receive measured ends as remnants, give stock to lays, plan all colours of an order and approve overcut.</p>
    <div class="sk-head">
      <ul class="sk-kpis" id="sk-kpis" tabindex="0" aria-label="Free cloth by colour"></ul>
      <div class="sk-actions" role="toolbar" aria-label="Stock actions">
        <button type="button" id="sk-issue">${icon('arrow-right')}<span data-floor-label="sk_issue">Issue roll</span></button>
        <button type="button" id="sk-return" class="primary">${icon('undo')}<span data-floor-label="sk_return">Return an end</span></button>
        <button type="button" id="sk-allocate">${icon('target')}<span data-floor-label="sk_allocate">Stock for a lay</span></button>
      </div>
    </div>
    <div class="tabbar" role="tablist" aria-label="Stock">${TABS.map((t, i) => `<button type="button" role="tab" id="sk-tab-${t.key}" aria-controls="sk-panel" aria-selected="${i === 0}" tabindex="${i ? -1 : 0}" data-sk-tab="${t.key}"><span data-floor-label="${TAB_KEY[t.key]}">${esc(t.label)}</span></button>`).join('')}</div>
    <div id="sk-panel" class="sk-panel" role="tabpanel" aria-labelledby="sk-tab-stock"></div>
    <p class="sk-error notice error" id="sk-error" role="alert" hidden></p>

    <dialog id="sk-return-dialog" class="sk-dialog" aria-labelledby="sk-return-title"><form class="dialog-body" id="sk-return-form" novalidate>
      <h2 id="sk-return-title" data-floor-label="sk_return_title">Return an end to stock</h2>
      <fieldset class="sk-step"><legend><span class="sk-no">1</span>Roll on the cutting table</legend>
        <label>Roll<select id="skr-roll" required></select></label>
        <dl class="facts sk-facts" id="skr-facts"></dl></fieldset>
      <fieldset class="sk-step"><legend><span class="sk-no">2</span>Measure the end</legend>
        <label class="check"><input type="checkbox" id="skr-waste"> No usable end. Close the roll as waste.</label>
        <div class="fields" id="skr-measure">
          <label>Usable length (m)<input id="skr-length" type="number" inputmode="decimal" min="0.1" step="0.01" required></label>
          <label>Usable width (mm)<input id="skr-width" type="number" inputmode="numeric" min="1" step="1"></label>
          <label>New stock ID<input id="skr-id" autocomplete="off" spellcheck="false"></label></div></fieldset>
      <fieldset class="sk-step" id="skr-checks"><legend><span class="sk-no">3</span>Check the end</legend>
        <div class="sk-radio" role="radiogroup" aria-label="Shade">
          <label class="check"><input type="radio" name="skr-shade" value="yes" checked> Matches the shade card</label>
          <label class="sk-inline">Shade group<input id="skr-shade" autocomplete="off" spellcheck="false"></label>
          <label class="check"><input type="radio" name="skr-shade" value="no"> Not checked yet</label></div>
        <label class="check"><input type="checkbox" id="skr-inspected" checked> I inspected this end now</label>
        <div id="skr-flaws" class="sk-flaws" role="group" aria-label="New flaws on this end"></div>
        <button type="button" class="small" id="skr-add-flaw">${icon('plus')}Add a flaw</button>
        <p class="hint">Flaws already recorded on the roll move to the end automatically, at their new distance from the end's start.</p></fieldset>
      <p class="sk-outcome" id="skr-outcome" role="status"></p>
      <p class="error-text" id="skr-error" role="alert"></p>
      <div class="dialog-actions"><button type="button" data-close data-floor-label="sk_cancel">Cancel</button><button type="button" class="primary" id="skr-save" data-floor-label="sk_receive">Receive end</button></div></form>
      <div class="dialog-body" id="skr-done" hidden></div></dialog>

    <dialog id="sk-issue-dialog" class="sk-dialog" aria-labelledby="sk-issue-title"><form class="dialog-body" novalidate>
      <h2 id="sk-issue-title" data-floor-label="sk_issue_title">Issue a roll to the cutting table</h2>
      <label>Roll<select id="ski-roll"></select></label>
      <fieldset><legend>Lays that receive it</legend><div id="ski-lays" class="sk-checks"></div></fieldset>
      <p class="hint">The roll stays on the table until you return its end. A lay that receives cloth starts spreading.</p>
      <p class="error-text" id="ski-error" role="alert"></p>
      <div class="dialog-actions"><button type="button" data-close data-floor-label="sk_cancel">Cancel</button><button type="button" class="primary" id="ski-save" data-floor-label="sk_issue">Issue roll</button></div></form></dialog>

    <dialog id="sk-verify-dialog" class="sk-dialog" aria-labelledby="sk-verify-title"><form class="dialog-body" novalidate>
      <h2 id="sk-verify-title" data-floor-label="sk_verify_title">Check a held remnant</h2>
      <p id="skv-what"></p>
      <label>Shade group on the shade card<input id="skv-shade" autocomplete="off" spellcheck="false" required></label>
      <label class="check"><input type="checkbox" id="skv-inspected"> I inspected this end. Its flaw list is correct.</label>
      <label>Note<input id="skv-note" autocomplete="off"></label>
      <p class="error-text" id="skv-error" role="alert"></p>
      <div class="dialog-actions"><button type="button" data-close data-floor-label="sk_cancel">Cancel</button><button type="button" class="primary" id="skv-save" data-floor-label="sk_release">Release for lays</button></div></form></dialog>

    <dialog id="sk-alloc-dialog" class="sk-dialog wide" aria-labelledby="sk-alloc-title"><form class="dialog-body" novalidate>
      <h2 id="sk-alloc-title" data-floor-label="sk_alloc_title">Stock for a planned lay</h2>
      <label>Lay<select id="ska-lay"></select></label>
      <p class="notice" id="ska-text" role="status"></p>
      <div class="table-wrap"><table class="sk-mini" aria-label="Free pieces of this colour"><thead><tr><th scope="col">Use</th><th scope="col">Piece</th><th scope="col" class="num">Free</th><th scope="col" class="num">Holds passes</th><th scope="col">Shade</th><th scope="col" class="num">Passes to use</th></tr></thead><tbody id="ska-rows"></tbody></table></div>
      <p class="hint" id="ska-total"></p>
      <p class="error-text" id="ska-error" role="alert"></p>
      <div class="dialog-actions"><button type="button" data-close data-floor-label="sk_cancel">Cancel</button><button type="button" class="primary" id="ska-save" data-floor-label="sk_give">Give this stock to the lay</button></div></form></dialog>

    <dialog id="sk-label-dialog" class="sk-dialog" aria-labelledby="sk-label-title"><div class="dialog-body">
      <h2 id="sk-label-title" data-floor-label="sk_label_title">Stock label</h2>
      <div id="sk-label" class="sk-label"></div>
      <div class="dialog-actions"><button type="button" data-close>Close</button><button type="button" class="primary" id="sk-label-print">${icon('print')}<span data-floor-label="sk_print_label">Print label</span></button></div></div></dialog>
  </section>`);
  const root = find<HTMLElement>(`#screen-${STOCK_SCREEN}`)!;
  const $ = <T extends Element = HTMLElement>(s: string) => root.querySelector<T>(s)!;
  root.querySelectorAll<HTMLButtonElement>('dialog [data-close]').forEach(b => b.onclick = () => b.closest('dialog')!.close());
  root.querySelectorAll<HTMLFormElement>('dialog form').forEach(f => f.addEventListener('submit', event => { event.preventDefault(); f.querySelector<HTMLButtonElement>('.dialog-actions .primary')?.click(); }));
  let tab: Tab = 'stock', list: StockList | null = null;
  let planOrder: string | null = null;

  const showError = (e: unknown) => { const box = $('#sk-error'); box.textContent = errorText(e); box.hidden = false; };
  const clearError = () => { $('#sk-error').hidden = true; };
  /** Short fabric name; two groups with the same short name (rib 720 mm and rib 850 mm) also show their width. */
  const groupName = (id: string) => {
    const groups = new Map<string, { name: string; width: number }>();
    for (const o of jobDb.orders()) for (const f of o.fabricGroups) if (!groups.has(f.id)) groups.set(f.id, { name: fabricShort(f.name), width: f.widthMm });
    const g = groups.get(id); if (!g) return id;
    const twin = [...groups.entries()].some(([k, v]) => k !== id && v.name === g.name);
    return twin ? `${g.name} ${shortLength(g.width)}` : g.name;
  };

  // ----- Stock table -----
  let table: DataTable<StockRow> | undefined;
  function stockTable(): DataTable<StockRow> {
    table ??= createDataTable<StockRow>({
      id: 'sk-rows', caption: 'Rolls and remnants', exportName: 'stock', rowKey: r => r.id, initialSort: { key: 'id', dir: 'ascending' },
      empty: 'No rolls yet. Import a roll list (File › Import) or open the sample factory.',
      filters: [
        { key: 'status', label: 'Status', options: ['available', 'reserved', 'quarantined', 'consumed'], value: r => r.status },
        { key: 'kind', label: 'Kind', options: ['roll', 'remnant'], value: r => r.kind },
        { key: 'colour', label: 'Colour', options: [...new Set(list?.rows.map(r => r.colour) ?? [])].sort(), value: r => r.colour },
      ],
      columns: [
        { key: 'id', label: 'Stock ID', value: r => r.id, html: r => `<strong>${esc(r.id)}</strong>${r.kind === 'remnant' ? ` <span class="sk-badge" title="Returned end of ${esc(r.parent)}">end of ${esc(r.parent)}</span>` : ''}` },
        { key: 'colour', label: 'Colour', value: r => r.colour },
        { key: 'fabric', label: 'Fabric', value: r => groupName(r.fabric_group_id), wide: true },
        { key: 'shade', label: 'Shade', value: r => r.shade, html: r => r.shade === 'UNCHECKED' ? '<span class="warn-text">not checked</span>' : esc(r.shade) },
        { key: 'status', label: 'Status', value: r => r.status, html: r => `${stockTag(r)}${r.hold ? `<span class="sk-hold">${esc(r.hold)}</span>` : ''}` },
        { key: 'measured', label: 'Length', value: r => r.measured_m, html: r => esc(m(r.measured_m)), align: 'right' },
        { key: 'free', label: 'Free', value: r => r.free_m, html: r => r.free_m > 0 ? `<strong>${esc(m(r.free_m))}</strong>` : '—', align: 'right' },
        { key: 'allocated', label: 'In lays', value: r => r.allocated_m, html: r => r.allocated_m ? esc(m(r.allocated_m)) : '—', align: 'right', wide: true },
        { key: 'width', label: 'Width', value: r => r.width_mm, html: r => esc(shortLength(r.width_mm)), align: 'right', wide: true },
        { key: 'lays', label: 'Lays', value: r => r.lays.join(' '), wide: true },
        { key: 'flaws', label: 'Flaws', value: r => r.defects, align: 'right', wide: true },
      ],
      onOpen: r => void showLabel(r.id),
      rowMenu: r => [
        { label: 'Print label', run: () => void showLabel(r.id) },
        ...(r.status === 'available' && r.lays.length ? [{ label: 'Issue to the cutting table…', run: () => openIssue(r.id) }] : []),
        ...(r.on_table.length ? [{ label: 'Return the end…', run: () => openReturn(r.id) }] : []),
        ...(r.status === 'quarantined' && r.kind === 'remnant' ? [{ label: 'Check shade and inspection…', run: () => openVerify(r.id) }] : []),
        ...(r.parent ? [{ label: `Show parent ${r.parent}`, run: () => table?.select(r.parent!) }] : []),
      ],
    });
    return table;
  }
  let moves: DataTable<StockMovementRow> | undefined;
  function movesTable(): DataTable<StockMovementRow> {
    moves ??= createDataTable<StockMovementRow>({
      id: 'sk-moves', caption: 'Stock movements', exportName: 'stock-movements', rowKey: r => r.id, initialSort: { key: 'at', dir: 'descending' },
      empty: 'No stock movements yet.',
      filters: [{ key: 'kind', label: 'Kind', options: ['issue', 'return', 'waste', 'verify', 'allocate'], value: r => r.kind }],
      columns: [
        { key: 'at', label: 'Time', value: r => r.at, html: r => esc(day(r.at)) },
        { key: 'kind', label: 'Movement', value: r => r.kind, html: r => statusTag(r.kind) },
        { key: 'roll', label: 'Roll', value: r => r.roll_id },
        { key: 'remnant', label: 'New stock', value: r => r.remnant_id ?? '' },
        { key: 'length', label: 'Length', value: r => r.length_m, html: r => esc(m(r.length_m)), align: 'right' },
        { key: 'lays', label: 'Lays', value: r => r.lay_ids.join(' '), wide: true },
        { key: 'user', label: 'By', value: r => r.user },
        { key: 'note', label: 'Note', value: r => r.note, wide: true },
      ],
    });
    return moves;
  }

  async function refresh(): Promise<void> {
    if (root.hidden && !root.isConnected) return;
    try {
      list = await read<StockList>({ op: 'stock_list' });
      clearError();
    } catch (e) { list = null; showError(e); }
    renderKpis(); renderTab();
  }
  function renderKpis(): void {
    const box = $('#sk-kpis');
    if (!list) { box.innerHTML = ''; return; }
    const held = list.rows.filter(r => r.status === 'quarantined').length, onTable = list.rows.filter(r => r.on_table.length && r.status === 'reserved').length;
    const failed = list.rows.filter(r => r.status === 'available' && r.inspection_failed).length;
    const groups = list.free.filter(f => f.free_m > 0).sort((a, b) => a.colour.localeCompare(b.colour) || a.fabric_group_id.localeCompare(b.fabric_group_id));
    box.innerHTML = groups.map(f => `<li class="sk-kpi"><span class="sk-kpi-label">${esc(f.colour)} · ${esc(groupName(f.fabric_group_id))}</span><strong>${esc(m(f.free_m))}</strong><span class="sk-kpi-sub">free${f.remnants ? ` · ${f.remnants} remnant${f.remnants > 1 ? 's' : ''}` : ''}</span></li>`).join('')
      + `<li class="sk-kpi${onTable ? ' info' : ''}"><span class="sk-kpi-label">On the cutting table</span><strong>${onTable}</strong><span class="sk-kpi-sub">roll${onTable === 1 ? '' : 's'}</span></li>`
      + `<li class="sk-kpi${held ? ' warn' : ''}"><span class="sk-kpi-label">On hold</span><strong>${held}</strong><span class="sk-kpi-sub">need a check</span></li>`
      + (failed ? `<li class="sk-kpi warn"><span class="sk-kpi-label">Failed inspection</span><strong>${failed}</strong><span class="sk-kpi-sub">roll${failed === 1 ? '' : 's'}, not counted as free</span></li>` : '');
  }
  function renderTab(): void {
    const panel = $('#sk-panel');
    panel.setAttribute('aria-labelledby', `sk-tab-${tab}`);
    root.querySelectorAll<HTMLButtonElement>('[data-sk-tab]').forEach(b => { const on = b.dataset.skTab === tab; b.setAttribute('aria-selected', String(on)); b.tabIndex = on ? 0 : -1; });
    if (tab === 'stock') { const t = stockTable(); t.setRows(list?.rows ?? []); if (panel.firstElementChild !== t.element) panel.replaceChildren(t.element); return; }
    if (tab === 'moves') { const t = movesTable(); t.setRows(list?.movements ?? []); if (panel.firstElementChild !== t.element) panel.replaceChildren(t.element); return; }
    if (tab === 'plan') { renderPlan(panel); return; }
    void renderOvercut(panel);
  }
  root.querySelector('.tabbar')!.addEventListener('click', event => {
    const b = (event.target as Element).closest<HTMLButtonElement>('[data-sk-tab]'); if (!b) return;
    tab = b.dataset.skTab as Tab; renderTab();
  });
  root.querySelector('.tabbar')!.addEventListener('keydown', event => {
    const e = event as KeyboardEvent; if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return;
    e.preventDefault(); const i = TABS.findIndex(x => x.key === tab);
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? TABS.length - 1 : (i + (e.key === 'ArrowRight' ? 1 : -1) + TABS.length) % TABS.length;
    tab = TABS[next]!.key; renderTab(); $<HTMLButtonElement>(`#sk-tab-${tab}`).focus();
  });

  // ----- Issue -----
  let issueId = '';
  async function openIssue(roll?: string): Promise<void> {
    await refresh();
    if (!list) return;
    const rolls = list.rows.filter(r => r.status === 'available' && r.lays.length);
    const sel = $<HTMLSelectElement>('#ski-roll');
    sel.innerHTML = rolls.length ? rolls.map(r => `<option value="${esc(r.id)}">${esc(r.id)} · ${esc(r.colour)} · ${esc(m(r.measured_m))} · lays ${esc(r.lays.join(', '))}</option>`).join('') : '<option value="">No roll is planned for a lay</option>';
    if (roll) sel.value = roll;
    issueId = newId('issue'); $('#ski-error').textContent = '';
    issueLays(); $<HTMLDialogElement>('#sk-issue-dialog').showModal(); sel.focus();
  }
  function issueLays(): void {
    const r = list?.rows.find(x => x.id === $<HTMLSelectElement>('#ski-roll').value);
    const open = jobDb.lays().filter(l => r?.lays.includes(l.id) && ['planned', 'spreading', 'spread'].includes(l.status));
    $('#ski-lays').innerHTML = open.length ? open.map(l => `<label class="check"><input type="checkbox" value="${esc(l.id)}" checked> ${esc(l.id)} · ${esc(l.colour)} · ${n(l.plies)} plies · ${esc(l.status)}</label>`).join('') : '<p class="hint">No open lay uses this roll.</p>';
  }
  $('#ski-roll').addEventListener('change', () => { issueId = newId('issue'); issueLays(); });
  $('#ski-save').addEventListener('click', async () => {
    $('#ski-error').textContent = '';
    const roll = $<HTMLSelectElement>('#ski-roll').value;
    const lays = Array.from(root.querySelectorAll<HTMLInputElement>('#ski-lays input:checked'), i => i.value);
    try {
      try { await write({ op: 'stock_issue', id: issueId, roll_id: roll, lay_ids: lays }); }
      catch (e) {
        // fix15a (C15-01): cloth on the table starts the lay; Rust refuses a lay over the order unless a person decides.
        const text = e instanceof Error ? e.message : String(e); if (!isOverOrder(text)) throw e;
        const d = await acceptOverOrder(text); if (!d) throw e;
        await write({ op: 'stock_issue', id: issueId, roll_id: roll, lay_ids: lays, by: d.by, reason: d.reason });
      }
      $<HTMLDialogElement>('#sk-issue-dialog').close(); host.message(`Roll ${roll} is on the cutting table for lay ${lays.join(', ')}.`);
    } catch (e) { $('#ski-error').textContent = errorText(e); }
  });

  // ----- Return (guided) -----
  let returnId = '';
  const flawRow = (i: number) => `<div class="sk-flaw" data-flaw="${i}"><label>From end start (m)<input type="number" inputmode="decimal" min="0" step="0.01" data-f="along_m" value="0"></label>
    <label>From left edge (mm)<input type="number" inputmode="numeric" min="0" step="1" data-f="across_mm" value="0"></label>
    <label>Length (mm)<input type="number" inputmode="numeric" min="1" step="1" data-f="length_mm" value="20"></label>
    <label>Width (mm)<input type="number" inputmode="numeric" min="1" step="1" data-f="width_mm" value="20"></label>
    <label>Type<select data-f="defect_type"><option>hole</option><option>stain</option><option>slub</option><option>shade bar</option><option>other</option></select></label>
    <label>Points<select data-f="points"><option>1</option><option>2</option><option selected>3</option><option>4</option></select></label>
    <button type="button" class="icon-btn ghost" data-remove-flaw aria-label="Remove this flaw">${icon('trash')}</button></div>`;
  async function openReturn(roll?: string): Promise<void> {
    await refresh();
    if (!list) return;
    const rolls = list.rows.filter(r => r.on_table.length && r.status !== 'consumed');
    const sel = $<HTMLSelectElement>('#skr-roll');
    sel.innerHTML = rolls.length ? rolls.map(r => `<option value="${esc(r.id)}">${esc(r.id)} · ${esc(r.colour)} · lay ${esc(r.on_table.join(', '))}</option>`).join('') : '<option value="">No roll is on the cutting table. Issue a roll first.</option>';
    if (roll) sel.value = roll;
    returnId = newId('return');
    $<HTMLFormElement>('#sk-return-form').hidden = false; $('#skr-done').hidden = true;
    $('#skr-flaws').innerHTML = ''; $('#skr-error').textContent = '';
    $<HTMLInputElement>('#skr-waste').checked = false; $<HTMLInputElement>('#skr-inspected').checked = true;
    root.querySelector<HTMLInputElement>('input[name="skr-shade"][value="yes"]')!.checked = true;
    fillReturn(); $<HTMLDialogElement>('#sk-return-dialog').showModal(); sel.focus();
  }
  function fillReturn(): void {
    const r = list?.rows.find(x => x.id === $<HTMLSelectElement>('#skr-roll').value);
    // C12-30: one limit, from Rust, with its reason (the floor may have recorded a shorter return).
    const left = r ? (r.max_end_m ?? Math.max(0, r.measured_m - r.allocated_m)) : 0;
    // fix13a (C13-02): lays count what the floor measured; ends already received from this roll are shown apart.
    $('#skr-facts').innerHTML = r ? `<div><dt>Roll length</dt><dd>${esc(m(r.measured_m))}</dd></div><div><dt>Used by lays</dt><dd>${esc(m(r.used_m ?? r.allocated_m))}${r.used_m !== undefined && Math.abs(r.used_m - r.allocated_m) > 0.0005 ? `<small class="hint"> (measured on the floor; planned ${esc(m(r.allocated_m))})</small>` : ''}</dd></div>${r.ends_m ? `<div><dt>Ends already received</dt><dd>${esc(m(r.ends_m))}${r.remnants.length ? ` <small class="hint">(${esc(r.remnants.join(', '))})</small>` : ''}</dd></div>` : ''}<div><dt>End can be at most</dt><dd><strong>${esc(m(left))}</strong>${r.max_end_reason ? `<small class="hint"> (${esc(r.max_end_reason)})</small>` : ''}</dd></div><div><dt>Shade</dt><dd>${esc(r.shade)}</dd></div><div><dt>Flaws on roll</dt><dd>${r.defects}</dd></div>` : '';
    $<HTMLInputElement>('#skr-length').value = ''; $<HTMLInputElement>('#skr-length').max = String(Math.floor(left * 100) / 100);
    $<HTMLInputElement>('#skr-width').value = r ? String(r.width_mm) : '';
    $<HTMLInputElement>('#skr-id').value = ''; $<HTMLInputElement>('#skr-id').placeholder = r ? `${r.id}-R${r.remnants.length + 1}` : '';
    $<HTMLInputElement>('#skr-shade').value = r?.shade ?? '';
    outcome();
  }
  function outcome(): void {
    const waste = $<HTMLInputElement>('#skr-waste').checked;
    $('#skr-measure').hidden = waste; $('#skr-checks').hidden = waste;
    const shade = root.querySelector<HTMLInputElement>('input[name="skr-shade"]:checked')?.value === 'yes', inspected = $<HTMLInputElement>('#skr-inspected').checked;
    $<HTMLInputElement>('#skr-shade').disabled = !shade;
    $('#skr-outcome').textContent = waste ? 'The roll closes. Nothing goes back to stock.'
      : shade && inspected ? 'The end goes back to stock and can be used in lays at once.'
      : `The end goes on hold: ${!shade && !inspected ? 'shade and inspection are' : !shade ? 'shade is' : 'inspection is'} not checked. It cannot be used until someone checks it.`;
    $('#skr-save').textContent = waste ? 'Close roll' : 'Receive end';
  }
  $('#skr-roll').addEventListener('change', () => { returnId = newId('return'); fillReturn(); });
  $('#sk-return-form').addEventListener('change', () => outcome());
  $('#sk-return-form').addEventListener('input', event => { if ((event.target as Element).id !== 'skr-roll') returnId = returnId || newId('return'); });
  $('#skr-add-flaw').addEventListener('click', () => { const box = $('#skr-flaws'); box.insertAdjacentHTML('beforeend', flawRow(box.children.length)); box.lastElementChild?.querySelector<HTMLInputElement>('input')?.focus(); });
  $('#skr-flaws').addEventListener('click', event => { (event.target as Element).closest('[data-remove-flaw]')?.closest('.sk-flaw')?.remove(); });
  $('#skr-save').addEventListener('click', async () => {
    $('#skr-error').textContent = '';
    const roll = $<HTMLSelectElement>('#skr-roll').value, waste = $<HTMLInputElement>('#skr-waste').checked;
    const length = waste ? 0 : Number($<HTMLInputElement>('#skr-length').value);
    if (!roll) { $('#skr-error').textContent = 'Choose the roll that comes back from the table.'; return; }
    if (!waste && !(length > 0)) { $('#skr-error').textContent = 'Enter the measured usable length of the end in metres.'; $<HTMLInputElement>('#skr-length').focus(); return; }
    const shade = root.querySelector<HTMLInputElement>('input[name="skr-shade"]:checked')?.value === 'yes';
    const flaws: StockDefect[] = Array.from(root.querySelectorAll<HTMLElement>('#skr-flaws .sk-flaw'), (row, i) => {
      const v = (f: string) => row.querySelector<HTMLInputElement | HTMLSelectElement>(`[data-f="${f}"]`)!.value;
      // fix13a (C13-04): a new flaw is cut out at spreading until someone accepts it in Rolls.
      return { id: `new${i + 1}`, along_m: Number(v('along_m')), across_mm: Number(v('across_mm')), length_mm: Number(v('length_mm')), width_mm: Number(v('width_mm')), points: Number(v('points')), defect_type: v('defect_type'), action: 'cut_out' };
    });
    const width = Number($<HTMLInputElement>('#skr-width').value);
    try {
      const result = await write<ReturnResult>({ op: 'stock_return', id: returnId, roll_id: roll, length_m: length, remnant_id: $<HTMLInputElement>('#skr-id').value.trim() || null,
        width_mm: width > 0 ? width : null, shade_verified: shade, shade_group: shade ? $<HTMLInputElement>('#skr-shade').value.trim() || null : null,
        inspected: $<HTMLInputElement>('#skr-inspected').checked, new_defects: flaws, note: '' });
      returnDone(result);
    } catch (e) { $('#skr-error').textContent = errorText(e); }
  });
  function returnDone(r: ReturnResult): void {
    $<HTMLFormElement>('#sk-return-form').hidden = true;
    const box = $('#skr-done'); box.hidden = false;
    const ok = r.status === 'available';
    box.innerHTML = r.remnant_id
      ? `<h2>${ok ? icon('check-circle') : icon('alert')} ${esc(r.remnant_id)} ${ok ? 'is in stock' : 'is on hold'}</h2>
        <p>${esc(m(r.length_m ?? 0))} received from roll ${esc(r.roll_id)}. ${r.roll_closed === false ? `Roll ${esc(r.roll_id)} stays open: ${esc(m(r.left_on_roll_m ?? 0))} is still on it. Receive that as another end when it comes back, or close the roll.` : `Roll ${esc(r.roll_id)} is closed.`}${r.hold ? ` ${esc(r.hold)} Check it before use.` : ''}</p>
        <p class="hint">${r.defects_moved?.length ? `Flaws moved to the end: ${esc(r.defects_moved.join(', '))}. ` : 'No recorded flaw lies in this end. '}${r.defects_dropped?.length ? `Left in the used cloth: ${esc(r.defects_dropped.join(', '))}.` : ''}</p>
        <div class="dialog-actions"><button type="button" data-done>Done</button><button type="button" class="primary" data-label="${esc(r.remnant_id)}">${icon('print')}Print label</button></div>`
      : `<h2>${icon('check-circle')} Roll ${esc(r.roll_id)} is closed</h2><p>No usable end came back.</p><div class="dialog-actions"><button type="button" class="primary" data-done>Done</button></div>`;
    box.querySelector<HTMLButtonElement>('[data-label], [data-done]')?.focus();
    host.message(r.remnant_id ? `End ${r.remnant_id} received from ${r.roll_id}${ok ? '.' : ': on hold until checked.'}${r.roll_closed === false ? ` ${r.roll_id} still has ${m(r.left_on_roll_m ?? 0)}.` : ''}` : `Roll ${r.roll_id} closed as waste.`);
  }
  $('#skr-done').addEventListener('click', event => {
    const t = event.target as Element;
    const label = t.closest<HTMLElement>('[data-label]')?.dataset.label;
    if (label) { $<HTMLDialogElement>('#sk-return-dialog').close(); void showLabel(label); }
    if (t.closest('[data-done]')) $<HTMLDialogElement>('#sk-return-dialog').close();
  });

  // ----- Verify a held remnant -----
  let verifyId = '', verifyRoll = '';
  function openVerify(roll: string): void {
    const r = list?.rows.find(x => x.id === roll); if (!r) return;
    verifyRoll = roll; verifyId = newId('verify');
    $('#skv-what').textContent = `${r.id}: ${m(r.measured_m)} of ${r.colour}, end of ${r.parent}. ${r.hold ?? ''}`;
    const parent = list?.rows.find(x => x.id === r.parent);
    $<HTMLInputElement>('#skv-shade').value = parent?.shade ?? ''; $<HTMLInputElement>('#skv-inspected').checked = false; $<HTMLInputElement>('#skv-note').value = '';
    $('#skv-error').textContent = ''; $<HTMLDialogElement>('#sk-verify-dialog').showModal(); $<HTMLInputElement>('#skv-shade').focus();
  }
  $('#skv-save').addEventListener('click', async () => {
    $('#skv-error').textContent = '';
    if (!$<HTMLInputElement>('#skv-inspected').checked) { $('#skv-error').textContent = 'Inspect the end first, then tick the box.'; return; }
    try {
      await write({ op: 'stock_verify', id: verifyId, roll_id: verifyRoll, shade_group: $<HTMLInputElement>('#skv-shade').value.trim(), note: $<HTMLInputElement>('#skv-note').value.trim() });
      $<HTMLDialogElement>('#sk-verify-dialog').close(); host.message(`${verifyRoll} is checked and free for lays.`);
    } catch (e) { $('#skv-error').textContent = errorText(e); }
  });

  // ----- Stock for a lay (best fit) -----
  let allocId = '', suggestion: Suggestion | null = null;
  function openAllocate(lay?: string): void {
    const lays = jobDb.lays().filter(l => l.status === 'planned' && !['complete', 'archived', 'cancelled'].includes(jobDb.order(l.orderId)?.status ?? ''));
    const sel = $<HTMLSelectElement>('#ska-lay');
    sel.innerHTML = lays.length ? lays.map(l => `<option value="${esc(l.id)}">${esc(l.id)} · ${esc(l.colour)} · ${n(l.plies)} plies${l.rolls.length ? ' · has stock' : ''}</option>`).join('') : '<option value="">No planned lay</option>';
    if (lay) sel.value = lay;
    $('#ska-error').textContent = ''; $<HTMLDialogElement>('#sk-alloc-dialog').showModal(); sel.focus();
    void suggest();
  }
  async function suggest(): Promise<void> {
    const lay = $<HTMLSelectElement>('#ska-lay').value; allocId = newId('alloc');
    $('#ska-rows').innerHTML = ''; $('#ska-text').textContent = lay ? 'Finding the best fit…' : 'There is no planned lay.'; suggestion = null;
    if (!lay) return;
    try { suggestion = await read<Suggestion>({ op: 'stock_suggest', lay_id: lay }); } catch (e) { $('#ska-text').textContent = errorText(e); return; }
    const s = suggestion;
    $('#ska-text').textContent = `${s.text} The lay needs ${s.passes} passes of ${m(s.pass_m)} = ${m(s.need_m)}.`;
    $('#ska-text').className = `notice${s.kind ? '' : ' warn'}`;
    const chosen = new Map(s.allocations.map(a => [a.roll_id, Math.round(a.length_m / s.pass_m)]));
    $('#ska-rows').innerHTML = s.pieces.length ? s.pieces.map(p => `<tr><td><input type="checkbox" data-piece="${esc(p.roll_id)}" aria-label="Use ${esc(p.roll_id)}"${chosen.has(p.roll_id) ? ' checked' : ''}></td>
      <th scope="row">${esc(p.roll_id)}${p.remnant ? ' <span class="sk-badge">remnant</span>' : ''}</th><td class="num">${esc(m(p.free_m))}</td><td class="num">${p.passes}</td><td>${esc(p.shade)}</td>
      <td class="num"><input type="number" min="1" max="${p.passes}" step="1" inputmode="numeric" class="sk-passes" data-passes="${esc(p.roll_id)}" value="${chosen.get(p.roll_id) ?? Math.min(p.passes, s.passes)}" aria-label="Passes from ${esc(p.roll_id)}"></td></tr>`).join('')
      : `<tr><td colspan="6" class="hint">No free ${esc(s.colour)} stock of this fabric.</td></tr>`;
    allocTotal();
  }
  function allocTotal(): void {
    if (!suggestion) return;
    const passes = Array.from(root.querySelectorAll<HTMLInputElement>('#ska-rows [data-piece]:checked'), c => Number(root.querySelector<HTMLInputElement>(`[data-passes="${CSS.escape(c.dataset.piece!)}"]`)?.value) || 0).reduce((a, b) => a + b, 0);
    $('#ska-total').textContent = `Chosen: ${passes} of ${suggestion.passes} passes (${m(passes * suggestion.pass_m)} of ${m(suggestion.need_m)}).`;
  }
  $('#ska-lay').addEventListener('change', () => void suggest());
  $('#ska-rows').addEventListener('input', () => allocTotal());
  $('#ska-save').addEventListener('click', async () => {
    $('#ska-error').textContent = '';
    if (!suggestion) return;
    const s = suggestion;
    const allocations = Array.from(root.querySelectorAll<HTMLInputElement>('#ska-rows [data-piece]:checked'), c => ({ roll_id: c.dataset.piece!, length_m: (Number(root.querySelector<HTMLInputElement>(`[data-passes="${CSS.escape(c.dataset.piece!)}"]`)?.value) || 0) * s.pass_m }));
    try {
      await write({ op: 'stock_allocate', id: allocId, lay_id: s.lay_id, allocations });
      $<HTMLDialogElement>('#sk-alloc-dialog').close(); host.message(`Lay ${s.lay_id} now has ${allocations.map(a => a.roll_id).join(', ') || 'no stock'}.`);
    } catch (e) { $('#ska-error').textContent = errorText(e); }
  });

  // ----- Label -----
  async function showLabel(id: string): Promise<void> {
    try {
      const t = await read<Ticket>({ op: 'stock_ticket', roll_id: id });
      const tick = (ok: boolean, what: string) => `<li class="${ok ? 'ok' : 'bad'}">${ok ? '✓' : '✗'} ${esc(what)}</li>`;
      $('#sk-label').innerHTML = `<div class="sk-label-qr">${t.qr_svg}</div>
        <div class="sk-label-body"><p class="sk-label-kind">${t.kind === 'remnant' ? `REMNANT · end of ${esc(t.parent)}` : 'ROLL'}</p>
        <p class="sk-label-id">${esc(t.id)}</p>
        <p class="sk-label-main">${esc(t.colour)} · ${esc(groupName(t.fabric_group_id))}</p>
        <dl><div><dt>Length</dt><dd>${esc(m(t.length_m))}</dd></div><div><dt>Width</dt><dd>${n(t.width_mm)} mm</dd></div><div><dt>Dye lot</dt><dd>${esc(t.dye_lot)}</dd></div><div><dt>Shade</dt><dd>${t.shade === 'UNCHECKED' ? 'NOT CHECKED' : esc(t.shade)}</dd></div></dl>
        <ul class="sk-label-checks">${tick(t.shade_checked, 'Shade checked')}${tick(t.inspected, 'Inspected')}</ul>
        ${t.status === 'quarantined' ? '<p class="sk-label-hold">ON HOLD · DO NOT CUT</p>' : ''}
        <p class="sk-label-flaws">${t.defects.length ? `Flaws: ${t.defects.map(d => `${esc(d.type)} at ${(Math.round(d.along_m * 100) / 100).toFixed(2)} m, ${n(d.across_mm)} mm from left`).join('; ')}` : 'No recorded flaws'}</p></div>`;
      $<HTMLDialogElement>('#sk-label-dialog').showModal(); $<HTMLButtonElement>('#sk-label-print').focus();
    } catch (e) { host.message(`Label not made: ${errorText(e)}`, true); }
  }
  $('#sk-label-print').addEventListener('click', () => {
    document.body.classList.add('sk-printing');
    const done = () => { document.body.classList.remove('sk-printing'); window.removeEventListener('afterprint', done); };
    window.addEventListener('afterprint', done); window.print(); setTimeout(done, 1500);
  });

  // ----- Colour plan -----
  let planId = '', planKey = '', planResult: PlanColoursResult | null = null;
  let planRenderedKey = '', planRenderedOrder = '', previewKey = '', previewView = '';  
  const orderOf = () => jobDb.order(planOrder ?? currentOrderId() ?? '') ?? jobDb.orders()[0];
  function orderSelect(o: Order | undefined): string {
    return `<label>Order<select id="skp-order">${jobDb.orders().map(x => `<option value="${esc(x.id)}"${x.id === o?.id ? ' selected' : ''}>${esc(x.po)} · ${esc(jobDb.style(x.styleId)?.name ?? x.styleId)}</option>`).join('')}</select></label>`;
  }
  function renderPlan(panel: HTMLElement): void {
    const o = orderOf();
    if (!o) { panel.innerHTML = '<p class="notice">No orders yet. Make an order first, or open the sample factory.</p>'; return; }
    // fix13a (C13-07): every approved marker of the style, including those Make cut plan made; a plan's copy of
    // a reused marker is listed once. All markers of the chosen fabric start checked.
    const markers = planMarkers(jobDb.markers(), o.styleId);
    const viewKey = JSON.stringify([o.id, o.styleId, o.status, o.fabricGroups, o.quantities, markers.map(m => [m.id, m.name, m.version, m.status])]);
    // A stock query may finish after the person chooses a fabric. Keep the live form when
    // its order and marker choices did not change; a redraw must not put Main back over Rib.
    if (planRenderedKey === viewKey && panel.querySelector('#skp-preview')) { if (planResult) drawPlan(planResult); return; }
    const keep = planRenderedOrder === o.id && panel.querySelector('#skp-preview') ? {
      group: panel.querySelector<HTMLSelectElement>('#skp-group')!.value,
      plies: panel.querySelector<HTMLInputElement>('#skp-plies')!.value,
      end: panel.querySelector<HTMLInputElement>('#skp-end')!.value,
      stock: panel.querySelector<HTMLInputElement>('#skp-stock')!.checked,
      markers: new Map(Array.from(panel.querySelectorAll<HTMLInputElement>('#skp-markers input'), e => [e.value, e.checked])),
      colours: new Map(Array.from(panel.querySelectorAll<HTMLInputElement>('#skp-colours input'), e => [e.value, e.checked])),
      focus: document.activeElement?.id,
    } : null;
    const group = o.fabricGroups.find(g => g.id === keep?.group) ?? o.fabricGroups[0];
    const checked = keep ? new Set([...keep.markers].filter(([, on]) => on).map(([id]) => id)) : defaultPlanMarkers(markers, group?.id);
    panel.innerHTML = `<div class="sk-plan">
      <section class="panel" aria-labelledby="skp-title"><header class="panel-head"><h2 id="skp-title" data-floor-label="skp_title">Plan all colours of one order</h2><span class="hint" data-floor-label="skp_hint">One action makes a separate plan and lays for each colour, with its own stock.</span></header>
      <div class="sk-form">
        <div class="fields">${orderSelect(o)}
          <label>Fabric<select id="skp-group">${o.fabricGroups.map(f => `<option value="${esc(f.id)}"${f.id === group?.id ? ' selected' : ''}>${esc(fabricShort(f.name))} · ${esc(shortLength(f.widthMm))}</option>`).join('')}</select></label>
          <label>Most plies in one lay<input id="skp-plies" type="number" inputmode="numeric" min="1" max="10000" step="1" value="60"></label>
          <label>Allowance at each end (mm)<input id="skp-end" type="number" inputmode="decimal" min="0" max="1000" step="any" value="${END_ALLOWANCE_MM}"></label>
          <label class="check sk-usestock"><input type="checkbox" id="skp-stock" checked> Give stock to the new lays</label></div>
        <fieldset><legend>Approved markers of this style (up to ${MAX_PLAN_MARKERS})</legend><div class="sk-checks" id="skp-markers">${markers.length ? markers.map(mk => `<label class="check"><input type="checkbox" value="${esc(mk.id)}" data-group="${esc(mk.fabricGroup)}"${checked.has(mk.id) ? ' checked' : ''}> ${esc(mk.name)} · ${esc(Object.entries(mk.ratio).sort(([a], [b]) => bySize(a, b)).map(([s, v]) => `${s}:${v}`).join(' '))} · ${esc(m(mk.lengthMm / 1000))} · ${esc(jobDb.order(mk.orderId)?.po ?? '')}</label>`).join('') : '<p class="hint">No approved marker for this style. Approve a marker first.</p>'}</div></fieldset>
        <fieldset><legend>Colours</legend><div class="sk-checks" id="skp-colours">${o.colours.map(c => `<label class="check"><input type="checkbox" value="${esc(c)}" checked> ${esc(c)} · ${n(Object.values(o.quantities[c] ?? {}).reduce((a, b) => a + b, 0))} ordered</label>`).join('')}</div></fieldset>
        <div class="sk-plan-actions"><button type="button" id="skp-preview">${icon('eye')}<span data-floor-label="skp_preview">Preview</span></button><button type="button" class="primary" id="skp-save" disabled>${icon('check')}<span data-floor-label="skp_save">Save plans</span></button><span class="hint" id="skp-state" role="status"></span></div>
        <p class="error-text" id="skp-error" role="alert"></p></div></section>
      <div id="skp-result"></div></div>`;
    planRenderedKey = viewKey; planRenderedOrder = o.id;
    if (keep) {
      panel.querySelector<HTMLInputElement>('#skp-plies')!.value = keep.plies;
      panel.querySelector<HTMLInputElement>('#skp-end')!.value = keep.end;
      panel.querySelector<HTMLInputElement>('#skp-stock')!.checked = keep.stock;
      panel.querySelectorAll<HTMLInputElement>('#skp-colours input').forEach(e => { e.checked = keep.colours.get(e.value) ?? false; });
      if (keep.focus) panel.querySelector<HTMLElement>('#' + CSS.escape(keep.focus))?.focus({ preventScroll: true });
    }
    if (planResult && planResult.order_id === o.id) drawPlan(planResult);
  }
  function planInput(dry: boolean): PlanColoursInput {
    const panel = $('#sk-panel');
    const input: PlanColoursInput = {
      id: '', order_id: panel.querySelector<HTMLSelectElement>('#skp-order')!.value, fabric_group_id: panel.querySelector<HTMLSelectElement>('#skp-group')!.value,
      marker_ids: Array.from(panel.querySelectorAll<HTMLInputElement>('#skp-markers input:checked'), i => i.value),
      max_plies: Number(panel.querySelector<HTMLInputElement>('#skp-plies')!.value) || 0,
      colours: Array.from(panel.querySelectorAll<HTMLInputElement>('#skp-colours input:checked'), i => i.value),
      use_stock: panel.querySelector<HTMLInputElement>('#skp-stock')!.checked, dry_run: dry,
      end_allowance_mm: Number(panel.querySelector<HTMLInputElement>('#skp-end')?.value ?? END_ALLOWANCE_MM),
    };
    const key = JSON.stringify({ ...input, dry_run: false });
    if (key !== planKey) { planKey = key; planId = newId('MC'); }
    input.id = planId;
    return input;
  }
  const planSettingsKey = (input: PlanColoursInput) => JSON.stringify({ ...input, id: '', dry_run: true });
  async function runPlan(dry: boolean): Promise<void> {
    if (changesPending()) {
      const state = $('#sk-panel').querySelector('#skp-state'); if (state) state.textContent = 'Waiting for the order changes to save...';
      while (changesPending()) await new Promise<void>(resolve => setTimeout(resolve, 20));
    }
    if (tab !== 'plan' || root.hidden || !root.isConnected) return;
    const panel = $('#sk-panel'), err = panel.querySelector('#skp-error')!;
    err.textContent = '';
    const input = planInput(dry), settingsKey = planSettingsKey(input), viewKey = planRenderedKey;
    if (!dry && (previewKey !== settingsKey || previewView !== viewKey)) { err.textContent = 'Preview the current settings before saving.'; return; }
    if (!input.marker_ids.length) { err.textContent = 'Choose at least one approved marker.'; return; }
    if (input.marker_ids.length > MAX_PLAN_MARKERS) { err.textContent = `Choose at most ${MAX_PLAN_MARKERS} markers.`; return; }
    if (!input.colours?.length) { err.textContent = 'Choose at least one colour.'; return; }
    panel.querySelector('#skp-state')!.textContent = dry ? 'Calculating…' : 'Saving…';
    try {
      const command = { op: 'plan_colours', ...input } as Command;
      const result = dry ? await read<PlanColoursResult>(command) : await write<PlanColoursResult>(command);
      if (tab !== 'plan' || !panel.querySelector('#skp-save')) return;
      if (dry && (viewKey !== planRenderedKey || settingsKey !== planSettingsKey(planInput(true)))) {
        previewKey = ''; panel.querySelector<HTMLButtonElement>('#skp-save')!.disabled = true;
        panel.querySelector('#skp-state')!.textContent = 'Settings changed. Preview again.'; return;
      }
      planResult = result;
      if (dry) { previewKey = settingsKey; previewView = viewKey; }
      drawPlan(planResult);
      const state = panel.querySelector('#skp-state');
      if (state) state.textContent = dry ? 'Preview only. Nothing is saved yet.' : planResult.saved || planResult.replay ? `Saved: ${planResult.colours.filter(c => c.plan_id).length} colour plans.` : 'Nothing new to plan.';
      const save = panel.querySelector<HTMLButtonElement>('#skp-save'); if (save) save.disabled = !dry || !planResult.colours.some(c => c.planned_now > 0);
      if (!dry) { host.message(planResult.saved ? `${planResult.po}: ${n(planResult.totals.planned_now ?? 0)} garments planned in ${planResult.totals.lays} lays.` : `${planResult.po}: nothing new to plan.`); planKey = ''; }
    } catch (e) {
      err.textContent = errorText(e);
      const state = panel.querySelector('#skp-state'); if (state) state.textContent = '';
    }
  }
  function drawPlan(r: PlanColoursResult): void {
    const box = $('#sk-panel').querySelector<HTMLElement>('#skp-result'); if (!box) return;
    const row = (c: PlanColourRow) => `<tr><th scope="row">${esc(c.colour)}</th><td class="num">${n(c.ordered)}</td><td class="num">${n(c.approved_overcut)}</td><td class="num">${n(c.planned_before)}</td><td class="num"><strong>${n(c.planned_now)}</strong></td>
      <td class="num">${c.short ? `<span class="warn-text">${n(c.short)}</span>` : '0'}</td><td class="num">${c.over ? n(c.over) : '0'}</td><td class="num">${c.lays.length}</td><td class="num">${esc(m(c.fabric_m))}</td>
      <td class="num">${esc(m(c.allocated_m))}</td><td class="num">${c.stock_short_m > 0 ? `<span class="warn-text">${esc(m(c.stock_short_m))}</span>` : '—'}</td></tr>`;
    const t = r.totals;
    box.innerHTML = `<section class="panel" aria-labelledby="skp-res-title"><header class="panel-head"><h2 id="skp-res-title">${r.dry_run ? 'Preview' : 'Saved plans'} · ${esc(r.po)}</h2><span class="hint">Totals per colour from Rust. Overcut is only used where it is approved.</span></header>
      ${r.problems.length ? `<div class="notice warn"><ul>${r.problems.map(p => `<li>${esc(p)}</li>`).join('')}</ul></div>` : ''}
      <div class="table-wrap"><table class="sk-mini sk-plan-table" aria-labelledby="skp-res-title"><thead><tr><th scope="col">Colour</th><th scope="col" class="num">Ordered</th><th scope="col" class="num">Overcut approved</th><th scope="col" class="num">Already planned</th><th scope="col" class="num">Planned now</th><th scope="col" class="num">Short</th><th scope="col" class="num">Over order</th><th scope="col" class="num">Lays</th><th scope="col" class="num">Fabric</th><th scope="col" class="num">Stock given</th><th scope="col" class="num">Stock short</th></tr></thead>
      <tbody>${r.colours.map(row).join('')}</tbody>
      <tfoot><tr><th scope="row">Total</th><td class="num">${n(t.ordered ?? 0)}</td><td class="num">${n(t.approved_overcut ?? 0)}</td><td class="num">${n(t.planned_before ?? 0)}</td><td class="num"><strong>${n(t.planned_now ?? 0)}</strong></td><td class="num">${n(t.short ?? 0)}</td><td class="num">${n(t.over ?? 0)}</td><td class="num">${n(t.lays ?? 0)}</td><td class="num">${esc(m(t.fabric_m ?? 0))}</td><td class="num">${esc(m(t.allocated_m ?? 0))}</td><td class="num">${esc(m(t.stock_short_m ?? 0))}</td></tr></tfoot></table></div>
      ${r.colours.filter(c => c.lays.length).map(c => `<details class="sk-detail"><summary>${esc(c.colour)}: ${c.lays.length} lay${c.lays.length > 1 ? 's' : ''}, sizes and stock</summary>
        <table class="sk-mini"><caption class="sr-only">${esc(c.colour)} sizes</caption><thead><tr><th scope="col">Size</th><th scope="col" class="num">Ordered</th><th scope="col" class="num">Overcut approved</th><th scope="col" class="num">Planned</th><th scope="col" class="num">Short</th><th scope="col" class="num">Over</th></tr></thead>
        <tbody>${c.sizes.map(s => `<tr><th scope="row">${esc(s.size)}</th><td class="num">${s.ordered}</td><td class="num">${s.approved_overcut}</td><td class="num">${s.planned}</td><td class="num">${s.short}</td><td class="num">${s.over}</td></tr>`).join('')}</tbody></table>
        <table class="sk-mini"><caption class="sr-only">${esc(c.colour)} lays</caption><thead><tr><th scope="col">Lay</th><th scope="col">Marker</th><th scope="col" class="num">Plies</th><th scope="col" class="num">Fabric</th><th scope="col">Stock</th></tr></thead>
        <tbody>${c.lays.map(l => `<tr><th scope="row">${esc(l.id)}</th><td>${esc(l.marker)}</td><td class="num">${l.plies}</td><td class="num">${esc(m(l.fabric_m))}</td><td>${l.rolls.length ? l.rolls.map(u => `${esc(u.roll_id)} (${esc(m(u.length_m))})`).join(', ') : r.dry_run ? '—' : '<span class="warn-text">no stock in one shade</span>'}</td></tr>`).join('')}</tbody></table></details>`).join('')}
      ${!r.dry_run && (r.saved || r.replay) ? `<p><button type="button" class="small" data-open-order="${esc(r.order_id)}">${icon('file')}Open order ${esc(r.po)}</button></p>` : ''}</section>`;
  }

  // ----- Overcut and totals -----
  let overcutId = '', overcutRender = 0;
  /** Form values survive a redraw (a save elsewhere redraws this tab). */
  let overcutForm: Record<string, string> = {};
  async function renderOvercut(panel: HTMLElement): Promise<void> {
    const o = orderOf();
    if (!o) { panel.innerHTML = '<p class="notice">No orders yet.</p>'; return; }
    const token = ++overcutRender;
    for (const k of ['colour', 'size', 'qty', 'reason', 'by']) { const e = panel.querySelector<HTMLInputElement>(`#sko-${k}`); if (e) overcutForm[k] = e.value; }
    if (!panel.querySelector('#sko-approve')) panel.innerHTML = `<p class="hint">Loading totals…</p>`;
    let rec: Reconcile;
    try { rec = await read<Reconcile>({ op: 'reconcile', order_id: o.id }); } catch (e) { panel.innerHTML = `<p class="notice error">${esc(errorText(e))}</p>`; return; }
    if (tab !== 'overcut' || token !== overcutRender) return;
    for (const k of ['colour', 'size', 'qty', 'reason', 'by']) { const e = panel.querySelector<HTMLInputElement>(`#sko-${k}`); if (e) overcutForm[k] = e.value; }
    const error = panel.querySelector('#sko-error')?.textContent ?? '';
    overcutId = newId('overcut');
    const tone = (s: ReconcileRow['status']) => s === 'ok' ? 'ok' : s === 'short' ? 'warn' : 'bad';
    const t = rec.totals;
    panel.innerHTML = `<div class="sk-plan">
      <section class="panel" aria-labelledby="sko-title"><header class="panel-head"><h2 id="sko-title"><span data-floor-label="sko_title">Ordered, planned, cut and issued</span> · ${esc(rec.po)}</h2>${orderSelect(o)}</header>
      ${rec.problems.length ? `<div class="notice error"><ul>${rec.problems.map(p => `<li>${esc(p)}</li>`).join('')}</ul></div>` : `<p class="notice">All colours and sizes are within the order plus approved overcut.</p>`}
      <ul class="sk-kpis inline" aria-label="Order totals">${([['Ordered', t.ordered], ['Overcut approved', t.approved_overcut], ['Planned', t.planned], ['Cut', t.cut], ['Issued', t.issued], ['Planned over order', t.overcut_planned]] as const).map(([l, v]) => `<li class="sk-kpi"><span class="sk-kpi-label">${l}</span><strong>${n(v ?? 0)}</strong></li>`).join('')}</ul>
      <div class="table-wrap"><table class="sk-mini" aria-label="Totals by colour and size"><thead><tr><th scope="col">Colour</th><th scope="col">Size</th><th scope="col" class="num">Ordered</th><th scope="col" class="num">Overcut approved</th><th scope="col" class="num">Allowed</th><th scope="col" class="num">Planned</th><th scope="col" class="num">Spread</th><th scope="col" class="num">Cut</th><th scope="col" class="num">Issued</th><th scope="col">Status</th></tr></thead>
      <tbody>${rec.rows.map(r => `<tr><th scope="row">${esc(r.colour)}</th><td>${esc(r.size)}</td><td class="num">${n(r.ordered)}</td><td class="num">${n(r.approved_overcut)}</td><td class="num">${n(r.allowed)}</td><td class="num">${n(r.planned)}</td><td class="num">${n(r.spread)}</td><td class="num">${n(r.cut)}</td><td class="num">${n(r.issued)}</td><td><span class="st-tag ${tone(r.status)}">${r.status === 'ok' ? 'ok' : r.status === 'short' ? `${r.not_planned} not planned` : 'over'}</span></td></tr>`).join('')}</tbody></table></div></section>
      <section class="panel" aria-labelledby="ska2-title"><header class="panel-head"><h2 id="ska2-title" data-floor-label="sko_approve_title">Approve overcut</h2><span class="hint" data-floor-label="sko_hint">Up to 25% of the ordered quantity, rounded down, and at least 1 garment. Your name, the number and the reason are recorded.</span></header>
        <div class="sk-form"><div class="fields">
          <label>Colour<select id="sko-colour">${o.colours.map(c => `<option${c === overcutForm.colour ? ' selected' : ''}>${esc(c)}</option>`).join('')}</select></label>
          <label>Size<select id="sko-size">${o.sizes.map(s => `<option${s === overcutForm.size ? ' selected' : ''}>${esc(s)}</option>`).join('')}</select></label>
          <label>Most extra garments<input id="sko-qty" type="number" inputmode="numeric" min="0" step="1" value="${esc(overcutForm.qty ?? '1')}"></label>
          <label class="sk-wide">Why<input id="sko-reason" autocomplete="off" value="${esc(overcutForm.reason ?? '')}" placeholder="For example: buyer asked for size-set samples"></label>
          <label>Approved by<input id="sko-by" autocomplete="name" maxlength="80" value="${esc(overcutForm.by ?? savedApprover())}" placeholder="Your name"></label></div>
          <div class="sk-plan-actions"><button type="button" class="primary" id="sko-approve">${icon('check-circle')}<span data-floor-label="sko_approve_title">Approve overcut</span></button></div>
          <p class="error-text" id="sko-error" role="alert">${esc(error)}</p></div>
        <div class="table-wrap"><table class="sk-mini" aria-label="Overcut approvals"><thead><tr><th scope="col">When</th><th scope="col">By</th><th scope="col">Colour</th><th scope="col">Size</th><th scope="col" class="num">Extra allowed</th><th scope="col">Why</th><th scope="col"><span class="sr-only">Action</span></th></tr></thead>
        <tbody data-count="${rec.approvals.length}">${rec.approvals.length ? [...rec.approvals].reverse().map((a, k, all) => `<tr><td>${esc(day(a.at))}</td><td>${esc(a.by || userText(a.user))}</td><td>${esc(a.colour)}</td><td>${esc(a.size)}</td><td class="num">${a.quantity}</td><td>${esc(a.reason)}</td><td>${a.quantity > 0 && all.findIndex(x => x.colour === a.colour && x.size === a.size) === k ? `<button type="button" class="small ghost" data-oc-withdraw="${esc(a.colour)}|${esc(a.size)}">Withdraw…</button>` : ''}</td></tr>`).join('') : '<tr><td colspan="7" class="hint">No overcut is approved for this order.</td></tr>'}</tbody></table></div></section></div>`;
  }
  root.addEventListener('click', async event => {
    const t = event.target as Element;
    if (t.closest('#skp-preview')) void runPlan(true);
    if (t.closest('#skp-save')) void runPlan(false);
    const open = t.closest<HTMLElement>('[data-open-order]')?.dataset.openOrder; if (open) host.openOrder(open);
    // fix14a (C14-04): take back the current approval of a colour and size, with a name and a reason (Rust refuses it
    // while more garments than ordered are already planned, and says so).
    const withdraw = t.closest<HTMLElement>('[data-oc-withdraw]')?.dataset.ocWithdraw;
    if (withdraw) {
      const o = orderOf(); if (!o) return;
      const [colour, size] = withdraw.split('|') as [string, string];
      const d = await askDecision({ title: `Withdraw the overcut of ${colour} ${size}`, text: `No garments above the order may be planned for ${o.po} ${colour} ${size} after this.`, yes: 'Withdraw', reasons: ['Buyer does not accept extra garments', 'Approved by mistake'] });
      if (!d) return;
      try {
        await write({ op: 'approve_overcut', id: `oc-${crypto.randomUUID()}`, order_id: o.id, colour, size, quantity: 0, reason: d.reason, by: d.by });
        host.message(`Overcut withdrawn: ${colour} ${size}.`);
        void renderOvercut($('#sk-panel'));
      } catch (e) { host.message(`Not withdrawn: ${errorText(e)}`, true); }
      return;
    }
    if (t.closest('#sko-approve')) {
      const v = (id: string) => root.querySelector<HTMLInputElement | HTMLSelectElement>(id)!.value;
      const o = orderOf(); if (!o) return;
      const colour = v('#sko-colour'), size = v('#sko-size'), qty = v('#sko-qty');
      try {
        const err = root.querySelector('#sko-error'); if (err) err.textContent = '';
        const by = v('#sko-by').trim();
        await write({ op: 'approve_overcut', id: overcutId, order_id: o.id, colour, size, quantity: Math.max(0, Math.round(Number(qty) || 0)), reason: v('#sko-reason').trim(), by });
        try { localStorage.setItem(APPROVER_KEY, by); } catch { /* private window: the name is asked again */ }
        host.message(`Overcut approved: ${colour} ${size}, up to ${qty} extra.`);
        // The save redraws this tab (job database change); start the next approval with an empty reason.
        overcutForm.reason = ''; const r = root.querySelector<HTMLInputElement>('#sko-reason'); if (r) r.value = '';
        void renderOvercut($('#sk-panel'));
      } catch (e) { const err = root.querySelector('#sko-error'); if (err) err.textContent = errorText(e); }
    }
  });
  root.addEventListener('change', event => {
    const t = event.target as Element;
    if (t.id === 'skp-order') { planOrder = (t as HTMLSelectElement).value; planResult = null; overcutForm = {}; renderTab(); }
    else if (t.id === 'skp-group') {
      // fix13a (C13-07): another fabric checks that fabric's markers.
      const g = (t as HTMLSelectElement).value; let n = 0;
      root.querySelectorAll<HTMLInputElement>('#skp-markers input').forEach(i => { i.checked = i.dataset.group === g && n++ < MAX_PLAN_MARKERS; });
      const save = root.querySelector<HTMLButtonElement>('#skp-save'); if (save) save.disabled = true;
    }
    else if (t.closest('#sk-panel .sk-form') && tab === 'plan') { const save = root.querySelector<HTMLButtonElement>('#skp-save'); if (save) save.disabled = true; }
  });

  $('#sk-issue').addEventListener('click', () => openIssue());
  $('#sk-return').addEventListener('click', () => openReturn());
  $('#sk-allocate').addEventListener('click', () => openAllocate());

  let active = false;
  window.addEventListener('beta-screen', event => { active = (event as CustomEvent<number>).detail === STOCK_SCREEN; if (active) void refresh(); });
  jobDb.onChange(() => { if (active) void refresh(); });
  window.addEventListener('beta-order', () => { planOrder = null; planResult = null; if (active && tab !== 'stock' && tab !== 'moves') renderTab(); });
  // Order screen: "Plan all colours" opens the colour plan of that order.
  window.addEventListener('beta-stock-plan', event => {
    const id = (event as CustomEvent<string>).detail; if (id) { setCurrentOrder(id); planOrder = id; }
    tab = 'plan'; planResult = null; host.go(STOCK_SCREEN); void refresh();
  });
  return {
    root,
    refresh,
    showTab(next: Tab) { tab = next; renderTab(); },
    openReturn, openIssue, openAllocate, showLabel,
  };
}
