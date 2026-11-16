import { dateText } from './dates';
import { icon } from './icons';
import { find } from './screens';
import { isDesktop } from './transport';
import type { DocumentState } from './state';
import { jobDb, type Lay, markerFabric, percentOf, percentText } from './library/jobdb';
import { orderStageTag, staleTag, statusTag } from './shell/explorer';
import { createDataTable } from './table/datatable';
import { t as tourText } from './tour/i18n';
import { t as styleText } from './style/i18n';
import { QUICK_SCREEN, STYLE_SCREEN } from './screen-ids';
import { readRecent } from './shell/recent';
import { switchMode } from './shop/mode';

export const HOME_SCREEN = 9;
const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const L = (key: string, text: string) => `<span data-floor-label="${key}">${esc(text)}</span>`;
const n = (v: number) => v.toLocaleString('en-US');

export interface HomeHost {
  go(index: number, floorPage?: string): void;
  openOrder(id: string): void;
  sample(): void;
  state(): DocumentState | undefined;
  message(text: string, error?: boolean): void;
}

/** Home for a production office: today's numbers, today's lays, open orders and alerts on the left; ways to start
 * on the right (the 60-second tour, Photo to marker, Make a style, DXF files, the sample factory). With an empty
 * job database the right column leads, so a small unit or a visitor knows where to begin. */
