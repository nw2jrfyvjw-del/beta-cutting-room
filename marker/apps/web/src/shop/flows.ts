import type { BlockKind, Job, Pt, QuickGate, QuickPiece } from '@beta/marker-wasm';
import * as Q from '../quick/state';
import { area, pathData, viewBoxFor } from '../quick/geometry';
import { icon, garmentArt, layersArt, PICTURES } from './art';
import { decimal, metresText, pieceName, pieceNames, t, warningName, whole } from './i18n';
import { DOWNLOAD_MB, nestMarker, planOrder, prefetch, quickEngine, styleCore, type Search, type SearchProgress, type SearchResult } from './engines';
import { WIDTHS, axisLines, clampCount, fromMm, ordered, parsePositive, planRequest, presetOf, resultFrom, toMm, widthProblem, type TapeAxis, markerLimitMm } from './logic';
import { LAYER_CHOICES, needsLayers, totalOf, type Cloth, type ExtraFabric, type Flow, type ShopData, type ShopResult, type WidthUnit, TABLE_CHOICES } from './store';
import { esc, type Route, type ShopContext, type View } from './util';
import { NotAPhoto, photoBytes } from './photo';

/** The two Shop jobs, one question per screen:
 * - Cloth calculator: garment → sizes and quantities → cloth width → (layers, for bigger orders) → result.
 * - Photo of paper pattern: photo → check pieces → garments → tape check → cloth width → (layers) → result. */
const BLOCKS: BlockKind[] = ['shirt', 't_shirt', 'kurta', 'trouser', 'polo', 'track_pant', 'a_line_skirt'];
export { whatName } from './util';
const SIZE_FREE = 'FREE';
const sizeLabel = (s: string) => s === SIZE_FREE ? t('size_free') : s;

const MAX_COUNT = 99999;
function stepper(id: string, label: string, value: number, act: string, arg: string, max = MAX_COUNT): string {
  return `<div class="stepper" role="group" aria-labelledby="${id}-l"><span class="stepper-label" id="${id}-l">${esc(label)}</span>
    <button type="button" class="step-btn" data-act="${act}" data-arg="${esc(arg)}" data-delta="-1" id="${id}-minus" aria-label="${esc(t('minus'))}: ${esc(label)}" ${value <= 0 ? 'disabled' : ''}>${icon('minus')}</button>
    <input type="text" inputmode="numeric" pattern="[0-9]*" id="${id}" value="${value}" data-set="${act}" data-arg="${esc(arg)}" aria-label="${esc(label)}" autocomplete="off" data-max="${max}">
    <button type="button" class="step-btn" data-act="${act}" data-arg="${esc(arg)}" data-delta="1" id="${id}-plus" aria-label="${esc(t('plus'))}: ${esc(label)}" ${value >= max ? 'disabled' : ''}>${icon('plus')}</button></div>`;
}
/** Steppers write through `apply(arg, next, typing)`. The + and − buttons redraw the screen; typing saves each
 * keystroke without a redraw (`typing` true), so the field keeps focus and the first tap on Next is never lost when
 * the field loses focus (C11-26). A number above the limit is cut to the limit and the field says so (C11-27). */
function bindSteppers(root: HTMLElement, act: string, get: (arg: string) => number, apply: (arg: string, value: number, typing: boolean, undoable: boolean) => void): void {
  root.querySelectorAll<HTMLButtonElement>(`button[data-act="${act}"]`).forEach(b => b.addEventListener('click', () => {
    const arg = b.dataset.arg!; apply(arg, clampCount(get(arg) + Number(b.dataset.delta), MAX_COUNT), false, true);
  }));
  root.querySelectorAll<HTMLInputElement>(`input[data-set="${act}"]`).forEach(input => {
    // One typed number is one Undo step (the first keystroke after the field gets focus), not one per digit.
    let typedSinceFocus = false;
    input.addEventListener('focus', () => { input.select(); typedSinceFocus = false; });
    input.addEventListener('input', () => {
      const typed = Number(input.value.replace(/[^\d]/g, '')), max = Number(input.dataset.max) || MAX_COUNT, value = clampCount(typed, max);
      if (typed > max) { input.value = String(max); limitNote(root, max); }
      apply(input.dataset.arg!, value, true, !typedSinceFocus); typedSinceFocus = true;
    });
    input.addEventListener('change', () => { const v = clampCount(Number(input.value.replace(/[^\d]/g, '')), Number(input.dataset.max) || MAX_COUNT); if (input.value !== String(v)) input.value = String(v); });
  });
}
function limitNote(root: HTMLElement, max: number): void {
  let note = root.querySelector<HTMLElement>('#count-limit');
  if (!note) { note = document.createElement('p'); note.id = 'count-limit'; note.className = 'hint'; note.setAttribute('role', 'status'); root.querySelector('.steppers')?.after(note); }
  note.textContent = t('count_max', { n: whole(max) });
}
/** After typing: the total and the Next button follow without redrawing the screen. */
function patchTotal(root: HTMLElement, totalId: string, nextId: string, total: number): void {
  const line = root.querySelector(`#${totalId}`); if (line) line.textContent = t('total_garments', { n: total });
  const next = root.querySelector<HTMLButtonElement>(`#${nextId}`); if (next) { next.disabled = total <= 0; if (total > 0) next.removeAttribute('aria-describedby'); }
  root.querySelector(`#${nextId}-why`)?.toggleAttribute('hidden', total > 0);
}
const nextButton = (id: string, enabled: boolean, label = t('next'), why = '') =>
  `<div class="actions sticky">${why && !enabled ? `<p class="why" id="${id}-why">${esc(why)}</p>` : ''}<button type="button" class="btn primary wide" id="${id}" ${enabled ? '' : `disabled aria-describedby="${id}-why"`}>${esc(label)}${icon('next')}</button></div>`;

