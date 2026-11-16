import { dateText } from './dates';
import { watchControlNames } from './a11y-names';
import { icon } from './icons';
import { find, findAll } from './screens';
import type { DocumentState } from './state';
import { fabricShort, jobDb, markerFabric, percentOf, percentText, type Lay, type Marker, type PercentKey } from './library/jobdb';
import { createDataTable } from './table/datatable';
import type { ProgressRow } from './jobdb/contract';
import { currentOrderId } from './library/context';
import { enhanceTables } from './table/datatable';
import { bySize } from './sizes';
import { approvedMarkers, markerLink } from './library/markers';
import { staleTag, statusLabel, statusTag } from './shell/explorer';
import { longLength, shortLength } from './units-pref';
import { colourChoiceProblem, planLimits, planSourceProblem } from './production';
import { layStepCell } from './order-floor';
import { bdi, isolate } from './bidi';

/** Production layouts for the cutting-room screens (Cut plan, Rolls, Floor, Bundles, Reports), applied around the
 * screens' own code: the screens keep their ids, handlers and Rust calls; this module changes how they are laid out
 * and connects them to the job database and the shell (screen actions, the current order).
 *  - every file input becomes a button with drag-and-drop ("Import roll list…"), no "Choose File / No file chosen"
 *  - every result table becomes a data table (sort, filter, resize, select, export)
 *  - the per-screen backup panels move to the File menu (one project file)
 *  - Cut plan takes its quantities from the current order. */
export interface ReworkHost {
  go(index: number, floorPage?: string): void;
  message(text: string, error?: boolean): void;
  setScreenActions(index: number, provider: () => Array<{ id: string; label: string; icon?: string; primary?: boolean; run: () => void; title?: string }>): void;
  openOrder(id: string): void;
  openSample(): void;
  cutPlanFor(id: string): void;
  state(): DocumentState;
  /** Open an approved marker of the order in the workspace and use it in the cut plan. */
  useMarker(id: string): void;
}
const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const click = (selector: string) => () => find<HTMLElement>(selector)?.click();

export function installScreenReworks(host: ReworkHost): void {
  const content = find<HTMLElement>('#content')!;
  enhanceTables(content);
  watchControlNames(content);
  fileButtons(content);
  new MutationObserver(() => fileButtons(content)).observe(content, { childList: true, subtree: true });
  reports();
  orderPack();
  cutPlan(host);
  rolls(host);
  floorLays(host);
  bundleDefaults();

  // Screen actions in the screen bar: the main commands of each screen, always in the same place.
  host.setScreenActions(1, () => [
    { id: 'plan-make', label: 'Make cut plan', icon: 'plan', primary: true, run: click('#make-plan') },
  ]);
  host.setScreenActions(6, () => [
    { id: 'roll-add', label: 'Add roll', icon: 'plus', run: () => { const d = find<HTMLDetailsElement>('#roll-form')?.closest('details'); if (d) d.open = true; const i = find<HTMLInputElement>('#roll-id'); i?.focus(); i?.select(); } },
    { id: 'roll-import', label: 'Import roll list…', icon: 'upload', run: click('#roll-file') },
    { id: 'roll-template', label: 'CSV template', icon: 'download', run: click('#roll-template') },
    { id: 'roll-save', label: 'Save roll list', icon: 'save', run: click('#roll-save') },
  ]);
  // With an order open, its bundles and lays are on the screen; tickets come from the floor's lay files (C11-09).
  host.setScreenActions(7, () => currentOrderId() && !find<HTMLDetailsElement>('#manual-bundles')?.open ? [
    { id: 'bundle-floor', label: 'Cut tracking', icon: 'cut', primary: true, run: () => host.go(8, 'tracking') },
    { id: 'bundle-files', label: 'Lay sheet and tickets', icon: 'print', run: () => host.go(8, 'spreading'), title: 'Cutting floor › Spreading: lay sheet, tickets and stickers of a prepared lay' },
  ] : [
    { id: 'bundle-make', label: 'Make bundles', icon: 'bundles', primary: true, run: click('#make-bundles') },
    { id: 'bundle-tickets', label: 'Print tickets', icon: 'print', run: click('#bundle-tickets') },
    { id: 'bundle-stickers', label: 'Print stickers', icon: 'print', run: click('#bundle-stickers') },
  ]);
  host.setScreenActions(8, () => {
    const page = find<HTMLElement>('[data-floor-page][aria-pressed=true]')?.dataset.floorPage ?? 'dashboard';
    if (page === 'dashboard') return [
      { id: 'floor-refresh', label: 'Refresh', icon: 'redo', run: click('#floor-refresh') },
      { id: 'floor-consumption', label: 'Consumption CSV', icon: 'download', run: click('#floor-consumption') },
    ];
    if (page === 'spreading') return [{ id: 'floor-sheet', label: 'Print lay sheet', icon: 'print', run: click('#floor-sheet') }];
    if (page === 'imports') return [{ id: 'floor-template', label: 'Order template (CSV)', icon: 'download', run: click('#floor-template-csv') }];
    if (page === 'manual') return [{ id: 'floor-manual-print', label: 'Print manual', icon: 'print', run: click('#floor-manual-print') }];
    return [];
  });
  host.setScreenActions(10, () => [{ id: 'reports-print', label: 'Print this list', icon: 'print', run: () => window.print() }]);
  host.setScreenActions(13, () => [{ id: 'lib-new', label: 'New order', icon: 'plus', primary: true, run: () => find<HTMLElement>('#ex-new')?.click() }]);
  host.setScreenActions(14, () => currentOrderId() ? [
    { id: 'order-plan', label: 'Make cut plan', icon: 'plan', primary: true, run: () => host.cutPlanFor(currentOrderId()!) },
    { id: 'order-rolls', label: 'Rolls', icon: 'rolls', run: () => host.go(6) },
    { id: 'order-floor', label: 'Lays on the floor', icon: 'cut', run: () => host.go(8, 'tracking') },
  ] : []);
  // C14-47: an empty Home shows its two first actions once, in the banner; the screen bar repeats them only when there
  // is work in the database.
  host.setScreenActions(9, () => !jobDb.orders().length ? [] : [
    { id: 'home-new-order', label: 'New order', icon: 'plus', run: () => find<HTMLElement>('#ex-new')?.click() },
    ...(jobDb.source().sample ? [{ id: 'home-sample', label: 'Open sample factory', icon: 'demo', run: () => host.openSample() }] : []),
  ]);
}

