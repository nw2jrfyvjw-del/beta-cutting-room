/** Job database as the screens see it: orders, styles, markers, lays and rolls, linked by id.
 *
 * The data lives in data9's Rust job database (src/jobdb: WASM engine + IndexedDB journal; the same commands run
 * on a BETA server). This module only turns its records into the small "view" rows the screens draw, keeps a
 * cache for synchronous drawing, and refreshes it after every command. Rust owns validation, status changes and
 * the progress numbers (ordered / planned / spread / cut / issued per colour and size).
 * If the job-database WASM cannot load (a test or an old build), data9's in-memory UI fixture is used and the
 * status bar says so; nothing is saved then. */
import type { Command, JobDatabase, JobRecord, Order as DbOrder, Project, ProgressRow, ProgressTotals } from '../jobdb/contract';
import { READ_OPS } from '../jobdb/contract';
import { emptyProject } from '../jobdb/contract';
import { localDay } from '../dates';
import { servedByBeta, knownShared } from '../server/session';

export type OrderStatus = string;
export interface FabricGroup { id: string; name: string; widthMm: number; gsm: number; price: number; priceUnit: 'per_m' | 'per_kg'; layType: string }
export interface Order {
  id: string; po: string; buyer: string; styleId: string;
  colours: string[]; sizes: string[];
  /** Garments ordered: colour -> size -> quantity (the order's own lines, not totals). */
  quantities: Record<string, Record<string, number>>;
  due: string; status: OrderStatus; fabricGroups: FabricGroup[]; updated: string;
}
export interface Style { id: string; code: string; name: string; sizes: string[]; pieces: number; status: string; updated: string;
  /** Fabric groups a new order of this style starts with (saved with the style, fix12). */
  fabrics: FabricGroup[] }
export interface Marker { id: string; name: string; orderId: string; styleId: string; fabricGroup: string; ratio: Record<string, number>; widthMm: number; lengthMm: number; efficiency: number; status: string; version: number; updated: string;
  /** fix16a (C16-03): "stripes 25 mm · 2 match pairs", "one-way": what the cutting room must keep for this marker. */
  fabricRule?: string;
  /** Set when the pattern changed after this marker was made (Rust stale mark): the plain reason. */
  stale?: string }
export interface Lay { id: string; orderId: string; cutPlanId: string; markerId: string; colour: string; plies: number; status: string; rolls: string[]; updated: string;
  /** Set when the lay's marker is stale (Rust stale mark), so the lay cannot start: the plain reason (C13-12). */
  stale?: string }
export interface Roll { id: string; lot: string; dyeLot: string; shade: string; lengthM: number; widthMm: number; fabricGroup: string; colour: string; orderId?: string; status: string }
/** Order progress from Rust: one row per colour and size, and the order's totals (Rust `totals` query). */
/** `planned` is the main fabric; `plannedComplete` counts garments with every fabric group in a lay (C11-07). */
export interface Progress { ordered: number; planned: number; plannedComplete: number; spread: number; cut: number; issued: number; rows: ProgressRow[];
  /** Where the order is in production, from its lays and floor records (Rust `production_stage`, int13): not_planned,
   * part_planned, planned, cutting, cut, sent_to_sewing. The user's own order status is `Order.status`. */
  stage: string;
  /** fix14a (C14-03): garments planned above the order (and approved overcut), and the lays it does not need (Rust). */
  overPlanned?: number; surplus?: import('../jobdb/contract').OrderSurplus;
  /** fix15a (C15-06): Rust's share of the order per figure (never rounded up) and the ordered garments in no lay. */
  percent?: ProgressTotals['percent']; notInLay?: number }
export type PercentKey = 'planned' | 'spread' | 'cut' | 'issued' | 'planned_complete';
/** fix15a (C15-06): the share of the order from Rust: per colour and size at most what was ordered, rounded down
 * (1,800 of 1,803 is 99.8 %, never 100 %). The fallback (an old engine) also rounds down. */