// ---------- Cloth calculator ----------
let chartSizes: string[] | null = null, chartError = '';
function loadSizes(ctx: ShopContext): void {
  if (chartSizes) return;
  void styleCore().then(core => { chartSizes = core.size_chart('indian_adult').sizes; chartError = ''; ctx.render(); })
    .catch(() => { chartError = t('run_offline'); ctx.render(); });
}
function garmentScreen(ctx: ShopContext): View {
  prefetch('pattern', 'marker');
  const chosen = ctx.store.data.calc.block;
  return {
    title: t('calc_title'), parent: '',
    html: `<h2 class="screen-q">${esc(t('garment_q'))}</h2><div class="choices garments">${BLOCKS.map(b => `<button type="button" class="choice" data-block="${b}" id="g-${b}" aria-pressed="${b === chosen}">${garmentArt(b)}<span>${esc(t(`g_${b}`))}</span></button>`).join('')}</div><p class="hint">${esc(t('garment_note'))}</p>`,
    bind(root) {
      root.querySelectorAll<HTMLElement>('[data-block]').forEach(b => b.addEventListener('click', () => {
        const block = b.dataset.block as BlockKind;
        ctx.store.change('garment', d => d.calc.block === block ? d : { ...d, calc: { ...d.calc, block } });
        ctx.go('calc/sizes');
      }));
    },
  };
}
function sizesScreen(ctx: ShopContext): View | { redirect: string } {
  const c = ctx.store.data.calc;
  if (!c.block) return { redirect: 'calc/garment' };
  loadSizes(ctx);
  const total = totalOf(ordered(c.qty, chartSizes ?? []));
  return {
    title: t(`g_${c.block}`), parent: 'calc/garment',
    html: `<h2 class="screen-q">${esc(t('sizes_q'))}</h2>${!chartSizes ? `<p class="loading" role="status">${chartError ? `${icon('alert')}${esc(chartError)}` : `<span class="spinner"></span>${esc(t('loading_sizes'))}`}</p>`
      : `<div class="steppers">${chartSizes.map((s, k) => stepper(`qty-${k}`, s, c.qty[s] ?? 0, 'qty', s)).join('')}</div><p class="total" role="status" id="calc-total">${esc(t('total_garments', { n: total }))}</p>`}
      ${nextButton('sizes-next', total > 0, t('next'), t('sizes_none'))}`,
    bind(root) {
      bindSteppers(root, 'qty', s => ctx.store.data.calc.qty[s] ?? 0, (s, v, typing, undoable) => {
        ctx.store.change('quantity', d => ({ ...d, calc: { ...d.calc, sizes: chartSizes ?? d.calc.sizes, qty: { ...d.calc.qty, [s]: v } } }), undoable);
        if (typing) patchTotal(root, 'calc-total', 'sizes-next', totalOf(ordered(ctx.store.data.calc.qty, chartSizes ?? []))); else ctx.render();
      });
      root.querySelector('#sizes-next')?.addEventListener('click', () => ctx.go('calc/width'));
    },
  };
}
export const calcRoutes: Record<string, Route> = { 'calc/garment': garmentScreen, 'calc/sizes': sizesScreen };

// ---------- Cloth: width, layers, run (shared by both flows) ----------
const orderOf = (d: ShopData, flow: Flow): Record<string, number> => flow === 'calc' ? ordered(d.calc.qty, chartSizes ?? d.calc.sizes) : ordered(d.photoQty, Q.orderSizes(d.photo));
const ready = (d: ShopData, flow: Flow): string | null => {
  if (flow === 'calc' && !d.calc.block) return 'calc/garment';
  if (flow === 'calc' && !totalOf(orderOf(d, flow))) return 'calc/sizes';
  if (flow === 'photo' && !Q.accepted(d.photo).length) return 'photo/start';
  if (flow === 'photo' && !totalOf(orderOf(d, flow))) return 'photo/sizes';
  return null;
};
let widthText: Partial<Record<Flow, string>> = {};
function widthScreen(flow: Flow) {
  return (ctx: ShopContext): View | { redirect: string } => {
    const d = ctx.store.data, missing = ready(d, flow);
    if (missing) return { redirect: missing };
    prefetch(...(flow === 'calc' ? ['pattern', 'marker'] as const : ['marker'] as const), ...(needsLayers(orderOf(d, flow)) ? ['cutroom'] as const : []));
    const cloth = d.cloth[flow], unit = cloth.unit, preset = presetOf(cloth.widthMm, unit);
    const problem = widthProblem(cloth.widthMm);
    const typed = widthText[flow] ?? (cloth.widthMm != null && preset == null ? decimal(fromMm(cloth.widthMm, unit)) : '');
    const back = flow === 'calc' ? 'calc/sizes' : 'photo/sizes';
    return {
      title: flow === 'calc' ? t('calc_title') : t('photo_bar'), parent: back,
      html: `<h2 class="screen-q">${esc(t('width_q'))}</h2><p class="hint">${esc(t('width_hint'))}</p>
        <div class="segmented" role="group" aria-label="${esc(t('unit_inch'))} / ${esc(t('unit_cm'))}">${(['inch', 'cm'] as WidthUnit[]).map(u => `<button type="button" data-unit="${u}" id="unit-${u}" aria-pressed="${u === unit}">${esc(t(`unit_${u}`))}</button>`).join('')}</div>
        <div class="choices widths">${WIDTHS[unit].map(v => `<button type="button" class="choice width-choice" data-width="${v}" id="w-${v}" aria-pressed="${v === preset}"><strong>${whole(v)}</strong><span>${esc(t(`unit_${unit}`))}</span></button>`).join('')}</div>
        <label class="field" for="width-other">${esc(t('width_other'))} (${esc(t(`unit_${unit}`))})<input id="width-other" type="text" inputmode="decimal" autocomplete="off" value="${esc(typed)}" maxlength="6"></label>
        ${nextButton('width-next', !problem, t('next'), t(problem && problem !== 'width_missing' && unit === 'inch' ? `${problem}_inch` : problem ?? 'width_missing'))}`,
      bind(root) {
        const setWidth = (mm: number | null, text?: string) => {
          widthText = { ...widthText, [flow]: text };
          ctx.store.change('width', dd => ({ ...dd, cloth: { ...dd.cloth, [flow]: { ...dd.cloth[flow], widthMm: mm } } }));
          ctx.render();
        };
        root.querySelectorAll<HTMLElement>('[data-unit]').forEach(b => b.addEventListener('click', () => {
          const u = b.dataset.unit as WidthUnit; widthText = { ...widthText, [flow]: undefined };
          // One unit for both flows: the calculator and the photo flow show the same widths (C11-42).
          ctx.store.change('unit', dd => ({ ...dd, cloth: { calc: { ...dd.cloth.calc, unit: u }, photo: { ...dd.cloth.photo, unit: u } } })); ctx.render();
        }));
        root.querySelectorAll<HTMLElement>('[data-width]').forEach(b => b.addEventListener('click', () => setWidth(toMm(Number(b.dataset.width), unit), undefined)));
        const other = root.querySelector<HTMLInputElement>('#width-other')!;
        other.addEventListener('change', () => { const v = parsePositive(other.value); setWidth(v == null ? null : toMm(v, unit), other.value); });
        root.querySelector('#width-next')!.addEventListener('click', () => {
          const v = parsePositive(other.value);
          if (v != null && presetOf(cloth.widthMm, unit) == null && Math.abs(toMm(v, unit) - (cloth.widthMm ?? 0)) > 0.5) { setWidth(toMm(v, unit), other.value); if (widthProblem(toMm(v, unit))) return; }
          // Every order is asked for the table length (C13-05); bigger orders are asked for layers first.
          ctx.go(needsLayers(orderOf(ctx.store.data, flow)) ? `${flow}/layers` : `${flow}/table`);
        });
      },
    };
  };
}
function layersScreen(flow: Flow) {
  return (ctx: ShopContext): View | { redirect: string } => {
    const d = ctx.store.data, missing = ready(d, flow);
    if (missing) return { redirect: missing };
    if (widthProblem(d.cloth[flow].widthMm)) return { redirect: `${flow}/width` };
    prefetch('cutroom');
    const current = d.cloth[flow].layers;
    return {
      title: flow === 'calc' ? t('calc_title') : t('photo_bar'), parent: `${flow}/width`,
      html: `<h2 class="screen-q">${esc(t('layers_q'))}</h2><div class="choices layers">${LAYER_CHOICES.map(n => `<button type="button" class="choice layer-choice" data-layers="${n}" id="layers-${n}" aria-pressed="${n === current}">${layersArt(n)}<span><strong>${esc(t(`layers_${n}`))}</strong><small>${esc(t(`layers_${n}_text`))}</small></span></button>`).join('')}</div><p class="hint">${esc(t('layers_hint'))}</p>`,
      bind(root) {
        root.querySelectorAll<HTMLElement>('[data-layers]').forEach(b => b.addEventListener('click', () => {
          const n = Number(b.dataset.layers);
          ctx.store.change('layers', dd => ({ ...dd, cloth: { ...dd.cloth, [flow]: { ...dd.cloth[flow], layers: n } } }));
          ctx.go(`${flow}/table`);
        }));
      },
    };
  };
}

