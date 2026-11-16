/** Job-database lays on the cutting floor (fixui11, round 1.1).
 *
 * Every lay of the job database can move on from the place where it is shown (C11-67):
 *  - a lay that the floor tracks (Rust `floor_links`) opens in Cutting floor > Cut tracking;
 *  - a planned lay can be prepared on the floor (lay sheet, rolls, tickets) with its order, colour and lay id taken
 *    from the job database and locked (C11-69), or simply started;
 *  - a lay that only the job database knows (for example the sample factory, or work recorded before floor
 *    tracking) records its next status in the job database. Rust checks every status step.
 * The Bundles screen shows the open order's bundles and lays instead of an editor-only form (C11-09, C11-11).
 * TypeScript only draws and sends commands: Rust validates and counts. */
import type { Job, MarkerResult } from '@beta/marker-wasm';
import { icon } from './icons';
import { find } from './screens';
import { statusLabel } from './status-label';
import { staleTag, statusTag } from './shell/explorer';
import { currentOrderId } from './library/context';
import { jobDb, markerFabric, percentOf, percentText, type Lay } from './library/jobdb';
import { bySize } from './sizes';
import { acceptOverOrder, isOverOrder, type Decision } from './library/corrections';

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const n = (v: number) => v.toLocaleString('en-US');

export interface LayStepHost {
  go(index: number, floorPage?: string): void | Promise<void>;
  message(text: string, error?: boolean): void;
  confirm(text: string, yes: string): Promise<boolean>;
}

/** fix14a (C14-04): complete, archived and cancelled orders: their lays leave the floor lists. */
export const orderClosed = (orderId: string): boolean => ['complete', 'archived', 'cancelled'].includes(jobDb.order?.(orderId)?.status ?? '');
/** The floor lay that tracks a job-database lay, if any. */
export function floorLayOf(layId: string): string | undefined {
  return Object.entries(jobDb.floorLinks()).find(([, id]) => id === layId)?.[0];
}

type Next = { act: 'floor' | 'prepare' | 'status'; to?: string; label: string; primary?: boolean };
const STEP: Record<string, { to: string; label: string } | undefined> = {
  planned: { to: 'spreading', label: 'Start spreading' },
  spreading: { to: 'spread', label: 'Record spread' },
  spread: { to: 'cut', label: 'Record cut' },
  cut: { to: 'bundled', label: 'Record bundled' },
};
/** What can happen next to a lay, most useful first. Empty when the lay is finished. */
export function layNext(l: Lay): Next[] {
  // fix14a (C14-04): a cancelled lay has no next step, and a closed order's lays do not start.
  if (l.status === 'cancelled') return [];
  if (l.status === 'planned' && orderClosed(l.orderId)) return [];
  if (floorLayOf(l.id)) return l.status === 'bundled' ? [] : [{ act: 'floor', label: 'Open on the floor', primary: true }];
  const step = STEP[l.status];
  if (!step) return [];
  // A stale lay cannot start (Rust refuses it): no Prepare or Start button, the cell says why (C13-12).
  if (l.status === 'planned' && l.stale) return [];
  if (l.status === 'planned') return [{ act: 'prepare', label: 'Prepare lay sheet', primary: true }, { act: 'status', to: step.to, label: step.label }];
  return [{ act: 'status', to: step.to, label: step.label, primary: true }];
}
/** Table cell with the next-step buttons of a lay (Order > Lays, Cutting floor > Lays in the job database). */
export function layStepCell(l: Lay): string {
  const next = layNext(l);
  if (l.status === 'cancelled') return '<span class="hint">Cancelled</span>';
  if (l.status === 'planned' && orderClosed(l.orderId)) return `<span class="hint">Order ${esc(statusLabel(jobDb.order(l.orderId)?.status ?? '').toLowerCase())}</span>`;
  if (l.status === 'planned' && l.stale) return `<span class="lay-steps">${staleTag(l.stale)}<span class="hint">Make a new marker for this lay</span></span>`;
  if (!next.length) return `<span class="lay-done">${icon('check')}Done</span>`;
  return `<span class="lay-steps">${next.map(s => `<button type="button" class="small${s.primary ? ' primary' : ''}" data-lay-act="${s.act}" data-lay-id="${esc(l.id)}"${s.to ? ` data-lay-to="${esc(s.to)}"` : ''}>${esc(s.label)}</button>`).join('')}</span>`;
}