export function percentOf(t: { ordered: number; percent?: ProgressTotals['percent'] }, key: PercentKey, value: number): number {
  const rust = t.percent?.[key];
  if (typeof rust === 'number') return rust;
  // Same rule as Rust's percent_share (fix16c, C16-36): rounded to 0.1, with 99.9 and 0.1 held for almost all and almost none.
  if (!t.ordered || value <= 0) return 0;
  const part = Math.min(value, t.ordered);
  return part === t.ordered ? 100 : Math.min(999, Math.max(1, Math.floor((part * 2000 + t.ordered) / (2 * t.ordered)))) / 10;
}
/** "99.8 %", "100 %". */
export const percentText = (v: number): string => `${Number.isInteger(v) ? v : v.toFixed(1)} %`;
export interface Alert { level: 'warn' | 'bad'; text: string; orderId?: string }

export interface JobDb {
  source(): { name: string; sample: boolean; live: boolean; revision: number; ready: boolean };
  orders(): Order[]; styles(): Style[]; markers(): Marker[]; lays(): Lay[]; rolls(): Roll[];
  order(id: string): Order | undefined; style(id: string): Style | undefined;
  progress(orderId: string): Progress;
  floorSnapshot(): import("../floor-types").FloorState|undefined;
  /** Whole-factory totals from Rust (all orders in the job database). */
  totals(openOnly?: boolean): ProgressTotals;
  statuses(kind: JobRecord['kind']): string[];
  alerts(): Alert[];
  /** Any job-database command (put, delete, search …); the view refreshes after it. */
  execute(command: Command): Promise<unknown>;
  saveOrder(order: Order): Promise<void>;
  saveQuantity(orderId: string, colour: string, size: string, quantity: number): Promise<void>;
  openSample(): Promise<void>;
  saveProject(): Promise<Blob | null>;
  openProject(file: Blob): Promise<void>;
  onChange(fn: () => void): () => void;
  savedAt(): string | null;
  /** The raw database (for screens that need records the view does not cover). */
  database(): JobDatabase | null;
  /** One record of the cached snapshot (no copy of the whole project). */
  record(id: string): JobRecord | undefined;
  /** Floor lay id -> job-database lay id (Rust floor_links). */
  floorLinks(): Record<string, string>;
  /** Bundles of every lay (job database). */
  bundles(): Bundle[];
}
export interface Bundle { id: string; layId: string; size: string; quantity: number; status: string }

const ZERO: Progress = { ordered: 0, planned: 0, plannedComplete: 0, spread: 0, cut: 0, issued: 0, rows: [], stage: 'not_planned' };
const NONE: ProgressTotals = { ordered: 0, planned: 0, spread: 0, cut: 0, issued: 0 };
const totalsOf = (v: unknown): ProgressTotals => {
  const t = v as Partial<ProgressTotals> | null;
  return { ordered: Number(t?.ordered ?? 0), planned: Number(t?.planned ?? 0), planned_complete: Number(t?.planned_complete ?? t?.planned ?? 0), spread: Number(t?.spread ?? 0), cut: Number(t?.cut ?? 0), issued: Number(t?.issued ?? 0),
    ...(t?.percent ? { percent: t.percent } : {}), ...(t?.not_in_lay ? { not_in_lay: Number(t.not_in_lay) } : {}) };
};
// C14-05: the calendar day in this computer's time zone (a UTC day dated evening work in India as yesterday).
const day = (ms: number) => localDay(ms);
const SIZE_ORDER = ['XXS', 'XS', 'S', 'M', 'L', 'XL', 'XXL', 'XXXL', '3XL', '4XL'];
const bySize = (a: string, b: string) => { const i = SIZE_ORDER.indexOf(a), j = SIZE_ORDER.indexOf(b); return i >= 0 && j >= 0 ? i - j : a.localeCompare(b, undefined, { numeric: true }); };

/** Short fabric name for tables, in sentence case like every other label (C13-19: "Main Fabric" next to "Main
 * fabric"): "Single jersey 180 GSM, 100% cotton" -> "Single jersey", "1x1 rib 240 GSM" -> "1x1 rib",
 * "main-fabric" -> "Main fabric". The full name stays on the order's fabric groups and in tooltips. */
export function fabricShort(name: string): string {
  const short = name.replace(/[\s,]+\d+(\.\d+)?\s*(gsm|g\/m2|g\/m²|oz).*$/i, '').replace(/,.*$/, '').trim() || name.trim();
  const words = /^[a-z0-9]+(-[a-z0-9]+)+$/.test(short) ? short.replace(/-/g, ' ') : short;
  return words.charAt(0).toUpperCase() + words.slice(1);
}
/** The fabric group of a marker (order + group id), as the order defines it. */
export function fabricGroupOf(orderId: string, groupId: string): FabricGroup | undefined {
  return jobDb.order(orderId)?.fabricGroups.find(g => g.id === groupId);
}
/** Short fabric label for a marker, e.g. "Single Jersey"; the group id when the order has no such group. */
export function markerFabric(m: { orderId: string; fabricGroup: string }): string {
  const g = fabricGroupOf(m.orderId, m.fabricGroup);
  return g ? fabricShort(g.name) : fabricShort(m.fabricGroup);
}