/** C12-11, C13-05: how long is the cutting table? No marker is longer than the table, at any quantity. */
function tableScreen(flow: Flow) {
  return (ctx: ShopContext): View | { redirect: string } => {
    const d = ctx.store.data, missing = ready(d, flow);
    if (missing) return { redirect: missing };
    if (widthProblem(d.cloth[flow].widthMm)) return { redirect: `${flow}/width` };
    prefetch('cutroom');
    const current = d.cloth[flow].tableMm ?? null;
    return {
      title: flow === 'calc' ? t('calc_title') : t('photo_bar'), parent: needsLayers(orderOf(d, flow)) ? `${flow}/layers` : `${flow}/width`,
      html: `<h2 class="screen-q">${esc(t('table_q'))}</h2><div class="choices tables">${TABLE_CHOICES.map(m => `<button type="button" class="choice table-choice" data-table="${m}" id="table-${m}" aria-pressed="${current === m * 1000}"><strong>${esc(t('table_m', { n: m }))}</strong><small>${esc(t(`table_${m}_text`))}${d.cloth[flow].unit === 'inch' ? ` · ${esc(t('table_ft', { n: Math.round(m / 0.3048) }))}` : ''}</small></button>`).join('')}</div><p class="hint">${esc(t('table_hint'))}</p>`,
      bind(root) {
        root.querySelectorAll<HTMLElement>('[data-table]').forEach(b => b.addEventListener('click', () => {
          const mm = Number(b.dataset.table) * 1000;
          ctx.store.change('table', dd => ({ ...dd, cloth: { ...dd.cloth, [flow]: { ...dd.cloth[flow], tableMm: mm } } }));
          ctx.go(`${flow}/run`);
        }));
      },
    };
  };
}

interface Running { flow: Flow; key: string; search?: Search; progress: SearchProgress; error?: string; big: boolean; startedAt?: number; lastNews?: number; tick?: number;
  /** The marker was longer than the table, so the planner splits it (C13-05). */
  split?: boolean;
  /** Plain name of the other fabric being worked out now (C13-01), for example "rib". */
  phase?: string }
