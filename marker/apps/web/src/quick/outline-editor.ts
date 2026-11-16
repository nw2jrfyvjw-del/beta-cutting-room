import type { Pt, QuickEditOp, QuickPiece } from '@beta/marker-wasm';
import { icon } from '../icons';
import { bounds } from './geometry';
import { t, type QuickKey } from './i18n';

/** Outline repair on the piece sheet. Every change is one Rust edit (`quick_edit`): this file only draws,
 * collects taps and keeps an undo list. Coordinates are mm with y up; the SVG flips y. */
export type Tool = 'move' | 'add' | 'delete' | 'smooth' | 'straight' | 'snap' | 'notch' | 'drill' | 'grain' | 'fold' | 'measure';
export const TOOLS: Tool[] = ['move', 'add', 'delete', 'smooth', 'straight', 'snap', 'notch', 'drill', 'grain', 'fold', 'measure'];
const TOOL_ICON: Record<Tool, string> = { move: 'move', add: 'plus', delete: 'trash', smooth: 'curve', straight: 'line', snap: 'target',
  notch: 'notch', drill: 'drill', grain: 'grain', fold: 'mirror', measure: 'measure' };

export interface EditorHost {
  /** Run one Rust edit on the current piece. Rejects with a plain message. */
  edit(piece: QuickPiece, op: QuickEditOp): Promise<QuickPiece>;
  /** Rectified photo behind the piece, or null (no photo kept, practice, old engine). */
  view(piece: QuickPiece): Promise<{ url: string; bbox: [number, number, number, number] } | null>;
  commit(piece: QuickPiece): void;
  /** The piece as it is now (edits queue up). */
  current(id: string): QuickPiece | undefined;
  say(text: string): void;
  tolerance(): number;
  readOnly(): string | null;
}
const esc = (v: unknown) => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const tx = (k: QuickKey, v?: Record<string, string | number>) => esc(t(k, v));
const dist = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** Forward range a->b or b->a, whichever passes fewer points (the part the user means). */
export function shortRange(n: number, a: number, b: number): [number, number] {
  const fwd = (b - a + n) % n, back = (a - b + n) % n;
  return fwd <= back ? [a, b] : [b, a];
}
/** Indexes from `from` to `to` going forward around the outline. */
export function rangeIndexes(n: number, from: number, to: number): number[] {
  const out = [from]; let i = from;
  while (i !== to && out.length <= n) { i = (i + 1) % n; out.push(i); }
  return out;
}
export function nearestPoint(outline: Pt[], p: Pt): { index: number; d: number } {
  let best = { index: -1, d: Infinity };
  outline.forEach((q, i) => { const d = dist(q, p); if (d < best.d) best = { index: i, d }; });
  return best;
}

export class OutlineEditor {
  tool: Tool = 'move';
  selected: number | null = null;
  picks: number[] = [];
  taps: Pt[] = [];
  tape = '';
  zoom = 1;
  focus: Pt | null = null;
  busy = false;
  error = '';
  private pieceId = '';
  private undo = new Map<string, QuickPiece[]>();
  private views = new Map<string, { url: string; bbox: [number, number, number, number] } | null>();
  private asked = new Set<string>();
  private drag: { index: number; start: Pt; moved: boolean } | null = null;
  private queue: Promise<unknown> = Promise.resolve();
  constructor(private host: EditorHost) {}

  /** Seed a saved photo view (reopened pattern set). */
  setView(pieceId: string, view: { url: string; bbox: [number, number, number, number] }): void { this.views.set(pieceId, view); }
  viewOf(pieceId: string) { return this.views.get(pieceId) ?? null; }
  forget(pieceId: string): void { this.views.delete(pieceId); this.asked.delete(pieceId); }

