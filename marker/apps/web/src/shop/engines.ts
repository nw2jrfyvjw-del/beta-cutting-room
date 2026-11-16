import { engineUrl } from '@beta/marker-wasm/assets';
import type { CutPlan, CutPlanner, Job, MarkerCore, MarkerNester, MarkerResult, NativeStyleCore, PlanRequest } from '@beta/marker-wasm';
import type { QuickEngine } from '../quick/adapter';
import { END_ALLOWANCE_MM } from './store';
import { paperSize } from '../paper';

/** Shop engines load only when a step needs them. Every number comes from Rust:
 * - pattern WASM (~1.0 MB compressed): garment blocks, Indian size chart, pieces for each size;
 * - marker WASM (~1.5 MB): photo reader, tape check, nesting, A4 pages;
 * - cut-room WASM (~3.0 MB): the cut planner, only for orders of more than SMALL_ORDER garments.
 * After the first download the service worker keeps them, so a later visit works without internet. */
// C14-36: measured at build time (download-size.ts).
export { DOWNLOAD_MB } from '../download-size';
const WASM_FILES = {
  pattern: ['beta_pattern_wasm.js', 'beta_pattern_wasm_bg.wasm'],
  marker: ['beta_marker_wasm.js', 'beta_marker_wasm_bg.wasm'],
  cutroom: ['beta_marker_cutroom_wasm.js', 'beta_marker_cutroom_wasm_bg.wasm'],
} as const;
export type EngineName = keyof typeof WASM_FILES;

let api: Promise<typeof import('@beta/marker-wasm')> | undefined;
const wasmApi = () => (api ??= import('@beta/marker-wasm'));

const warmed = new Set<string>();
/** Start downloading an engine the next step will need (into the browser cache), without running it. */
export function prefetch(...names: EngineName[]): void {
  const connection = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection;
  if (connection?.saveData) return;
  for (const name of names) for (const file of WASM_FILES[name]) {
    if (warmed.has(file)) continue;
    warmed.add(file);
    // C11-31: a module script is warmed as a module, a .wasm file as a low-priority prefetch. A "preload" for a later
    // step made the browser warn that it was not used within a few seconds.
    const link = document.createElement('link');
    if (file.endsWith('.js')) { link.rel = 'modulepreload'; link.crossOrigin = ''; }
    else link.rel = 'prefetch';
    link.href = engineUrl(`wasm/${file}`,document.baseURI).href;
    (link as HTMLLinkElement & { fetchPriority?: string }).fetchPriority = 'low';
    document.head.append(link);
  }
}

let style: Promise<NativeStyleCore> | undefined;
export function styleCore(): Promise<NativeStyleCore> {
  style ??= wasmApi().then(m => m.loadStyleCore());
  style.catch(() => { style = undefined; });
  return style;
}
let core: Promise<MarkerCore> | undefined;
export function markerCore(): Promise<MarkerCore> {
  core ??= wasmApi().then(m => m.loadMarkerCore());
  core.catch(() => { core = undefined; });
  return core;
}
let quick: Promise<QuickEngine> | undefined;
/** The photo reader. Scans run in a Web Worker when the phone allows it. `?quick-mock=1` uses the practice engine (tests). */
export function quickEngine(): Promise<QuickEngine> {
  quick ??= import('../quick/adapter').then(async adapter => {
    const loaded = await adapter.loadQuickEngine({ mock: adapter.mockRequested(location.search) });
    if (!loaded.ok) throw new Error(loaded.error);
    if (loaded.engine.kind !== 'wasm') return loaded.engine;
    const moduleUrl = engineUrl('wasm/beta_marker_wasm.js', document.baseURI).href;
    return adapter.scanInWorker(loaded.engine, () => new Worker(new URL('../quick/scan-worker.ts', import.meta.url), { type: 'module' }), moduleUrl);
  });
  quick.catch(() => { quick = undefined; });
  return quick;
}