let running: Running | null = null;
/** Seconds on the clock, plans tried, and the best complete plan so far (never a part plan, so it never gets worse). */
function runLine(r: Running): string {
  const p = r.progress, s = Math.round(p.seconds);
  const parts = [esc(t('run_seconds', { s, n: s }))];
  if (r.big && p.tried) parts.push(esc(t('run_tried', { n: p.tried })));
  if (p.bestMm != null) parts.push(`<strong>${esc(t(r.big ? 'run_best_plan' : 'run_best', { m: metresText(p.bestMm) }))}</strong>`);
  return parts.join(' · ');
}
/** A long plan without news for a few seconds is checking its lays: say so, so a slow phone does not look stuck. */
function runHeading(r: Running): string {
  if (r.phase) return t('run_extra', { fabric: r.phase });
  if (r.split) return t('run_split');
  if (!r.big) return t('run_marker');
  return r.lastNews && performance.now() - r.lastNews > 3000 ? t('run_check') : t('run_plan');
}
/** Same inputs → same search; a changed input starts a new one. */
const searchKey = (d: ShopData, flow: Flow): string => JSON.stringify([flow, flow === 'calc' ? d.calc.block : Q.jobPieces(d.photo).map(p => [p.id, p.quantity, p.mirror_quantity, p.grain]), orderOf(d, flow), d.cloth[flow]]);
function runScreen(flow: Flow) {
  return (ctx: ShopContext): View | { redirect: string } => {
    const d = ctx.store.data, missing = ready(d, flow);
    if (missing) return { redirect: missing };
    if (widthProblem(d.cloth[flow].widthMm)) return { redirect: `${flow}/width` };
    // Every order needs the table length first (C12-11, C13-05).
    if (!d.cloth[flow].tableMm) return { redirect: `${flow}/table` };
    const key = searchKey(d, flow);
    if (!running || running.key !== key || (running.error && running.flow !== flow)) start(ctx, flow, key);
    const r = running!;
    const mb = r.big ? DOWNLOAD_MB.cutroom + (flow === 'calc' ? DOWNLOAD_MB.pattern : DOWNLOAD_MB.marker) : DOWNLOAD_MB.marker + (flow === 'calc' ? DOWNLOAD_MB.pattern : 0);
    const p = r.progress;
    return {
      title: t('run_title'), parent: `${flow}/table`, noUndo: true,
      html: `<section class="run" aria-labelledby="run-h"><div class="run-pic">${PICTURES.result}</div>
        <h2 class="screen-q" id="run-h">${esc(r.error ? t('run_failed') : p.loading ? t('run_title') : runHeading(r))}</h2>
        ${r.error ? `<p class="error" role="alert">${icon('alert')}${esc(r.error)}</p><div class="actions"><button type="button" class="btn primary wide" id="run-retry">${icon('turn')}${esc(t('try_again'))}</button></div>`
          : `<div class="bar" role="progressbar" aria-label="${esc(t('run_title'))}" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${p.loading ? 5 : Math.min(95, Math.round(p.seconds / (r.big ? 40 : 20) * 100))}"><span style="transform:scaleX(${p.loading ? 0.05 : Math.min(0.95, p.seconds / (r.big ? 40 : 20))})"></span></div>
          <p class="run-status" role="status" id="run-status">${p.loading ? esc(t('run_loading', { mb: decimal(mb) })) : runLine(r)}</p>
          <div class="actions"><button type="button" class="btn wide center" id="run-stop" ${p.bestMm == null ? 'disabled' : ''}>${esc(t('run_stop'))}</button></div>`}
      </section>`,
      bind(root) {
        root.querySelector('#run-stop')?.addEventListener('click', () => running?.search?.stop());
        root.querySelector('#run-retry')?.addEventListener('click', () => { running = null; ctx.render(); });
      },
    };
  };
}
function start(ctx: ShopContext, flow: Flow, key: string): void {
  running?.search?.stop();
  const d = ctx.store.data, qty = orderOf(d, flow), cloth = d.cloth[flow], big = needsLayers(qty);
  const r: Running = { flow, key, big, progress: { seconds: 0, bestMm: null, loading: true } };
  running = r;
  let shown = { loading: true, best: false };
  const paint = () => {
    if (running !== r || location.hash !== `#/shop/${flow}/run` || r.progress.loading) return;
    const status = document.getElementById('run-status'); if (status) status.innerHTML = runLine(r);
    const heading = document.getElementById('run-h'); if (heading && !r.error) heading.textContent = runHeading(r);
    const bar = document.querySelector<HTMLElement>('.run .bar span');
    if (bar) bar.style.transform = `scaleX(${Math.min(0.95, r.progress.seconds / (big ? 40 : 20))})`;
  };
  // The clock moves every second even while the engine is busy between reports (C11-25).
  r.tick = window.setInterval(() => {
    if (running !== r) { window.clearInterval(r.tick); return; }
    if (r.startedAt != null && !r.progress.loading) { r.progress = { ...r.progress, seconds: (performance.now() - r.startedAt) / 1000 }; paint(); }
  }, 1000);
  const progress = (p: SearchProgress) => {
    if (running !== r) return;
    if (!p.loading && r.startedAt == null) r.startedAt = performance.now() - p.seconds * 1000;
    if (!p.loading) r.lastNews = performance.now();
    r.progress = p;
    if (location.hash !== `#/shop/${flow}/run`) return;
    const now = { loading: p.loading, best: p.bestMm != null };
    // Redraw when the screen changes shape; otherwise only the numbers, so the Stop button keeps focus.
    if (now.loading !== shown.loading || now.best !== shown.best) { shown = now; ctx.render(); return; }
    paint();
  };
  void (async () => {
    // One marker job per fabric, main fabric first (C13-01): a T-shirt's rib is its own cloth.
    const jobs = await jobsFor(ctx.store.data, flow, qty, big);
    const limit = cloth.tableMm ? markerLimitMm(cloth.tableMm) : null;
    const found = await searchFabric(r, jobs[0]!.job, qty, cloth, big, limit, 20, progress);
    if (running !== r) return;
    const data = ctx.store.data;
    const meta = { flow, what: flow === 'calc' ? data.calc.block! : data.sample ? 'sample' : data.photo.setName, qty, widthMm: cloth.widthMm!, unit: cloth.unit, practice: flow === 'photo' && (data.sample || data.photo.practice), at: new Date().toISOString() };
    const extras: ExtraFabric[] = [];
    for (const extra of jobs.slice(1)) {
      r.phase = extra.label; r.split = false;
      if (location.hash === `#/shop/${flow}/run`) { const heading = document.getElementById('run-h'); if (heading) heading.textContent = runHeading(r); }
      const part = resultFrom(await searchFabric(r, extra.job, qty, cloth, big, limit, 6, () => {}), meta);
      if (running !== r) return;
      extras.push({ label: extra.label, pieces: extra.pieces, buyMm: part.buyMm, lays: part.lays, shortfall: part.shortfall });
    }
    window.clearInterval(r.tick);
    const result: ShopResult = { ...resultFrom(found, meta), ...(extras.length ? { extras } : {}) };
    if (!result.lays.length || extras.some(e => !e.lays.length)) throw new Error(t('run_failed'));
    running = null;
    ctx.store.change('result', dd => ({ ...dd, result }));
    if (location.hash === `#/shop/${flow}/run`) ctx.go('result', true);
  })().catch((error: unknown) => {
    if (running !== r) return;
    const text = error instanceof Error ? error.message : String(error);
    r.error = /fetch|import|network|load|wasm/i.test(text) ? t('run_offline') : `${t('run_failed')} ${text}`;
    if (location.hash === `#/shop/${flow}/run`) ctx.render();
  });
}
/** One cloth of the garment: the main fabric first, then rib, lining or fusing (C13-01). */
export interface FabricJob { label: string; pieces: string[]; job: Job }
async function jobsFor(d: ShopData, flow: Flow, qty: Record<string, number>, big: boolean): Promise<FabricJob[]> {
  const cloth = d.cloth[flow];
  // Bigger orders: one garment of each size in the job; the planner chooses ratios and layers.
  const ratio = big ? Object.fromEntries(Object.keys(qty).map(s => [s, 1])) : qty;
  if (flow === 'calc') {
    const core = await styleCore();
    const chart = core.size_chart('indian_adult');
    const doc = core.create({ name: t(`g_${d.calc.block!}`), block: d.calc.block!, chart });
    // Rust lists the fabrics; each makes its own marker job. Screens show the plain names, never the material keys.
    return core.fabric_groups(doc).map(g => ({
      label: g.label, pieces: g.pieces,
      job: core.to_job(doc, { fabric: { width: cloth.widthMm! }, spacing: { piece_gap: 2, edge_gap: 5 }, ratio, ...(g.material != null ? { material: g.material } : {}) }),
    }));
  }
  const engine = await quickEngine();
  // C14-12: one name per piece across all photos, so the chalk guide never names two pieces alike.
  const names = pieceNames(d.photo.pieces.map(r => r.piece));
  return [{ label: t('fabric_main'), pieces: [], job: await engine.toJob(Q.jobPieces(d.photo).map(p => ({ ...p, name: names.get(p.id) ?? p.name })), { width_mm: cloth.widthMm!, layout: 'open', piece_gap_mm: 2, edge_gap_mm: 5, set_name: d.photo.setName || t('your_pattern'), ...(d.photo.practice ? {} : { tolerance_mm: d.photo.tolerance }) }, ratio) }];
}
/** Work out one fabric. Bigger orders: the Rust cut planner, every marker inside the table. Small orders: one marker
 * with every garment on one layer; when that marker is longer than the table, the planner splits the order into
 * markers that fit, one layer each (C13-05). */
async function searchFabric(r: Running, job: Job, qty: Record<string, number>, cloth: Cloth, big: boolean, limit: number | null, seconds: number, progress: (p: SearchProgress) => void): Promise<SearchResult> {
  const each = Object.fromEntries(Object.keys(qty).map(s => [s, 1]));
  if (big) {
    const planned: Job = limit ? { ...job, fabric: { ...job.fabric, max_length: limit } } : job;
    r.search = planOrder(planRequest(planned, qty, cloth.layers, job.name), progress);
    return r.search.done;
  }
  let nest: Search | undefined, tooLong = false;
  nest = nestMarker(job, seconds, p => {
    // Far longer than the table after a few seconds: no point waiting for this marker.
    if (limit && p.bestMm != null && p.seconds >= 3 && p.bestMm > limit * 1.25 && !tooLong) { tooLong = true; nest?.stop(); }
    progress(p);
  });
  r.search = nest;
  const found = await nest.done;
  if (!limit || found.kind !== 'marker' || found.result.length <= limit || running !== r) return found;
  r.split = true;
  if (location.hash.endsWith('/run')) { const heading = document.getElementById('run-h'); if (heading) heading.textContent = runHeading(r); }
  const split: Job = { ...job, order: { sizes: each }, fabric: { ...job.fabric, max_length: limit } };
  r.search = planOrder(planRequest(split, qty, 1, job.name), progress);
  return r.search.done;
}
export const clothRoutes: Record<string, Route> = Object.fromEntries((['calc', 'photo'] as Flow[]).flatMap(f => [[`${f}/width`, widthScreen(f)], [`${f}/layers`, layersScreen(f)], [`${f}/table`, tableScreen(f)], [`${f}/run`, runScreen(f)]]));

// ---------- Photo of paper pattern ----------
interface Reading { id: string; error?: string; file?: boolean }
let reading: Reading | null = null;
const overlays = new Map<string, string>();
const scanWarnings = new Map<string, { code: string; message: string }[]>();
let photoCounter = 0;
/** Rust reads photos up to 30 MB and 120 MP (C11-76). */
const MAX_PHOTO = 30 * 1024 * 1024;
const samplePhotoUrl = new URL('../quick/sample-tshirt.png', import.meta.url).href;