/** The job-database lay the Spreading page should prepare next (set by "Prepare lay sheet"). */
let wantedSource: string | null = null;
export function takeWantedSource(): string | null { const v = wantedSource; wantedSource = null; return v; }

const layLabel = (l: Lay) => `${l.id} · ${jobDb.order(l.orderId)?.po ?? l.orderId} · ${l.colour} · ${n(l.plies)} plies`;
/** Planned job-database lays that the floor does not track yet: sources for "Prepare a lay". */
export function jobLayOptions(): Array<{ value: string; label: string }> {
  const order = currentOrderId();
  return jobDb.lays().filter(l => l.status === 'planned' && !floorLayOf(l.id) && !orderClosed(l.orderId))
    .sort((a, b) => Number(b.orderId === order) - Number(a.orderId === order) || a.id.localeCompare(b.id, undefined, { numeric: true }))
    // fix14a (C14-03): a lay the order no longer needs says so in the list (Rust surplus); the floor refuses it.
    .map(l => { const s = jobDb.progress?.(l.orderId)?.surplus?.lays.find(x => x.lay === l.id); return { value: `job:${l.id}`, label: `Job lay ${layLabel(l)}${s ? (s.whole ? ' · not needed by the order' : ` · ${n(s.over)} over the order`) : ''}` }; });
}
/** Everything the floor needs to prepare a job-database lay: the saved marker (job + layout) of the lay, its passes,
 * and the identity that must not change (lay id, PO, colour) and the rolls the plan assigned. */
export function jobLaySource(value: string): { job: Job; marker: MarkerResult; passes: number; lay: string; order: string; colour: string; rolls: string[]; endMm: number | null } {
  const id = value.replace(/^job:/, ''), l = jobDb.lays().find(x => x.id === id);
  if (!l) throw new Error(`Lay ${id} is no longer in the job database.`);
  const marker = jobDb.record(l.markerId), mo = marker?.kind === 'marker' ? jobDb.record(marker.data.marker_order_id) : undefined;
  const saved = marker?.kind === 'marker' ? marker.data.result as { job?: Job; result?: MarkerResult } | null : null;
  if (!saved?.job || !saved.result || mo?.kind !== 'marker_order') throw new Error(`The marker of lay ${id} has no saved layout. Open it in the marker editor, nest it and save it to the order again.`);
  const layers = mo.data.lay_type === 'open' ? 1 : 2;
  const job: Job = { ...structuredClone(saved.job), order: { sizes: { ...mo.data.size_ratio } } };
  // C12-19: the lay sheet uses the end allowance its cut plan used, so plan and lay sheet give the same cloth.
  const plan = jobDb.record(l.cutPlanId), planned = plan?.kind === 'cut_plan' ? (plan.data.legacy_v2 as { options?: { end_allowance_mm?: number } } | null)?.options?.end_allowance_mm : undefined;
  return { job, marker: structuredClone(saved.result), passes: Math.max(1, Math.round(l.plies / layers)), lay: l.id, order: jobDb.order(l.orderId)?.po ?? l.orderId, colour: l.colour, rolls: l.rolls, endMm: typeof planned === 'number' ? planned : null };
}

