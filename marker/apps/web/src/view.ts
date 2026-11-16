import type { Pt } from '@beta/marker-wasm';
/** SVG view in drawing coordinates (y down). */
export interface View { x: number; y: number; width: number; height: number }
/** Fit the whole strip without distorting millimetres. */
export function fitView(length: number, width: number, aspect: number): View {
  const padding = Math.max(width, length, 100) * 0.07;
  const w = Math.max(length + padding * 2, (width + padding * 2) * aspect);
  const h = w / aspect;
  return { x: (length - w) / 2, y: (width - h) / 2, width: w, height: h };
}
/** Fit for reading. A short marker shows whole; a long one fills about half the height from its start, so pieces stay
 * readable (move along the length to see the rest). */
export function fitReadable(length: number, width: number, aspect: number, minShare = 0.5): View {
  const whole = fitView(length, width, aspect);
  if (width / whole.height >= minShare) return whole;
  const h = width / minShare, w = h * aspect, pad = width * 0.06;
  return { x: -pad, y: (width - h) / 2, width: w, height: h };
}
/** Zoom around a point; the anchor stays at the same screen position. */
export function zoomAt(view: View, anchor: Pt, factor: number): View {
  const scale = Math.max(20 / view.width, Math.min(200000 / view.width, factor));
  return { x: anchor[0] - (anchor[0] - view.x) * scale, y: anchor[1] - (anchor[1] - view.y) * scale,
    width: view.width * scale, height: view.height * scale };
}
/** Map an SVG drawing point back to marker axes (y up). */
export function markerPoint(drawing: Pt, fabricWidth: number): Pt { return [drawing[0], fabricWidth - drawing[1]]; }
/** Pixel position to view coordinates; useful for pointer interaction and tests. */
export function screenPoint(view: View, pixel: Pt, width: number, height: number): Pt {
  return [view.x + pixel[0] * view.width / width, view.y + pixel[1] * view.height / height];
}
/** Readable metre ruler ticks, about eight divisions across the current view. */
export function rulerTicks(view: View): number[] {
  const raw = view.width / 8;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].find(n => n * power >= raw)! * power;
  const start = Math.max(0, Math.ceil(view.x / step) * step);
  const ticks: number[] = [];
  for (let x = start; x <= view.x + view.width + 1e-6 && ticks.length < 30; x += step) ticks.push(x);
  return ticks;
}
/** Fit the whole marker: its full length and width with `marginPx` screen pixels around it. The start of the marker
 * stays at the left; a short, wide marker is centred across. Used by default in the marker workspace. */
export function fitLength(length: number, width: number, pxWidth: number, pxHeight: number, marginPx = 28): View {
  const w = Math.max(1, pxWidth), h = Math.max(1, pxHeight);
  const scale = Math.max(1e-6, Math.min((w - 2 * marginPx) / Math.max(1, length), (h - 2 * marginPx) / Math.max(1, width)));
  const vw = w / scale, vh = h / scale;
  return { x: -marginPx / scale, y: (width - vh) / 2, width: vw, height: vh };
}
/** View around a box in drawing coordinates [x0, y0, x1, y1] (y down), keeping the screen aspect. */
export function fitBox(box: [number, number, number, number], pxWidth: number, pxHeight: number, marginPx = 48): View {
  const w = Math.max(1, pxWidth), h = Math.max(1, pxHeight);
  const bw = Math.max(20, box[2] - box[0]), bh = Math.max(20, box[3] - box[1]);
  const scale = Math.max(1e-6, Math.min((w - 2 * marginPx) / bw, (h - 2 * marginPx) / bh));
  const vw = w / scale, vh = h / scale, cx = (box[0] + box[2]) / 2, cy = (box[1] + box[3]) / 2;
  return { x: cx - vw / 2, y: cy - vh / 2, width: vw, height: vh };
}
/** Ruler and grid spacing in the user's unit. `unitMm` is one display unit (10 for cm, 25.4 for inch). Returns the
 * labelled step and the minor step in mm, with at least `minPx` screen pixels between labels. */
export function rulerStep(pxPerMm: number, unitMm: number, minPx = 64): { major: number; minor: number } {
  const steps = unitMm === 10 ? [0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000]
    : [0.125, 0.25, 0.5, 1, 2, 3, 6, 12, 36, 72, 180, 360, 720, 1800];
  const units = steps.find(s => s * unitMm * pxPerMm >= minPx) ?? steps[steps.length - 1]!;
  const major = units * unitMm;
  const parts = unitMm === 10 ? (String(units).startsWith('2') ? 4 : 5) : units === 3 || units === 36 ? 3 : units === 12 ? 4 : units === 180 ? 5 : units === 6 ? 6 : units < 1 ? 2 : 4;
  return { major, minor: major / parts };
}
/** Ruler label for a position in mm: cm (or m for long steps) when the unit is cm, inches (or yards) for inch. */
export function rulerLabel(mm: number, stepMm: number, unitMm: number): string {
  const trim = (n: number, d: number) => String(Number(n.toFixed(d)));
  if (unitMm === 10) return stepMm >= 1000 ? `${trim(mm / 1000, 1)} m` : trim(mm / 10, stepMm < 10 ? 1 : 0);
  return stepMm >= 914.4 ? `${trim(mm / 914.4, 1)} yd` : trim(mm / 25.4, stepMm < 25.4 ? 3 : 0);
}
