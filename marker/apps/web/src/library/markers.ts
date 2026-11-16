/** Markers in the job database (QA9-03): save the marker open in the workspace under an order and fabric group, with a
 * name from the naming rule, a version and a status (draft, then approved); open a saved marker again; approve it.
 *
 * The job database (Rust) owns the rules: a marker belongs to a marker order (order + fabric group + size ratio +
 * width + lay), an approved marker is locked (a change is a new version), and only approved markers may go to
 * production lays. This module only builds the records and turns the Rust messages into plain words. */
import type { Job, MarkerResult } from '@beta/marker-wasm';
import type { Entity, JobRecord, LayType, Project } from '../jobdb/contract';
import { jobDb, readJobDb, type FabricGroup, type Marker, type Order } from './jobdb';

/** What a marker record keeps: the job and the checked layout, the same pair the marker workspace opens. */
export interface MarkerPayload { job: Job; result: MarkerResult }
export type MarkerStatus = 'draft' | 'approved';
type MarkerRecord = Extract<JobRecord, { kind: 'marker' }>;
type MarkerOrderRecord = Extract<JobRecord, { kind: 'marker_order' }>;

/** int13 (C13-30): records are read from the job database's current project without copying it. `snapshot()` copies
 * the whole project (8 MB for a 30-lay order): one copy per marker made Cut plan block the page for 2-4 s. These
 * records are read only; never change them. */
function current(): Readonly<Project> | undefined { const db = jobDb.database(); return db ? db.peek?.() ?? db.snapshot() : undefined; }
function records(): JobRecord[] { return Object.values(current()?.records ?? {}); }
function markerRecord(id: string): MarkerRecord | undefined {
  const r = current()?.records[id];
  return r?.kind === 'marker' ? r : undefined;
}
const hasLayout = (result: unknown): result is MarkerPayload => {
  const r = result as Partial<MarkerPayload> | null | undefined;
  return !!r && typeof r === 'object' && !!r.job && !!r.result && Array.isArray(r.result.placements);
};
/** Does this marker record keep a layout? (No copy: for lists such as the approved markers of an order.) */
export function hasMarkerPayload(id: string): boolean { return hasLayout(markerRecord(id)?.data.result); }

/** The saved layout of a marker record, or null when the record has none (a ledger entry only). A copy, so the marker
 * workspace may change it freely. */
export function markerPayload(id: string): MarkerPayload | null {
  const result = markerRecord(id)?.data.result;
  return hasLayout(result) ? structuredClone({ job: result.job, result: result.result }) : null;
}

/** Lay of a marker job in the job database's words. */
export function layTypeOf(job: Job): LayType {
  const layout = job.fabric.layout ?? 'open';
  return layout === 'tubular' ? 'tube' : layout;
}
/** Sizes and ratio of the marker (garments of each size in one marker). */
export function ratioOf(job: Job): Record<string, number> {
  return Object.fromEntries(Object.entries(job.order?.sizes ?? {}).filter(([, n]) => n > 0));
}
/** Fabric groups of an order that can take this marker: same lay, at least as wide. Rust checks again on save. */
export function fittingGroups(order: Order, job: Job): FabricGroup[] {
  return order.fabricGroups.filter(g => g.layType === layTypeOf(job) && g.widthMm + 1e-6 >= job.fabric.width);
}

/** The marker the workspace shows, when it came from (or was saved to) the job database. */
export interface MarkerLink { id: string; name: string; version: number; status: string; orderId: string; jobName: string }
// Kept in this browser, so a reload (the workspace restores its marker) still knows the saved record.
const LINK_KEY = 'beta-marker-link';
let link: MarkerLink | null = null;
try { link = JSON.parse(localStorage.getItem(LINK_KEY) ?? 'null') as MarkerLink | null; } catch { link = null; }
export function markerLink(job?: Job): MarkerLink | null {
  // Another job opened in the workspace (a file, the demo, a nest of a new job) ends the link.
  if (link && job && job.name !== link.jobName) return null;
  if (link) { const m = jobDb.markers().find(x => x.id === link!.id); if (m) link = { ...link, status: m.status, version: m.version, name: m.name }; }
  return link;
}
/** fix15a (C15-10): the fabric of a job-database marker (its order's fabric group) for the costing sheet of the Excel
 * report. Rust computes metres, kilograms and cost per garment and per dozen. fix16a (C16-07, C16-16): a GSM or price
 * of 0 is "not set" and the sheet says so. */
