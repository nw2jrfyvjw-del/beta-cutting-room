import { dateText, localDay } from '../dates';
import { ask } from '../ask';
import { icon } from '../icons';
import { find } from '../screens';
import { fabricGroupOf, fabricShort, jobDb, markerFabric, percentOf, percentText, trackChange, type PercentKey, type Progress, type FabricGroup, type Lay, type Marker, type Order, type Roll, type Style } from './jobdb';
import type { ProgressRow } from '../jobdb/contract';
import { currentOrderId, currentStyleId, setCurrentOrder } from './context';
import { orderStageTag, staleTag, statusLabel, statusTag } from '../shell/explorer';
import { correctRoll } from '../correct-roll';
import { createDataTable, type DataTable } from '../table/datatable';
import { progressBar } from '../home';
import { appUnit, longLength, shortLength } from '../units-pref';
import { hasMarkerPayload } from './markers';
import { bySize } from '../sizes';
import { layStepCell } from '../order-floor';
import { saveStyle } from './styles';
import { STYLE_SCREEN } from '../style/ui';
import type { MenuItems } from '../shell/contextmenu';
import { attachQtyCells, qtyShown, qtyValue, QTY_INPUT_ATTRS } from './qty-cell';
import { reverseCut, cancelLay, cancelOrder, shortenLay, withdrawApproval } from './corrections';
import { editFabric } from './fabric-edit';

export const LIBRARY_SCREEN = 13, ORDER_SCREEN = 14;
const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const n = (v: number) => v.toLocaleString('en-US');
const sum = (q: Record<string, number>) => Object.values(q).reduce((a, b) => a + b, 0);
const metres = (mm: number) => { const v = longLength(mm, appUnit(), 2); return `${v.value} ${v.unit}`; };

export interface LibraryHost {
  go(index: number, floorPage?: string): void;
  message(text: string, error?: boolean): void;
  openOrder(id: string): void;
  cutPlanFor(id: string): void;
  newOrder(styleId?: string): void;
  openLay(id: string): void;
  copy(text: string, what: string): void;
  /** Markers in the job database: open in the marker workspace, approve, use in the order's cut plan. */
  openMarker(id: string): void;
  approveMarker(id: string): void;
  useMarker(id: string): void;
  /** The marker open in the marker editor when it is the user's own (a DXF, a photo, a nest), not the demo. */
  editorJob?(): import('@beta/marker-wasm').Job | null;
}
type Tab = 'orders' | 'styles' | 'markers' | 'lays' | 'rolls';
const TABS: Array<{ key: Tab; label: string }> = [{ key: 'orders', label: 'Orders' }, { key: 'styles', label: 'Styles' }, { key: 'markers', label: 'Markers' }, { key: 'lays', label: 'Lays' }, { key: 'rolls', label: 'Rolls' }];

/** Library: every order, style, marker, lay and roll in the job database, with search, filters and status.
 * Order: one purchase order — header facts, colour × size quantities, fabric groups, linked markers and lays,
 * and progress (ordered / planned / cut / issued). Both read and write the job database (library/jobdb.ts). */