/** Records -> view rows. Pure; tested in jobdb.test.ts. */
export function viewOf(project: Project) {
  const all = Object.values(project.records);
  const of = <K extends JobRecord['kind']>(kind: K) => all.filter((r): r is Extract<JobRecord, { kind: K }> => r.kind === kind);
  const styles: Style[] = of('style').map(r => {
    const chart = r.data.size_chart as { sizes?: string[]; fabrics?: import('../jobdb/contract').FabricGroup[] } | null;
    const fabrics = Array.isArray(chart?.fabrics) ? chart!.fabrics.map(f => ({ id: f.id, name: f.name, widthMm: f.width_mm, gsm: f.gsm, price: f.price, priceUnit: f.price_unit, layType: f.lay_type })) : [];
    return { id: r.id, code: r.id, name: r.data.name, sizes: Array.isArray(chart?.sizes) ? chart!.sizes : [], pieces: r.data.piece_ids.length, status: r.status, updated: day(r.updated_at), fabrics };
  });
  const orders: Order[] = of('order').map((r: DbOrder) => {
    const colours = [...new Set(r.data.quantities.map(q => q.colour))];
    const sizes = [...new Set(r.data.quantities.map(q => q.size))].sort(bySize);
    const quantities: Order['quantities'] = {};
    for (const q of r.data.quantities) (quantities[q.colour] ??= {})[q.size] = q.quantity;
    return { id: r.id, po: r.data.po_number, buyer: r.data.buyer_ref ?? '', styleId: r.data.style_id, colours, sizes, quantities, due: r.data.delivery_date, status: r.status,
      fabricGroups: r.data.fabric_groups.map(f => ({ id: f.id, name: f.name, widthMm: f.width_mm, gsm: f.gsm, price: f.price, priceUnit: f.price_unit, layType: f.lay_type })), updated: day(r.updated_at) };
  });
  const markerOrders = new Map(of('marker_order').map(r => [r.id, r]));
  const markers: Marker[] = of('marker').map(r => {
    const mo = markerOrders.get(r.data.marker_order_id);
    const order = orders.find(o => o.id === mo?.data.order_id);
    return { id: r.id, name: r.data.name, orderId: mo?.data.order_id ?? '', styleId: order?.styleId ?? '', fabricGroup: mo?.data.fabric_group_id ?? '', ratio: mo?.data.size_ratio ?? {},
      widthMm: mo?.data.width_mm ?? 0, lengthMm: Math.round(r.data.length_m * 1000), efficiency: r.data.efficiency, status: r.status, version: r.data.version, updated: day(r.updated_at),
      ...(project.stale?.[r.id] ? { stale: project.stale[r.id]!.reason } : {}), ...fabricRuleOf(r.data.result) };
  });
  const plans = new Map(of('cut_plan').map(r => [r.id, r]));
  // The same mark Rust uses to refuse the start of a lay: its own marker's, or its plan's when the marker has no
  // recorded pattern (revisions.rs check_stale_use).
  const layStale = (markerId: string, planId: string) => project.stale?.[markerId]?.reason ?? (project.pattern_basis?.[markerId] ? undefined : project.stale?.[planId]?.reason);
  const lays: Lay[] = of('lay').map(r => { const stale = layStale(r.data.marker_id, r.data.cut_plan_id); return { id: r.id, orderId: plans.get(r.data.cut_plan_id)?.data.order_id ?? '', cutPlanId: r.data.cut_plan_id, markerId: r.data.marker_id, colour: r.data.colour,
    plies: r.data.plies, status: r.status, rolls: r.data.assigned_rolls.map(a => a.roll_id), updated: day(r.updated_at), ...(stale ? { stale } : {}) }; });
  const rolls: Roll[] = of('roll').map(r => ({ id: r.id, lot: r.data.roll.lot, dyeLot: r.data.roll.dye_lot, shade: r.data.roll.shade_group, lengthM: r.data.roll.measured_length_m,
    widthMm: r.data.roll.usable_width_mm, fabricGroup: r.data.fabric_group_id, colour: r.data.colour, status: r.status,
    orderId: orders.find(o => o.fabricGroups.some(f => f.id === r.data.fabric_group_id) && o.colours.includes(r.data.colour))?.id }));
  const bundles: Bundle[] = of('bundle').map(r => ({ id: r.id, layId: r.data.lay_id, size: r.data.size, quantity: r.data.quantity, status: r.status }));
  return { orders, styles, markers, lays, rolls, bundles };
}