/** File inputs become a button that says what it opens, plus drag-and-drop onto the button or the screen.
 * The input stays (hidden) with its id and change handler, so the screen's code and tests are unchanged. */
function fileButtons(root: HTMLElement): void {
  root.querySelectorAll<HTMLInputElement>('input[type=file]:not([hidden]):not([data-file-button])').forEach(input => {
    input.dataset.fileButton = 'true';
    const label = input.closest('label');
    const text = (label ? Array.from(label.childNodes).filter(n => n !== input).map(n => n.textContent).join(' ') : input.getAttribute('aria-label') ?? 'Open a file').replace(/\s+/g, ' ').trim();
    const pick = document.createElement('span'); pick.className = 'file-pick';
    pick.innerHTML = `<button type="button" class="small file-pick-button">${icon('upload')}<span>${esc(text.replace(/[.…]+$/, ''))}…</span></button><span class="file-pick-name" aria-live="polite">or drop a file here</span>`;
    input.tabIndex = -1; input.classList.add('file-input-hidden'); input.setAttribute('aria-hidden', 'true'); input.setAttribute('aria-label', text || 'Open a file');
    if (label) { label.classList.add('file-label'); label.before(pick); pick.append(label); Array.from(label.childNodes).forEach(n => { if (n !== input) n.remove(); }); }
    else input.before(pick);
    const button = pick.querySelector('button')!, name = pick.querySelector('.file-pick-name')!;
    button.addEventListener('click', () => input.click());
    input.addEventListener('change', () => { const f = input.files?.[0]; name.textContent = f ? f.name : 'or drop a file here'; });
    const accept = (f: File) => !input.accept || input.accept.split(',').some(a => { a = a.trim().toLowerCase(); return a.startsWith('.') ? f.name.toLowerCase().endsWith(a) : a.endsWith('/*') ? f.type.startsWith(a.slice(0, -1)) : f.type === a; });
    const drop = (event: DragEvent) => {
      const f = event.dataTransfer?.files?.[0]; if (!f) return;
      event.preventDefault(); pick.classList.remove('drag');
      if (!accept(f)) { name.textContent = `${f.name} is not a ${input.accept} file.`; return; }
      const dt = new DataTransfer(); dt.items.add(f); input.files = dt.files; input.dispatchEvent(new Event('change', { bubbles: true }));
    };
    pick.addEventListener('dragover', event => { event.preventDefault(); pick.classList.add('drag'); });
    pick.addEventListener('dragleave', () => pick.classList.remove('drag'));
    pick.addEventListener('drop', drop);
  });
}

/** Reports: one dense list (what, from which screen, which files) instead of a page of cards. */
function reports(): void {
  const body = find<HTMLElement>('#reports-body'); if (!body) return;
  const row = (iconName: string, title: string, text: string, where: string, buttons: string) => `<tr><th scope="row">${icon(iconName)}<span>${title}</span></th><td>${text}</td><td class="where">${where}</td><td class="actions">${buttons}</td></tr>`;
  body.innerHTML = `<section class="panel order-pack" aria-labelledby="pack-title"><header class="panel-head"><h2 id="pack-title">Order report</h2>
      <label class="pack-order">Order<select id="pack-order"></select></label><button type="button" class="small" id="pack-print">${icon('print')}Print</button></header>
      <div id="pack-body"></div></section>
    <div class="panel"><header class="panel-head"><h2 id="reports-list-title">Reports</h2><span class="hint">Every report is made on this computer from checked data.</span></header>
    <div class="table-wrap"><table class="report-table" aria-labelledby="reports-list-title"><thead><tr><th scope="col">Report</th><th scope="col">Contents</th><th scope="col">Made on</th><th scope="col">Open or download</th></tr></thead><tbody>
    ${row('marker', 'Marker report and mini-marker', 'Length, efficiency, piece counts and a small printable picture of the marker. The marker must pass all checks.', 'Marker editor', '<button type="button" class="small" data-act="export" data-format="report">Report (TXT)</button><button type="button" class="small" data-act="export" data-format="mini">Mini-marker (PDF)</button><button type="button" class="small" data-act="export" data-format="xlsx">Excel</button>')}
    ${row('plan', 'Cut plan', 'Lays, plies, size ratios, marker lengths and total fabric for an order.', 'Cut plan', '<button type="button" class="small" data-go="1">Open cut plan</button>')}
    ${row('spread', 'Lay sheet and spreader files', 'Printable lay sheet with rolls, plies and end allowances; spreader CSV.', 'Cutting floor › Spreading', '<button type="button" class="small" data-go="8" data-page="spreading">Open spreading</button>')}
    ${row('cut', 'Cutting report and fabric cost', 'Issued fabric, end bits, cut pieces, re-cuts and fabric cost per garment.', 'Bundles', '<button type="button" class="small" data-go="7">Open bundles</button>')}
    ${row('floor', 'Daily floor dashboard', 'Fabric used, weighted efficiency, end bits, re-cuts and sewing issues for a date; consumption CSV.', 'Cutting floor › Dashboard', '<button type="button" class="small" data-go="8" data-page="dashboard">Open dashboard</button>')}
    ${row('sewing', 'Sewing work in progress', 'Bundles issued to each sewing line, as CSV.', 'Cutting floor › Issue to sewing', '<button type="button" class="small" data-go="8" data-page="sewing">Open sewing issue</button>')}
    ${row('rolls', 'Roll inspection', 'Four-point scores, pass or fail against the buyer limit, shade and shrinkage groups.', 'Rolls', '<button type="button" class="small" data-go="6">Open rolls</button>')}
    ${row('library', 'Orders, markers, lays and rolls', 'Any list of the job database, filtered and exported to Excel or CSV.', 'Library', '<button type="button" class="small" data-go="13">Open library</button>')}
    ${row('help', 'User manual', 'The common jobs step by step, from an order to sewing, with pictures; print it to train new staff.', 'Help', '<button type="button" class="small" data-go="3">Open the manual</button>')}
    </tbody></table></div></div>`;
}

