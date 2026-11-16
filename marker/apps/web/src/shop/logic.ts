import type { Job, PlanRequest, Pt } from '@beta/marker-wasm';
import type { SearchResult } from './engines';
import { END_ALLOWANCE_MM, MAX_GARMENTS_PER_MARKER, totalOf, type Flow, type LayView, type ShopResult, type WidthUnit } from './store';
import { SHOP_LAY_COST_M, SHOP_MARKER_SAVING_M, SHOP_MARKER_SAVING_PCT, SHOP_MAX_CANDIDATES, SHOP_MIN_PASSES_PER_LAY } from '../plan-defaults';

/** Pure helpers for the Shop screens. Geometry, nesting and plans are Rust; these only arrange inputs and outputs. */
export const MM_PER_INCH = 25.4;
/** Common cloth widths in Indian shops: inches as cloth is sold, cm for mills that mark cm. */
export const WIDTHS: Record<WidthUnit, number[]> = { inch: [36, 44, 58, 60], cm: [90, 112, 150, 160] };
export const toMm = (value: number, unit: WidthUnit): number => unit === 'inch' ? value * MM_PER_INCH : value * 10;
export const fromMm = (mm: number, unit: WidthUnit): number => unit === 'inch' ? mm / MM_PER_INCH : mm / 10;
/** Is this width one of the presets of its unit (so its chip shows as chosen)? */
export function presetOf(mm: number | null, unit: WidthUnit): number | null {
  if (mm == null) return null;
  return WIDTHS[unit].find(v => Math.abs(toMm(v, unit) - mm) < 0.5) ?? null;
}
/** Cloth widths the engine accepts: 20 cm to 4 m. */
export function widthProblem(mm: number | null): 'width_missing' | 'width_too_small' | 'width_too_large' | null {
  if (mm == null || !Number.isFinite(mm)) return 'width_missing';
  if (mm < 200) return 'width_too_small';
  if (mm > 4000) return 'width_too_large';
  return null;
}
/** What a person types: "44", "44.5" or "44,5". Null for empty, zero or nonsense. */
export function parsePositive(text: string): number | null {
  const value = Number(text.trim().replace(',', '.'));
  return Number.isFinite(value) && value > 0 ? value : null;
}
/** Steppers keep counts whole and inside limits. */
export const clampCount = (value: number, max = 9999): number => Math.min(max, Math.max(0, Math.round(Number.isFinite(value) ? value : 0)));
/** Only sizes with garments, in the given order. */
export function ordered(qty: Record<string, number>, sizes: string[]): Record<string, number> {
  const out: Record<string, number> = {};
  for (const size of sizes) { const n = clampCount(qty[size] ?? 0); if (n > 0) out[size] = n; }
  return out;
}

export const CUT_ORDER_FORMAT = 'beta-marker.cutorder/v2';
/** The longest marker a table takes: the table less the cloth left at each end (C12-11). */
export const markerLimitMm = (tableMm: number): number => Math.max(300, tableMm - 2 * END_ALLOWANCE_MM);
/** Plan request for an order bigger than one marker: Rust tries ratios, nests each and keeps the least cloth. With a
 * table length (`job.fabric.max_length`) Rust offers only ratios that can fit the table, so a marker holds several
 * garments up to the table length (int13). The Shop sends its own planning defaults (Rust `PlanOptions::shop()`, mirrored
 * in plan-defaults.ts): a lay costs little cloth, one layer is a normal lay, a marker is one more chalk guide. */
export function planRequest(job: Job, quantities: Record<string, number>, layers: number, name: string): PlanRequest {
  return {
    order: { format: CUT_ORDER_FORMAT, name, job, quantities, max_plies: Math.max(1, Math.round(layers)), max_garments_per_marker: MAX_GARMENTS_PER_MARKER },
    options: { time_per_marker_s: 2, final_time_s: 4, end_allowance_mm: END_ALLOWANCE_MM, max_candidates: SHOP_MAX_CANDIDATES, seed: 42,
      lay_cost_m: SHOP_LAY_COST_M, min_passes_per_lay: SHOP_MIN_PASSES_PER_LAY, marker_saving_m: SHOP_MARKER_SAVING_M, marker_saving_pct: SHOP_MARKER_SAVING_PCT },
  };
}

export interface ResultMeta { flow: Flow; what: string; qty: Record<string, number>; widthMm: number; unit: WidthUnit; practice: boolean; at: string }
/** The result the phone keeps: cloth to buy and the markers to print. */
export function resultFrom(found: SearchResult, meta: ResultMeta): ShopResult {
  const base = { buyingRounded: found.buyMm != null, flow: meta.flow, what: meta.what, garments: totalOf(meta.qty), widthMm: meta.widthMm, unit: meta.unit, endMm: END_ALLOWANCE_MM, stopped: found.stopped, practice: meta.practice, at: meta.at };
  if (found.kind === 'marker') {
    if (found.buyMm == null) throw new Error('The Rust fabric length is missing. Make the marker again.');
    const lay: LayView = { ratio: { ...meta.qty }, plies: 1, lengthMm: found.result.length, job: found.job, result: found.result };
    return { ...base, buyMm: found.buyMm!, lays: [lay], shortfall: {} };
  }
  const lays: LayView[] = found.plan.lays.filter(l => l.result).map(l => ({
    ratio: l.ratio, plies: l.plies, lengthMm: l.marker_length_mm,
    job: { ...found.job, order: { sizes: l.ratio } }, result: l.result!,
  }));
  const shortfall = Object.fromEntries(Object.entries(found.plan.shortfall).filter(([, n]) => n > 0));
  return { ...base, buyMm: found.buyMm ?? (found.plan.total_fabric_m * 1000), lays, shortfall };
}
/** Garments in one lay: ratio total × layers. */
export const layGarments = (lay: Pick<LayView, 'ratio' | 'plies'>): number => totalOf(lay.ratio) * lay.plies;