export function installHome(content: HTMLElement, host: HomeHost): { render(): void; dispose(): void } {
  const art = `<svg viewBox="0 0 220 120" aria-hidden="true" focusable="false"><rect class="fab" x="2" y="2" width="216" height="116" rx="4"/><path class="p" d="M10 10h46l6 10h10v50H10z"/><path class="p p1" d="M66 10h42v60H66z"/><path class="p p2" d="M10 76h52l8 34H10z"/><path class="p p3" d="M112 10h38l10 22-10 22h-38z"/><path class="p" d="M76 76h40v34H76z"/><path class="p p1" d="M120 60h40v50h-40z"/><path class="p p2" d="M154 10h30v40h-30z"/><path class="p p3" d="M166 56h22v54h-22z"/></svg>`;
  const start = (go: string, iconName: string, title: string, text: string, id = '') => `<li><button type="button" class="start-row" ${go}${id ? ` id="${id}"` : ''}>${icon(iconName)}<span><strong>${title}</strong><small>${text}</small></span>${icon('chevron-right', 'action-arrow')}</button></li>`;
  content.insertAdjacentHTML('beforeend', `<section id="screen-${HOME_SCREEN}" class="screen home" hidden aria-labelledby="screen-title">
    <p class="sr-only" data-screen-info>Today in the cutting room, open orders and ways to start.</p>
    <div class="home-kpis" id="home-kpis" role="list" aria-label="Today"></div>
    <div class="home-grid">
      <div class="home-main">
        <section class="panel" aria-labelledby="home-lays-title"><header class="panel-head"><h2 id="home-lays-title" data-floor-label="lays_in_work">Lays in work</h2><button type="button" class="small ghost" data-go="8" data-page="tracking">${icon('cut')}Cut tracking</button></header><div id="home-lays"></div></section>
        <section class="panel" aria-labelledby="home-orders-title"><header class="panel-head"><h2 id="home-orders-title" data-floor-label="open_orders">Open orders</h2><button type="button" class="small ghost" data-go="13">${icon('library')}<span data-floor-label="library">Library</span></button></header><div id="home-orders"></div></section>
      </div>
      <aside class="home-side" aria-label="Start and alerts">
        <section class="panel home-start" aria-labelledby="home-start-title"><header class="panel-head"><h2 id="home-start-title">${L('home_start_here', 'Start here')}</h2></header>
          <div class="tour-start-card"><div class="tour-start-text"><strong id="home-tour-title">${L('tour_home_title', tourText('home_title'))}</strong><p>${L('tour_home_text', tourText('home_text'))}</p>
            <button type="button" class="primary" data-act="tour" data-tour-start id="tour-start">${icon('play')}${L('tour_start', tourText('start'))}</button></div><div class="tour-start-art">${art}</div></div>
          <ul class="start-list">
            ${start(`data-go="${QUICK_SCREEN}"`, 'photo-marker', 'Photo to marker', 'Paper pattern pieces on a phone: photograph, check the size, make a marker.', 'home-paper-start')}
            ${start(`data-go="${STYLE_SCREEN}"`, 'style', esc(styleText('nav')), esc('From a block or a blank sheet to a cut-ready marker, in guided steps.'), 'home-style-start')}
            ${start('data-act="new-marker"', 'marker', 'Marker from DXF files', 'Open DXF pieces from your CAD, set the fabric and nest.')}
            ${isDesktop() ? start('data-act="open-project"', 'open', 'Open a project', 'A saved .betaproj folder with all screens.') : start('data-act="demo"', 'demo', 'Try the demo marker', 'A small sample shirt in the marker editor.')}
            ${start('data-act="sample"', 'floor', 'Open sample factory', 'Orders, styles, markers, lays and rolls of an invented factory, on every screen.', 'home-sample')}
            ${start('data-act="shop-mode"', 'photo-marker', 'Small shop mode', 'For a tailor or a small unit on a phone: cloth calculator, photo of a paper pattern, A4 print. Big buttons, few words.', 'home-shop-mode')}
          </ul><p id="home-style-continue"></p></section>
        <section class="panel" aria-labelledby="home-alerts-title"><header class="panel-head"><h2 id="home-alerts-title" data-floor-label="alerts">Alerts</h2></header><ul class="alert-list" id="home-alerts"></ul></section>
        <section class="panel" aria-labelledby="home-continue"><header class="panel-head"><h2 id="home-continue">${L('home_continue', 'Continue')}</h2></header><div id="home-recent"></div></section>
      </aside>
    </div></section>`);
  const root = find<HTMLElement>(`#screen-${HOME_SCREEN}`)!;
  const laysTable = createDataTable<Lay>({
    id: 'home-lays-table', caption: 'Lays in work', exportName: 'lays-in-work', rowKey: l => l.id,
    empty: 'No lays waiting to be spread or cut.',
    columns: [
      { key: 'id', label: 'Lay', value: l => l.id },
      { key: 'order', label: 'Order', value: l => jobDb.order(l.orderId)?.po ?? l.orderId },
      { key: 'marker', label: 'Marker', value: l => jobDb.markers().find(m => m.id === l.markerId)?.name ?? '', wide: true },
      { key: 'fabric', label: 'Fabric', value: l => { const m = jobDb.markers().find(x => x.id === l.markerId); return m ? markerFabric(m) : ''; } },
      { key: 'colour', label: 'Colour', value: l => l.colour },
      { key: 'plies', label: 'Plies', value: l => l.plies, align: 'right' },
      { key: 'rolls', label: 'Rolls', value: l => l.rolls.length, align: 'right' },
      { key: 'updated', label: 'Date', value: l => l.updated, html: l => dateText(l.updated), wide: true },
      { key: 'status', label: 'Status', value: l => l.stale ? `${l.status} stale` : l.status, html: l => statusTag(l.status) + staleTag(l.stale) },
    ],
    onOpen: l => host.openOrder(l.orderId),
  });
  const ordersTable = createDataTable<ReturnType<typeof orderRow>>({
    id: 'home-orders-table', caption: 'Open orders', exportName: 'open-orders', rowKey: r => r.id,
    empty: 'No open orders.', initialSort: { key: 'due', dir: 'ascending' },
    columns: [
      { key: 'po', label: 'Order', value: r => r.po },
      { key: 'buyer', label: 'Buyer', value: r => r.buyer, wide: true },
      { key: 'style', label: 'Style', value: r => r.style },
      { key: 'due', label: 'Due', value: r => r.due, html: r => dateText(r.due) },
      { key: 'ordered', label: 'Ordered', value: r => r.ordered, html: r => n(r.ordered), align: 'right' },
      { key: 'progress', label: 'Planned / cut', value: r => r.cutPct, exportText: r => `planned ${r.plannedPct} %, cut ${r.cutPct} %`, html: r => progressBar(r.plannedPct, r.cutPct), wide: true },
      { key: 'stage', label: 'Production', value: r => r.stage, html: r => orderStageTag(r.stage, r.status) },
    ],
    onOpen: r => host.openOrder(r.id),
  });
  root.querySelector('#home-lays')!.append(laysTable.element);
  root.querySelector('#home-orders')!.append(ordersTable.element);
  function orderRow(id: string) {
    const o = jobDb.order(id)!, p = jobDb.progress(id);
    return { id, po: o.po, buyer: o.buyer || '—', style: jobDb.style(o.styleId)?.name ?? o.styleId, due: o.due, status: o.status, stage: p.stage, ordered: p.ordered,
      // fix15a (C15-06): Rust's per-cell share, rounded down.
      plannedPct: percentOf(p, 'planned', p.planned), cutPct: percentOf(p, 'cut', p.cut) };
  }

  function render(): void {
    // fix14a (C14-04): complete, archived and cancelled orders and cancelled lays are not "in work".
    const closed = (id: string) => ['complete', 'archived', 'cancelled'].includes(jobDb.order(id)?.status ?? '');
    const orders = jobDb.orders().filter(o => !closed(o.id));
    const lays = jobDb.lays().filter(l => l.status !== 'bundled' && l.status !== 'archived' && l.status !== 'cancelled' && !closed(l.orderId));
    // Factory totals come from Rust (job database `totals` query over open orders); Home does not add numbers up.
    const totals = jobDb.totals(true);
    const add = (k: 'ordered' | 'planned' | 'spread' | 'cut' | 'issued') => totals[k];
    // C12-04: "in a lay" counts the main fabric, like Cut and Issued; the garments with every fabric in a lay are named
    // under it when they are fewer.
    const ordered = add('ordered'), planned = add('planned'), complete = totals.planned_complete ?? planned;
    const alerts = jobDb.alerts();
    const empty = jobDb.source().ready && !jobDb.orders().length;
    const kpi = (label: string, value: string, sub = '', tone = '') => `<div class="kpi ${tone}" role="listitem"><span class="kpi-label">${esc(label)}</span><strong class="kpi-value">${value}</strong>${sub ? `<span class="kpi-sub">${esc(sub)}</span>` : ''}</div>`;
    root.querySelector('#home-kpis')!.innerHTML = !jobDb.source().ready ? `<div class="home-empty-banner" role="listitem">${icon('library')}<div><strong>Opening the job database…</strong></div></div>` : empty
      ? `<div class="home-empty-banner" role="listitem">${icon('floor')}<div><strong>No orders in the job database yet.</strong><span>Open the sample factory to see a working cutting room, or start with a style, a photo or DXF files under Start here.</span></div><button type="button" class="primary" data-act="sample">${icon('demo')}Open sample factory</button><button type="button" data-act="new-order-home">${icon('plus')}New order</button></div>`
      : [kpi('Open orders', n(orders.length), `${jobDb.orders().length} in total`),
         kpi('Garments ordered', n(ordered), 'open orders'),
         // fix16c (C16-34): when another fabric (rib, lining) has no lay yet, the headline is the share of garments that
         // can be completed (every fabric in a lay); the main fabric's share follows in words, never cut off.
         complete >= planned
           ? kpi('In a lay', ordered ? percentText(percentOf(totals, 'planned', planned)) : '—', `${n(planned)} garments planned${totals.not_in_lay ? ` · ${n(totals.not_in_lay)} not in a lay` : ''}`)
           : kpi('Every fabric in a lay', ordered ? percentText(percentOf(totals, 'planned_complete', complete)) : '—', `${n(complete)} of ${n(ordered)} garments · main fabric ${percentText(percentOf(totals, 'planned', planned))}`, 'warn kpi-wrap'),
         kpi('Lays in work', n(lays.length), `${lays.filter(l => l.status === 'planned').length} waiting to spread`),
         kpi('Cut', n(add('cut')), 'garments, open orders'),
         kpi('Issued to sewing', n(add('issued')), 'garments, open orders'),
         kpi('Alerts', n(alerts.length), alerts.some(a => a.level === 'bad') ? 'needs action' : 'to check', alerts.some(a => a.level === 'bad') ? 'bad' : alerts.length ? 'warn' : '')].join('');
    laysTable.setRows(lays);
    ordersTable.setRows(orders.map(o => orderRow(o.id)));
    root.querySelector('#home-alerts')!.innerHTML = alerts.length
      ? alerts.slice(0, 8).map(a => `<li class="${a.level}">${icon('alert')}<span>${esc(a.text)}</span>${a.orderId ? `<button type="button" class="small ghost" data-open-order="${esc(a.orderId)}">Open</button>` : ''}</li>`).join('')
        + (alerts.length > 8 ? `<li class="more">${icon('info')}<span>${n(alerts.length - 8)} more alert${alerts.length - 8 === 1 ? '' : 's'}: open the orders to see them all.</span></li>` : '')
      : `<li class="none">${icon('check')}<span>${empty ? 'Alerts about due dates, unplanned garments and failed rolls show here.' : 'No alerts.'}</span></li>`;
    root.classList.toggle('home-is-empty', empty);
    renderRecent();
  }
  root.addEventListener('click', event => {
    const b = (event.target as Element).closest<HTMLElement>('[data-open-order]'); if (b) host.openOrder(b.dataset.openOrder!);
    if ((event.target as Element).closest('[data-act="new-order-home"]')) find<HTMLElement>('#ex-new')?.click();
    if ((event.target as Element).closest('[data-act="shop-mode"]')) switchMode('shop');
  });
  /** Name of the starter pattern in packages/marker-wasm/test/fixtures/pattern.doc.json (pattern starters.rs). */
  const TEACHING_BODICE = 'BETA original basic bodice';
  function renderRecent(): void {
    const list: string[] = [];
    const job = host.state()?.job;
    const sample = job?.meta?.source === 'Original synthetic demo' && job.name === 'Everyday shirt · demo';
    if (job && !sample) list.push(`<li><button type="button" data-go="0">${icon('marker')}<span><strong>${esc(job.name)}</strong><small>Current marker · ${job.pieces.length} pieces · ${(job.fabric.width / 10).toFixed(1)} cm wide</small></span></button></li>`);
    try {
      const saved = JSON.parse(localStorage.getItem('beta-cutting-room-v1') ?? 'null') as { document?: { name?: string; sizes?: string[] } } | null;
      // C13-31: the teaching bodice the Pattern screen opens by itself is not the user's work; a first visit has none.
      if (saved?.document?.name && saved.document.name !== TEACHING_BODICE) list.push(`<li><button type="button" data-go="4">${icon('pattern')}<span><strong>${esc(saved.document.name)}</strong><small>Pattern draft · ${saved.document.sizes?.length ?? 0} sizes</small></span></button></li>`);
    } catch { /* No draft. */ }
    const recent = find<HTMLSelectElement>('#native-recent');
    if (recent) for (const o of Array.from(recent.options).filter(o => o.value).slice(0, 6)) list.push(`<li><button type="button" data-act="recent" data-path="${esc(o.value)}">${icon('file')}<span><strong>${esc(o.value.split(/[\\/]/).pop())}</strong><small>${esc(o.value)}</small></span></button></li>`);
    let style: { info?: { name?: string }; step?: string; doc?: unknown } | null = null;
    try { style = JSON.parse(localStorage.getItem('beta-style-v1') ?? 'null'); } catch { /* none */ }
    const stepName = (s: string) => esc(styleText(`step_${s}` as Parameters<typeof styleText>[0]));
    root.querySelector('#home-style-continue')!.innerHTML = style?.doc && style.step ? `<button type="button" class="small" data-go="${STYLE_SCREEN}">${icon('arrow-right')}Continue: ${esc(style.info?.name || styleText('step_style'))} · ${stepName(style.step)}</button>` : '';
    if (style?.doc && style.step) list.unshift(`<li><button type="button" data-go="${STYLE_SCREEN}">${icon('style')}<span><strong>${esc(style.info?.name || styleText('step_style'))}</strong><small>${esc(styleText('nav'))} · ${stepName(style.step)}</small></span></button></li>`);
    const files = isDesktop() ? [] : readRecent();
    root.querySelector('#home-recent')!.innerHTML = !list.length && !files.length
      ? `<p class="home-empty" data-floor-label="home_nothing">Nothing to continue yet. Work you start here stays on this device.</p>`
      : `<ul class="recent-list">${list.join('')}</ul>${files.length ? `<details class="recent-files"><summary>Files opened in this browser (${files.length})</summary><p class="hint">A browser cannot reopen a file by itself. Open it again from File › Open.</p><ul class="plain-list">${files.map(f => `<li>${esc(f.name)} <span class="chip">${esc(f.kind)}</span> <span class="hint">${esc(new Date(f.at).toLocaleString())}</span></li>`).join('')}</ul></details>` : ''}`;
  }
  const dispose = jobDb.onChange(() => { if (!root.hidden) render(); });
  return { render, dispose };
}

export function progressBar(planned: number, cut: number): string {
  return `<span class="progress2" role="img" aria-label="${planned} % planned, ${cut} % cut"><span class="pb-planned" style="width:${planned}%"></span><span class="pb-cut" style="width:${cut}%"></span></span><span class="progress2-text">${cut} %</span>`;
}