/** QA9-09: one order with its figures together: ordered, planned, spread, cut and issued (from the job database),
 * by colour and size, with its fabric groups, markers and lays. Each table exports to Excel; the whole pack prints. */
function orderPack(): void {
  const root = find<HTMLElement>('#reports-body'); if (!root) return;
  const select = root.querySelector<HTMLSelectElement>('#pack-order')!, box = root.querySelector<HTMLElement>('#pack-body')!;
  const rowsTable = createDataTable<ProgressRow>({ id: 'pack-progress', caption: 'Progress by colour and size', exportName: 'order-progress', rowKey: r => `${r.colour}|${r.size}`, empty: 'No quantities.',
    columns: [{ key: 'colour', label: 'Colour', value: r => r.colour }, { key: 'size', label: 'Size', value: r => r.size },
      ...(['ordered', 'planned', 'spread', 'cut', 'issued'] as const).map(k => ({ key: k, label: k[0]!.toUpperCase() + k.slice(1), value: (r: ProgressRow) => r[k], align: 'right' as const })),
      { key: 'complete', label: 'Every fabric', value: (r: ProgressRow) => r.planned_complete ?? r.planned, align: 'right' as const }] });
  const markerTable = createDataTable<Marker>({ id: 'pack-markers', caption: 'Markers', exportName: 'order-markers', rowKey: m => m.id, empty: 'No markers.',
    columns: [{ key: 'name', label: 'Marker', value: m => m.name }, { key: 'fabric', label: 'Fabric', value: m => markerFabric(m) },
      { key: 'ratio', label: 'Size ratio', value: m => Object.entries(m.ratio).sort(([a], [b]) => bySize(a, b)).map(([s, v]) => `${s}:${v}`).join(' ') },
      { key: 'length', label: 'Length (m)', value: m => m.lengthMm / 1000, align: 'right' }, { key: 'eff', label: 'Efficiency %', value: m => Math.round(m.efficiency * 1000) / 10, align: 'right' },
      { key: 'status', label: 'Status', value: m => m.stale ? `${m.status} stale` : m.status, html: m => statusTag(m.status) + staleTag(m.stale) }] });
  const layTable = createDataTable<Lay>({ id: 'pack-lays', caption: 'Lays', exportName: 'order-lays', rowKey: l => l.id, empty: 'No lays.',
    columns: [{ key: 'id', label: 'Lay', value: l => l.id }, { key: 'marker', label: 'Marker', value: l => { const m = jobDb.markers().find(x => x.id === l.markerId); return m ? `${m.name} v${m.version}` : ''; } }, { key: 'colour', label: 'Colour', value: l => l.colour }, { key: 'plies', label: 'Plies', value: l => l.plies, align: 'right' },
      { key: 'rolls', label: 'Rolls', value: l => l.rolls.join(' ') }, { key: 'status', label: 'Status', value: l => l.stale ? `${l.status} stale` : l.status, html: l => statusTag(l.status) + staleTag(l.stale) }] });
  const render = () => {
    const orders = jobDb.orders(), wanted = select.value || currentOrderId() || orders[0]?.id || '';
    select.innerHTML = orders.map(o => `<option value="${esc(o.id)}"${o.id === wanted ? ' selected' : ''}>${esc(o.po)} · ${esc(jobDb.style(o.styleId)?.name ?? '')}</option>`).join('') || '<option value="">No orders</option>';
    const o = jobDb.order(select.value);
    if (!o) { box.innerHTML = `<p class="pack-empty">${icon('info')} No order in the job database yet. Open the sample factory or add an order to see its report here.</p>`; return; }
    // fix15a (C15-06): Rust's per-cell share, rounded down.
    const p = jobDb.progress(o.id), pct = (key: PercentKey) => (v: number) => p.ordered ? percentText(percentOf(p, key, v)) : '—';
    // C13-19: one way to write a cloth width everywhere (147.3 cm, or inches when the app is in inches).
    const fabric = o.fabricGroups.map(f => esc(`${f.name} ${shortLength(f.widthMm)} ${f.gsm} GSM${f.price ? ` ₹${f.price}/${f.priceUnit === 'per_kg' ? 'kg' : 'm'}` : ''}`)).join('; ');
    // C12-04: Planned, Spread, Cut and Issued count the main fabric (one basis); "Every fabric" counts garments with all
    // their fabrics in a lay, as on the order screen.
    const figures: Array<[string, number, string]> = [['Ordered', p.ordered, 'garments'], ['Planned', p.planned, pct('planned')(p.planned)], ['Spread', p.spread, pct('spread')(p.spread)], ['Cut', p.cut, pct('cut')(p.cut)], ['Issued to sewing', p.issued, pct('issued')(p.issued)], ['Every fabric in a lay', p.plannedComplete, pct('planned_complete')(p.plannedComplete)]];
    box.innerHTML = `<dl class="facts pack-facts"><div><dt>Order</dt><dd><strong>${esc(o.po)}</strong></dd></div><div><dt>Buyer</dt><dd>${esc(o.buyer || '—')}</dd></div><div><dt>Style</dt><dd>${esc(jobDb.style(o.styleId)?.name ?? o.styleId)}</dd></div><div><dt>Delivery</dt><dd>${esc(dateText(o.due))}</dd></div><div><dt>Production</dt><dd>${esc(statusLabel(jobDb.progress(o.id).stage))}</dd></div><div><dt>Order status</dt><dd>${esc(statusLabel(o.status))}</dd></div><div><dt>Fabric</dt><dd title="${fabric}">${fabric}</dd></div></dl>
      <div class="home-kpis pack-kpis" role="list" aria-label="Order figures from the job database">${figures.map(([l, v, sub]) => `<div class="kpi" role="listitem"><span class="kpi-label">${l}</span><strong class="kpi-value">${v.toLocaleString('en-US')}</strong><span class="kpi-sub">${sub}</span></div>`).join('')}</div>
      <div class="pack-grid"><div id="pack-progress-box"></div><div><div id="pack-markers-box"></div><div id="pack-lays-box"></div></div></div>
      <p class="hint">Costing per garment and per dozen (metres, kilograms, fabric cost from the order's GSM and price): open the order's marker, then File › Export marker › Excel report, sheet Costing. The whole order's fabric cost, with end allowance: Cut plan › Compare fabric widths and order cost.</p>`;
    rowsTable.setRows(p.rows.filter(r => r.colour || r.size).sort((a, b) => (o.colours.indexOf(a.colour) - o.colours.indexOf(b.colour)) || a.colour.localeCompare(b.colour) || bySize(a.size, b.size))); markerTable.setRows(jobDb.markers().filter(m => m.orderId === o.id)); layTable.setRows(jobDb.lays().filter(l => l.orderId === o.id));
    box.querySelector('#pack-progress-box')!.append(rowsTable.element); box.querySelector('#pack-markers-box')!.append(markerTable.element); box.querySelector('#pack-lays-box')!.append(layTable.element);
  };
  select.addEventListener('change', render);
  root.querySelector('#pack-print')!.addEventListener('click', () => { document.documentElement.classList.add('print-pack'); window.print(); document.documentElement.classList.remove('print-pack'); });
  jobDb.onChange(render); window.addEventListener('beta-jobdb', render); window.addEventListener('beta-order', render);
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === 10) render(); });
  render();
}