/** Totals of a progress answer, only for an engine without the `totals` query (data9's UI fixture). The real job
 * database answers `{op:'totals'}` in Rust, and the view uses that. */
export function progressTotal(rows: ProgressRow[]): Omit<Progress, 'rows' | 'stage'> {
  const total = rows.find(r => !r.colour && !r.size);
  if (total) return { ordered: total.ordered, planned: total.planned, plannedComplete: total.planned_complete ?? total.planned, spread: total.spread, cut: total.cut, issued: total.issued };
  return rows.reduce((a, r) => ({ ordered: a.ordered + r.ordered, planned: a.planned + r.planned, plannedComplete: a.plannedComplete + (r.planned_complete ?? r.planned), spread: a.spread + r.spread, cut: a.cut + r.cut, issued: a.issued + r.issued }), { ordered: 0, planned: 0, plannedComplete: 0, spread: 0, cut: 0, issued: 0 });
}

/** The browser refused to store the change (quota): the message from jobdb/storage.ts, or the browser's own error. */
/** C14-40: the work changed somewhere else first (another tab or window, another user, a newer revision). */
export const isElsewhereChange = (text: string): boolean => /another (tab|window)|changed (in|by) another|revision conflict|reload before editing|changed by someone|after your screen was loaded/i.test(text);
/** A shared server refused or could not take the change (a conflict, no connection, sign-in ended): the server says so. */
export const isNotSaved = (text: string): boolean => isElsewhereChange(text) || /(change|it) was not saved/i.test(text);
export const isStorageFull = (error: unknown): boolean => /storage is full|QuotaExceeded|quota/i.test(error instanceof Error ? `${error.name} ${error.message}` : String(error));

