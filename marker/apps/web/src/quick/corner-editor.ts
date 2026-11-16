import type { Pt, QuickSheet } from '@beta/marker-wasm';
import { icon } from '../icons';
import { t, type QuickKey } from './i18n';

/** Reference-sheet corner correction. The operator drags four corners onto the sheet (a magnifier shows
 * the corner under the finger) and picks the sheet size. Rust then refines the corners onto the sheet
 * edges and reads the photo again, so the taps need not be exact. Coordinates are original photo pixels. */
export const SHEETS: QuickSheet[] = ['a4', 'a3', 'letter', 'beta-sheet'];
export interface CornerRequest { url: string; size: [number, number]; corners: Pt[] | null; sheet: QuickSheet; photoLabel: string }
export interface CornerResult { corners: [Pt, Pt, Pt, Pt]; sheet: QuickSheet }
const esc = (v: unknown) => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const tx = (k: QuickKey, v?: Record<string, string | number>) => esc(t(k, v));

/** Default corners when none were found: a centred portrait rectangle. */
export function defaultCorners([w, h]: [number, number]): Pt[] {
  const sw = Math.min(w, h) * 0.25, sh = sw * 1.414, cx = w / 2, cy = h / 2;
  return [[cx - sw / 2, cy - sh / 2], [cx + sw / 2, cy - sh / 2], [cx + sw / 2, cy + sh / 2], [cx - sw / 2, cy + sh / 2]];
}