function photoInputs(): string {
  return `<input type="file" accept="image/*" capture="environment" id="photo-camera" aria-label="Take a pattern photo" class="sr-only" tabindex="-1"><input type="file" accept="image/*" id="photo-file" aria-label="Choose a pattern photo" class="sr-only" tabindex="-1">`;
}
function bindPhotoInputs(ctx: ShopContext, root: HTMLElement): void {
  for (const id of ['photo-camera', 'photo-file']) {
    const input = root.querySelector<HTMLInputElement>(`#${id}`);
    input?.addEventListener('change', () => { const file = input.files?.[0]; input.value = ''; if (file) void addPhoto(ctx, file, false); });
  }
  root.querySelector('#photo-take')?.addEventListener('click', () => root.querySelector<HTMLInputElement>('#photo-camera')!.click());
  root.querySelector('#photo-pick')?.addEventListener('click', () => root.querySelector<HTMLInputElement>('#photo-file')!.click());
}
function photoStart(ctx: ShopContext): View {
  prefetch('marker');
  return {
    title: t('photo_bar'), parent: '',
    html: `<h2 class="screen-q">${esc(t('photo_q'))}</h2><div class="guide-pic small">${PICTURES.layout}</div>
      <ul class="tips"><li>${esc(t('photo_tip1'))}</li><li>${esc(t('photo_tip2'))}</li><li>${esc(t('photo_tip3'))}</li></ul>
      ${photoInputs()}<div class="actions stack"><button type="button" class="btn primary wide" id="photo-take">${icon('camera')}${esc(t('photo_take'))}</button>
      <button type="button" class="btn wide" id="photo-pick">${icon('gallery')}${esc(t('photo_gallery'))}</button>
      <button type="button" class="btn ghost wide" id="photo-sample">${icon('sample')}${esc(t('photo_sample'))}</button></div>
      <a class="link-btn" href="#/shop/guide/1">${icon('guide')}${esc(t('home_guide'))}</a>`,
    bind(root) {
      bindPhotoInputs(ctx, root);
      root.querySelector('#photo-sample')!.addEventListener('click', () => void trySample(ctx));
    },
  };
}
async function trySample(ctx: ShopContext): Promise<void> {
  // A new sample starts a new photo set (the sample's pieces must not mix with real ones). The sample is a full-size
  // size M T-shirt pattern (C13-06), so the usual 60 inch cloth is chosen for it.
  ctx.store.change('sample', d => ({ ...d, photo: { ...Q.initialState(), setName: t('sample_name') }, photoQty: {}, sample: true, cloth: { ...d.cloth, photo: { ...d.cloth.photo, widthMm: 60 * 25.4 } } }));
  try {
    const response = await fetch(samplePhotoUrl);
    if (!response.ok) throw new Error(String(response.status));
    await addPhoto(ctx, new File([await response.blob()], 'sample-t-shirt.png', { type: 'image/png' }), true);
    nameSample(ctx);
  } catch { ctx.toast(t('run_offline')); }
}
/** The sample's pieces, in the order the Rust scanner reads them (top row first, left to right; sample-scan.mjs
 * checks it): plain names instead of "Piece 1", and the one sleeve is cut as a left and right pair (C13-06). */