export function createJobView(): JobDb & { attach(db: JobDatabase, live: boolean): Promise<void>; failed(error: string): void; refreshView(): Promise<void> } {
  let db: JobDatabase | null = null, live = false, project: Project = emptyProject();
  let view = viewOf(project), savedAt: string | null = null;
  let alertRows: Alert[] = [];
  const statusLists = new Map<string, string[]>();
  const progress = new Map<string, Progress>();
  let factory: ProgressTotals = NONE, openFactory: ProgressTotals = NONE;
  const listeners = new Set<() => void>();
  async function refresh(): Promise<void> {
    if (!db) return;
    // A read-only view needs no copy: each command returns a new project object and nothing changes it afterwards.
    project = (db.peek?.() ?? db.snapshot()) as Project;
    // Let the browser paint after copying a large ledger before building its view.
    await new Promise(resolve=>setTimeout(resolve,0));
    view = viewOf(project);
    progress.clear();
    // One Rust query validates and serializes the project once, not twice per order.
    try {
      const overview = await db.execute({ op: 'overview',date:localDay(Date.now()) }) as import('../jobdb/contract').ProgressOverview;
      if (!overview?.orders || !overview.totals) throw new Error('Overview is unavailable.');
      for (const o of view.orders) {
        const item = overview.orders[o.id];
        if (!item || !Array.isArray(item.rows)) throw new Error('Incomplete order overview.');
        { const t = totalsOf(item.totals); progress.set(o.id, { ...t, plannedComplete: t.planned_complete ?? t.planned, rows: item.rows, stage: String((item as { stage?: string }).stage ?? 'not_planned'), overPlanned: Number(item.totals?.over_planned ?? 0), ...(item.surplus ? { surplus: item.surplus } : {}), ...(t.not_in_lay ? { notInLay: t.not_in_lay } : {}) }); }
      }
      factory = totalsOf(overview.totals);
      openFactory = totalsOf(overview.open_totals??overview.totals);
      clockWarning(overview.clock);
      alertRows=overview.alerts??[];
      for(const [kind,values] of Object.entries(overview.statuses??{}))statusLists.set(kind,values);
      listeners.forEach(fn => fn());
      return;
    } catch { progress.clear(); /* Compatibility with old engines and the UI-only fixture. */ }
    alertRows = await db.execute({op:'alerts',date:localDay(Date.now())}) as Alert[] ?? [];
    if (!statusLists.size) for (const kind of ['style','order','marker_order','marker','cut_plan','lay','roll','bundle','floor_record'] as const) {
      statusLists.set(kind, await db.execute({op:'statuses',kind}) as string[]);
    }
    // Counts come from Rust: progress rows per colour and size, and the `totals` query for each order and the factory.
    for (const o of view.orders) {
      try {
        const rows = (await db.execute({ op: 'progress', order_id: o.id })) as ProgressRow[];
        const totals = await db.execute({ op: 'totals', order_id: o.id }).then(v => { const t = totalsOf(v); return { ...t, plannedComplete: t.planned_complete ?? t.planned, stage: String((v as { stage?: string } | null)?.stage ?? 'not_planned'), ...(t.not_in_lay ? { notInLay: t.not_in_lay } : {}) }; }, () => ({ ...progressTotal(rows), stage: 'not_planned' }));
        progress.set(o.id, { ...totals, rows });
      } catch { progress.set(o.id, ZERO); }
    }
    try { factory = totalsOf(await db.execute({ op: 'totals' })); openFactory = totalsOf(await db.execute({ op: 'totals', open_only: true })); }
    catch { factory = [...progress.values()].reduce((a, p) => ({ ordered: a.ordered + p.ordered, planned: a.planned + p.planned, planned_complete: (a.planned_complete ?? 0) + p.plannedComplete, spread: a.spread + p.spread, cut: a.cut + p.cut, issued: a.issued + p.issued }), NONE); }
    listeners.forEach(fn => fn());
  }
  async function run(command: Parameters<JobDatabase['execute']>[0]): Promise<unknown> {
    if (!db) throw new Error('The job database is still starting. Try again in a moment.');
    // fix15a (C15-05): a change says "Saving…" from the moment it is sent until the store (or the server) has it, and
    // the page asks before it closes meanwhile.
    const write = !READ_OPS.has(command.op);
    if (write) return trackChange(runWrite(command));
    return db.execute(command);
  }
  async function runWrite(command: Parameters<JobDatabase['execute']>[0]): Promise<unknown> {
    if (!db) throw new Error('The job database is still starting. Try again in a moment.');
    let data: unknown;
    const before = (db.peek?.() ?? project).revision;
    try { data = await db.execute(command); }
    catch (error) {
      // C13-29, C14-40: a write refused because storage is full or because the work changed elsewhere (another tab, a
      // newer revision) must not leave "Saved" in the status bar. A rule refusal is shown where the user acted; the
      // status bar goes back to the last save.
      const text = error instanceof Error ? error.message : String(error);
      if (live && (isStorageFull(error) || isNotSaved(text))) window.dispatchEvent(new CustomEvent('beta-save-failed', { detail: isStorageFull(error) ? 'Device storage is full.' : text }));
      else if (live) window.dispatchEvent(new CustomEvent('beta-saved', { detail: { at: savedAt ?? new Date().toISOString(), what: 'job database', where: shared ? 'server' : 'browser' } }));
      throw error;
    }
    // fix14b: on a shared server the change is saved there ("Saved on the server" in the status bar).
    // On a shared server only a change that the server saved says "Saved" (a Viewer's look-ups do not).
    const saved = !shared || (db.peek?.() ?? project).revision !== before;
    if (live && saved) { savedAt = new Date().toISOString(); window.dispatchEvent(new CustomEvent('beta-saved', { detail: { at: savedAt, what: 'job database', where: shared ? 'server' : 'browser' } })); }
    // fix15a (C15-05): nothing changed (a look-up, or a change the server already had): the status bar goes back to the
    // last save instead of staying on "Saving…".
    else if (live) window.dispatchEvent(new CustomEvent('beta-saved', { detail: { at: savedAt ?? new Date().toISOString(), what: 'job database', where: shared ? 'server' : 'browser' } }));
    await refresh();
    return data;
  }
  return {
    floorSnapshot: () => structuredClone(project.floor),
    source: () => ({ name: project.name, sample: /sample/i.test(project.name), live, revision: project.revision, ready: !!db }),
    orders: () => view.orders, styles: () => view.styles, markers: () => view.markers, lays: () => view.lays, rolls: () => view.rolls,
    order: id => view.orders.find(o => o.id === id || o.po === id),
    style: id => view.styles.find(s => s.id === id),
    progress: id => progress.get(view.orders.find(o => o.id === id || o.po === id)?.id ?? '') ?? ZERO,
    totals: openOnly => openOnly ? openFactory : factory,
    statuses: kind => statusLists.get(kind) ?? [],
    execute: command => run(command),
    alerts: () => alertRows,
    async saveQuantity(orderId, colour, size, quantity) {
      await run({ op: 'set_order_quantity', order_id: orderId, colour, size, quantity });
    },
    async saveOrder(order) {
      const old = project.records[order.id];
      const data = old?.kind === 'order' ? old.data : { po_number: order.po, buyer_ref: null, delivery_date: order.due, style_id: order.styleId, quantities: [], fabric_groups: [] };
      const quantities = order.colours.flatMap(c => order.sizes.map(s => ({ colour: c, size: s, quantity: order.quantities[c]?.[s] ?? 0 })));
      await run({ op: 'put', id: order.id, status: order.status, entity: { kind: 'order', data: { ...data, po_number: order.po, buyer_ref: order.buyer || null, delivery_date: order.due, style_id: order.styleId, quantities,
        fabric_groups: order.fabricGroups.map(f => ({ id: f.id, name: f.name, width_mm: f.widthMm, gsm: f.gsm, price: f.price, price_unit: f.priceUnit, lay_type: f.layType as 'open' | 'folded' | 'tube' })) } } });
    },
    async openSample() { await run({ op: 'open_sample' }); },
    async saveProject() { return db ? db.saveProject() : null; },
    async openProject(file) { if (!db) throw new Error('The job database is still starting.'); await db.openProject(file); await refresh(); },
    onChange(fn) { listeners.add(fn); return () => listeners.delete(fn); },
    savedAt: () => savedAt,
    database: () => db,
    record: id => project.records[id],
    floorLinks: () => project.floor_links ?? {},
    bundles: () => view.bundles,
    async attach(next, isLive) { db = next; live = isLive; await refresh(); window.dispatchEvent(new Event('beta-jobdb')); },
    /** fix14b: other people's changes arrived from the shared server: rebuild the view and redraw the screens. */
    refreshView: () => refresh(),
    failed(error) { window.dispatchEvent(new CustomEvent('beta-jobdb-error', { detail: error })); },
  };
}