  reset(piece: QuickPiece): void {
    if (piece.id === this.pieceId) return;
    this.pieceId = piece.id; this.selected = null; this.picks = []; this.taps = []; this.tape = ''; this.zoom = 1; this.focus = null; this.error = '';
  }
  private stage(piece: QuickPiece, i: number): 'detected' | 'corrected' { return piece.provenance?.points?.[i] ?? 'detected'; }
  private viewBox(piece: QuickPiece): [number, number, number, number] {
    const b = bounds(piece.outline), m = Math.max(b.width, b.height) * 0.06 + 4;
    const w = b.width + 2 * m, h = b.height + 2 * m;
    if (this.zoom <= 1) return [b.minX - m, -b.maxY - m, w, h];
    const c = this.focus ?? [b.minX + b.width / 2, b.minY + b.height / 2];
    const zw = w / this.zoom, zh = h / this.zoom;
    return [c[0] - zw / 2, -c[1] - zh / 2, zw, zh];
  }
  private hint(): string {
    const n = this.picks.length;
    switch (this.tool) {
      case 'move': return t('ed_hint_move');
      case 'add': return t('ed_hint_add');
      case 'delete': return t('ed_hint_delete');
      case 'smooth': case 'straight': return n < 2 ? t('ed_hint_range', { n }) : t('ed_hint_range_ready');
      case 'snap': return n === 0 ? t('ed_hint_snap') : n === 1 ? t('ed_hint_snap_one') : t('ed_hint_range_ready');
      case 'notch': return t('ed_hint_notch');
      case 'drill': return t('ed_hint_drill');
      case 'grain': return t('ed_hint_grain', { n: this.taps.length });
      case 'fold': return t('ed_hint_fold', { n: this.taps.length });
      case 'measure': return t('ed_hint_measure', { n: this.taps.length });
    }
  }