const SAMPLE_PIECES: { name: string; pair?: boolean }[] = [{ name: 'sample_front' }, { name: 'sample_back' }, { name: 'sample_sleeve', pair: true }, { name: 'sample_binding' }];
function nameSample(ctx: ShopContext): void {
  const s = ctx.store.data.photo;
  if (!ctx.store.data.sample || s.pieces.length !== SAMPLE_PIECES.length) return;
  ctx.store.change('sample names', d => {
    let photo = d.photo;
    d.photo.pieces.forEach((r, k) => {
      const spec = SAMPLE_PIECES[k]!;
      photo = Q.rename(photo, r.piece.id, t(spec.name));
      if (spec.pair) photo = Q.setPair(photo, r.piece.id, true);
    });
    return { ...d, photo };
  }, false);
  if (location.hash === '#/shop/photo/pieces') ctx.render();
}
async function addPhoto(ctx: ShopContext, file: File, sample: boolean): Promise<void> {
  if (!sample && ctx.store.data.sample) ctx.store.change('new set', d => ({ ...d, photo: Q.initialState(), photoQty: {}, sample: false }));
  let id: string;
  do { id = `photo-${Date.now().toString(36)}-${++photoCounter}`; } while (ctx.store.data.photo.photos.some(p => p.id === id));
  reading = { id };
  ctx.store.change('photo', d => ({ ...d, photo: Q.addPhoto(d.photo, id, file.name) }));
  ctx.go('photo/reading');
  try {
    if (file.size > MAX_PHOTO) throw new Error(t('photo_too_big'));
    const { bytes } = await photoBytes(file);
    const engine = await quickEngine();
    const scan = await engine.scan(bytes, { reference: 'a4-sheet', photoId: id });
    if (scan.overlayPng.length) overlays.set(id, URL.createObjectURL(new Blob([scan.overlayPng as BlobPart], { type: 'image/png' })));
    scanWarnings.set(id, scan.warnings.map(w => ({ code: w.code, message: w.message })));
    // Earlier photos are rebuilt from their pieces, so a reload of the page does not lose them.
    const state = Q.photoScanned(ctx.store.data.photo, id, scan);
    const done = state.photos.filter(p => p.status === 'done').map(p => p.id === id ? { photoId: id, pieces: scan.pieces, warnings: scan.warnings } : { photoId: p.id, pieces: state.pieces.filter(r => r.piece.photoId === p.id).map(r => r.piece), warnings: [] });
    const session = await engine.merge(done);
    ctx.store.change('photo', d => {
      // The scan (with its photo overlay) stays in memory only; the phone keeps the pieces.
      const scanned = Q.photoScanned(d.photo, id, scan);
      return { ...d, photo: Q.clearNest(Q.applySession({ ...scanned, photos: scanned.photos.map(p => p.id === id ? { ...p, scan: undefined } : p) }, session)) };
    });
    reading = null;
    if (location.hash === '#/shop/photo/reading') ctx.go('photo/pieces', true);
  } catch (error) {
    const text = error instanceof Error ? error.message : String(error);
    // Tips about the A4 sheet only help when the engine could not find the pieces, not for a file problem.
    reading = error instanceof NotAPhoto ? { id, error: t('photo_not_photo'), file: true }
      : /fetch|import|network|wasm/i.test(text) ? { id, error: t('run_offline'), file: true }
      : /format could not be determined|unsupported image|decod/i.test(text) ? { id, error: t('photo_not_photo'), file: true }
      : { id, error: text };
    ctx.store.change('photo failed', d => ({ ...d, photo: Q.removePhoto(d.photo, id) }));
    if (location.hash === '#/shop/photo/reading') ctx.render();
  }
}
function readingScreen(ctx: ShopContext): View | { redirect: string } {
  if (!reading) return { redirect: Q.accepted(ctx.store.data.photo).length || ctx.store.data.photo.pieces.length ? 'photo/pieces' : 'photo/start' };
  return {
    title: t('photo_bar'), parent: 'photo/start', noUndo: true,
    html: reading.error ? `<h2 class="screen-q">${esc(t('photo_failed'))}</h2><p class="error" role="alert">${icon('alert')}${esc(reading.error)}</p>${reading.file ? '' : `<p class="lead">${esc(t('photo_check'))}</p>`}${photoInputs()}<div class="actions stack"><button type="button" class="btn primary wide" id="photo-take">${icon('camera')}${esc(t('try_again'))}</button><button type="button" class="btn wide" id="photo-pick">${icon('gallery')}${esc(t('photo_gallery'))}</button></div>`
      : `<section class="run"><div class="run-pic">${PICTURES.photo}</div><h2 class="screen-q">${esc(t('photo_reading'))}</h2><p class="loading" role="status"><span class="spinner"></span>${esc(t('photo_first', { mb: decimal(DOWNLOAD_MB.marker) }))}</p></section>`,
    bind(root) { bindPhotoInputs(ctx, root); },
  };
}
function pieceSvg(p: QuickPiece, grain: [Pt, Pt], line?: [Pt, Pt]): string {
  const flip = (pt: Pt): Pt => [pt[0], -pt[1]];
  const [a, b] = grain.map(flip) as [Pt, Pt];
  const len = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1, ux = (b[0] - a[0]) / len, uy = (b[1] - a[1]) / len, head = Math.max(6, len * 0.08);
  const arrow = (tip: Pt, s: number) => `M${tip[0] - s * (ux * head) - uy * head * 0.6} ${tip[1] - s * (uy * head) + ux * head * 0.6}L${tip[0]} ${tip[1]}L${tip[0] - s * (ux * head) + uy * head * 0.6} ${tip[1] - s * (uy * head) - ux * head * 0.6}`;
  const extra = line ? `<path class="tape-line" d="M${line[0][0]} ${-line[0][1]}L${line[1][0]} ${-line[1][1]}"/><circle class="tape-end" cx="${line[0][0]}" cy="${-line[0][1]}" r="${head * 0.7}"/><circle class="tape-end" cx="${line[1][0]}" cy="${-line[1][1]}" r="${head * 0.7}"/>` : `<path class="grain" d="M${a[0]} ${a[1]}L${b[0]} ${b[1]}${arrow(b, 1)}${arrow(a, -1)}"/>`;
  return `<svg class="piece-svg" viewBox="${viewBoxFor(p.outline, 12)}" aria-hidden="true" focusable="false"><path class="piece" d="${pathData(p.outline)}"/>${extra}</svg>`;
}
function piecesScreen(ctx: ShopContext): View | { redirect: string } {
  const s = ctx.store.data.photo;
  if (!s.pieces.length) return { redirect: 'photo/start' };
  const live = s.pieces.filter(r => r.status !== 'deleted'), removed = s.pieces.filter(r => r.status === 'deleted');
  const photos = s.photos.filter(p => s.pieces.some(r => r.piece.photoId === p.id));
  // A photo read at a smaller size is a note (information), not a warning (C11-76).
  const all = photos.flatMap(p => scanWarnings.get(p.id) ?? []);
  const warnings = [...new Set(all.filter(w => w.code !== 'photo_reduced').map(w => warningName(w.code, w.message)))];
  const notes = [...new Set(all.filter(w => w.code === 'photo_reduced').map(w => w.message))];
  const names = pieceNames(s.pieces.map(r => r.piece));
  const card = (r: Q.ReviewPiece, k: number) => {
    const p = r.piece, pair = Q.isPair(p), copies = Q.copies(p);
    return `<li class="piece-card" id="pc-${k}"><div class="piece-pic">${pieceSvg(p, Q.shownGrain(p))}</div><div class="piece-body"><strong>${esc(names.get(p.id) ?? pieceName(p.name))}</strong>
      ${stepper(`copies-${k}`, t('piece_copies'), copies, 'copies', p.id, 20)}
      <label class="switch"><input type="checkbox" role="switch" data-pair="${esc(p.id)}" id="pair-${k}" ${pair ? 'checked' : ''}><span><strong>${esc(t('piece_pair'))}</strong><small>${esc(t('piece_pair_text'))}</small></span></label>
      <div class="row"><button type="button" class="btn small" data-turn="${esc(p.id)}" id="turn-${k}">${icon('turn')}${esc(t('piece_turn'))}</button><button type="button" class="btn small danger" data-remove="${esc(p.id)}" id="remove-${k}">${icon('trash')}${esc(t('piece_remove'))}</button></div></div></li>`;
  };
  const sizeRow = (photoId: string, size: string) => `<div class="size-row" role="group" aria-label="${esc(t('photo_size'))}"><span>${esc(t('photo_size'))}</span>${[SIZE_FREE, ...['S', 'M', 'L', 'XL', 'XXL']].map(z => `<button type="button" class="chip" data-size="${z}" data-photo="${esc(photoId)}" aria-pressed="${z === size}">${esc(sizeLabel(z))}</button>`).join('')}</div>`;
  return {
    title: t('photo_bar'), parent: 'photo/start',
    html: `<h2 class="screen-q">${esc(live.length ? t('pieces', { n: live.length }) : t('pieces_none'))}</h2><p class="hint">${esc(t('pieces_hint'))}</p><p class="hint">${esc(t('piece_arrow_hint'))}</p>
      ${notes.map(m => `<p class="hint info-note">${icon('check')}${esc(m)}</p>`).join('')}
      ${warnings.length ? `<ul class="warn-list">${warnings.map(w => `<li>${icon('alert')}${esc(t('photo_warn', { text: w }))}</li>`).join('')}</ul>` : ''}
      ${photos.map(ph => `<section class="photo-group" aria-label="${esc(ph.name)}">${overlays.get(ph.id) ? `<details class="overlay"><summary>${icon('gallery')}${esc(ph.name)}</summary><img src="${overlays.get(ph.id)}" alt=""></details>` : ''}
        ${sizeRow(ph.id, ph.size)}<ul class="piece-list">${live.map((r, k) => r.piece.photoId === ph.id ? card(r, k) : '').join('')}</ul></section>`).join('')}
      ${removed.length ? `<details class="removed"><summary>${esc(t('piece_removed', { name: whole(removed.length) }))}</summary><ul>${removed.map(r => `<li><span>${esc(names.get(r.piece.id) ?? pieceName(r.piece.name))}</span><button type="button" class="btn small" data-restore="${esc(r.piece.id)}">${icon('undo')}${esc(t('piece_restore'))}</button></li>`).join('')}</ul></details>` : ''}
      ${photoInputs()}<div class="actions stack"><button type="button" class="btn wide" id="photo-take">${icon('camera')}${esc(t('pieces_add'))}</button></div>
      ${nextButton('pieces-ok', live.length > 0, t('pieces_ok'), t('pieces_none'))}`,
    bind(root) {
      bindPhotoInputs(ctx, root);
      const edit = (label: string, fn: (q: Q.QuickState) => Q.QuickState) => { ctx.store.change(label, d => ({ ...d, photo: Q.clearNest(fn(d.photo)) })); ctx.render(); };
      bindSteppers(root, 'copies', id => Q.copies(ctx.store.data.photo.pieces.find(r => r.piece.id === id)!.piece), (id, v) => {
        const p = ctx.store.data.photo.pieces.find(r => r.piece.id === id)!.piece, n = Math.max(1, Math.min(20, v));
        edit('copies', q => Q.isPair(p) ? Q.setQuantity(q, id, Math.ceil(n / 2), Math.max(1, Math.floor(n / 2))) : Q.setQuantity(q, id, n, 0));
      });
      root.querySelectorAll<HTMLInputElement>('[data-pair]').forEach(i => i.addEventListener('change', () => edit('pair', q => Q.setPair(q, i.dataset.pair!, i.checked))));
      root.querySelectorAll<HTMLElement>('[data-turn]').forEach(b => b.addEventListener('click', () => edit('grain', q => Q.turnGrain(q, b.dataset.turn!))));
      root.querySelectorAll<HTMLElement>('[data-remove]').forEach(b => b.addEventListener('click', () => {
        const p = ctx.store.data.photo.pieces.find(r => r.piece.id === b.dataset.remove)!.piece;
        edit('remove', q => Q.remove(q, p.id)); ctx.toast(t('piece_removed', { name: pieceName(p.name) }), true);
      }));
      root.querySelectorAll<HTMLElement>('[data-restore]').forEach(b => b.addEventListener('click', () => edit('restore', q => Q.restore(q, b.dataset.restore!))));
      root.querySelectorAll<HTMLElement>('[data-size]').forEach(b => b.addEventListener('click', () => edit('size', q => Q.setPhotoSize(q, b.dataset.photo!, b.dataset.size!))));
      root.querySelector('#pieces-ok')?.addEventListener('click', () => {
        ctx.store.change('pieces ok', d => {
          const photo = Q.acceptAllPending(d.photo), sizes = Q.orderSizes(photo);
          const photoQty = Object.fromEntries(sizes.map(z => [z, d.photoQty[z] ?? 1]));
          return { ...d, photo, photoQty };
        });
        ctx.go('photo/sizes');
      });
    },
  };
}
/** Quick state keeps a garment count per size; Shop counts can be large, so it keeps 1 (on) or 0 (off) there. */
const syncGarments = (q: Q.QuickState, qty: Record<string, number>): Q.QuickState =>
  Q.orderSizes(q).reduce((s, size) => Q.setGarments(s, size, (qty[size] ?? 0) > 0 ? 1 : 0), q);