/** fix16a (C16-03): the stripes, checks and nap of a saved marker as a short tag for tables and printouts. */
export function fabricRuleOf(result: unknown): { fabricRule?: string } {
  const job = (result as { job?: { fabric?: { nap?: string; repeat?: { period_x?: number | null; period_y?: number | null } | null }; match_rules?: unknown[] } } | null)?.job;
  const f = job?.fabric, r = f?.repeat, parts: string[] = [];
  const x = r?.period_x && r.period_x > 0 ? r.period_x : 0, y = r?.period_y && r.period_y > 0 ? r.period_y : 0;
  if (x && y) parts.push(`checks ${x} × ${y} mm`); else if (x || y) parts.push(`stripes ${x || y} mm`);
  // One rule per size: count the pairs of points, not the sizes.
  const rules = (job?.match_rules ?? []) as Array<{ a?: { point_id?: string }; b?: { point_id?: string } | null }>;
  const pairs = new Set(rules.map(m => `${m.a?.point_id ?? ''}|${m.b?.point_id ?? ''}`)).size;
  if (pairs) parts.push(`${pairs} match pair${pairs === 1 ? '' : 's'}`);
  if (f?.nap === 'one_way') parts.push('one-way'); else if (f?.nap === 'one_way_per_bundle') parts.push('one way per garment');
  return parts.length ? { fabricRule: parts.join(' · ') } : {};
}

export const jobDb = createJobView();

/** fix15a (C15-05): changes on their way to the job database (queued by a screen, or running). "Saving…" shows from
 * the first one; the page asks before it closes while any is pending. */