/** Cut plan reads the order: a strip above the plan form shows the current order's quantities (by colour) and fills
 * the size fields from it. Sizes the current marker does not have are named, so nothing is lost silently. */
function cutPlan(host: ReworkHost): void {
  const screen = find<HTMLElement>('#screen-1'); if (!screen) return;
  const strip = document.createElement('section'); strip.className = 'order-strip'; strip.id = 'plan-order'; strip.setAttribute('aria-label', 'Order for this cut plan');
  screen.querySelector('.screen-head')?.after(strip);
  const render = () => {
    const o = jobDb.order(currentOrderId() ?? '');
    if (!o) { strip.innerHTML = `${icon('info')}<span>No order chosen: enter the garments to cut by size, or pick an order to take its quantities.</span><button type="button" class="small" data-go="13">Choose an order</button>`; return; }
    const style = jobDb.style(o.styleId);
    const left = colourLeft(o.id), chosen = find<HTMLSelectElement>('#plan-order-colour')?.value;
    // Keep a colour the user picked for this order; otherwise the first colour that still has garments to plan.
    const sameOrder = strip.dataset.order === o.id; strip.dataset.order = o.id;
    if (!sameOrder) delete strip.dataset.userColour;
    const picked = strip.dataset.userColour;
    const keep = sameOrder && picked !== undefined && chosen !== undefined && (chosen === '' || o.colours.includes(chosen)) ? chosen : (o.colours.find(c => (left.get(c)?.open ?? 0) > 0) ?? o.colours[0] ?? '');
    // C12-04: the colour list counts the fabric of the marker in use, and names the other fabrics still to plan.
    const group = groupInUse(host) ?? o.fabricGroups[0]?.id, groupLabel = (id?: string) => fabricShort(o.fabricGroups.find(f => f.id === id)?.name ?? 'main fabric');
    const others = otherGroupsLeft(o.id, group);
    const colourText = (c: string) => {
      const v = left.get(c); if (!v) return c;
      const several = o.fabricGroups.length > 1, label = several ? ` ${groupLabel(group)}` : '';
      const own = v.ordered <= 0 ? 'nothing ordered' : v.open <= 0 ? `all${label} planned` : v.open < v.ordered ? `${v.open.toLocaleString('en-US')} of ${v.ordered.toLocaleString('en-US')}${label} to plan` : several ? `${v.ordered.toLocaleString('en-US')}${label} to plan` : v.ordered.toLocaleString('en-US');
      const rest = [...others].filter(([, by]) => (by.get(c) ?? 0) > 0).map(([g, by]) => `${groupLabel(g)} ${by.get(c)!.toLocaleString('en-US')} to plan`);
      return `${c} (${[own, ...rest].join('; ')})`;
    };
    const ownPlanned = o.colours.length > 0 && o.colours.every(c => (left.get(c)?.open ?? 1) <= 0);
    const otherOpen = [...others].filter(([, by]) => [...by.values()].some(v => v > 0));
    const allPlanned = ownPlanned && !otherOpen.length;
    const otherNote = ownPlanned && otherOpen.length ? `Every ${groupLabel(group)} garment is in a lay. Still to plan: ${otherOpen.map(([g, by]) => `${groupLabel(g)} ${[...by.values()].reduce((a, b) => a + b, 0).toLocaleString('en-US')} garments`).join(', ')}. Choose that fabric's approved marker.` : '';
    strip.innerHTML = `${icon('file')}<span class="os-order"><strong>${bdi(esc(o.po))}</strong>${[o.buyer, style?.name].filter(Boolean).map(t => ` · ${bdi(esc(t!))}`).join('')}</span>
      <label class="os-colour">Colour<select id="plan-order-colour">${o.colours.length > 1 ? `<option value=""${keep ? '' : ' selected'}>All colours (${jobDb.progress(o.id).ordered.toLocaleString('en-US')})</option>` : ''}${o.colours.map(c => `<option value="${esc(c)}"${c === keep ? ' selected' : ''}>${esc(colourText(c))}</option>`).join('')}</select></label>
      ${o.colours.length > 1 ? `<button type="button" class="small" id="plan-order-all" title="One action plans every colour of this order, each with its own lays and stock (Stock screen).">${icon('layers')}<span data-floor-label="plan_all_colours">Plan all colours</span></button>` : ''}
      <button type="button" class="small primary" id="plan-order-fill">Use order quantities</button><button type="button" class="small ghost" data-plan-open-order>Open order</button>
      ${markerPick(o.id)}<span class="os-note" id="plan-order-note" role="status"></span>`;
    // C14-07: the colour changed without the user (the last one is fully planned): refill the quantities from the order.
    const shown = `${o.id}|${keep}`; if (strip.dataset.shown !== undefined && strip.dataset.shown !== shown && sameOrder && picked === undefined) requestAnimationFrame(() => fillFromOrder(host, false)); strip.dataset.shown = shown;
    const note = find<HTMLElement>('#plan-order-note'); if (note) note.dataset.filled = allPlanned ? `${o.po} is fully planned: ${laysText(o.id)}. Nothing is left to plan; open the order to see its lays.` : otherNote; colourHint();
    // C11-06: the limits follow the approved marker in use and the largest lay as soon as the order is shown.
    limitsFromOrder(host, o.id);
    // C11-05: the empty result area says what the order already has instead of "No cut plan yet".
    const result = find<HTMLElement>('#plan-result');
    if (result) result.dataset.empty = allPlanned ? `${o.po} already has its lays (${laysText(o.id)}). Nothing is left to plan. To plan again, change the order's quantities or choose another order.`
      : 'No cut plan yet. Choose the colour, check the garments for each size, then choose Make cut plan.';
  };
  /** Other fabric groups of the order (rib, lining...) with garments not yet in a lay, per colour. */
  const otherGroupsLeft = (orderId: string, group?: string) => {
    const out = new Map<string, Map<string, number>>();
    for (const r of jobDb.progress(orderId).rows) {
      if (!r.colour || !r.size) continue;
      for (const [g, v] of Object.entries(r.planned_by_group ?? {})) {
        if (g === group) continue;
        const by = out.get(g) ?? new Map<string, number>(); by.set(r.colour, (by.get(r.colour) ?? 0) + Math.max(0, r.ordered - v)); out.set(g, by);
      }
    }
    return out;
  };
  /** Ordered and not yet in a lay, per colour (Rust progress rows). */
  const colourLeft = (orderId: string) => {
    const out = new Map<string, { ordered: number; open: number }>();
    const group = groupInUse(host);
    for (const r of jobDb.progress(orderId).rows) { if (!r.colour || !r.size) continue; const v = out.get(r.colour) ?? { ordered: 0, open: 0 }; v.ordered += r.ordered; v.open += Math.max(0, r.ordered - plannedIn(r, group)); out.set(r.colour, v); }
    return out;
  };
  const laysText = (orderId: string) => { const lays = jobDb.lays().filter(l => l.orderId === orderId); const by = new Map<string, number>(); for (const l of lays) by.set(l.colour, (by.get(l.colour) ?? 0) + 1); return `${lays.length} lay${lays.length === 1 ? '' : 's'}${by.size ? `: ${[...by].map(([c, k]) => `${c} ${k}`).join(', ')}` : ''}`; };
  /** Several colours and "All colours" chosen: one cut plan is for one colour, so point to Plan all colours. */
  const colourHint = () => { const note = find<HTMLElement>('#plan-order-note'); if (note) note.textContent = [note.dataset.filled ?? '', colourChoiceProblem()].filter(Boolean).join(' '); };
  /** Approved markers of the order (job database): the cut plan uses the one chosen here. */
  const markerPick = (orderId: string): string => {
    const list = approvedMarkers(orderId), link = markerLink(host.state().job);
    const inUse = link && list.some(m => m.id === link.id) ? link.id : '';
    if (!list.length) return `<span class="os-marker warn">${icon('alert')}No approved marker for this order yet. Save and approve one in the marker editor (Marker menu).</span>`;
    return `<label class="os-marker">Approved marker<select id="plan-order-marker">${inUse ? '' : '<option value="">Choose…</option>'}${list.map(m => `<option value="${esc(m.id)}"${m.id === inUse ? ' selected' : ''}>${esc(m.name)} · v${m.version} · ${esc(longText(m.lengthMm))}${m.orderId !== orderId ? ` · from ${esc(jobDb.order(m.orderId)?.po ?? '')} (same style)` : ''}</option>`).join('')}</select></label>
      ${inUse ? `<span class="os-in-use">${icon('check')}In use</span>`
        : link && planSourceProblem(host.state().job) === '' ? `<span class="os-in-use">${icon('check')}In use (same style)</span>` : `<button type="button" class="small" id="plan-order-use">Use this marker</button><span class="os-marker warn">${icon('alert')}The marker editor holds a marker that is not approved for this order.</span>`}`;
  };
  const longText = (mm: number) => { const v = longLength(mm); return `${v.value} ${v.unit}`; };
  strip.addEventListener('click', event => {
    if ((event.target as Element).closest('#plan-order-fill')) fillFromOrder(host, true);
    if ((event.target as Element).closest('#plan-order-all')) { const id = currentOrderId(); if (id) window.dispatchEvent(new CustomEvent('beta-stock-plan', { detail: id })); }
    if ((event.target as Element).closest('#plan-order-use')) { const id = find<HTMLSelectElement>('#plan-order-marker')?.value; if (id) host.useMarker(id); else host.message('Choose an approved marker of this order first.', true); }
    if ((event.target as Element).closest('[data-plan-open-order]')) { const id = currentOrderId(); if (id) host.openOrder(id); }
  });
  strip.addEventListener('change', event => { if ((event.target as Element).id === 'plan-order-marker') { const id = (event.target as HTMLSelectElement).value; if (id) host.useMarker(id); } if ((event.target as Element).id === 'plan-order-colour') { if (event.isTrusted) strip.dataset.userColour = (event.target as HTMLSelectElement).value; fillFromOrder(host, false); colourHint(); } });
  window.addEventListener('beta-order', render);
  window.addEventListener('beta-marker-link', render);
  jobDb.onChange(render);
  window.addEventListener('beta-plan-order', () => { delete strip.dataset.userColour; render(); requestAnimationFrame(() => fillFromOrder(host, false)); });
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === 1) { const id = jobDb.order(currentOrderId() ?? '')?.id; if (id) limitsFromOrder(host, id, true); } });
  render();
}
/** Garments of a progress row already in a lay for one fabric group (C11-07: Rust `planned_by_group`); the main
 * fabric when the group is unknown. The cut plan fills what is left for the fabric of the marker in use. */