function photoSizes(ctx: ShopContext): View | { redirect: string } {
  const d = ctx.store.data, sizes = Q.orderSizes(d.photo);
  if (!Q.accepted(d.photo).length || Q.pending(d.photo).length) return { redirect: 'photo/pieces' };
  const total = totalOf(ordered(d.photoQty, sizes));
  const single = sizes.length === 1;
  return {
    title: t('photo_bar'), parent: 'photo/pieces',
    html: `<h2 class="screen-q">${esc(single ? t('garments_q') : t('sizes_q'))}</h2><div class="steppers">${sizes.map((s, k) => stepper(`pq-${k}`, single ? t('garments_label') : sizeLabel(s), d.photoQty[s] ?? 0, 'pqty', s)).join('')}</div>
      <p class="total" role="status" id="photo-total">${esc(t('total_garments', { n: total }))}</p>${nextButton('psizes-next', total > 0, t('next'), t('sizes_none'))}`,
    bind(root) {
      bindSteppers(root, 'pqty', s => ctx.store.data.photoQty[s] ?? 0, (s, v, typing, undoable) => {
        ctx.store.change('quantity', dd => { const photoQty = { ...dd.photoQty, [s]: v }; return { ...dd, photoQty, photo: Q.clearNest(syncGarments(dd.photo, photoQty)) }; }, undoable);
        if (typing) patchTotal(root, 'photo-total', 'psizes-next', totalOf(ordered(ctx.store.data.photoQty, Q.orderSizes(ctx.store.data.photo)))); else ctx.render();
      });
      root.querySelector('#psizes-next')?.addEventListener('click', () => {
        ctx.store.change('garments', dd => ({ ...dd, photo: syncGarments(dd.photo, dd.photoQty) }));
        const q = ctx.store.data.photo;
        ctx.go(!q.practice && !shopGate(q)?.allowed ? 'photo/tape' : 'photo/width');
      });
    },
  };
}
// ---------- Tape check: Rust's two-axis gate (digitize10) ----------
/** The gate covers the pieces that go into the marker (sizes that are on). The stored result counts only while the
 * pieces, their checks and the tolerance are unchanged. */
const shopGateKey = (q: Q.QuickState) => `${Q.gateKey(q)}|${Q.jobPieces(q).map(p => p.id).join(',')}`;
function shopGate(q: Q.QuickState): QuickGate | null { return q.gate && q.gate.key === shopGateKey(q) ? q.gate.result : null; }
let gateAsked = '';
async function refreshGate(ctx: ShopContext): Promise<void> {
  const q = ctx.store.data.photo, key = shopGateKey(q);
  if (gateAsked === key) return;
  gateAsked = key;
  try {
    const engine = await quickEngine();
    const result = await engine.gate(Q.jobPieces(q), { toleranceMm: q.tolerance });
    if (shopGateKey(ctx.store.data.photo) !== key) return;
    ctx.store.change('check', dd => ({ ...dd, photo: { ...dd.photo, gate: { key, result } } }));
  } catch (error) { if (tape) tape.error = error instanceof Error ? error.message : String(error); }
  finally { gateAsked = ''; }
  if (location.hash === '#/shop/photo/tape') ctx.render();
}
/** What to measure next: per photo one distance along the grain, then one across; a piece corrected by hand needs
 * one of its own. One question per screen. */