let pendingChanges = 0;
export function trackChange<T>(work: Promise<T>): Promise<T> {
  if (pendingChanges++ === 0) window.dispatchEvent(new CustomEvent('beta-saving', { detail: { what: 'job database' } }));
  return work.finally(() => { pendingChanges--; });
}
export const changesPending = (): boolean => pendingChanges > 0 || !!jobDb.database()?.saving?.();
let leaveGuard = false;
/** Ask before the page closes while a change is not stored yet. A number still being typed is committed first. */
export function installLeaveGuard(): void {
  if (leaveGuard) return; leaveGuard = true;
  window.addEventListener('beforeunload', event => {
    const a = document.activeElement as HTMLElement | null;
    if (a && a !== document.body && a.matches('input, textarea, select')) a.blur();
    if (changesPending()) { event.preventDefault(); event.returnValue = ''; }
  });
}

/** A read-only job-database query (plan_markers, next_version, roll_register...). It does not refresh the view or
 * say "Saved": going through jobDb.execute re-rendered every listening screen and reset choices such as the cut plan
 * colour, and each refresh is a full round trip. */
export async function readJobDb(command: Parameters<JobDatabase['execute']>[0]): Promise<unknown> {
  const db = jobDb.database();
  if (!db) throw new Error('The job database is still starting. Try again in a moment.');
  return db.execute(command);
}

/** True when the job database is the shared one on a BETA server (fix14b, C14-01). */
let shared = false;
/** fix16b (C16-26): in this browser every change is dated with this computer's clock. When Rust finds the clock more
 * than a week ahead of the job database's last change, say so once, before the first change is dated with it. */
let clockWarned = false;
function clockWarning(clock: { latest_change: number; ahead_days: number } | undefined): void {
  if (shared || clockWarned || !clock || clock.ahead_days <= 0) return;
  clockWarned = true;
  const day = (ms: number) => new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
  const el = document.getElementById('message');
  if (!el) return;
  el.hidden = false; el.classList.add('error');
  el.textContent = `This computer's date is ${day(Date.now())}, ${clock.ahead_days} days after the last change in the job database (${day(clock.latest_change)}). If the date is wrong, correct it first: every change is dated with this computer's clock. If nobody worked for a while, ignore this.`;
}
export const sharedJobDb = (): boolean => shared;

/** Start the job database. Called once by the shell.
 * - Opened from a BETA server that has a shared job file (`beta-marker serve` with BETA_JOB_FILE): sign in and use the
 *   server's job database; this browser keeps no copy of its own (fix14b, C14-01, server/ui.ts).
 * - Otherwise (GitHub Pages, the desktop app, a plain local server): Rust WASM engine + IndexedDB journal in this
 *   browser, exactly as before. */
let connection: Promise<void> | undefined;
/** A progressive screen upgrade shares the already-open ledger and its subscriptions. */
export function connectJobDb(): Promise<void> {
  return connection ??= connectJobDbOnce().catch(error => {
    // A rejected lazy import must not pin every later connection to that failure.
    connection = undefined;
    jobDb.failed(`The job database could not load. Check the connection and try again. ${error instanceof Error ? error.message : String(error)}`);
  });
}
async function connectJobDbOnce(): Promise<void> {
  const { createDatabase, indexedStore, memoryStore, workerEngine } = await import('../jobdb');
  installLeaveGuard();
  if(servedByBeta()||knownShared())try {
    const { connectShared } = await import('../server/ui');
    let worker: ReturnType<typeof workerEngine> | undefined;
    if (await connectShared(jobDb, () => (worker ??= workerEngine()), () => { shared = true; })) return;
  } catch (error) {
    // The shared database is required once a server says it has one: never fall back to a private copy quietly.
    jobDb.failed(`The shared job database could not start: ${error instanceof Error ? error.message : String(error)}`);
    return;
  }
  try {
    const background = workerEngine();
    // fix15a (C15-04, C15-05): the project stays open in the worker's Rust session; each change is written to
    // IndexedDB as the records it changed, before it is acknowledged.
    const db = await createDatabase(background.session, await indexedStore(), {
      open: background.open,
      onError: error => window.dispatchEvent(new CustomEvent('beta-save-failed', { detail: error.message })),
    });
    await jobDb.attach(db, true);
    // fix14b (C14-59): work an 0.8 build kept in this browser is offered for import on the first start.
    void import('../upgrade').then(m => m.offerLegacyImport(jobDb)).catch(() => undefined);
  } catch (error) {
    const { fakeEngine } = await import('../jobdb/fake');
    await jobDb.attach(await createDatabase(fakeEngine(), memoryStore()), false);
    jobDb.failed(error instanceof Error ? error.message : String(error));
  }
}