  html(piece: QuickPiece): string {
    this.reset(piece);
    const ro = this.host.readOnly();
    const vb = this.viewBox(piece), unit = Math.max(vb[2], vb[3]);
    const r = unit / 70, sw = unit / 450;
    const view = this.views.get(piece.id);
    const flip = (p: Pt) => `${p[0].toFixed(2)},${(-p[1]).toFixed(2)}`;
    const path = piece.outline.map(flip).join(' ');
    const range = this.picks.length === 2 && ['smooth', 'straight', 'snap'].includes(this.tool)
      ? (() => { const [a, b] = shortRange(piece.outline.length, this.picks[0]!, this.picks[1]!); return rangeIndexes(piece.outline.length, a, b).map(i => flip(piece.outline[i]!)).join(' '); })() : '';
    const marks = (piece.marks ?? []).map((m, i) => {
      const p = m.points[0]; if (!p) return '';
      const corrected = piece.provenance?.marks?.[i] === 'corrected' ? ' q-ed-corrected' : '';
      if (m.kind === 'notch') return `<g class="q-ed-notch${corrected}"><line x1="${p[0]}" y1="${-p[1]}" x2="${(m.points[1] ?? p)[0]}" y2="${-(m.points[1] ?? p)[1]}" style="stroke-width:${sw * 3}"/><circle cx="${p[0]}" cy="${-p[1]}" r="${r * 0.8}"/></g>`;
      if (m.kind === 'drill') return `<circle class="q-ed-drill${corrected}" cx="${p[0]}" cy="${-p[1]}" r="${r}" style="stroke-width:${sw * 2.5}"/>`;
      return '';
    }).join('');
    const line = (l: [Pt, Pt] | null | undefined, cls: string, marker = '') => l ? `<line class="${cls}" x1="${l[0][0]}" y1="${-l[0][1]}" x2="${l[1][0]}" y2="${-l[1][1]}" style="stroke-width:${sw * 3}" ${marker}/>` : '';
    const tol = this.host.tolerance();
    const checks = (piece.provenance?.checks ?? []).map(c => {
      const ok = Math.abs(c.errorMm) <= tol;
      const m: Pt = [(c.endpoints[0][0] + c.endpoints[1][0]) / 2, (c.endpoints[0][1] + c.endpoints[1][1]) / 2];
      return `${line(c.endpoints, `q-ed-check ${ok ? 'ok' : 'bad'}`)}<text class="q-ed-label" x="${m[0]}" y="${-m[1]}" font-size="${r * 2.2}">${c.errorMm >= 0 ? '+' : ''}${c.errorMm.toFixed(1)}</text>`;
    }).join('');
    const handles = piece.outline.map((p, i) => `<circle class="q-ed-pt q-ed-${this.stage(piece, i)}${i === this.selected ? ' q-ed-sel' : ''}${this.picks.includes(i) ? ' q-ed-pick' : ''}" cx="${p[0]}" cy="${-p[1]}" r="${i === this.selected ? r * 1.5 : r}" data-pt="${i}" style="stroke-width:${sw * 2}"/>`).join('');
    const taps = this.taps.map(p => `<path class="q-ed-tap" d="M${p[0] - r * 1.4} ${-p[1]}h${r * 2.8}M${p[0]} ${-p[1] - r * 1.4}v${r * 2.8}" style="stroke-width:${sw * 3}"/>`).join('');
    const selText = this.selected != null && piece.outline[this.selected]
      ? tx('ed_point', { n: this.selected + 1, total: piece.outline.length, stage: t(`stage_${this.stage(piece, this.selected)}` as QuickKey) }) : tx('ed_point_none', { total: piece.outline.length });
    const toolbar = TOOLS.map(k => `<button type="button" class="q-ed-tool" data-ed="tool" data-tool="${k}" aria-pressed="${this.tool === k}" ${ro ? 'disabled' : ''}>${icon(TOOL_ICON[k])}<span>${tx(`tool_${k}` as QuickKey)}</span></button>`).join('');
    const ready = this.picks.length === 2 || (this.tool === 'snap' && this.picks.length === 1);
    const apply = ['smooth', 'straight', 'snap'].includes(this.tool)
      ? `<button type="button" class="primary" data-ed="apply" ${ready && !this.busy ? '' : 'disabled'}>${icon('check')}${tx(this.tool === 'snap' ? (this.picks.length === 1 ? 'ed_snap_point' : 'ed_snap_part') : this.tool === 'smooth' ? 'ed_smooth_part' : 'ed_straight_part')}</button>` : '';
    const measure = this.tool === 'measure' ? `<div class="q-ed-measure"><label>${tx('ed_tape_label')}<input id="q-ed-tape" type="number" inputmode="decimal" min="1" max="10000" step="any" value="${esc(this.tape)}" data-ed-input="tape"></label>
      <button type="button" class="primary" data-ed="measure" ${this.taps.length === 2 && !this.busy ? '' : 'disabled'}>${icon('measure')}${tx('ed_measure_go')}</button></div>` : '';
    const fold = this.tool === 'fold' && piece.fold_line ? `<button type="button" data-ed="clear-fold">${icon('close')}${tx('ed_fold_clear')}</button>` : '';
    return `<section class="q-ed" aria-labelledby="q-ed-title"><div class="q-ed-head"><h3 id="q-ed-title">${tx('ed_title')}</h3>
        <span class="chip q-status-${esc(piece.provenance?.status ?? 'detected')}">${tx(`status_geo_${piece.provenance?.status ?? 'detected'}` as QuickKey)}</span></div>
      ${ro ? `<p class="notice warn q-notice">${icon('alert')}<span>${esc(ro)}</span></p>` : ''}
      <div class="q-ed-tools" role="toolbar" aria-label="${tx('ed_tools')}">${toolbar}</div>
      <p class="hint q-ed-hint" aria-live="polite">${esc(this.hint())}</p>
      <div class="q-ed-stage">
        <svg id="q-ed-svg" class="q-ed-svg" viewBox="${vb.map(v => v.toFixed(2)).join(' ')}" tabindex="0" role="application" aria-roledescription="${tx('ed_svg_role')}" aria-label="${tx('ed_svg_label')}" aria-describedby="q-ed-status">
          ${view ? `<image href="${esc(view.url)}" x="${view.bbox[0]}" y="${-view.bbox[3]}" width="${view.bbox[2] - view.bbox[0]}" height="${view.bbox[3] - view.bbox[1]}" preserveAspectRatio="none" class="q-ed-photo"/>` : ''}
          <polygon class="q-ed-outline" points="${path}" style="stroke-width:${sw * 3}"/>
          ${range ? `<polyline class="q-ed-range" points="${range}" style="stroke-width:${sw * 9}"/>` : ''}
          ${line(piece.fold_line, 'q-ed-fold')}${line(piece.grain ?? null, 'q-ed-grain', 'marker-end="url(#q-arrow)"')}${marks}${checks}${handles}${taps}
        </svg>
        <div class="q-ed-zoom" role="group" aria-label="${tx('ed_zoom')}">
          <button type="button" class="icon-btn" data-ed="zoom-in" aria-label="${tx('ed_zoom_in')}">${icon('zoom-in')}</button>
          <button type="button" class="icon-btn" data-ed="zoom-out" aria-label="${tx('ed_zoom_out')}" ${this.zoom <= 1 ? 'disabled' : ''}>${icon('zoom-out')}</button>
          <button type="button" class="icon-btn" data-ed="undo" aria-label="${tx('ed_undo')}" ${(this.undo.get(piece.id)?.length ?? 0) && !ro ? '' : 'disabled'}>${icon('undo')}</button>
        </div>
      </div>
      <p class="q-ed-status" id="q-ed-status" aria-live="polite">${selText}${view ? '' : ` · ${tx('ed_no_photo')}`}</p>
      <div class="q-ed-legend" aria-hidden="true"><span><i class="q-key q-ed-detected"></i>${tx('stage_detected')}</span><span><i class="q-key q-ed-corrected"></i>${tx('stage_corrected')}</span><span><i class="q-key notch"></i>${tx('tool_notch')}</span><span><i class="q-key drill"></i>${tx('tool_drill')}</span><span><i class="q-key grain"></i>${tx('tool_grain')}</span></div>
      <div class="q-row q-ed-actions">${apply}${fold}</div>${measure}
      ${this.error ? `<p class="error-text" role="alert">${esc(this.error)}</p>` : ''}
      <p class="hint">${tx('ed_keys')}</p>
    </section>`;
  }