export interface Search {
  /** Resolves with the best checked marker or plan. */
  done: Promise<SearchResult>;
  /** Stop now and keep the best result found so far. */
  stop(): void;
}
export type SearchResult = { kind: 'marker'; job: Job; result: MarkerResult; stopped: boolean; buyMm?: number } | { kind: 'plan'; job: Job; plan: CutPlan; stopped: boolean; buyMm?: number };
/** `bestMm` is the best complete result so far; `tried` counts the plans the cut planner has checked. */
export interface SearchProgress { seconds: number; bestMm: number | null; loading: boolean; tried?: number }

/** One marker with every garment (small orders). The browser nester validates each result in Rust. */
export function nestMarker(job: Job, seconds: number, onProgress: (p: SearchProgress) => void): Search {
  let nester: MarkerNester | undefined, stopped = false;
  const started = performance.now();
  const done = (async (): Promise<SearchResult> => {
    onProgress({ seconds: 0, bestMm: null, loading: true });
    const m = await wasmApi();
    nester = m.createMarkerNester();
    await nester.ready;
    if (stopped) throw new Error('stopped');
    onProgress({ seconds: (performance.now() - started) / 1000, bestMm: null, loading: false });
    const result = await nester.nest(job, { time_limit_s: seconds, round_time_s: 2, seed: 42 }, p => onProgress({ seconds: p.seconds, bestMm: p.result.length, loading: false }));
    return { kind: 'marker', job, result, stopped, buyMm: (await markerCore()).buying_length_mm((await markerCore()).pass_length_mm(job, result.length, END_ALLOWANCE_MM)) };
  })();
  void done.finally(() => nester?.dispose()).catch(() => {});
  return { done, stop() { stopped = true; nester?.stop(); } };
}

let planner: CutPlanner | undefined;
/** Several lays (bigger orders): the Rust cut planner tries ratios, nests each marker and picks the least cloth. */
export function planOrder(request: PlanRequest, onProgress: (p: SearchProgress) => void): Search {
  let stopped = false;
  const started = performance.now();
  const done = (async (): Promise<SearchResult> => {
    onProgress({ seconds: 0, bestMm: null, loading: true });
    const m = await wasmApi();
    if (!planner) planner = m.createCutPlanner();
    const current = planner;
    try { await current.ready; } catch (error) { planner = undefined; throw error; }
    onProgress({ seconds: (performance.now() - started) / 1000, bestMm: null, loading: false });
    try {
      // A part plan (not every garment yet) uses less cloth than a full one: only full plans count as "best" (C11-43).
      let tried = 0, best: number | null = null;
      const plan = await current.plan(request, p => {
        tried++;
        if (p.complete && Object.keys(p.shortfall ?? {}).length === 0 && (best == null || p.total_fabric_m * 1000 < best)) best = p.total_fabric_m * 1000;
        onProgress({ seconds: (performance.now() - started) / 1000, bestMm: best, loading: false, tried });
      });
      return { kind: 'plan', job: request.order.job, plan, stopped, buyMm: (await markerCore()).buying_length_mm(plan.total_fabric_m * 1000) };
    } finally { if (stopped) planner = undefined; }
  })();
  return { done, stop() { stopped = true; planner?.stop(); } };
}

/** Full-size marker on A4 pages, with an assembly map, crosses and a 100 mm scale check (Rust). The words on the pages
 * use the tailor's unit (int13, C13-25): "3/8 inch" for an inch user, "1.0 cm" otherwise. */
export async function a4Pages(job: Job, result: MarkerResult, units: 'cm' | 'inch' = 'cm'): Promise<Uint8Array> {
  const engine = await quickEngine();
  // C14-65: A4 or US Letter pages, from View › Paper (the factory app) or the browser's language.
  return engine.tiledPdf(job, result, { paper: paperSize() === 'letter' ? 'Letter' : 'A4', overlap_mm: 10, units });
}
/** One page: where each piece goes, with distances in the tailor's unit (cm or inch), for marking with chalk (Rust). */
export async function chalkPage(job: Job, result: MarkerResult, units: 'cm' | 'inch' = 'cm'): Promise<Uint8Array> {
  const engine = await quickEngine();
  return engine.chalkPdf(job, result, units);
}
/** Placed outlines for the picture of the marker (Rust). */
export async function outlines(job: Job, result: MarkerResult): Promise<[number, number][][]> {
  return (await markerCore()).drawing(job, result.placements).outlines as [number, number][][];
}