export function markerCosting(markerId?: string): { fabric: string; gsm: number; price: number; price_unit: 'per_m' | 'per_kg'; currency: string } | null {
  const m = markerId ? jobDb.markers().find(x => x.id === markerId) : undefined; if (!m) return null;
  const g = jobDb.order(m.orderId)?.fabricGroups.find(f => f.id === m.fabricGroup);
  if (!g || !(g.gsm >= 0) || !(g.price >= 0)) return null;
  return { fabric: g.name, gsm: g.gsm, price: g.price, price_unit: g.priceUnit, currency: '₹' };
}
export function setMarkerLink(next: MarkerLink | null): void {
  link = next;
  try { if (next) localStorage.setItem(LINK_KEY, JSON.stringify(next)); else localStorage.removeItem(LINK_KEY); } catch { /* this session only */ }
  window.dispatchEvent(new CustomEvent('beta-marker-link', { detail: next }));
}
function linkTo(m: Marker, payload: MarkerPayload): void {
  setMarkerLink({ id: m.id, name: m.name, version: m.version, status: m.status, orderId: m.orderId, jobName: payload.job.name });
}

/** Title for the marker workspace: "TS-101 Crew neck tee · jersey-SXXL-175" for a job-database marker, else the job name. */
export function markerDisplayName(job: Job): string {
  const link = markerLink(job); if (!link) return job.name;
  const order = jobDb.order(link.orderId), style = order ? jobDb.style(order.styleId) : undefined;
  return [style?.name, link.name].filter(Boolean).join(' · ') || job.name;
}

/** Open a saved marker in the marker workspace. Returns false when the record has no saved layout. */
export function openMarker(id: string, options: { stay?: boolean } = {}): boolean {
  const payload = markerPayload(id), m = jobDb.markers().find(x => x.id === id);
  if (!payload || !m) return false;
  window.dispatchEvent(new CustomEvent('beta-open-document', { detail: { ...structuredClone(payload), stay: options.stay } }));
  linkTo(m, payload);
  return true;
}