/** Straight lines a person can measure with a tape: the longest outline edges, longest first. */
export function tapeLines(outline: Pt[], count = 4): [Pt, Pt][] {
  const edges: { a: Pt; b: Pt; length: number }[] = [];
  for (let k = 0; k < outline.length; k++) {
    const a = outline[k]!, b = outline[(k + 1) % outline.length]!;
    edges.push({ a, b, length: Math.hypot(b[0] - a[0], b[1] - a[1]) });
  }
  return edges.sort((x, y) => y.length - x.length).slice(0, count).map(e => [e.a, e.b]);
}

/** Two-axis tape check (round 1.0 gate, decided in Rust): lines a person can measure with a tape along the piece's
 * length (grain) or across it. Straight outline edges first (easiest to hold a tape on), longest first; when the
 * piece has none in that direction, a straight line across the paper through its middle. The Rust gate wants each
 * distance at least 50 mm and the two directions at least 60 degrees apart, so this asks for 60 mm and a clear angle. */
export type TapeAxis = 'length' | 'width';
export function axisLines(outline: Pt[], grain: [Pt, Pt], axis: TapeAxis, minMm = 60): [Pt, Pt][] {
  const gx = grain[1][0] - grain[0][0], gy = grain[1][1] - grain[0][1], gl = Math.hypot(gx, gy) || 1, ux = gx / gl, uy = gy / gl;
  const fits = (a: Pt, b: Pt) => {
    const len = Math.hypot(b[0] - a[0], b[1] - a[1]); if (len < minMm) return false;
    const cos = Math.abs(((b[0] - a[0]) * ux + (b[1] - a[1]) * uy) / len);
    return axis === 'length' ? cos >= 0.8 : cos <= 0.4;
  };
  const edges = tapeLines(outline, outline.length).filter(([a, b]) => fits(a, b));
  const chord = chordThrough(outline, axis === 'length' ? [ux, uy] : [-uy, ux]);
  return chord && fits(chord[0], chord[1]) ? [...edges, chord] : edges;
}
/** The longest straight line across the outline through its centre, in direction `dir` (unit vector). */
export function chordThrough(outline: Pt[], dir: [number, number]): [Pt, Pt] | null {
  if (outline.length < 3) return null;
  const c: Pt = [outline.reduce((s, p) => s + p[0], 0) / outline.length, outline.reduce((s, p) => s + p[1], 0) / outline.length];
  const hits: number[] = [];
  for (let k = 0; k < outline.length; k++) {
    const a = outline[k]!, b = outline[(k + 1) % outline.length]!;
    const ex = b[0] - a[0], ey = b[1] - a[1], den = dir[0] * ey - dir[1] * ex;
    if (Math.abs(den) < 1e-9) continue;
    const t = ((a[0] - c[0]) * ey - (a[1] - c[1]) * ex) / den, u = ((a[0] - c[0]) * dir[1] - (a[1] - c[1]) * dir[0]) / den;
    if (u >= 0 && u <= 1) hits.push(t);
  }
  if (hits.length < 2) return null;
  const lo = Math.min(...hits), hi = Math.max(...hits);
  return hi - lo > 1 ? [[c[0] + dir[0] * lo, c[1] + dir[1] * lo], [c[0] + dir[0] * hi, c[1] + dir[1] * hi]] : null;
}

/** Lays that use the same marker print once (C11-24): "Marker A: lays 1-16", "Marker B: lay 17". */
export interface MarkerGroup { letter: string; lays: number[] }
export function markerGroups(lays: Pick<LayView, 'result' | 'lengthMm'>[]): MarkerGroup[] {
  const groups: MarkerGroup[] = [], keys = new Map<string, MarkerGroup>();
  lays.forEach((lay, i) => {
    const key = `${Math.round(lay.lengthMm)}|${lay.result.width}|${JSON.stringify(lay.result.placements)}`;
    let g = keys.get(key);
    if (!g) { g = { letter: String.fromCharCode(65 + (groups.length % 26)), lays: [] }; keys.set(key, g); groups.push(g); }
    g.lays.push(i);
  });
  return groups;
}
/** "1-16", "1-3, 5" (1-based). */
export function layRange(indexes: number[]): string {
  const parts: string[] = [];
  for (let i = 0; i < indexes.length; i++) {
    let j = i; while (j + 1 < indexes.length && indexes[j + 1] === indexes[j]! + 1) j++;
    parts.push(j > i ? `${indexes[i]! + 1}–${indexes[j]! + 1}` : String(indexes[i]! + 1));
    i = j;
  }
  return parts.join(', ');
}