/** One click handler for every next-step button in the app. */
export function installLaySteps(host: LayStepHost): void {
  document.addEventListener('click', async event => {
    const b = (event.target as Element).closest<HTMLButtonElement>('[data-lay-act]'); if (!b || b.disabled) return;
    const l = jobDb.lays().find(x => x.id === b.dataset.layId); if (!l) { host.message('This lay is no longer in the job database.', true); return; }
    event.preventDefault(); event.stopPropagation();
    if (b.dataset.layAct === 'floor') {
      const floorId = floorLayOf(l.id)!;
      await host.go(8, 'tracking');
      requestAnimationFrame(() => { const s = find<HTMLSelectElement>('#floor-track-lay'); if (s) { s.value = floorId; s.dispatchEvent(new Event('change')); } });
      return;
    }
    if (b.dataset.layAct === 'prepare') {
      wantedSource = `job:${l.id}`;
      await host.go(8, 'spreading');
      requestAnimationFrame(() => window.dispatchEvent(new CustomEvent('beta-floor-source', { detail: `job:${l.id}` })));
      return;
    }
    const to = b.dataset.layTo!;
    void (async () => {
      // fix15a (C15-01): a lay over the order (Rust surplus) asks who decides and why instead of a plain confirm; Rust
      // refuses the step without that decision whatever screen or API sends it.
      const over = to !== 'bundled' ? jobDb.progress(l.orderId).surplus?.lays.find(x => x.lay === l.id) : undefined;
      let decision: Decision | null = null;
      if (over && (over.accepted ?? 0) < over.over) {
        decision = await acceptOverOrder(`${l.id} cuts ${n(over.over)} garments more than ${jobDb.order(l.orderId)?.po ?? 'the order'} needs${over.whole ? ' (the order does not need this lay at all)' : ''}. Cancel or shorten it in Lays, or write who decides to ${STEP[l.status]?.label.toLowerCase() ?? 'go on'} anyway and why.`);
        if (!decision) return;
      } else if (!await host.confirm(`${layLabel(l)}: record "${statusLabel(to)}" in the job database? The lay's history keeps the time of this step.`, STEP[l.status]?.label ?? 'Record')) return;
      const send = (d: Decision | null) => {
        const record = jobDb.record(l.id);
        if (record?.kind !== 'lay') throw new Error('This lay is no longer in the job database.');
        return jobDb.execute({ op: 'put', id: l.id, status: to, entity: { kind: 'lay', data: record.data }, ...(d ? { by: d.by, reason: d.reason } : {}) });
      };
      b.disabled = true;
      try {
        try { await send(decision); }
        catch (error) {
          // The order changed after this screen was drawn: Rust says it is over the order now.
          const text = error instanceof Error ? error.message : String(error);
          if (decision || !isOverOrder(text)) throw error;
          decision = await acceptOverOrder(text); if (!decision) throw error;
          await send(decision);
        }
        host.message(`${l.id}: ${statusLabel(to).toLowerCase()} recorded.${decision ? ` Over the order, decided by ${decision.by}.` : ''}${to === 'bundled' ? ' Print its tickets on the Cutting floor if the floor tracks this lay.' : ''}`);
      } catch (error) {
        host.message(`${l.id} was not changed: ${error instanceof Error ? error.message : String(error)}`, true);
      } finally { b.disabled = false; }
    })();
  });
}

/** Bundles screen with an open order (C11-09, C11-11): the order's lays and bundles from the job database come
 * first; the editor-only form (a marker without an order) folds away under its own heading. */