const stamp = (prefix: string) => `${prefix}-${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const sameRatio = (a: Record<string, number>, b: Record<string, number>) => {
  const ka = Object.keys(a).sort(), kb = Object.keys(b).sort();
  return ka.length === kb.length && ka.every((k, i) => k === kb[i] && a[k] === b[k]);
};

/** Plain words for the job database's refusals. */
export function markerError(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  if (/width or lay differs/i.test(text)) return 'This fabric group does not fit the marker: the marker is wider than the fabric, or the lay (open, folded, tube) is different. Choose another fabric group.';
  if (/Invalid size ratio/i.test(text)) return 'The marker has a size that this order does not have. Choose the order this marker was made for, or change the size ratio in the marker.';
  if (/Invalid marker measurements/i.test(text)) return 'The marker has no length yet. Nest it first.';
  if (/locked/i.test(text)) return 'This marker is approved and locked. Save the change as a new version.';
  if (/status transition/i.test(text)) return 'This status change is not allowed for the marker.';
  if (/Missing fabric group/i.test(text)) return 'The order has no such fabric group.';
  return text;
}

export interface SaveMarker {
  orderId: string;
  fabricGroupId: string;
  name: string;
  status: MarkerStatus;
  payload: MarkerPayload;
  /** Nesting quality used (quick, production, overnight). */
  preset?: string;
}
/** Save a marker. A new name or a changed approved marker gets the next version; a draft of the same name and order
 * is updated in place. Returns the saved marker. */
export async function saveMarker(input: SaveMarker): Promise<Marker> {
  const { job, result } = input.payload;
  if (!result.placements.length || !(result.length > 0)) throw new Error('The marker has no length yet. Nest it first.');
  const ratio = ratioOf(job);
  if (!Object.keys(ratio).length) throw new Error('The marker has no size ratio. Set the sizes in the marker first.');
  const all = records();
  // One marker order per order + fabric group + size ratio + width + lay.
  const lay = layTypeOf(job);
  let mo = all.find((r): r is MarkerOrderRecord => r.kind === 'marker_order' && r.data.quality_preset !== 'imported' && r.data.order_id === input.orderId && r.data.fabric_group_id === input.fabricGroupId
    && Math.abs(r.data.width_mm - job.fabric.width) < 0.5 && r.data.lay_type === lay && sameRatio(r.data.size_ratio, ratio));
  const draft = mo ? records().find((r): r is MarkerRecord => r.kind === 'marker' && r.data.marker_order_id === mo!.id && r.data.name === input.name && r.status === 'draft') : undefined;
  // Each new version captures the current style kit instead of reusing an older revision.
  if (!draft) mo = undefined;
  if (!mo) {
    const id = stamp('mo');
    const entity: Entity = { kind: 'marker_order', data: { order_id: input.orderId, fabric_group_id: input.fabricGroupId, size_ratio: ratio, width_mm: job.fabric.width, lay_type: lay, rules: { from: 'marker workspace' }, quality_preset: input.preset || 'production' } };
    await jobDb.execute({ op: 'put', id, status: 'complete', entity });
    mo = current()!.records[id] as MarkerOrderRecord;
  }
  const version = draft ? draft.data.version : Number(await readJobDb({ op: 'next_version', order_id: input.orderId, fabric_group_id: input.fabricGroupId, name: input.name }));
  const id = draft?.id ?? stamp('mk');
  const entity: Entity = { kind: 'marker', data: { name: input.name, marker_order_id: mo.id, result: { job, result }, length_m: result.length / 1000, efficiency: result.efficiency, version } };
  await jobDb.execute({ op: 'put', id, status: 'draft', entity });
  if (input.status === 'approved') await jobDb.execute({ op: 'put', id, status: 'approved', entity });
  const saved = jobDb.markers().find(m => m.id === id)!;
  linkTo(saved, input.payload);
  return saved;
}

/** Approve a draft marker (its layout is then locked; Rust records who and when). */
export async function approveMarker(id: string): Promise<Marker> {
  const r = markerRecord(id);
  if (!r) throw new Error('This marker is not in the job database.');
  if (r.status !== 'draft') throw new Error(`This marker is already ${r.status.replace(/_/g, ' ')}.`);
  if (!hasMarkerPayload(id)) throw new Error('This marker has no saved layout. Open the order’s marker in the workspace, nest it and save it.');
  await jobDb.execute({ op: 'put', id, status: 'approved', entity: { kind: 'marker', data: r.data } });
  return jobDb.markers().find(m => m.id === id)!;
}

/** Approved markers of an order (newest version first): the markers a cut plan may use. */
export function approvedMarkers(orderId: string): Marker[] {
  // fix14a (C14-41): a repeat order of the same style and fabric group also lists the style's approved markers of other
  // orders (Rust saves an approved copy for this order, with the source in the audit). Its own markers come first.
  const order = jobDb.order(orderId);
  const usable = (m: Marker) => ['approved', 'plotted', 'cut'].includes(m.status) && !m.stale && hasMarkerPayload(m.id);
  const byName = (a: Marker, b: Marker) => a.name.localeCompare(b.name) || b.version - a.version;
  const own = jobDb.markers().filter(m => m.orderId === orderId && usable(m)).sort(byName);
  const style = order ? jobDb.markers().filter(m => m.orderId !== orderId && usable(m) && jobDb.order(m.orderId)?.styleId === order.styleId
    && order.fabricGroups.some(f => f.id === m.fabricGroup) && !own.some(o => sameRatio(o.ratio, m.ratio) && Math.abs(o.widthMm - m.widthMm) <= 1)).sort(byName) : [];
  return [...own, ...style];
}