export function installLibrary(content: HTMLElement, host: LibraryHost) {
  content.insertAdjacentHTML('beforeend', `<section id="screen-${LIBRARY_SCREEN}" class="screen library" hidden aria-labelledby="screen-title">
    <p class="sr-only" data-screen-info>All orders, styles, markers, lays and rolls in the job database.</p>
    <div class="tabbar" role="tablist" aria-label="Library">${TABS.map((t, i) => `<button type="button" role="tab" id="lib-tab-${t.key}" aria-controls="lib-panel" aria-selected="${i === 0}" tabindex="${i ? -1 : 0}" data-lib-tab="${t.key}"><span data-floor-label="tab_${t.key}">${t.label}</span><span class="tab-count" id="lib-count-${t.key}"></span></button>`).join('')}</div>
    <div id="lib-panel" role="tabpanel" aria-labelledby="lib-tab-orders" class="lib-panel"></div>
    <dialog id="order-dialog" class="order-dialog" aria-labelledby="order-dialog-title"><form method="dialog" class="dialog-body" id="order-form">
      <h2 id="order-dialog-title">New order</h2>
      <div class="fields"><label>Order number (PO)<input id="od-po" required placeholder="PO-2407"></label><label>Buyer<input id="od-buyer" required></label>
        <label>Style<select id="od-style" aria-describedby="od-style-help"></select></label><label>Delivery date<input id="od-due" type="date" required></label></div>
      <div id="od-no-style" class="notice warn od-no-style" hidden><p id="od-style-help"><strong>No style yet.</strong> A style holds the pattern of the garment. Make one in Style and pattern, or save the marker that is open in the marker editor as a style.</p>
        <p class="od-style-actions"><button type="button" class="small primary" data-od-make-style>${icon('style')}Make a style</button><button type="button" class="small" data-od-marker-style hidden>${icon('marker')}Use the open marker as a style</button></p></div>
      <label>Colours (comma between)<input id="od-colours" placeholder="Navy, White" required></label>
      <label>Sizes (comma between)<input id="od-sizes" placeholder="S, M, L, XL" required></label>
      <p class="hint">The order starts with no garments. You type the quantity of each colour and size on the order screen.</p>
      <p id="od-error" class="error-text" role="alert"></p>
      <div class="dialog-actions"><button type="submit" value="cancel" formnovalidate>Cancel</button><button type="submit" value="save" class="primary" id="od-save">Create order</button></div></form></dialog>
  </section>
  <section id="screen-${ORDER_SCREEN}" class="screen order-screen" hidden aria-labelledby="screen-title">
    <p class="sr-only" data-screen-info>One order: quantities by colour and size, fabric groups, markers, lays and progress.</p>
    <div id="order-body"></div></section>`);
  const lib = find<HTMLElement>(`#screen-${LIBRARY_SCREEN}`)!, orderRoot = find<HTMLElement>(`#screen-${ORDER_SCREEN}`)!;
  let tab: Tab = 'orders', orderId: string | null = currentOrderId(), pendingSelect: string | null = null;

  const orderTable = createDataTable<Order>({
    id: 'lib-orders', caption: 'Orders', exportName: 'orders', rowKey: o => o.id, initialSort: { key: 'due', dir: 'ascending' },
    empty: 'No orders. Use New order, import orders (File › Import) or open the sample factory.',
    filters: [{ key: 'status', label: 'Status', options: jobDb.statuses('order'), value: o => o.status }],
    tools: `<button type="button" class="small primary" data-lib-new>${icon('plus')}New order</button>`,
    columns: [
      { key: 'po', label: 'Order', value: o => o.po, html: o => `<strong>${esc(o.po)}</strong>` },
      { key: 'buyer', label: 'Buyer', value: o => o.buyer || '—' },
      { key: 'style', label: 'Style', value: o => jobDb.style(o.styleId)?.name ?? o.styleId },
      { key: 'sizes', label: 'Sizes', value: o => o.sizes.join(' '), wide: true },
      { key: 'colours', label: 'Colours', value: o => o.colours.join(', '), wide: true },
      { key: 'due', label: 'Due', value: o => o.due, html: o => dateText(o.due) },
      { key: 'ordered', label: 'Ordered', value: o => jobDb.progress(o.id).ordered, html: o => n(jobDb.progress(o.id).ordered), align: 'right' },
      // fix15a (C15-06): Rust's per-cell share, rounded down.
      { key: 'progress', label: 'Planned / cut', value: o => { const p = jobDb.progress(o.id); return percentOf(p, 'cut', p.cut); }, exportText: o => { const p = jobDb.progress(o.id); return p.ordered ? `planned ${percentText(percentOf(p, 'planned', p.planned))}, cut ${percentText(percentOf(p, 'cut', p.cut))}` : '—'; }, html: o => { const p = jobDb.progress(o.id); return progressBar(percentOf(p, 'planned', p.planned), percentOf(p, 'cut', p.cut)); }, wide: true },
      { key: 'stage', label: 'Production', value: o => jobDb.progress(o.id).stage, html: o => orderStageTag(jobDb.progress(o.id).stage, o.status) },
      { key: 'status', label: 'Order status', value: o => o.status, html: o => statusTag(o.status) },
    ],
    onOpen: o => host.openOrder(o.id),
    rowMenu: o => [
      { label: 'Open order', keys: 'Enter', run: () => host.openOrder(o.id) },
      { label: 'Make cut plan from this order', run: () => host.cutPlanFor(o.id) },
      { label: 'Set as current order', run: () => setCurrentOrder(o.id) },
      'separator', { label: 'Copy order number', run: () => host.copy(o.po, 'Order number') },
    ],
  });
  const styleTable = createDataTable<Style>({
    id: 'lib-styles', caption: 'Styles', exportName: 'styles', rowKey: s => s.id, empty: 'No styles. Make a style, or open the sample factory.',
    filters: [{ key: 'status', label: 'Status', options: ['draft', 'approved'], value: s => s.status }],
    tools: `<button type="button" class="small" data-go="12">${icon('style')}Make a style</button>`,
    columns: [
      { key: 'name', label: 'Style', value: s => s.name, html: s => `<strong>${esc(s.name)}</strong>` },
      { key: 'id', label: 'Id', value: s => s.id, wide: true },
      { key: 'sizes', label: 'Sizes', value: s => s.sizes.join(' ') },
      { key: 'pieces', label: 'Pieces', value: s => s.pieces, align: 'right' },
      { key: 'orders', label: 'Orders', value: s => jobDb.orders().filter(o => o.styleId === s.id).length, align: 'right' },
      { key: 'status', label: 'Status', value: s => s.status, html: s => statusTag(s.status) },
    ],
    onOpen: s => { const o = jobDb.orders().find(x => x.styleId === s.id); if (o) host.openOrder(o.id); else host.go(12); },
  });
  const markerTable = createDataTable<Marker>({
    id: 'lib-markers', caption: 'Markers', exportName: 'markers', rowKey: m => m.id, empty: 'No markers in the job database yet.',
    filters: [{ key: 'status', label: 'Status', options: ['draft', 'approved', 'plotted', 'cut', 'archived'], value: m => m.status }],
    columns: [
      { key: 'name', label: 'Marker', value: m => m.name, html: m => `<strong>${esc(m.name)}</strong>` },
      { key: 'order', label: 'Order', value: m => jobDb.order(m.orderId)?.po ?? m.orderId },
      { key: 'fabric', label: 'Fabric', value: m => markerFabric(m), html: m => `<span title="${esc(fabricGroupOf(m.orderId, m.fabricGroup)?.name ?? '')}">${esc(markerFabric(m))}</span>`, wide: true },
      { key: 'ratio', label: 'Size ratio', value: m => Object.entries(m.ratio).sort(([a], [b]) => bySize(a, b)).map(([s, v]) => `${s}:${v}`).join(' ') },
      { key: 'width', label: 'Width', value: m => m.widthMm, html: m => esc(shortLength(m.widthMm)), align: 'right' },
      { key: 'length', label: 'Length', value: m => m.lengthMm, html: m => esc(metres(m.lengthMm)), align: 'right' },
      { key: 'eff', label: 'Efficiency', value: m => Math.round(m.efficiency * 1000) / 10, html: m => `${(m.efficiency * 100).toFixed(1)} %`, align: 'right' },
      { key: 'version', label: 'Version', value: m => m.version, align: 'right', wide: true },
      { key: 'status', label: 'Status', value: m => m.stale ? `${m.status} stale` : m.status, html: m => markerStatus(m) },
    ],
    onOpen: m => host.openMarker(m.id),
    rowMenu: m => markerMenu(m),
  });
  /** Status tag, plus a Stale tag (with the plain reason) when the pattern changed after the marker was made. */
  function markerStatus(m: Marker): string {
    return statusTag(m.status) + (m.stale ? ` <span class="st-tag bad" title="${esc(m.stale)}">Stale</span>` : '');
  }
  function markerMenu(m: Marker): MenuItems {
    const saved = hasMarkerPayload(m.id);
    // A stale marker's approval cannot be reused (Rust refuses it too): make a new version instead.
    const usable = saved && !m.stale;
    return [
      { label: saved ? 'Open in marker editor' : 'Open in marker editor (no saved layout)', run: () => host.openMarker(m.id), disabled: !saved },
      ...(m.status === 'draft' ? [{ label: m.stale ? 'Approve for cutting (pattern changed)' : 'Approve for cutting', run: () => host.approveMarker(m.id), disabled: !usable }] : []),
      ...(['approved', 'plotted', 'cut'].includes(m.status) ? [{ label: m.stale ? 'Use in the cut plan (pattern changed)' : 'Use in the cut plan', run: () => host.useMarker(m.id), disabled: !usable }] : []),
      // fix14a (C14-04): an approval can be taken back, with a name and a reason (Rust withdraw_approval).
      ...(['approved', 'plotted', 'cut'].includes(m.status) ? [{ label: 'Withdraw approval…', need: 'withdraw_approval', run: () => { void withdrawApproval(m.id, `${m.name} v${m.version}`, host.message); } }] : []),
      'separator',
      { label: `Open order ${jobDb.order(m.orderId)?.po ?? ''}`, run: () => host.openOrder(m.orderId) },
      { label: 'Copy marker name', run: () => host.copy(m.name, 'Marker name') },
    ];
  }
  const layTable = createDataTable<Lay>({
    id: 'lib-lays', caption: 'Lays', exportName: 'lays', rowKey: l => l.id, empty: 'No lays yet. Make a cut plan for an order.',
    filters: [{ key: 'status', label: 'Status', options: ['planned', 'spreading', 'spread', 'cut', 'bundled'], value: l => l.status }],
    columns: [
      { key: 'id', label: 'Lay', value: l => l.id, html: l => `<strong>${esc(l.id)}</strong>` },
      { key: 'order', label: 'Order', value: l => jobDb.order(l.orderId)?.po ?? l.orderId },
      { key: 'marker', label: 'Marker', value: l => jobDb.markers().find(m => m.id === l.markerId)?.name ?? l.markerId, wide: true },
      { key: 'colour', label: 'Colour', value: l => l.colour },
      { key: 'plies', label: 'Plies', value: l => l.plies, align: 'right' },
      { key: 'rolls', label: 'Rolls', value: l => l.rolls.length, align: 'right' },
      { key: 'updated', label: 'Date', value: l => l.updated, html: l => dateText(l.updated), wide: true },
      { key: 'status', label: 'Status', value: l => l.stale ? `${l.status} stale` : l.status, html: l => statusTag(l.status) + staleTag(l.stale) },
    ],
    onOpen: l => host.openLay(l.id),
  });
  const rollTable = createDataTable<Roll>({
    id: 'lib-rolls', caption: 'Rolls', exportName: 'rolls', rowKey: r => r.id, empty: 'No rolls in the job database. Rolls you inspect on the Rolls screen stay in its register.',
    filters: [{ key: 'status', label: 'Status', options: ['received', 'inspected', 'allocated', 'used', 'rejected'], value: r => r.status }],
    tools: `<button type="button" class="small" data-go="6">${icon('rolls')}Rolls screen</button>`,
    columns: [
      { key: 'id', label: 'Roll', value: r => r.id, html: r => `<strong>${esc(r.id)}</strong>` },
      { key: 'order', label: 'Order', value: r => jobDb.order(r.orderId ?? '')?.po ?? '' },
      { key: 'fabric', label: 'Fabric', value: r => r.fabricGroup },
      { key: 'colour', label: 'Colour', value: r => r.colour },
      { key: 'lot', label: 'Lot', value: r => r.lot },
      { key: 'dye', label: 'Dye lot', value: r => r.dyeLot, wide: true },
      { key: 'shade', label: 'Shade', value: r => r.shade },
      { key: 'length', label: 'Length (m)', value: r => r.lengthM, align: 'right' },
      { key: 'width', label: 'Width', value: r => r.widthMm, html: r => esc(shortLength(r.widthMm)), align: 'right' },
      { key: 'status', label: 'Status', value: r => r.status, html: r => statusTag(r.status) },
    ],
    // fix14b (C14-63): lot, dye lot and shade of a roll in a started lay are locked; corrections carry a reason.
    // fix15a (C15-08): lot, shade, measured length and width of a roll in a started lay are locked; an admin corrects them.
    rowMenu: r => [{ label: 'Correct roll details…', need: 'correct_roll', run: () => correctRoll(r, host.message) }],
  });
  const tables: Record<Tab, DataTable<never>> = { orders: orderTable as DataTable<never>, styles: styleTable as DataTable<never>, markers: markerTable as DataTable<never>, lays: layTable as DataTable<never>, rolls: rollTable as DataTable<never> };

  function renderLibrary(): void {
    const panel = lib.querySelector<HTMLElement>('#lib-panel')!;
    const counts: Record<Tab, number> = { orders: jobDb.orders().length, styles: jobDb.styles().length, markers: jobDb.markers().length, lays: jobDb.lays().length, rolls: jobDb.rolls().length };
    TABS.forEach(t => { lib.querySelector(`#lib-count-${t.key}`)!.textContent = String(counts[t.key]); const b = lib.querySelector<HTMLElement>(`#lib-tab-${t.key}`)!; b.setAttribute('aria-selected', String(t.key === tab)); b.tabIndex = t.key === tab ? 0 : -1; });
    panel.setAttribute('aria-labelledby', `lib-tab-${tab}`);
    const statusFilter = orderTable.element.querySelector<HTMLSelectElement>('[data-filter="status"]');
    if (statusFilter) {
      const selected = statusFilter.value;
      statusFilter.innerHTML = '<option value="">Status: all</option>' + jobDb.statuses('order').map(s => `<option value="${esc(s)}">${esc(statusLabel(s))}</option>`).join('');
      statusFilter.value = selected;
    }
    // Render only the selected table. Hidden stock tables can contain thousands of cells.
    const rows={orders:jobDb.orders(),styles:jobDb.styles(),markers:jobDb.markers(),lays:jobDb.lays(),rolls:jobDb.rolls()};
    tables[tab].setRows(rows[tab] as never[]);
    panel.replaceChildren(tables[tab].element);
    if (jobDb.source().ready && !jobDb.orders().length && !jobDb.styles().length) panel.insertAdjacentHTML('afterbegin', `<div class="notice lib-empty">${icon('info')} The job database is empty. <button type="button" class="small primary" data-act="sample">Open sample factory</button> <button type="button" class="small" data-lib-new>New order</button></div>`);
    if (pendingSelect) { tables[tab].select(pendingSelect); pendingSelect = null; }
  }
  lib.addEventListener('click', event => {
    const t = (event.target as Element).closest<HTMLElement>('[data-lib-tab]'); if (t) { tab = t.dataset.libTab as Tab; renderLibrary(); return; }
    if ((event.target as Element).closest('[data-lib-new]')) newOrder();
  });
  lib.querySelector('.tabbar')!.addEventListener('keydown', event => {
    const e = event as KeyboardEvent; if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return;
    e.preventDefault(); const i = TABS.findIndex(x => x.key === tab);
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? TABS.length - 1 : (i + (e.key === 'ArrowRight' ? 1 : -1) + TABS.length) % TABS.length;
    tab = TABS[next]!.key; renderLibrary(); lib.querySelector<HTMLElement>(`#lib-tab-${tab}`)!.focus();
  });

  // ----- New order -----
  const dialog = lib.querySelector<HTMLDialogElement>('#order-dialog')!;
  /** Style choices of the dialog. With no style, Create order is off and the dialog says how to make one (C12-01). */
  function fillStyles(select?: string): void {
    const styles = jobDb.styles(), box = lib.querySelector<HTMLElement>('#od-no-style')!, list = lib.querySelector<HTMLSelectElement>('#od-style')!;
    // The newest style first: usually the one just made in Style and pattern.
    const sorted = [...styles].sort((a, b) => b.updated.localeCompare(a.updated) || a.name.localeCompare(b.name));
    list.innerHTML = sorted.length ? sorted.map(s => `<option value="${esc(s.id)}">${esc(s.name)}</option>`).join('') : '<option value="">No style yet</option>';
    if (select && sorted.some(s => s.id === select)) list.value = select;
    list.disabled = !sorted.length;
    box.hidden = !!sorted.length;
    const marker = host.editorJob?.() ?? null;
    lib.querySelector<HTMLElement>('[data-od-marker-style]')!.hidden = !marker?.pieces.length;
    const save = lib.querySelector<HTMLButtonElement>('#od-save')!;
    save.disabled = !sorted.length;
    save.title = sorted.length ? '' : 'Make a style first';
    // The style's sizes fill the field (the user can change them); a size list the user typed stays.
    const sizes = lib.querySelector<HTMLInputElement>('#od-sizes')!, style = jobDb.style(list.value);
    const auto = style?.sizes.length ? style.sizes.join(', ') : '';
    if (!sizes.value.trim() || sizes.dataset.auto === sizes.value) { sizes.value = auto; sizes.dataset.auto = auto; }
    sizes.placeholder = 'S, M, L, XL';
  }
  lib.querySelector('#od-style')!.addEventListener('change', () => fillStyles(lib.querySelector<HTMLSelectElement>('#od-style')!.value));
  lib.querySelector('[data-od-make-style]')!.addEventListener('click', () => { dialog.close('cancel'); host.go(STYLE_SCREEN); host.message('Make the style here: give it a name, choose a block or draw the pieces. It is saved in the job database by itself; then use File › New order again.'); });
  lib.querySelector('[data-od-marker-style]')!.addEventListener('click', event => {
    const job = host.editorJob?.(); if (!job) return;
    const button = event.currentTarget as HTMLButtonElement; button.disabled = true;
    void saveStyle({ name: job.name, job, fabrics: [{ id: 'main', name: 'Main fabric', widthMm: job.fabric.width, gsm: 0, price: 0, priceUnit: 'per_m', layType: job.fabric.layout === 'tubular' ? 'tube' : job.fabric.layout ?? 'open' }] })
      .then(saved => { fillStyles(saved.id); host.message(`Style ${jobDb.style(saved.id)?.name ?? job.name} is saved from the marker. Fill in the order and press Create order.`); (lib.querySelector('#od-buyer') as HTMLInputElement).focus(); })
      .catch(error => { lib.querySelector('#od-error')!.textContent = `The style was not saved: ${error instanceof Error ? error.message : String(error)}`; })
      .finally(() => { button.disabled = false; });
  });
  /** fix16a (C16-05): the dialog starts with the given style, else the style open in Style and pattern. */
  function newOrder(styleId?: string): void {
    if (dialog.open) { (lib.querySelector('#od-buyer') as HTMLInputElement).focus(); return; }
    for (const id of ['od-buyer', 'od-colours', 'od-sizes']) { const e = lib.querySelector<HTMLInputElement>(`#${id}`)!; e.value = ''; delete e.dataset.auto; }
    fillStyles(styleId ?? currentStyleId() ?? undefined);
    const next = jobDb.orders().map(o => Number(/(\d+)$/.exec(o.po)?.[1] ?? 0)).reduce((a, b) => Math.max(a, b), 2400) + 1;
    (lib.querySelector('#od-po') as HTMLInputElement).value = `PO-${next}`;
    (lib.querySelector('#od-due') as HTMLInputElement).value = localDay(Date.now() + 21 * 864e5);
    lib.querySelector('#od-error')!.textContent = '';
    dialog.showModal(); (lib.querySelector('#od-buyer') as HTMLInputElement).focus();
  }
  const dv = (id: string) => (lib.querySelector(`#${id}`) as HTMLInputElement).value.trim();
  const dlist = (id: string) => dv(id).split(',').map(s => s.trim()).filter(Boolean);
  /** The first problem with the dialog's fields, in plain words, or '' (C11-50: checked before the dialog closes). */
  function orderProblem(): { field: string; text: string } | null {
    const po = dv('od-po');
    if (!po) return { field: 'od-po', text: 'Enter an order number.' };
    if (jobDb.order(po)) return { field: 'od-po', text: `Order ${po} already exists. Choose another number.` };
    if (!jobDb.style(dv('od-style'))) return { field: 'od-style', text: 'Choose a style. If there is none, make one first (Make a style).' };
    if (!dv('od-buyer')) return { field: 'od-buyer', text: 'Enter the buyer.' };
    if (!/^\d{4}-\d{2}-\d{2}$/.test(dv('od-due'))) return { field: 'od-due', text: 'Choose the delivery date.' };
    const twice = (id: string, what: string) => {
      const seen = new Map<string, string>();
      for (const item of dlist(id)) { const key = item.toLowerCase(); if (seen.has(key)) return { field: id, text: `${item} is listed twice in ${what}. List each one once.` }; seen.set(key, item); }
      return null;
    };
    const style = jobDb.style(dv('od-style'));
    if (!dlist('od-sizes').length && !style?.sizes.length) return { field: 'od-sizes', text: 'Enter the sizes, for example S, M, L, XL.' };
    return twice('od-colours', 'Colours') ?? twice('od-sizes', 'Sizes');
  }
  lib.querySelector<HTMLFormElement>('#order-form')!.addEventListener('submit', event => {
    if ((event.submitter as HTMLButtonElement | null)?.value !== 'save') return;
    const problem = orderProblem(), error = lib.querySelector<HTMLElement>('#od-error')!;
    lib.querySelectorAll('#order-form [aria-invalid]').forEach(e => e.removeAttribute('aria-invalid'));
    error.textContent = problem?.text ?? '';
    if (!problem) return;
    event.preventDefault();
    const field = lib.querySelector<HTMLInputElement>(`#${problem.field}`)!;
    field.setAttribute('aria-invalid', 'true'); field.setAttribute('aria-describedby', 'od-error'); field.focus();
  });
  dialog.addEventListener('close', () => {
    if (dialog.returnValue !== 'save') return;
    const v = dv, list = dlist;
    const po = v('od-po');
    if (orderProblem()) return;
    const style = jobDb.style(v('od-style'));
    const sizes = list('od-sizes').length ? list('od-sizes') : style?.sizes ?? [];
    const colours = list('od-colours').length ? list('od-colours') : ['Colour 1'];
    // C11-49: a new order starts with no garments; the user types the real numbers on the order screen.
    const order: Order = { id: po, po, buyer: v('od-buyer'), styleId: style?.id ?? '', colours, sizes,
      quantities: Object.fromEntries(colours.map(c => [c, Object.fromEntries(sizes.map(s => [s, 0]))])), due: v('od-due'), status: 'draft',
      // A repeat order of a style uses the same fabric groups, so it shares that fabric's roll stock and approved markers.
      // A new style starts with the fabrics saved with it (fabric and width from Style and pattern).
      fabricGroups: structuredClone(jobDb.orders().filter(o => o.styleId === style?.id).sort((a, b) => b.updated.localeCompare(a.updated))[0]?.fabricGroups
        ?? (style?.fabrics.length ? style.fabrics : null)
        ?? [{ id: 'main', name: 'Main fabric', widthMm: 1500, gsm: 0, price: 0, priceUnit: 'per_m', layType: 'open' }]), updated: localDay(Date.now()) };
    void jobDb.saveOrder(order).then(() => { host.openOrder(order.id); host.message(`Order ${po} created. Enter the quantities for each colour and size.`); window.dispatchEvent(new CustomEvent('beta-order-created', { detail: order.id })); }, error => host.message(`Order not saved: ${error instanceof Error ? error.message : String(error)}`, true));
  });

  // ----- Order screen -----
  const markersOf = (o: Order) => jobDb.markers().filter(m => m.orderId === o.id);
  const laysOf = (o: Order) => jobDb.lays().filter(l => l.orderId === o.id);
  let orderMarkers: DataTable<Marker> | undefined, orderLays: DataTable<Lay> | undefined, fabricTable: DataTable<FabricGroup> | undefined, progressTable: DataTable<ProgressRow> | undefined;
  // fix12 (C12-04): one meaning for "planned" everywhere: garments of the main fabric in a lay, the same basis as
  // Spread, Cut and Issued (so a planned figure never contradicts them). "Every fabric" counts garments whose
  // other fabrics (rib, lining...) are in a lay too, and names the fabric that is missing.
  const groupName = (id: string) => fabricShort(jobDb.order(orderId ?? '')?.fabricGroups.find(f => f.id === id)?.name ?? id);
  /** "120" or "120 · 1x1 Rib 0" when another fabric group has fewer garments in a lay. */
  function plannedCell(r: ProgressRow): string {
    // C14-03: a cell planned above the order (and its approved overcut) says by how much.
    const over = jobDb.progress(orderId ?? '').surplus?.cells.find(c => c.colour === r.colour && c.size === r.size)?.over ?? 0;
    if (over) return `<span class="error-text" title="Planned above the order. Cancel or shorten the lays it does not need (Lays).">${n(r.planned)} · ${n(over)} over</span>`;
    const others = Object.entries(r.planned_by_group ?? {}).slice(1).filter(([, v]) => v !== r.planned);
    return others.length ? `${n(r.planned)} <small class="pg-groups">${others.map(([g, v]) => `${esc(groupName(g))} ${n(v)}`).join(' · ')}</small>` : n(r.planned);
  }
  /** Garments with every fabric in a lay; the cell is plain when there is one fabric. */
  function completeCell(r: ProgressRow): string {
    const complete = r.planned_complete ?? r.planned;
    return complete < r.planned ? `<span class="warn-text">${n(complete)}</span>` : n(complete);
  }
  /** Garments of the main fabric not in a lay yet, and the other fabrics still to plan. */
  function openCell(r: ProgressRow): string {
    const open = Math.max(0, r.ordered - r.planned);
    const others = Object.entries(r.planned_by_group ?? {}).slice(1).filter(([, v]) => v < r.ordered);
    const which = others.length ? `<small class="pg-groups">${others.map(([g, v]) => `${esc(groupName(g))} ${n(r.ordered - v)}`).join(' · ')}</small>` : '';
    return open || which ? `<span${open ? ' class="warn-text"' : ''}>${n(open)}</span>${which}` : '0';
  }
  /** Under "Every fabric": the fabric groups with fewer garments in a lay than the main fabric. */
  function completeNote(p: Progress, o: Order): string {
    const short = o.fabricGroups.slice(1).filter(g => p.rows.some(r => (r.colour || r.size) && (r.planned_by_group?.[g.id] ?? r.planned) < r.planned));
    return short.length ? ` · ${short.map(g => fabricShort(g.name)).join(', ')} missing` : '';
  }
  const FIGURES = ['Ordered', 'Planned', 'Spread', 'Cut', 'Issued', 'Every fabric'] as const;
  const figureTitle: Record<string, string> = {
    Planned: 'Garments of the main fabric in a lay. Spread, Cut and Issued count the main fabric too.',
    'Every fabric': 'Garments with every fabric of the order (main fabric, rib, lining...) in a lay.',
  };
  const figureValue = (p: Progress, l: typeof FIGURES[number]) => l === 'Ordered' ? p.ordered : l === 'Planned' ? p.planned : l === 'Spread' ? p.spread : l === 'Cut' ? p.cut : l === 'Issued' ? p.issued : p.plannedComplete;
  /** C14-03: "· 1,080 over the order" under Planned when any cell is planned above the order. fix15a (C15-06): and
   * "· 3 not in a lay" when ordered garments have no lay, even if another cell is over. */
  const overNote = (p: Progress) => `${p.notInLay ? ` · ${n(p.notInLay)} not in a lay` : ''}${p.overPlanned ? ` · ${n(p.overPlanned)} over the order` : ''}`;
  const figureKey = (l: typeof FIGURES[number]): PercentKey => l === 'Every fabric' ? 'planned_complete' : (l.toLowerCase() as PercentKey);
  /** C14-03: the lays the order no longer needs, from Rust (latest unstarted lays first), with one-click actions. */
  function overNotice(p: Progress, o: Order): string {
    const s = p.surplus; if (!s?.over || o.status === 'cancelled') return '';
    const whole = s.lays.filter(l => l.whole), part = s.lays.filter(l => !l.whole);
    const started = Object.entries(s.started_over ?? {});
    return `<div class="notice error over-plan" role="alert" data-over-plan>${icon('alert')}<span><strong>${n(s.over)} garments are planned above the order.</strong>
      ${s.cells.map(c => `${esc(c.colour)} ${esc(c.size)}: ${n(c.planned)} planned, ${n(c.ordered)} ordered${c.overcut ? ` + ${n(c.overcut)} overcut` : ''}`).join('; ')}.
      ${whole.length ? `Not needed: ${whole.map(l => `<button type="button" class="small" data-lay-cancel="${esc(l.lay)}">Cancel ${esc(l.lay)}</button>${accepted(l)}`).join(' ')}` : ''}
      ${part.map(l => `${esc(l.lay)} cuts ${n(l.over)} more than needed${l.status === 'planned' ? `: <button type="button" class="small" data-lay-shorten="${esc(l.lay)}">Shorten ${esc(l.lay)}</button>` : ` (${esc(statusLabel(l.status).toLowerCase())})`}${accepted(l)}`).join(' ')}
      ${started.length ? `Already cut over the order: ${started.map(([k, v]) => `${esc(k)} ${n(v)}`).join(', ')}.` : ''}</span></div>`;
  }
  /** fix15a (C15-01): the named decision that let a lay over the order go on (Rust keeps it in the lay's history). */
  const accepted = (l: { accepted?: number; decision?: string }) => l.accepted ? ` <small class="hint">accepted: ${esc(l.decision ?? `${n(l.accepted)} garments`)}</small>` : '';
  /** C14-03: a lay the order does not need (in full). fix15a (C15-01): the tag stays until the lay is cut. */
  function surplusTag(l: Lay): string {
    const s = jobDb.progress(l.orderId).surplus?.lays.find(x => x.lay === l.id); if (!s) return '';
    const decided = s.accepted ? ` Accepted: ${s.decision ?? ''}` : '';
    return s.whole ? ` <span class="st-tag bad" title="The order no longer needs this lay. Cancel it.${esc(decided)}">Not needed${s.accepted ? ' · accepted' : ''}</span>` : ` <span class="st-tag warn" title="This lay cuts ${n(s.over)} garments more than the order needs.${s.status === 'planned' ? ' Shorten it.' : ''}${esc(decided)}">${n(s.over)} over${s.accepted ? ' · accepted' : ''}</span>`;
  }
  /** C14-04: cancel or shorten a lay (right-click on the order's Lays table). */
  function layMenu(l: Lay): MenuItems {
    const open = ['planned', 'spreading', 'spread'].includes(l.status);
    return [
      { label: 'Correct cut lay…', need: 'shorten_lay', run: () => { void reverseCut(l.id, l.plies, host.message); }, disabled: !['cut', 'bundled'].includes(l.status) },
      { label: 'Open lay', run: () => host.openLay(l.id) },
      'separator',
      { label: 'Correct actual plies…', need: 'shorten_lay', run: () => { void shortenFor(l); }, disabled: !['cut', 'bundled'].includes(l.status) },
      { label: 'Shorten lay…', need: 'shorten_lay', run: () => { void shortenFor(l); }, disabled: l.status !== 'planned' },
      { label: 'Cancel lay…', need: 'cancel_lay', run: () => { void cancelLay(l.id, l.status, host.message); }, disabled: !open },
      'separator',
      { label: 'Copy lay number', run: () => host.copy(l.id, 'Lay number') },
    ];
  }
  function shortenFor(l: Lay): Promise<boolean> {
    const o = jobDb.order(l.orderId), step = o?.fabricGroups[0]?.layType === 'open' || !o ? 1 : 2;
    const s = jobDb.progress(l.orderId).surplus?.lays.find(x => x.lay === l.id);
    // Suggest the plies that remove the garments over the order (Rust counts them per size).
    const marker = jobDb.markers().find(m => m.id === l.markerId);
    const perPass = marker ? Object.values(marker.ratio).reduce((a, b) => a + b, 0) : 0;
    const suggest = s && perPass ? Math.max(step, l.plies - Math.ceil(s.over / perPass) * step) : undefined;
    return shortenLay(l.id, l.plies, step, suggest && suggest < l.plies ? suggest : undefined, host.message);
  }
  /** The order's "Changed" date (fix16b, C16-09: it follows other people's changes too). */
  const changedHtml = (o: { updated: string }) => `${esc(dateText(o.updated))}${Date.parse(o.updated) > Date.now() + 36 * 3_600_000 ? ' <small class="warn-text" title="The order was last changed on a computer or server whose clock was ahead. Changes are still saved; check the date and time of that computer.">(clock ahead)</small>' : ''}`;
  // The statuses the job database (Rust) accepts for an order.
  function renderOrder(): void {
    const ORDER_STATUS = jobDb.statuses('order');
    const body = orderRoot.querySelector<HTMLElement>('#order-body')!;
    const o = jobDb.order(orderId ?? '');
    if (!o) { body.innerHTML = `<div class="notice">${icon('info')} No order is open. Choose an order in the Library or the explorer. <button type="button" class="small" data-go="${LIBRARY_SCREEN}">Open Library</button></div>`; return; }
    // C13-31: the order on screen is the current order, so the header never names another one.
    if (currentOrderId() !== o.id) setCurrentOrder(o.id);
    const style = jobDb.style(o.styleId), p = jobDb.progress(o.id);
    // fix15a (C15-06): Rust's share of the order, per colour and size, rounded down (never 100 % with a gap); garments
    // above the order are named next to it ("· 595 over the order"), never added to another cell.
    const pct = (l: typeof FIGURES[number]) => percentOf(p, figureKey(l), figureValue(p, l));
    // Row and column sums of the quantities the user typed (an entry grid), not production totals.
    const rowSum = (c: string) => sum(o.quantities[c] ?? {});
    const colSum = (s: string) => o.colours.reduce((a, c) => a + (o.quantities[c]?.[s] ?? 0), 0);
    // C14-04: "Cancelled" is set by Cancel order (it asks for the reason), not by this menu.
    const choices = ORDER_STATUS.filter(s => s !== 'cancelled');
    const statuses = choices.includes(o.status) ? choices : [o.status, ...choices];
    const cancelled = o.status === 'cancelled';
    body.innerHTML = `<div class="order-head">
        <dl class="facts"><div><dt>Order</dt><dd><strong>${esc(o.po)}</strong></dd></div><div><dt>Buyer</dt><dd>${esc(o.buyer || '—')}</dd></div>
          <div><dt>Style</dt><dd>${style ? esc(style.name) : esc(o.styleId || '—')}</dd></div><div><dt>Delivery</dt><dd>${esc(dateText(o.due))}</dd></div>
          <div><dt>Changed</dt><dd id="order-changed">${changedHtml(o)}</dd></div><div><dt>Production</dt><dd id="order-stage">${orderStageTag(p.stage, o.status)}</dd></div><div><dt>Order status</dt><dd><label class="sr-only" for="order-status">Order status (yours)</label><select id="order-status" class="compact-select" title="The status you set. Production is worked out from the lays."${cancelled ? ' disabled' : ''}>${statuses.map(s => `<option value="${esc(s)}"${s === o.status ? ' selected' : ''}>${esc(statusLabel(s))}</option>`).join('')}</select></dd></div></dl>
        <div class="progress-grid six" role="list" aria-label="Progress (from the job database)">
          ${FIGURES.map(l => { const v = figureValue(p, l); return `<div class="pg" role="listitem" data-pg="${l}"${figureTitle[l] ? ` title="${esc(figureTitle[l])}"` : ''}><span class="pg-label">${l}</span><strong>${n(v)}</strong><span class="pg-bar"><span style="width:${l === 'Ordered' ? 100 : pct(l)}%"></span></span><span class="pg-pct${l === 'Planned' && (p.overPlanned || p.notInLay) ? ' error-text' : ''}">${l === 'Ordered' ? 'garments' : `${percentText(pct(l))}${l === 'Every fabric' ? completeNote(p, o) : ''}${l === 'Planned' ? overNote(p) : ''}`}</span></div>`; }).join('')}</div></div>
        ${overNotice(p, o)}
      <div class="order-grid">
        <section class="panel" aria-labelledby="qty-title"><header class="panel-head"><h2 id="qty-title">Quantities by colour and size</h2><span class="hint" id="qty-hint"><span class="on-mouse">Type a number, then Tab.</span><span class="on-touch">Type a number, then tap the next cell.</span> Each cell is saved when you leave it.</span></header>
          <div class="table-wrap"><table class="qty-grid" aria-labelledby="qty-title"><thead><tr><th scope="col">Colour</th>${o.sizes.map(s => `<th scope="col" class="num">${esc(s)}</th>`).join('')}<th scope="col" class="num">Total</th></tr></thead>
          <tbody>${o.colours.map(c => `<tr><th scope="row">${esc(c)}</th>${o.sizes.map(s => `<td class="num"><input ${QTY_INPUT_ATTRS} value="${qtyShown(o.quantities[c]?.[s] ?? 0)}" data-qty-colour="${esc(c)}" data-qty-size="${esc(s)}" aria-label="Quantity, ${esc(c)} ${esc(s)}" aria-describedby="qty-hint"></td>`).join('')}<td class="num total" data-row-total="${esc(c)}">${n(rowSum(c))}</td></tr>`).join('')}</tbody>
          <tfoot><tr><th scope="row">Total</th>${o.sizes.map(s => `<td class="num total" data-col-total="${esc(s)}">${n(colSum(s))}</td>`).join('')}<td class="num total grand" data-grand-total>${n(sum(Object.fromEntries(o.colours.map(c => [c, rowSum(c)]))))}</td></tr></tfoot></table></div>
          ${p.ordered ? '' : '<p class="notice qty-empty" data-qty-empty>No garments yet. Type the quantity of each colour and size.</p>'}</section>
        <section class="panel" aria-labelledby="fabric-title"><header class="panel-head"><h2 id="fabric-title">Fabric groups</h2><span class="hint">The first group is the main fabric. Edit sets the GSM and the price the Costing sheet uses.</span></header><div id="order-fabric"></div></section>
        <section class="panel span2" aria-labelledby="op-title"><header class="panel-head"><h2 id="op-title">Progress by colour and size</h2><span class="hint">Counted by the job database. Planned, Spread, Cut and Issued count the main fabric; Every fabric counts garments with all their fabrics in a lay.</span></header><div id="order-progress"></div></section>
        <section class="panel span2" aria-labelledby="om-title"><header class="panel-head"><h2 id="om-title">Markers</h2><span class="hint"><span class="on-mouse">Double-click a marker to open it. Right-click to approve it or use it in the cut plan.</span><span class="on-touch">Tap a marker to open it. Press and hold it to approve it or use it in the cut plan.</span></span>${(() => { const drafts = markersOf(o).filter(m => m.status === 'draft' && !m.stale); return drafts.length ? `<button type="button" class="small primary" data-order-approve-drafts>${icon('check')}Approve ${drafts.length} draft marker${drafts.length === 1 ? '' : 's'}</button>` : ''; })()}<button type="button" class="small ghost" data-go="0">${icon('marker')}Marker editor</button><button type="button" class="small ghost" data-go="15">${icon('batch')}Batch markers</button></header><div id="order-markers"></div></section>
        <section class="panel span2" aria-labelledby="ol-title"><header class="panel-head"><h2 id="ol-title">Lays</h2>${o.status === 'cancelled' ? '' : `<button type="button" class="small ghost" data-order-cancel title="Cancel the order: lays not cut are cancelled, cut lays stay in its history">${icon('close')}Cancel order…</button>`}<button type="button" class="small" data-order-colours title="One plan per colour, each with its own stock">${icon('layers')}Plan all colours</button><button type="button" class="small primary" data-order-plan>${icon('plan')}Make cut plan</button></header><div id="order-lays"></div></section>
      </div>`;
    fabricTable ??= createDataTable<FabricGroup>({ id: 'order-fabric-table', caption: 'Fabric groups', exportName: 'fabric-groups', rowKey: f => f.id, empty: 'No fabric groups.',
      columns: [
        { key: 'name', label: 'Fabric', value: f => f.name, html: f => `<strong>${esc(f.name)}</strong>` },
        { key: 'lay', label: 'Lay', value: f => f.layType },
        { key: 'width', label: 'Width', value: f => f.widthMm, html: f => esc(shortLength(f.widthMm)), align: 'right' },
        // fix16a (C16-07, C16-16): a GSM or price nobody typed says so; Edit fabric sets them.
        { key: 'gsm', label: 'GSM', value: f => f.gsm, html: f => f.gsm > 0 ? esc(String(f.gsm)) : '<span class="hint">not set</span>', align: 'right' },
        { key: 'price', label: 'Price', value: f => f.price, html: f => f.price ? `₹ ${f.price.toFixed(2)} / ${f.priceUnit === 'per_kg' ? 'kg' : 'm'}` : '<span class="hint">not set</span>', align: 'right' },
        // C12-04: the order may be open by its PO; markers link to the order's record id.
        { key: 'markers', label: 'Markers', value: f => { const id = jobDb.order(orderId ?? '')?.id; return jobDb.markers().filter(m => m.orderId === id && m.fabricGroup === f.id).length; }, align: 'right' },
        { key: 'edit', label: 'Edit', value: () => '', html: f => `<button type="button" class="small" data-fabric-edit="${esc(f.id)}" aria-label="Edit fabric ${esc(f.name)}">Edit…</button>`, action: true },
      ], onOpen: f => { if (orderId) editFabric(orderId, f.id, host.message); },
      rowMenu: f => [{ label: 'Edit fabric (name, width, GSM, price)…', need: 'put:order', run: () => { if (orderId) editFabric(orderId, f.id, host.message); } }] });
    progressTable ??= createDataTable<ProgressRow>({ id: 'order-progress-table', caption: 'Progress by colour and size', exportName: 'order-progress', rowKey: r => `${r.colour}|${r.size}`, empty: 'No quantities yet.',
      columns: [
        { key: 'colour', label: 'Colour', value: r => r.colour },
        { key: 'size', label: 'Size', value: r => r.size },
        { key: 'ordered', label: 'Ordered', value: r => r.ordered, html: r => n(r.ordered), align: 'right' },
        { key: 'planned', label: 'Planned', value: r => r.planned, html: r => plannedCell(r), align: 'right' },
        { key: 'spread', label: 'Spread', value: r => r.spread, html: r => n(r.spread), align: 'right' },
        { key: 'cut', label: 'Cut', value: r => r.cut, html: r => n(r.cut), align: 'right' },
        { key: 'issued', label: 'Issued', value: r => r.issued, html: r => n(r.issued), align: 'right' },
        { key: 'complete', label: 'Every fabric', value: r => r.planned_complete ?? r.planned, html: r => completeCell(r), align: 'right' },
        { key: 'open', label: 'Not in a lay', value: r => Math.max(0, r.ordered - r.planned), html: r => openCell(r), align: 'right' },
      ] });
    orderMarkers ??= createDataTable<Marker>({ id: 'order-markers-table', caption: 'Markers of this order', exportName: 'order-markers', rowKey: m => m.id, empty: 'No markers yet. Nest one in the marker editor or the Style flow.',
      columns: [
        { key: 'name', label: 'Marker', value: m => m.name, html: m => `<strong>${esc(m.name)}</strong>${m.fabricRule ? ` <span class="tag" title="The lay sheet tells the spreader how to lay this fabric.">${esc(m.fabricRule)}</span>` : ''}` },
        { key: 'fabric', label: 'Fabric', value: m => markerFabric(m), html: m => `<span title="${esc(fabricGroupOf(m.orderId, m.fabricGroup)?.name ?? '')}">${esc(markerFabric(m))}</span>` },
        { key: 'ratio', label: 'Size ratio', value: m => Object.entries(m.ratio).sort(([a], [b]) => bySize(a, b)).map(([s, v]) => `${s}:${v}`).join(' ') },
        { key: 'width', label: 'Width', value: m => m.widthMm, html: m => esc(shortLength(m.widthMm)), align: 'right' },
        { key: 'length', label: 'Length', value: m => m.lengthMm, html: m => esc(metres(m.lengthMm)), align: 'right' },
        { key: 'eff', label: 'Efficiency', value: m => Math.round(m.efficiency * 1000) / 10, html: m => `${(m.efficiency * 100).toFixed(1)} %`, align: 'right' },
        { key: 'version', label: 'Version', value: m => m.version, align: 'right' },
        { key: 'status', label: 'Status', value: m => m.status, html: m => markerStatus(m) },
      ], onOpen: m => host.openMarker(m.id), rowMenu: m => markerMenu(m) });
    orderLays ??= createDataTable<Lay>({ id: 'order-lays-table', caption: 'Lays of this order', exportName: 'order-lays', rowKey: l => l.id, empty: 'No lays yet. Choose Make cut plan.',
      columns: [
        { key: 'id', label: 'Lay', value: l => l.id, html: l => `<strong>${esc(l.id)}</strong>` },
        { key: 'marker', label: 'Marker', value: l => jobDb.markers().find(m => m.id === l.markerId)?.name ?? '', html: l => { const m = jobDb.markers().find(x => x.id === l.markerId); return m ? `${esc(m.name)}${m.fabricRule ? ` <span class="tag">${esc(m.fabricRule)}</span>` : ''}` : ''; } },
        { key: 'colour', label: 'Colour', value: l => l.colour },
        { key: 'plies', label: 'Plies', value: l => l.plies, align: 'right' },
        { key: 'rolls', label: 'Rolls', value: l => l.rolls.length, align: 'right' },
        { key: 'updated', label: 'Date', value: l => l.updated, html: l => dateText(l.updated) },
        { key: 'status', label: 'Status', value: l => l.stale ? `${l.status} stale` : l.status, html: l => statusTag(l.status) + staleTag(l.stale) + surplusTag(l) },
        { key: 'next', label: 'Next step', value: () => '', html: l => layStepCell(l), action: true },
      ], onOpen: l => host.openLay(l.id), rowMenu: l => layMenu(l) });
    fabricTable.setRows(o.fabricGroups); progressTable.setRows(p.rows.filter(r => r.colour || r.size).sort((a, b) => (o.colours.indexOf(a.colour) - o.colours.indexOf(b.colour)) || a.colour.localeCompare(b.colour) || bySize(a.size, b.size))); orderMarkers.setRows(markersOf(o)); orderLays.setRows(laysOf(o));
    body.querySelector('#order-fabric')!.append(fabricTable.element);
    body.querySelector('#order-progress')!.append(progressTable.element);
    body.querySelector('#order-markers')!.append(orderMarkers.element);
    body.querySelector('#order-lays')!.append(orderLays.element);
  }
  // ----- Quantity grid (C11-48): what is typed stays where it was typed. -----
  // Totals follow each keystroke. A cell is saved when it is left (Tab, Enter, a click elsewhere); saves run one after
  // another in the background, and saving never rebuilds the grid, so the keyboard stays where it is. The figures
  // that come back from the job database (progress cards and table) update when the last save is done.
  let saveChain: Promise<void> = Promise.resolve(), savesPending = 0;
  const cellValue = (input: HTMLInputElement) => qtyValue(input.value);
  // C14-02: select on focus (mouse too), digits only, no wheel steps.
  attachQtyCells(orderRoot, '[data-qty-colour]');
  function patchTotals(): void {
    const cells = Array.from(orderRoot.querySelectorAll<HTMLInputElement>('[data-qty-colour]'));
    const rows = new Map<string, number>(), cols = new Map<string, number>(); let all = 0;
    for (const c of cells) {
      const v = cellValue(c); all += v;
      rows.set(c.dataset.qtyColour!, (rows.get(c.dataset.qtyColour!) ?? 0) + v);
      cols.set(c.dataset.qtySize!, (cols.get(c.dataset.qtySize!) ?? 0) + v);
    }
    orderRoot.querySelectorAll<HTMLElement>('[data-row-total]').forEach(e => { e.textContent = n(rows.get(e.dataset.rowTotal!) ?? 0); });
    orderRoot.querySelectorAll<HTMLElement>('[data-col-total]').forEach(e => { e.textContent = n(cols.get(e.dataset.colTotal!) ?? 0); });
    const grand = orderRoot.querySelector<HTMLElement>('[data-grand-total]'); if (grand) grand.textContent = n(all);
    const ordered = orderRoot.querySelector<HTMLElement>('[data-pg="Ordered"] strong'); if (ordered) ordered.textContent = n(all);
    const empty = orderRoot.querySelector<HTMLElement>('[data-qty-empty]'); if (empty) empty.hidden = all > 0;
  }
  /** The figures that come back from the job database (progress cards and table), without touching the grid. */
  function refreshFigures(): void {
    const o = jobDb.order(orderId ?? ''); if (!o) return;
    const p = jobDb.progress(o.id), pct = (l: typeof FIGURES[number]) => percentOf(p, figureKey(l), figureValue(p, l));
    for (const l of FIGURES) {
      if (l === 'Ordered') continue;
      const v = figureValue(p, l), card = orderRoot.querySelector<HTMLElement>(`[data-pg="${l}"]`); if (!card) continue;
      card.querySelector('strong')!.textContent = n(v);
      card.querySelector<HTMLElement>('.pg-bar > span')!.style.width = `${pct(l)}%`;
      const pctEl = card.querySelector<HTMLElement>('.pg-pct')!;
      pctEl.textContent = `${percentText(pct(l))}${l === 'Every fabric' ? completeNote(p, o) : ''}${l === 'Planned' ? overNote(p) : ''}`;
      pctEl.classList.toggle('error-text', l === 'Planned' && !!p.overPlanned);
    }
    progressTable?.setRows(p.rows.filter(r => r.colour || r.size).sort((a, b) => (o.colours.indexOf(a.colour) - o.colours.indexOf(b.colour)) || a.colour.localeCompare(b.colour) || bySize(a.size, b.size)));
    // C14-03: the over-plan notice follows a quantity change at once (the grid is not rebuilt).
    const notice = overNotice(p, o), old = orderRoot.querySelector('[data-over-plan]');
    if (old) { if (notice) old.outerHTML = notice; else old.remove(); }
    else if (notice) orderRoot.querySelector('.order-head')?.insertAdjacentHTML('afterend', notice);
  }
  // fix12 (last pass): the cut plan's new markers are drafts; approve them in one action (Rust checks each one).
  orderRoot.addEventListener('click', event => {
    const b = (event.target as Element).closest<HTMLButtonElement>('[data-order-approve-drafts]'); if (!b) return;
    const o = jobDb.order(orderId ?? ''); if (!o) return;
    const drafts = markersOf(o).filter(m => m.status === 'draft' && !m.stale);
    const list = drafts.map(m => `${m.name} v${m.version}`).join(', ');
    if (!drafts.length) return;
    b.disabled = true;
    void (async () => {
      if (!(await ask(`Approve ${drafts.length} draft marker${drafts.length === 1 ? '' : 's'} of ${o.po} for cutting? Each one is checked again and then locked: ${list}.`, `Approve ${drafts.length} marker${drafts.length === 1 ? '' : 's'}`))) return;
      // C14-06: progress on the button while Rust checks each marker; the button stays off until the last one.
      let k = 0;
      for (const m of drafts) {
        k++;
        b.textContent = `Approving ${k} of ${drafts.length}…`;
        if (jobDb.markers().find(x => x.id === m.id)?.status !== 'draft') continue;
        await host.approveMarker(m.id);
      }
    })().finally(() => { if (b.isConnected) { b.disabled = false; } });
  });
  orderRoot.addEventListener('input', event => { if ((event.target as Element).closest('[data-qty-colour]')) patchTotals(); });
  orderRoot.addEventListener('keydown', event => {
    // Enter in a cell moves down one colour, like a spreadsheet (the change event saves the cell).
    const input = (event.target as Element).closest<HTMLInputElement>('[data-qty-colour]');
    if (!input || event.key !== 'Enter') return;
    event.preventDefault();
    const cells = Array.from(orderRoot.querySelectorAll<HTMLInputElement>(`[data-qty-size="${CSS.escape(input.dataset.qtySize!)}"]`));
    const next = cells[cells.indexOf(input) + (event.shiftKey ? -1 : 1)];
    if (next) { next.focus(); next.select(); } else input.blur();
  });
  orderRoot.addEventListener('change', event => {
    const o = jobDb.order(orderId ?? ''); if (!o) return;
    const fail = (error: unknown) => { host.message(`Not saved: ${error instanceof Error ? error.message : String(error)}`, true); renderOrder(); };
    const input = (event.target as Element).closest<HTMLInputElement>('[data-qty-colour]');
    if (input) {
      const value = cellValue(input), colour = input.dataset.qtyColour!, size = input.dataset.qtySize!, id = o.id;
      // Totals follow every saved value, also when a value arrives without typing (autofill, assistive tools).
      if (input.value !== qtyShown(value)) input.value = qtyShown(value);
      patchTotals();
      const cell = input.closest('td');
      cell?.classList.add('saving'); input.removeAttribute('aria-invalid');
      savesPending++;
      // fix15a (C15-05): "Saving…" and the leave question from the moment the cell is left, also while it waits.
      saveChain = trackChange(saveChain.then(() => jobDb.saveQuantity(id, colour, size, value))).then(() => {
        cell?.classList.remove('saving');
      }, (error: unknown) => {
        cell?.classList.remove('saving'); input.setAttribute('aria-invalid', 'true');
        // C12-32: a refused number does not stay in the cell or in the totals; the saved number comes back.
        const saved = jobDb.order(id)?.quantities[colour]?.[size] ?? 0;
        input.value = qtyShown(saved); patchTotals();
        // fix15b (C15-03): when the server's answer was lost, say "not known yet", not "not saved".
        const text = error instanceof Error ? error.message : String(error);
        host.message((error as { unsure?: boolean } | null)?.unsure ? `${colour} ${size}: ${text}` : `${colour} ${size} was not saved: ${text} The cell shows the saved number (${n(saved)}) again.`, true);
      }).finally(() => {
        savesPending--;
        if (!savesPending && orderId === id) refreshFigures();
      });
      return;
    }
    const st = (event.target as Element).closest<HTMLSelectElement>('#order-status');
    if (st) void jobDb.saveOrder({ ...o, status: st.value }).then(() => host.message(`${o.po} status: ${st.value}.`), fail);
  });
  orderRoot.addEventListener('click', event => {
    const t = event.target as Element;
    // fix14a (C14-04, C14-03): Cancel order, and Cancel / Shorten for the lays the order no longer needs.
    if (t.closest('[data-order-cancel]') && orderId) { const o = jobDb.order(orderId); if (o) void cancelOrder(o.id, o.po, host.message); return; }
    const cancelId = t.closest<HTMLElement>('[data-lay-cancel]')?.dataset.layCancel;
    if (cancelId) { const l = jobDb.lays().find(x => x.id === cancelId); if (l) void cancelLay(l.id, l.status, host.message); return; }
    const shortenId = t.closest<HTMLElement>('[data-lay-shorten]')?.dataset.layShorten;
    if (shortenId) { const l = jobDb.lays().find(x => x.id === shortenId); if (l) void shortenFor(l); return; }
    if ((event.target as Element).closest('[data-order-plan]') && orderId) host.cutPlanFor(orderId);
    // fix16a (C16-07): Edit… on a fabric group row.
    { const edit = (event.target as Element).closest<HTMLElement>('[data-fabric-edit]'); if (edit && orderId) editFabric(orderId, edit.dataset.fabricEdit!, host.message); }
    // stock10: multi-colour plans live on the Stock screen.
    if ((event.target as Element).closest('[data-order-colours]') && orderId) window.dispatchEvent(new CustomEvent('beta-stock-plan', { detail: orderId }));
  });
  jobDb.onChange(() => {
    if (!lib.hidden) renderLibrary();
    // The open order follows changes from other places (a lay step, a cut plan) without rebuilding the quantity grid,
    // so typing and keyboard focus are never disturbed (C11-48).
    if (!orderRoot.hidden && orderRoot.isConnected) refreshOrderTables();
  });
  function refreshOrderTables(): void {
    const o = jobDb.order(orderId ?? '');
    if (!o || !orderRoot.querySelector('.qty-grid')) { if (!orderRoot.contains(document.activeElement)) renderOrder(); return; }
    // C14-04: a cancelled order is drawn again (status menu off, no Cancel order button).
    if (o.status === 'cancelled' && orderRoot.querySelector<HTMLSelectElement>('#order-status')?.disabled === false) { renderOrder(); return; }
    fabricTable?.setRows(o.fabricGroups); orderMarkers?.setRows(markersOf(o)); orderLays?.setRows(laysOf(o));
    const status = orderRoot.querySelector<HTMLSelectElement>('#order-status'); if (status && document.activeElement !== status) status.value = o.status;
    const stage = orderRoot.querySelector<HTMLElement>('#order-stage'); if (stage) stage.innerHTML = orderStageTag(jobDb.progress(o.id).stage, o.status);
    const changed = orderRoot.querySelector<HTMLElement>('#order-changed'); if (changed) changed.innerHTML = changedHtml(o);
    if (!savesPending) refreshFigures();
  }

  // Switching the current order (header menu, Library) shows that order here too.
  window.addEventListener('beta-order', event => { const id = (event as CustomEvent<string | null>).detail; if (id && id !== orderId) { orderId = id; if (!orderRoot.hidden) renderOrder(); } });
  return {
    activate(index: number) { if (index === LIBRARY_SCREEN) renderLibrary(); else renderOrder(); },
    showOrder(id: string) { orderId = jobDb.order(id)?.id ?? id; if (!orderRoot.hidden) renderOrder(); },
    showTab(next: string, select?: string) { tab = (TABS.some(t => t.key === next) ? next : 'orders') as Tab; pendingSelect = select ?? null; renderLibrary(); },
    newOrder,
    orderId: () => orderId,
  };
}