export class CornerEditor {
  private dialog: HTMLDialogElement;
  private req: CornerRequest | null = null;
  private corners: Pt[] = [];
  private active = 0;
  private sheet: QuickSheet = 'a4';
  private resolve: ((r: CornerResult | null) => void) | null = null;
  private dragging = false;
  constructor() {
    document.body.insertAdjacentHTML('beforeend', `<dialog id="q-corners" class="q-sheet q-corners" aria-labelledby="q-corners-title"><div class="q-sheet-body" id="q-corners-body"></div></dialog>`);
    this.dialog = document.getElementById('q-corners') as HTMLDialogElement;
    this.dialog.addEventListener('close', () => { const r = this.resolve; this.resolve = null; r?.(null); });
  }
  open(req: CornerRequest): Promise<CornerResult | null> {
    this.req = req; this.sheet = req.sheet; this.active = 0;
    this.corners = (req.corners && req.corners.length === 4 ? req.corners : defaultCorners(req.size)).map(p => [p[0], p[1]] as Pt);
    this.render();
    if (!this.dialog.open) this.dialog.showModal();
    this.dialog.querySelector<HTMLElement>('#q-corners-title')?.focus();
    return new Promise(resolve => { this.resolve = resolve; });
  }
  private render(): void {
    const req = this.req!, [w, h] = req.size, r = Math.max(w, h) / 90, sw = Math.max(w, h) / 600;
    const a = this.corners[this.active]!, lz = Math.max(w, h) / 18;
    const poly = this.corners.map(p => `${p[0].toFixed(1)},${p[1].toFixed(1)}`).join(' ');
    const handles = this.corners.map((p, i) => `<g class="q-cn${i === this.active ? ' q-cn-active' : ''}" data-corner="${i}"><circle cx="${p[0]}" cy="${p[1]}" r="${r}" style="stroke-width:${sw * 2}"/><text x="${p[0] + r * 1.3}" y="${p[1] - r * 1.3}" font-size="${r * 2.2}">${i + 1}</text></g>`).join('');
    const body = this.dialog.querySelector('#q-corners-body')!;
    body.innerHTML = `<div class="q-sheet-head"><h2 id="q-corners-title" tabindex="-1">${tx('cn_title', { photo: req.photoLabel })}</h2>
        <button type="button" class="ghost icon-btn" data-cn="cancel" aria-label="${tx('close')}">${icon('close')}</button></div>
      <p class="hint">${tx('cn_hint')}</p>
      <fieldset class="q-cn-sheet"><legend>${tx('sheet_kind')}</legend><div class="segmented" role="group">${SHEETS.map(s => `<button type="button" data-cn="sheet" data-sheet="${s}" aria-pressed="${this.sheet === s}">${tx(`sheet_${s.replace('-', '_')}` as QuickKey)}</button>`).join('')}</div></fieldset>
      <div class="q-cn-stage">
        <svg id="q-cn-svg" class="q-cn-svg" viewBox="0 0 ${w} ${h}" tabindex="0" role="application" aria-label="${tx('cn_svg')}" aria-describedby="q-cn-status">
          <image href="${esc(req.url)}" x="0" y="0" width="${w}" height="${h}"/>
          <polygon class="q-cn-poly" points="${poly}"/>${handles}
        </svg>
        <svg class="q-cn-loupe" viewBox="${a[0] - lz / 2} ${a[1] - lz / 2} ${lz} ${lz}" aria-hidden="true">
          <image href="${esc(req.url)}" x="0" y="0" width="${w}" height="${h}"/>
          <polygon class="q-cn-poly" points="${poly}" style="stroke-width:${lz / 200}"/>
          <path d="M${a[0] - lz / 2} ${a[1]}H${a[0] + lz / 2}M${a[0]} ${a[1] - lz / 2}V${a[1] + lz / 2}" class="q-cn-cross" style="stroke-width:${lz / 300}"/>
        </svg>
      </div>
      <div class="segmented q-cn-pick" role="group" aria-label="${tx('cn_pick')}">${this.corners.map((_, i) => `<button type="button" data-cn="pick" data-i="${i}" aria-pressed="${i === this.active}">${tx('cn_corner', { n: i + 1 })}</button>`).join('')}</div>
      <p class="q-ed-status" id="q-cn-status" aria-live="polite">${tx('cn_status', { n: this.active + 1, x: Math.round(a[0]), y: Math.round(a[1]) })}</p>
      <p class="hint">${tx('cn_keys')}</p>
      <div class="q-sheet-actions"><button type="button" data-cn="cancel">${tx('close')}</button><button type="button" class="primary" data-cn="apply">${icon('check')}${tx('cn_apply')}</button></div>`;
    this.bind();
  }
  /** Move the drawn corners and magnifier without rebuilding the dialog (keeps the drag). */
  private update(): void {
    const [w, h] = this.req!.size, r = Math.max(w, h) / 90, lz = Math.max(w, h) / 18, a = this.corners[this.active]!;
    const poly = this.corners.map(p => `${p[0].toFixed(1)},${p[1].toFixed(1)}`).join(' ');
    this.dialog.querySelectorAll('.q-cn-poly').forEach(el => el.setAttribute('points', poly));
    this.dialog.querySelectorAll<SVGGElement>('[data-corner]').forEach(g => {
      const i = Number(g.dataset.corner), p = this.corners[i]!;
      g.classList.toggle('q-cn-active', i === this.active);
      g.querySelector('circle')?.setAttribute('cx', String(p[0])); g.querySelector('circle')?.setAttribute('cy', String(p[1]));
      g.querySelector('text')?.setAttribute('x', String(p[0] + r * 1.3)); g.querySelector('text')?.setAttribute('y', String(p[1] - r * 1.3));
    });
    this.dialog.querySelector('.q-cn-loupe')?.setAttribute('viewBox', `${a[0] - lz / 2} ${a[1] - lz / 2} ${lz} ${lz}`);
    this.dialog.querySelector('.q-cn-cross')?.setAttribute('d', `M${a[0] - lz / 2} ${a[1]}H${a[0] + lz / 2}M${a[0]} ${a[1] - lz / 2}V${a[1] + lz / 2}`);
    const st = this.dialog.querySelector('#q-cn-status'); if (st) st.textContent = t('cn_status', { n: this.active + 1, x: Math.round(a[0]), y: Math.round(a[1]) });
  }
  private bind(): void {
    const svg = this.dialog.querySelector<SVGSVGElement>('#q-cn-svg')!, req = this.req!;
    const toPx = (e: PointerEvent): Pt | null => {
      const m = svg.getScreenCTM(); if (!m) return null;
      const pt = svg.createSVGPoint(); pt.x = e.clientX; pt.y = e.clientY; const q = pt.matrixTransform(m.inverse());
      return [Math.max(0, Math.min(req.size[0] - 1, q.x)), Math.max(0, Math.min(req.size[1] - 1, q.y))];
    };
    svg.addEventListener('pointerdown', e => {
      const p = toPx(e); if (!p) return;
      // Pick the nearest corner; a tap away from all corners moves the active one there.
      const near = this.corners.map((c, i) => [Math.hypot(c[0] - p[0], c[1] - p[1]), i] as const).sort((x, y) => x[0] - y[0])[0]!;
      if (near[0] < Math.max(...req.size) / 15) this.active = near[1];
      this.corners[this.active] = p; this.dragging = true; svg.setPointerCapture(e.pointerId); e.preventDefault(); this.update();
    });
    svg.addEventListener('pointermove', e => { if (!this.dragging) return; const p = toPx(e); if (p) { this.corners[this.active] = p; this.update(); } });
    svg.addEventListener('pointerup', () => { if (!this.dragging) return; this.dragging = false; this.render(); this.dialog.querySelector<SVGElement>('#q-cn-svg')?.focus(); });
    svg.addEventListener('keydown', e => {
      const step = (e.shiftKey ? 10 : 2) * Math.max(...req.size) / 1000;
      const d: Record<string, Pt> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] };
      if (d[e.key]) { e.preventDefault(); const c = this.corners[this.active]!; this.corners[this.active] = [c[0] + d[e.key]![0], c[1] + d[e.key]![1]]; this.render(); this.dialog.querySelector<SVGElement>('#q-cn-svg')?.focus(); }
      if (/^[1-4]$/.test(e.key)) { this.active = Number(e.key) - 1; this.render(); this.dialog.querySelector<SVGElement>('#q-cn-svg')?.focus(); }
    });
    this.dialog.querySelectorAll<HTMLElement>('[data-cn]').forEach(b => b.addEventListener('click', () => {
      switch (b.dataset.cn) {
        case 'cancel': this.dialog.close(); return;
        case 'sheet': this.sheet = b.dataset.sheet as QuickSheet; this.render(); return;
        case 'pick': this.active = Number(b.dataset.i); this.render(); this.dialog.querySelector<SVGElement>('#q-cn-svg')?.focus(); return;
        case 'apply': {
          const r = this.resolve; this.resolve = null; this.dialog.close();
          r?.({ corners: this.corners.map(p => [p[0], p[1]]) as [Pt, Pt, Pt, Pt], sheet: this.sheet }); return;
        }
      }
    }));
  }
}