function plannedIn(r: ProgressRow, group?: string): number { return group && r.planned_by_group?.[group] !== undefined ? r.planned_by_group[group]! : r.planned; }
function groupInUse(host: ReworkHost): string | undefined { const link = markerLink(host.state().job); return link ? jobDb.markers().find(m => m.id === link.id)?.fabricGroup : undefined; }
function fillFromOrder(host: ReworkHost, say: boolean): void {
  const o = jobDb.order(currentOrderId() ?? ''); if (!o) return;
  const colour = find<HTMLSelectElement>('#plan-order-colour')?.value ?? '';
  const wanted: Record<string, number> = {};
  for (const c of colour ? [colour] : o.colours) for (const [s, q] of Object.entries(o.quantities[c] ?? {})) wanted[s] = (wanted[s] ?? 0) + q;
  // C11-05: fill what is still to plan (ordered minus garments already in lays), which is also what Rust accepts.
  const progressRows = jobDb.progress(o.id).rows.filter(r => r.colour && r.size && (!colour || r.colour === colour));
  const group = groupInUse(host);
  const alreadyPlanned = progressRows.reduce((a, r) => a + plannedIn(r, group), 0);
  if (progressRows.length && alreadyPlanned > 0) {
    const left: Record<string, number> = {};
    for (const r of progressRows) left[r.size] = (left[r.size] ?? 0) + Math.max(0, r.ordered - plannedIn(r, group));
    for (const size of Object.keys(wanted)) wanted[size] = left[size] ?? 0;
  }
  const fields = findAll<HTMLInputElement>('#plan-quantities input[id^="quantity-"]');
  const filled: string[] = [];
  for (const input of fields) {
    const size = input.closest('label')?.textContent?.replace(/garments.*$/i, '').trim() ?? '';
    if (size in wanted) { input.value = String(wanted[size]); filled.push(size); input.dispatchEvent(new Event('input', { bubbles: true })); }
    else input.value = '0';
  }
  const missing = Object.keys(wanted).filter(s => !filled.includes(s) && wanted[s]! > 0).sort(bySize);
  const note = find<HTMLElement>('#plan-order-note');
  const limits = limitsFromOrder(host, o.id);
  // C11-05: say so when everything chosen is already in lays (the planner would refuse it anyway).
  const rows = jobDb.progress(o.id).rows.filter(r => r.colour && r.size && (!colour || r.colour === colour));
  const open = rows.reduce((a, r) => a + Math.max(0, r.ordered - plannedIn(r, group)), 0), ordered = rows.reduce((a, r) => a + r.ordered, 0);
  const planned = rows.length > 0 && open === 0 ? `${o.po}${colour ? ` ${colour}` : ''}: all ${ordered.toLocaleString('en-US')} garments are already in lays. Nothing is left to plan; open the order to see its lays.` : '';
  const text = planned ? planned : !fields.length ? 'The current marker has no sizes. Open the marker for this order first.'
    : `${filled.length ? `Filled ${filled.join(', ')} from ${isolate(o.po)}${colour ? ` (${isolate(colour)})` : ''}${alreadyPlanned > 0 ? ': the garments not yet in a lay' : ''}.` : 'No size of the order is in the current marker.'}${missing.length ? ` Not in the current marker: ${missing.join(', ')} — plan them with a marker that has these sizes.` : ''}${limits ? ` ${limits}` : ''}`;
  const stop = colourChoiceProblem();
  // The fill text stays when the colour changes; the colour message follows the chosen colour (colourHint).
  if (note) { note.dataset.filled = text; note.textContent = stop ? `${text} ${stop}` : text; }
  if (say) host.message(text, !filled.length);
}