export function installOrderBundles(host: LayStepHost): void {
  const screen = find<HTMLElement>('#screen-7'); if (!screen) return;
  const head = screen.querySelector('.screen-head, .floor-heading, h1')?.closest('div, header') ?? screen.firstElementChild;
  const box = document.createElement('section'); box.className = 'order-bundles panel'; box.id = 'order-bundles'; box.setAttribute('aria-labelledby', 'order-bundles-title');
  (head ?? screen).after(box);
  // The editor-only sections: everything after the order panel. They fold into one "without an order" group.
  const manual = document.createElement('details'); manual.className = 'manual-bundles'; manual.id = 'manual-bundles';
  manual.innerHTML = '<summary><span>Bundles for a marker without an order</span><small>Enter the lay by hand: current editor marker or a cut-plan lay</small></summary>';
  const rest = Array.from(screen.children).filter(e => e !== box && e !== head && !e.matches('.screen-head, .floor-heading, .order-strip, [data-screen-info], .sr-only'));
  if (rest.length) { rest[0]!.before(manual); manual.append(...rest); }
  const render = () => {
    const o = jobDb.order(currentOrderId() ?? '');
    box.hidden = !o;
    manual.open = !o || manual.dataset.userOpen === 'true';
    if (!o) return;
    const lays = jobDb.lays().filter(l => l.orderId === o.id).sort((a, b) => a.id.localeCompare(b.id, undefined, { numeric: true }));
    const bundles = jobDb.bundles().filter(b => lays.some(l => l.id === b.layId));
    const p = jobDb.progress(o.id);
    const bySizeRows = new Map<string, { bundles: number; garments: number; issued: number }>();
    for (const b of bundles) {
      const key = `${b.layId}|${b.size}`, row = bySizeRows.get(key) ?? { bundles: 0, garments: 0, issued: 0 };
      row.bundles++; row.garments += b.quantity; if (b.status === 'issued' || b.status === 'sewn') row.issued += b.quantity;
      bySizeRows.set(key, row);
    }
    const rows = [...bySizeRows.entries()].map(([k, v]) => { const [lay, size] = k.split('|') as [string, string]; return { lay, size, ...v }; })
      .sort((a, b) => a.lay.localeCompare(b.lay, undefined, { numeric: true }) || bySize(a.size, b.size));
    const garments = bundles.reduce((a, b) => a + b.quantity, 0);
    // fix13a (C13-28): a floor-tracked lay keeps one kit per garment (all its parts); the floor's release files count
    // floor bundles (one part and size over a few plies). Name each count for what it counts.
    const kits = bundles.filter(b => b.id.includes(':kit:')).length, loose = bundles.length - kits;
    const counted = [kits ? `${n(kits)} garment kit${kits === 1 ? '' : 's'}` : '', loose ? `${n(loose)} bundle${loose === 1 ? '' : 's'}` : ''].filter(Boolean).join(' · ') || '0 bundles';
    const layRows = lays.map(l => { const m = jobDb.markers().find(x => x.id === l.markerId); const own = bundles.filter(b => b.layId === l.id);
      return `<tr><th scope="row">${esc(l.id)}</th><td>${esc(l.colour)}</td><td>${esc(m ? markerFabric(m) : '')}</td><td class="num">${n(l.plies)}</td><td class="num">${own.length ? n(own.length) : '—'}</td><td>${statusTag(l.status)}${staleTag(l.stale)}</td><td>${layStepCell(l)}</td></tr>`; }).join('');
    box.innerHTML = `<header class="panel-head"><h2 id="order-bundles-title">${icon('bundles')}Bundles of ${esc(o.po)}</h2><span class="hint">${counted} · ${n(garments)} garments · ${n(p.issued)} issued to sewing</span>
        <button type="button" class="small ghost" data-go-order="${esc(o.id)}">${icon('file')}Open order</button></header>
      <div class="ob-grid">
        <div class="table-wrap"><table class="ob-table"><caption class="sr-only">Lays of ${esc(o.po)}</caption><thead><tr><th scope="col">Lay</th><th scope="col">Colour</th><th scope="col">Fabric</th><th scope="col" class="num">Plies</th><th scope="col" class="num" title="Garment kits: one per garment, all parts">Kits</th><th scope="col">Status</th><th scope="col">Next step</th></tr></thead><tbody>${layRows || '<tr><td colspan="7" class="empty">No lays yet. Make a cut plan for this order.</td></tr>'}</tbody></table></div>
        <div class="table-wrap"><table class="ob-table"><caption class="sr-only">Bundles by lay and size</caption><thead><tr><th scope="col">Lay</th><th scope="col">Size</th><th scope="col" class="num" title="Garment kits: one per garment, all parts">Kits</th><th scope="col" class="num">Garments</th><th scope="col" class="num">Issued</th></tr></thead><tbody>${rows.map(r => `<tr><th scope="row">${esc(r.lay)}</th><td>${esc(r.size)}</td><td class="num">${n(r.bundles)}</td><td class="num">${n(r.garments)}</td><td class="num">${n(r.issued)}</td></tr>`).join('') || '<tr><td colspan="5" class="empty">No bundles yet. A lay gets bundles when it is cut and bundled.</td></tr>'}</tbody></table></div>
      </div>
      <p class="hint">${(() => {
        // C12-28: say how to get tickets now: a planned lay prints its tickets as soon as it is prepared on the floor.
        const planned = lays.find(l => l.status === 'planned' && !floorLayOf(l.id));
        const tracked = lays.filter(l => floorLayOf(l.id)).map(l => l.id);
        return `Bundle tickets with QR codes and piece stickers print as soon as a lay is prepared on the Cutting floor (Spreading, Release files).${tracked.length ? ` Ready now: ${esc(tracked.join(', '))}.` : ''}${planned ? ` To see them, press Prepare lay sheet on ${esc(planned.id)}, then Prepare.` : ''} Lays recorded before floor tracking keep their bundle counts only. A kit is one garment with all its parts; the floor's tickets count floor bundles (one part and size over a few plies), so the two numbers differ.`;
      })()}</p>`;
  };
  manual.addEventListener('toggle', () => { if (jobDb.order(currentOrderId() ?? '')) manual.dataset.userOpen = String(manual.open); window.dispatchEvent(new Event('beta-actions')); });
  box.addEventListener('click', event => { const b = (event.target as Element).closest<HTMLElement>('[data-go-order]'); if (b) window.dispatchEvent(new CustomEvent('beta-open-order', { detail: b.dataset.goOrder })); });
  jobDb.onChange(render); window.addEventListener('beta-jobdb', render); window.addEventListener('beta-order', render);
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === 7) render(); });
  render();
  void host;
}

/** Cut tracking with no floor lay yet: list the job-database lays with their next step instead of "No saved lays". */
export function jobLaysHtml(): string {
  const order = currentOrderId();
  const lays = jobDb.lays().filter(l => (!order || l.orderId === order) && l.status !== 'cancelled' && (order ? true : !orderClosed(l.orderId))).sort((a, b) => a.id.localeCompare(b.id, undefined, { numeric: true }));
  if (!lays.length) return '<p class="floor-empty-note">No lays yet. Make a cut plan for an order, then prepare its lays here.</p>';
  const o = order ? jobDb.order(order) : undefined;
  return `<p>${o ? `Lays of ${esc(o.po)} in the job database.` : 'Lays in the job database.'} Prepare a lay sheet to track spreading and cutting here with measured roll use, or record each step of the lay.</p>
    <div class="floor-scroll"><table><caption>Lays in the job database</caption><thead><tr><th scope="col">Lay</th><th scope="col">Order</th><th scope="col">Colour</th><th scope="col" class="num">Plies</th><th scope="col">Status</th><th scope="col">Next step</th></tr></thead><tbody>${lays.map(l => `<tr><th scope="row">${esc(l.id)}</th><td>${esc(jobDb.order(l.orderId)?.po ?? l.orderId)}</td><td>${esc(l.colour)}</td><td class="num">${n(l.plies)}</td><td>${statusTag(l.status)}</td><td>${layStepCell(l)}</td></tr>`).join('')}</tbody></table></div>`;
}

/** Cutting floor dashboard while the floor tracks no lay yet (C11-12): the job database's lays and garments,
 * so the sample factory never shows a page of dashes. Counts and totals come from Rust; this only adds them up. */
export function jobDashboardHtml(): string {
  const lays = jobDb.lays().filter(l => l.status !== 'cancelled' && !orderClosed(l.orderId)), t = jobDb.totals(true);
  if (!lays.length) return '';
  const by = new Map<string, number>(); for (const l of lays) by.set(l.status, (by.get(l.status) ?? 0) + 1);
  const order = ['planned', 'spreading', 'spread', 'cut', 'bundled'];
  const statusText = order.filter(s => by.get(s)).map(s => `${by.get(s)} ${statusLabel(s).toLowerCase()}`).join(' · ');
  const metres = (statuses: string[]) => lays.filter(l => statuses.includes(l.status)).reduce((a, l) => {
    const r = jobDb.record(l.id); return a + (r?.kind === 'lay' ? r.data.assigned_rolls.reduce((x, u) => x + u.length_m, 0) : 0); }, 0);
  const effs = [...new Set(lays.map(l => l.markerId))].map(id => jobDb.markers().find(m => m.id === id)?.efficiency).filter((e): e is number => typeof e === 'number' && e > 0);
  const eff = effs.length ? (Math.min(...effs) === Math.max(...effs) ? `${(effs[0]! * 100).toFixed(1)}%` : `${(Math.min(...effs) * 100).toFixed(1)}–${(Math.max(...effs) * 100).toFixed(1)}%`) : '—';
  const metric = (title: string, v: string, detail: string) => `<article><span>${esc(title)}</span><strong>${esc(v)}</strong><small>${esc(detail)}</small></article>`;
  // fix15a (C15-06): Rust's per-cell share, rounded down.
  const pct = (key: 'cut' | 'issued', v: number) => t.ordered ? ` (${percentText(percentOf(t, key, v))})` : '';
  return `<div class="floor-metrics">${metric('Lays in the job database', n(lays.length), statusText)}${metric('Fabric in lays to spread', `${metres(['planned', 'spreading']).toFixed(1)} m`, 'Roll lengths the cut plans assigned to planned and spreading lays')}${metric('Fabric in spread and cut lays', `${metres(['spread', 'cut', 'bundled']).toFixed(1)} m`, 'Planned use; measured use appears once the floor records the lay')}${metric('Garments cut', n(t.cut), `${n(t.spread)} spread · ${n(t.ordered)} ordered${pct('cut', t.cut)}`)}${metric('Issued to sewing', n(t.issued), `garments${pct('issued', t.issued)}`)}${metric('Marker efficiency', eff, 'Markers used by these lays')}</div>
    <div class="floor-empty"><p>The floor has not recorded a lay yet, so measured fabric, variance and cutting yield are empty. Prepare a lay sheet from a planned lay to record them.</p><div class="toolgroup"><button type="button" class="small primary" data-floor-page-go="spreading">Prepare a lay</button><button type="button" class="small" data-floor-page-go="tracking">Record lay steps</button></div></div>`;
}
