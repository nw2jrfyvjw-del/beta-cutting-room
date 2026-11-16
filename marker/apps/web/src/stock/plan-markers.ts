import type { Marker } from '../library/jobdb';

/** Most approved markers one "Plan all colours" uses (Rust stock::MAX_PLAN_MARKERS). */
export const MAX_PLAN_MARKERS = 8;

/** fix13a (C13-07): the approved markers "Plan all colours" offers for one style: every approved, plotted or
 * cut marker, including the markers Make cut plan made (IDs '<plan>:marker:<n>'). A plan's checked copy of a
 * marker it reused has the same ratio, width and length: it is listed once (the source marker first). */
export function planMarkers(markers: readonly Marker[], styleId: string): Marker[] {
  // fix14a (C14-39): a stale marker (the pattern changed after it was made) is not offered: Rust refuses it.
  const usable = markers.filter(mk => ['approved', 'plotted', 'cut'].includes(mk.status) && mk.styleId === styleId && !mk.stale);
  // Source markers before plan copies, then newest first, so the kept one is the marker people know.
  usable.sort((a, b) => Number(a.id.includes(':marker:')) - Number(b.id.includes(':marker:')) || (b.updated > a.updated ? 1 : b.updated < a.updated ? -1 : 0));
  const seen = new Set<string>(), out: Marker[] = [];
  for (const mk of usable) {
    const key = [mk.fabricGroup, Math.round(mk.widthMm), Math.round(mk.lengthMm), ...Object.entries(mk.ratio).filter(([, v]) => v > 0).sort(([a], [b]) => a.localeCompare(b)).map(([s, v]) => `${s}${v}`)].join('|');
    if (seen.has(key)) continue;
    seen.add(key); out.push(mk);
  }
  return out;
}

/** The markers checked at first: every offered marker of the chosen fabric, up to the limit. */
export function defaultPlanMarkers(offered: readonly Marker[], fabricGroup: string | undefined): Set<string> {
  return new Set(offered.filter(mk => mk.fabricGroup === fabricGroup).slice(0, MAX_PLAN_MARKERS).map(mk => mk.id));
}