/** C11-06: the planner's limits follow the order. Max garments per marker is at least the garments in the approved
 * marker in use (so the planner can use it), and max plies at least the plies of the factory's largest saved lay.
 * Fields the user changed are kept. Returns a short note of what changed, or ''. */
let limitsKey = '', limitsMarker = '';
function limitsFromOrder(host: ReworkHost, orderId: string, onPlanScreen = false): string {
  const field = (id: string) => find<HTMLInputElement>(`#${id}`);
  for (const id of ['max-garments', 'max-plies']) { const input = field(id); if (input && !input.dataset.watch) { input.dataset.watch = 'true'; input.addEventListener('input', event => { if (event.isTrusted) input.dataset.userSet = 'true'; }); } }
  const raise = (id: string, value: number | null, exact = false): boolean => {
    const input = field(id); if (!input || !value) return false;
    if (input.dataset.userSet === 'true' || (exact ? Number(input.value) === value : Number(input.value) >= value)) return false;
    input.value = String(value); input.dispatchEvent(new Event('input', { bubbles: true })); return true;
  };
  // Rust (`plan_markers`) gives the limits: the largest approved marker of the fabric group and the order's largest lay.
  const link = markerLink(host.state().job), marker = approvedMarkers(orderId).find(m => m.id === link?.id);
  // Ask Rust only on the Cut plan screen, and only when the order, the marker in use, the approved markers or the
  // order's lays changed (asking on every job-database change slowed marker saves).
  const onPlan = onPlanScreen || document.querySelector<HTMLElement>('#app')?.dataset.activeScreen === '1';
  const key = `${orderId}|${marker?.id ?? ''}|${approvedMarkers(orderId).length}|${jobDb.lays().filter(l => l.orderId === orderId).length}`;
  if (!onPlan || key === limitsKey) return '';
  limitsKey = key;
  void planLimits(marker?.fabricGroup).then(limits => {
    if (!limits || jobDb.order(currentOrderId() ?? '')?.id !== orderId) return;
    // C12-14: a new marker in use sets max garments to its fabric's approved markers (rib 10, then pique 5).
    const markerChanged = limitsMarker !== (marker?.id ?? ''); limitsMarker = marker?.id ?? '';
    const said = [raise('max-garments', limits.maxGarments, markerChanged) ? `Max garments per marker ${limits.maxGarments}, as in the approved marker.` : '',
      raise('max-plies', limits.maxPlies) ? `Max plies ${limits.maxPlies}, as in this order's largest lay.` : ''].filter(Boolean).join(' ');
    const note = find<HTMLElement>('#plan-order-note');
    if (said && note) { note.dataset.filled = [note.dataset.filled, said].filter(Boolean).join(' '); note.textContent = [note.textContent, said].filter(Boolean).join(' '); }
  });
  return '';
}
/** Bundles: while its lay fields still hold the blank form's examples (LAY-01, ORDER-01, Blue), they take the current
 * order's cut lay from the job database (lay id, order, colour, passes, one shade run). Typed values are never replaced. */