  /** Attach listeners after the sheet markup is replaced. */
  bind(root: HTMLElement, piece: QuickPiece): void {
    const svg = root.querySelector<SVGSVGElement>('#q-ed-svg');
    if (!svg) return;
    if (!this.views.has(piece.id) && !this.asked.has(piece.id)) {
      this.asked.add(piece.id);
      void this.host.view(piece).then(v => { this.views.set(piece.id, v); if (v) this.host.commit(piece); }).catch(() => this.views.set(piece.id, null));
    }
    const toMm = (e: PointerEvent): Pt | null => {
      const m = svg.getScreenCTM(); if (!m) return null;
      const pt = svg.createSVGPoint(); pt.x = e.clientX; pt.y = e.clientY;
      const q = pt.matrixTransform(m.inverse()); return [q.x, -q.y];
    };
    const vb = svg.viewBox.baseVal, near = Math.max(vb.width, vb.height) / 25;
    svg.addEventListener('pointerdown', e => {
      if (this.host.readOnly() || this.busy) return;
      const p = toMm(e); if (!p) return;
      const hit = nearestPoint(piece.outline, p);
      if (this.tool === 'move' && hit.d <= near) {
        this.drag = { index: hit.index, start: p, moved: false }; this.selected = hit.index;
        svg.setPointerCapture(e.pointerId); e.preventDefault();
      }
    });
    svg.addEventListener('pointermove', e => {
      if (!this.drag) return;
      const p = toMm(e); if (!p) return;
      if (dist(p, this.drag.start) > near / 8) this.drag.moved = true;
      const c = svg.querySelector<SVGCircleElement>(`[data-pt="${this.drag.index}"]`);
      c?.setAttribute('cx', String(p[0])); c?.setAttribute('cy', String(-p[1]));
      const poly = svg.querySelector('.q-ed-outline');
      if (poly) { const pts = piece.outline.map((q, i) => i === this.drag!.index ? p : q); poly.setAttribute('points', pts.map(q => `${q[0]},${-q[1]}`).join(' ')); }
    });
    svg.addEventListener('pointerup', e => {
      const p = toMm(e); if (!p || this.host.readOnly()) { this.drag = null; return; }
      if (this.drag) {
        const d = this.drag; this.drag = null;
        if (d.moved) { void this.run(piece, { op: 'move', index: d.index, to: p }, t('ed_moved', { n: d.index + 1 })); return; }
        this.focus = piece.outline[d.index] ?? null; this.host.commit(piece); return;
      }
      this.tap(piece, p, near);
    });
    svg.addEventListener('keydown', e => this.key(piece, e));
    root.querySelectorAll<HTMLElement>('[data-ed]').forEach(b => b.addEventListener('click', () => this.button(piece, b.dataset.ed!, b.dataset.tool as Tool | undefined)));
    root.querySelector<HTMLInputElement>('[data-ed-input="tape"]')?.addEventListener('input', e => { this.tape = (e.target as HTMLInputElement).value; });
  }