interface TapeNeed { photo: string; axis: TapeAxis; piece?: string; k: number }
function nextNeed(q: Q.QuickState, gate: QuickGate): TapeNeed | null {
  for (const id of [...new Set(Q.jobPieces(q).map(p => p.photoId))]) {
    const g = gate.photos.find(p => p.photoId === id);
    if (!g || g.ok) continue;
    return g.length ? { photo: id, axis: 'width', k: 2 } : { photo: id, axis: 'length', k: 1 };
  }
  const piece = gate.pieces.find(p => !p.ok);
  return piece ? { photo: piece.photoId, axis: 'length', piece: piece.pieceId, k: 1 } : null;
}
/** Candidate lines for a need: the photo's pieces, biggest first; the sample's known edges go first. */
function needLines(q: Q.QuickState, need: TapeNeed, sample: boolean): { piece: QuickPiece; line: [Pt, Pt] }[] {
  const pieces = Q.jobPieces(q).filter(p => need.piece ? p.id === need.piece : p.photoId === need.photo).sort((a, b) => area(b.outline) - area(a.outline));
  const all = pieces.flatMap(piece => axisLines(piece.outline, Q.shownGrain(piece), need.axis).map(line => ({ piece, line })));
  const known = need.axis === 'length' ? SAMPLE_EDGE_MM : SAMPLE_HEM_MM;
  return sample ? [...all].sort((x, y) => Math.abs(len(x.line) - known) - Math.abs(len(y.line) - known)) : all;
}
let tape: { key: string; line: number; text: string; unit: 'cm' | 'inch'; error: string; result?: { pass: boolean; digital: number; paper: number } } | null = null;
function tapeScreen(ctx: ShopContext): View | { redirect: string } {
  const d = ctx.store.data, q = d.photo;
  if (!Q.accepted(q).length || Q.pending(q).length) return { redirect: 'photo/pieces' };
  if (!totalOf(ordered(d.photoQty, Q.orderSizes(q)))) return { redirect: 'photo/sizes' };
  if (q.practice) return { redirect: 'photo/width' };
  const gate = shopGate(q);
  if (!gate) {
    void refreshGate(ctx);
    return { title: t('tape_bar'), parent: 'photo/sizes', html: `<h2 class="screen-q">${esc(t('tape_q'))}</h2><p class="lead" role="status">${esc(t('tape_checking'))}</p>${tape?.error ? `<p class="error" role="alert">${icon('alert')}${esc(tape.error)}</p>` : ''}` };
  }
  const need = gate.allowed ? null : nextNeed(q, gate);
  if (!need) return { redirect: 'photo/width' };
  const key = `${need.photo}|${need.axis}|${need.piece ?? ''}`;
  if (!tape || tape.key !== key) tape = { key, line: 0, text: '', unit: tape?.unit ?? 'cm', error: '' };
  const lines = needLines(q, need, d.sample);
  const used = [...new Set(Q.jobPieces(q).map(p => p.photoId))];
  const res = tape.result;
  const cm = (mm: number) => tape!.unit === 'cm' ? `${decimal(mm / 10, 2)} ${t('unit_cm')}` : `${decimal(mm / 25.4, 2)} ${t('unit_inch')}`;
  const pick = lines.length ? lines[tape.line % lines.length]! : null;
  const sampleMm = need.axis === 'length' ? SAMPLE_EDGE_MM : SAMPLE_HEM_MM;
  const steps = [used.length > 1 ? t('tape_photo', { i: used.indexOf(need.photo) + 1, n: used.length }) : '', need.piece ? '' : t('tape_step', { k: need.k })].filter(Boolean).join(' · ');
  return {
    title: t('tape_bar'), parent: 'photo/sizes',
    html: `<h2 class="screen-q">${esc(t('tape_q'))}</h2>${steps ? `<p class="step-count">${esc(steps)}</p>` : ''}
      <p class="lead">${esc(t(need.piece ? 'tape_text' : need.axis === 'length' ? 'tape_text_length' : 'tape_text_width'))}</p>
      ${pick ? `<div class="tape-pic">${pieceSvg(pick.piece, Q.shownGrain(pick.piece), pick.line)}</div>` : ''}
      ${lines.length > 1 ? `<button type="button" class="btn small" id="tape-other">${icon('turn')}${esc(t('tape_other'))}</button>` : ''}
      ${d.sample ? `<p class="hint sample-hint">${esc(t('tape_sample', { v: tape.unit === 'cm' ? `${decimal(sampleMm / 10, 2)} ${t('unit_cm')}` : `${decimal(sampleMm / 25.4, 2)} ${t('unit_inch')}` }))}</p>` : ''}
      <div class="tape-entry"><label class="field" for="tape-value">${esc(t('tape_input'))}<input id="tape-value" type="text" inputmode="decimal" autocomplete="off" maxlength="7" value="${esc(tape.text)}"></label>
        <div class="segmented" role="group" aria-label="${esc(t('unit_cm'))} / ${esc(t('unit_inch'))}">${(['cm', 'inch'] as const).map(u => `<button type="button" data-tape-unit="${u}" aria-pressed="${u === tape!.unit}">${esc(t(`unit_${u}`))}</button>`).join('')}</div></div>
      ${tape.error ? `<p class="error" role="alert">${icon('alert')}${esc(tape.error)}</p>` : ''}
      ${res && !res.pass ? `<p class="error" role="alert">${icon('alert')}${esc(t('tape_bad', { digital: cm(res.digital), paper: cm(res.paper) }))}</p>` : ''}
      <div class="actions sticky"><button type="button" class="btn primary wide" id="tape-check" ${pick ? '' : 'disabled'}>${icon('tape')}${esc(t('tape_check'))}</button></div>`,
    bind(root) {
      const input = root.querySelector<HTMLInputElement>('#tape-value')!;
      input.addEventListener('input', () => { tape!.text = input.value; });
      root.querySelector('#tape-other')?.addEventListener('click', () => { tape!.line++; tape!.result = undefined; ctx.render(); });
      root.querySelectorAll<HTMLElement>('[data-tape-unit]').forEach(b => b.addEventListener('click', () => { tape!.unit = b.dataset.tapeUnit as 'cm' | 'inch'; ctx.render(); }));
      root.querySelector('#tape-check')!.addEventListener('click', () => void (async () => {
        if (!pick) return;
        const value = parsePositive(input.value);
        if (value == null) { tape!.error = t('tape_need'); ctx.render(); return; }
        const measured = tape!.unit === 'cm' ? value * 10 : value * 25.4;
        try {
          const engine = await quickEngine();
          // Rust records the check on the piece (length or width follows the grain), then decides the gate.
          let piece = await engine.edit(pick.piece, { op: 'add-check', a: pick.line[0], b: pick.line[1], measured_mm: measured, at: new Date().toISOString().slice(0, 16) });
          const checks = piece.provenance?.checks ?? [], c = checks[checks.length - 1];
          const pass = !!c && Math.abs(c.errorMm) <= q.tolerance;
          tape!.error = ''; tape!.result = c ? { pass, digital: c.digitalMm, paper: c.measuredMm } : undefined;
          // A failed reading is shown, not kept: the next try starts clean.
          if (c && !pass) piece = await engine.edit(piece, { op: 'delete-check', index: checks.length - 1 });
          ctx.store.change('tape', dd => ({ ...dd, photo: Q.pieceEdited(dd.photo, piece) }));
          const fresh = ctx.store.data.photo, result = await engine.gate(Q.jobPieces(fresh), { toleranceMm: fresh.tolerance });
          ctx.store.change('check', dd => ({ ...dd, photo: { ...dd.photo, gate: { key: shopGateKey(dd.photo), result } } }));
          if (pass) { ctx.toast(t(result.allowed ? 'tape_ok' : 'tape_ok_next')); tape = null; ctx.go(result.allowed ? 'photo/width' : 'photo/tape', true); }
          else ctx.render();
        } catch (error) { tape!.error = error instanceof Error ? error.message : String(error); ctx.render(); }
      })());
    },
  };
}
/** The sample's straight side seam on the front and back (SAMPLE.md, 479.5 mm): the along-the-grain check. */
const SAMPLE_EDGE_MM = 479.5;
/** The sample's straight hem (SAMPLE.md, 550.0 mm): the across-the-grain check. */
const SAMPLE_HEM_MM = 550.0;
const len = ([a, b]: [Pt, Pt]) => Math.hypot(b[0] - a[0], b[1] - a[1]);
export const photoRoutes: Record<string, Route> = { 'photo/start': photoStart, 'photo/reading': readingScreen, 'photo/pieces': piecesScreen, 'photo/sizes': photoSizes, 'photo/tape': tapeScreen };