function bundleDefaults(): void {
  const field = (id: string) => find<HTMLInputElement | HTMLTextAreaElement>(`#${id}`);
  const fill = () => {
    const lay = field('bundle-lay'), order = field('bundle-order'), colour = field('bundle-colour'), passes = field('bundle-plies'), runs = field('bundle-runs');
    if (!lay || !order || !colour || !passes || !runs) return;
    if (lay.value !== 'LAY-01' || order.value !== 'ORDER-01' || colour.value !== 'Blue') return;
    const o = jobDb.order(currentOrderId() ?? ''); if (!o) return;
    const l = jobDb.lays().filter(x => x.orderId === o.id).sort((a, b) => ['cut', 'bundled', 'spread', 'spreading', 'planned'].indexOf(a.status) - ['cut', 'bundled', 'spread', 'spreading', 'planned'].indexOf(b.status))[0];
    if (!l) return;
    lay.value = l.id.toUpperCase(); order.value = o.po; colour.value = l.colour; passes.value = String(l.plies); runs.value = `1,${l.plies},A`;
    for (const e of [lay, order, colour, passes, runs]) e.dispatchEvent(new Event('input', { bubbles: true }));
  };
  window.addEventListener('beta-order', fill); jobDb.onChange(fill);
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === 7) fill(); });
  fill();
}

/** Cutting floor dashboard: the lays of the job database (all dates) under the floor's own day view, with the
 * current order's spread, cut and issued garments from Rust. The floor's day records (spreading sheets, actuals)
 * stay in the floor module; this panel shows where every lay of the job is. */