  private tap(piece: QuickPiece, p: Pt, near: number): void {
    const hit = nearestPoint(piece.outline, p);
    this.error = '';
    switch (this.tool) {
      case 'move': this.selected = hit.d <= near ? hit.index : null; break;
      case 'add': void this.run(piece, { op: 'insert', at: p }, t('ed_added')); return;
      case 'delete': if (hit.d <= near) { void this.run(piece, { op: 'delete', index: hit.index }, t('ed_deleted', { n: hit.index + 1 })); return; } break;
      case 'smooth': case 'straight': case 'snap':
        if (hit.d <= near) { this.picks = this.picks.length >= 2 ? [hit.index] : [...this.picks.filter(i => i !== hit.index), hit.index]; this.selected = hit.index; }
        break;
      case 'notch': case 'drill': {
        const kind = this.tool, idx = (piece.marks ?? []).findIndex(m => m.kind === kind && m.points[0] && dist(m.points[0], p) <= near * 0.8);
        if (idx >= 0) { void this.run(piece, { op: 'delete-mark', index: idx }, t('ed_mark_removed')); return; }
        void this.run(piece, { op: kind === 'notch' ? 'add-notch' : 'add-drill', at: p }, t(kind === 'notch' ? 'ed_notch_added' : 'ed_drill_added')); return;
      }
      case 'grain': case 'fold': case 'measure':
        this.taps = this.taps.length >= 2 ? [p] : [...this.taps, p];
        if (this.taps.length === 2 && this.tool !== 'measure') {
          const [a, b] = this.taps as [Pt, Pt]; this.taps = [];
          void this.run(piece, { op: this.tool === 'grain' ? 'set-grain' : 'set-fold', a, b }, t(this.tool === 'grain' ? 'ed_grain_set' : 'ed_fold_set')); return;
        }
        break;
    }
    this.host.commit(piece);
  }
  private key(piece: QuickPiece, e: KeyboardEvent): void {
    if (this.host.readOnly()) return;
    const n = piece.outline.length;
    if (e.key === ']' || e.key === '[') {
      e.preventDefault(); this.selected = ((this.selected ?? -1) + (e.key === ']' ? 1 : -1) + n) % n;
      this.focus = piece.outline[this.selected] ?? null; this.host.commit(piece); return;
    }
    if (this.selected == null) return;
    const step = e.shiftKey ? 5 : 0.5, p = piece.outline[this.selected]!;
    const delta: Record<string, Pt> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    if (delta[e.key]) {
      e.preventDefault(); const d = delta[e.key]!;
      void this.run(piece, { op: 'move', index: this.selected, to: [p[0] + d[0], p[1] + d[1]] }, t('ed_moved', { n: this.selected + 1 }));
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault(); void this.run(piece, { op: 'delete', index: this.selected }, t('ed_deleted', { n: this.selected + 1 }));
    } else if (e.key.toLowerCase() === 's') {
      e.preventDefault(); void this.run(piece, { op: 'snap', from: this.selected, to: this.selected }, t('ed_snapped'));
    }
  }
  private button(piece: QuickPiece, action: string, tool?: Tool): void {
    this.error = '';
    switch (action) {
      case 'tool': if (tool) { this.tool = tool; this.picks = []; this.taps = []; } break;
      case 'zoom-in': this.zoom = Math.min(8, this.zoom * 2); if (this.selected != null) this.focus = piece.outline[this.selected] ?? null; break;
      case 'zoom-out': this.zoom = Math.max(1, this.zoom / 2); break;
      case 'undo': {
        const stack = this.undo.get(piece.id); const prev = stack?.pop();
        if (prev) { this.selected = null; this.picks = []; this.host.commit(prev); this.host.say(t('ed_undone')); return; }
        break;
      }
      case 'apply': {
        const n = piece.outline.length;
        if (this.tool === 'snap' && this.picks.length === 1) { const i = this.picks[0]!; this.picks = []; void this.run(piece, { op: 'snap', from: i, to: i }, t('ed_snapped')); return; }
        if (this.picks.length !== 2) break;
        const [from, to] = shortRange(n, this.picks[0]!, this.picks[1]!); this.picks = [];
        const op: QuickEditOp = this.tool === 'smooth' ? { op: 'smooth', from, to } : this.tool === 'straight' ? { op: 'straighten', from, to } : { op: 'snap', from, to };
        void this.run(piece, op, t(this.tool === 'snap' ? 'ed_snapped' : this.tool === 'smooth' ? 'ed_smoothed' : 'ed_straightened')); return;
      }
      case 'clear-fold': void this.run(piece, { op: 'clear-fold' }, t('ed_fold_cleared')); return;
      case 'measure': {
        const mm = Number(this.tape);
        if (this.taps.length !== 2) { this.error = t('ed_hint_measure', { n: this.taps.length }); break; }
        const [a, b] = this.taps as [Pt, Pt];
        void this.run(piece, { op: 'add-check', a, b, measured_mm: mm, at: new Date().toISOString().slice(0, 16) }, t('ed_checked')).then(ok => { if (ok) { this.taps = []; this.tape = ''; } }); return;
      }
    }
    this.host.commit(piece);
  }
  /** Delete one tape check (from the list beside the editor). */
  deleteCheck(piece: QuickPiece, index: number): Promise<boolean> { return this.run(piece, { op: 'delete-check', index }, t('ed_check_removed')); }

  /** Edits run one after another; a refused edit leaves the piece unchanged and says why. */
  run(piece: QuickPiece, op: QuickEditOp, done: string): Promise<boolean> {
    const job = this.queue.then(async () => {
      this.busy = true;
      piece = this.host.current(piece.id) ?? piece;
      try {
        const next = await this.host.edit(piece, op);
        const stack = this.undo.get(piece.id) ?? []; stack.push(piece); if (stack.length > 30) stack.shift(); this.undo.set(piece.id, stack);
        if (op.op === 'insert' || op.op === 'delete') this.selected = null;
        this.error = ''; this.busy = false; this.host.commit(next); this.host.say(done); return true;
      } catch (error) {
        this.busy = false; this.error = error instanceof Error ? error.message : String(error); this.host.commit(piece); this.host.say(this.error); return false;
      }
    });
    this.queue = job.catch(() => undefined);
    return job;
  }
}