function floorLays(host: ReworkHost): void {
  const dash = find<HTMLElement>('#floor-dashboard'); if (!dash) return;
  const box = document.createElement('section'); box.className = 'panel floor-jobdb'; box.id = 'floor-jobdb'; box.setAttribute('aria-labelledby', 'floor-jobdb-title');
  box.innerHTML = `<header class="panel-head"><h2 id="floor-jobdb-title">Lays in the job database</h2><span class="hint" id="floor-jobdb-sum" role="status"></span><button type="button" class="small ghost" data-go="13">${icon('library')}Library</button></header><div id="floor-jobdb-table"></div>`;
  dash.after(box);
  const table = createDataTable<Lay>({
    id: 'floor-jobdb-lays', caption: 'Lays in the job database', exportName: 'job-lays', rowKey: l => l.id, empty: 'No lays in the job database yet. Make a cut plan for an order.',
    filters: [{ key: 'status', label: 'Status', options: ['planned', 'spreading', 'spread', 'cut', 'bundled'], value: l => l.status }],
    columns: [
      { key: 'id', label: 'Lay', value: l => l.id, html: l => `<strong>${esc(l.id)}</strong>` },
      { key: 'order', label: 'Order', value: l => jobDb.order(l.orderId)?.po ?? l.orderId },
      { key: 'marker', label: 'Marker', value: l => { const m = jobDb.markers().find(x => x.id === l.markerId); return m ? `${m.name} v${m.version}` : ''; }, wide: true },
      { key: 'fabric', label: 'Fabric', value: l => { const m = jobDb.markers().find(x => x.id === l.markerId); return m ? markerFabric(m) : ''; } },
      { key: 'colour', label: 'Colour', value: l => l.colour },
      { key: 'plies', label: 'Plies', value: l => l.plies, align: 'right' },
      { key: 'rolls', label: 'Rolls', value: l => l.rolls.length, align: 'right' },
      { key: 'updated', label: 'Date', value: l => l.updated, html: l => dateText(l.updated), wide: true },
      { key: 'status', label: 'Status', value: l => l.stale ? `${l.status} stale` : l.status, html: l => statusTag(l.status) + staleTag(l.stale) },
      { key: 'next', label: 'Next step', value: () => '', html: l => layStepCell(l), action: true },
    ],
    onOpen: l => host.openOrder(l.orderId),
  });
  box.querySelector('#floor-jobdb-table')!.append(table.element);
  const render = () => {
    const lays = jobDb.lays();
    box.hidden = !lays.length;
    table.setRows(lays);
    const o = jobDb.order(currentOrderId() ?? ''), p = o ? jobDb.progress(o.id) : null, n = (v: number) => v.toLocaleString('en-US');
    box.querySelector('#floor-jobdb-sum')!.textContent = `${lays.length} lay${lays.length === 1 ? '' : 's'}${o && p ? ` · ${o.po}: ${n(p.spread)} spread, ${n(p.cut)} cut, ${n(p.issued)} issued of ${n(p.ordered)} garments` : ''}`;
  };
  jobDb.onChange(render); window.addEventListener('beta-jobdb', render); window.addEventListener('beta-order', render);
  render();
}

function rolls(host: ReworkHost): void {
  const screen = find<HTMLElement>('#screen-6'); if (!screen) return;
  const strip = document.createElement('section'); strip.className = 'order-strip'; strip.id = 'rolls-order'; strip.setAttribute('aria-label', 'Rolls of the current order');
  screen.querySelector('.floor-heading')?.after(strip);
  // C11-13: one roll store. The register below reads the job database; new rolls go to the fabric and colour chosen here.
  const render = () => {
    const o = jobDb.order(currentOrderId() ?? '');
    if (!o) { strip.innerHTML = `${icon('info')}<span>No order chosen. Each roll belongs to an order’s fabric and colour: choose an order to see and receive its rolls.</span><button type="button" class="small" data-go="13">Choose an order</button>`; return; }
    const keep = (id: string) => find<HTMLSelectElement>(`#${id}`)?.value;
    const group = keep('roll-group'), colour = keep('roll-colour');
    // C12-15: the same rule as the register below (Rust roll_register): the order's fabric groups in its own colours.
    const list = jobDb.rolls().filter(r => o.fabricGroups.some(f => f.id === r.fabricGroup) && o.colours.includes(r.colour) && !['consumed', 'quarantined'].includes(r.status)), free = list.filter(r => r.status === 'available').length;
    strip.innerHTML = `${icon('rolls')}<span class="os-order"><strong>${esc(o.po)}</strong> · ${list.length} roll${list.length === 1 ? '' : 's'} in the job database, ${free} available</span>
      <label class="os-marker">Receive into fabric<select id="roll-group">${o.fabricGroups.map(f => `<option value="${esc(f.id)}"${f.id === group ? ' selected' : ''}>${esc(f.name)}</option>`).join('')}</select></label>
      <label class="os-marker">Colour<select id="roll-colour">${o.colours.map(c => `<option${c === colour ? ' selected' : ''}>${esc(c)}</option>`).join('')}</select></label>
      <button type="button" class="small ghost" data-go="13">All rolls</button>`;
  };
  strip.addEventListener('change', event => { if ((event.target as Element).matches('#roll-group, #roll-colour')) window.dispatchEvent(new Event('beta-roll-target')); });
  window.addEventListener('beta-order', render);
  jobDb.onChange(render);
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === 6) requestAnimationFrame(render); });
  render();
}
