import { engineUrl } from './assets';
import type { Job, MarkerResult } from './types';
import type { BrowserNestOptions, BrowserPortfolio, NestProgress, NestWorkerRequest, NestWorkerResponse } from './nest-types';
export type { BrowserNestOptions, BrowserPortfolio, NestProgress } from './nest-types';

export interface MarkerNester {
  /** Wait until JS and WASM are loaded; nesting then needs no network. */
  ready: Promise<void>;
  /** A timeout or worker failure closes this instance. Create another to retry. */
  readonly closed: boolean;
  nest(job: Job, options?: BrowserNestOptions, onProgress?: (progress: NestProgress) => void): Promise<MarkerResult>;
  /** Stop after the current round, with a five-second host watchdog, and resolve with the last valid marker.
   * Before the first round, cancellation rejects because no marker exists yet. */
  stop(): void;
  /** Release worker and WASM memory. Rejects any pending search. */
  dispose(): void;
}
export interface MarkerNesterConfig {
  /** Maximum preloaded workers. Defaults to the conservative device cap. */
  cores?: number;
  moduleUrl?: string | URL;
  /** Useful for bundlers with a custom worker entry, and for host tests. */
  workerFactory?: () => Worker;
}

function createSingleNester(config: MarkerNesterConfig = {}): MarkerNester {
  const base = typeof document === 'undefined' ? globalThis.location?.href : document.baseURI;
  const url = engineUrl(String(config.moduleUrl ?? 'wasm/beta_marker_wasm.js'), base).href;
  const worker = config.workerFactory?.() ?? new Worker(new URL('./nest.worker.ts', import.meta.url), { type: 'module' });
  let resolveReady!: () => void;
  let rejectReady!: (reason: Error) => void;
  const ready = new Promise<void>((resolve, reject) => { resolveReady = resolve; rejectReady = reject; });
  // The public promise still rejects; this prevents a delayed caller from creating
  // an unhandled rejection when initialization fails before it starts a search.
  void ready.catch(() => {});
  let sequence = 0;
  let disposed = false;
  let failed: Error | undefined;
  let pending: { id: number; resolve: (r: MarkerResult) => void; reject: (e: Error) => void;
    progress?: (p: NestProgress) => void; latest?: NestProgress; started: number;
    timer?: ReturnType<typeof setTimeout>; cancelled: boolean } | undefined;
  const post = (message: NestWorkerRequest) => worker.postMessage(message);
  const initializationTimer = setTimeout(() => fail(new Error('Nesting worker initialization timed out.')), 30000);
  const fail = (error: Error) => {
    clearTimeout(initializationTimer);
    failed = error;
    disposed = true;
    worker.terminate();
    rejectReady(error);
    clearTimeout(pending?.timer);
    pending?.reject(error);
    pending = undefined;
  };
  const retain = (message: string): boolean => {
    const current = pending;
    if (!current?.latest) return false;
    clearTimeout(current.timer);
    pending = undefined;
    disposed = true;
    worker.terminate();
    const progress = current.latest;
    progress.seconds = Math.max(progress.seconds, (performance.now() - current.started) / 1000);
    progress.result.runtime_s = progress.seconds;
    progress.result.warnings = [...(progress.result.warnings ?? []), message];
    progress.done = true;
    progress.cancelled = current.cancelled;
    progress.improved = false;
    try { current.progress?.(structuredClone(progress)); current.resolve(progress.result); }
    catch (error) { current.reject(error instanceof Error ? error : new Error(String(error))); }
    return true;
  };
  const arm = (milliseconds: number, message: string) => {
    const current = pending;
    if (!current) return;
    clearTimeout(current.timer);
    current.timer = setTimeout(() => {
      if (pending !== current) return;
      if (!retain(message)) fail(new Error('Search stopped before a complete valid marker was available.'));
    }, milliseconds);
  };
  worker.onmessage = ({ data }: MessageEvent<NestWorkerResponse>) => {
    if (disposed) return;
    if (data.type === 'ready') { clearTimeout(initializationTimer); resolveReady(); return; }
    if (data.type === 'error' && data.id === undefined) { fail(new Error(data.message)); return; }
    if (!pending || data.id !== pending.id) return;
    if (data.type === 'progress') {
      const current = pending;
      try {
        // Keep a private copy: a drawing callback may mutate its own payload.
        current.latest = structuredClone(data.progress);
        current.progress?.(data.progress);
        if (!disposed && !current.latest.done && !current.latest.checkpoint) post({ type: 'continue', id: data.id, round: current.latest.round });
      }
      catch (error) {
        clearTimeout(current.timer);
        current.reject(error instanceof Error ? error : new Error(String(error)));
        pending = undefined;
        disposed = true;
        worker.terminate();
      }
    } else if (data.type === 'done') {
      clearTimeout(pending.timer);
      pending.resolve(data.result); pending = undefined;
    } else if (data.type === 'error') {
      // A cooperative Stop before construction is a job cancellation, not a dead worker.
      // Keep its loaded WASM available for the next offline job.
      if (pending.cancelled && !pending.latest && data.message === 'Error: Search cancelled before a complete marker was available.') {
        clearTimeout(pending.timer);
        pending.reject(new Error(data.message));
        pending = undefined;
        return;
      }
      if (!retain(`Browser search failed; last independently checked marker retained. ${data.message}`)) fail(new Error(data.message));
    }
  };
  worker.onerror = event => {
    if (disposed) return;
    if (!retain('Nesting worker failed; last independently checked marker retained.')) fail(new Error(event.message || 'Nesting worker failed.'));
  };
  worker.onmessageerror = () => {
    if (disposed) return;
    if (!retain('Worker response failed; last independently checked marker retained.')) fail(new Error('Could not read nesting worker response.'));
  };
  post({ type: 'init', moduleUrl: url });
  return {
    ready,
    get closed() { return disposed || !!failed; },
    nest(job, options = {}, onProgress) {
      if (disposed || failed) return Promise.reject(failed ?? new Error('Nesting worker is disposed.'));
      if (pending) return Promise.reject(new Error('A search is already running.'));
      if (options.seed != null && (!Number.isSafeInteger(options.seed) || options.seed < 0)) {
        return Promise.reject(new Error('seed must be a non-negative JavaScript safe integer.'));
      }
      const limit = options.time_limit_s ?? 30;
      if (!Number.isFinite(limit) || limit < 0.001 || limit > 3600) return Promise.reject(new Error('time_limit_s must be between 0.001 and 3600.'));
      const id = ++sequence;
      return new Promise<MarkerResult>((resolve, reject) => {
        pending = { id, resolve, reject, progress: onProgress, started: performance.now(), cancelled: false };
        void ready.then(() => {
          if (pending?.id !== id) return;
          pending.started = performance.now();
          if (!pending.cancelled) arm((limit + 5) * 1000, 'Browser time limit reached; last independently checked marker retained.');
        }, () => {});
        try { post({ type: 'nest', id, job, options }); }
        catch (error) { pending = undefined; reject(error); }
      });
    },
    stop() {
      if (!pending) return;
      pending.cancelled = true;
      post({ type: 'cancel', id: pending.id });
      arm(5000, 'Browser search stopped; last independently checked marker retained.');
    },
    dispose() {
      if (disposed) return;
      fail(new Error('Nesting worker is disposed.'));
    },
  };
}

/** Conservative per-device cap; each worker owns a separate WASM heap. */
export function browserCoreLimit(device: { hardwareConcurrency?: number; deviceMemory?: number; userAgent?: string } = globalThis.navigator ?? {}): number {
  const threads = Number.isFinite(device.hardwareConcurrency) ? Math.floor(device.hardwareConcurrency!) : 2;
  const mobile = /Android|iPhone|iPad|Mobile/i.test(device.userAgent ?? '');
  const memory = device.deviceMemory;
  const memoryCap = memory !== undefined && memory <= 2 ? 1 : memory !== undefined && memory <= 4 ? 2 : 8;
  return Math.max(1, Math.min(threads - 1, mobile ? 2 : 8, memoryCap));
}

/** Pool schedule; see PORTFOLIO.md. The round 1.0 browser study found no gain from
 * pruning (7 workers: +0.67 pp over one worker with or without it), so every worker runs to the end. */
export const BROWSER_PORTFOLIO: BrowserPortfolio = { prune_at: [], prune_keep: 0.5 };
function checkPortfolio(plan: BrowserPortfolio): void {
  const points = plan.prune_at ?? [];
  if (!points.every((f, i) => Number.isFinite(f) && f > 0 && f < 1 && (i === 0 || f > points[i - 1]!))) throw new Error('prune_at must increase strictly between 0 and 1.');
  const keep = plan.prune_keep ?? 0.5;
  if (!Number.isFinite(keep) || keep < 0 || keep > 1) throw new Error('prune_keep must be between 0 and 1.');
}

/** Independent workers need no shared memory or cross-origin isolation. */
export function createMarkerNester(config: MarkerNesterConfig = {}): MarkerNester {
  if (config.cores !== undefined && (!Number.isInteger(config.cores) || config.cores < 1 || config.cores > 8)) throw new Error('cores must be an integer between 1 and 8.');
  const members: MarkerNester[] = [];
  try {
    for (let i = 0; i < Math.min(config.cores ?? browserCoreLimit(), browserCoreLimit()); i++) members.push(createSingleNester(config));
  } catch (error) { members.forEach(member => member.dispose()); throw error; }
  const ready = Promise.all(members.map(member => member.ready)).then(() => {});
  void ready.catch(() => members.forEach(member => member.dispose()));
  let busy = false;
  let disposed = false;
  let stopped = false;
  return {
    ready,
    get closed() { return disposed || members.some(member => member.closed); },
    async nest(job, options = {}, onProgress) {
      if (disposed) throw new Error('Nesting worker is disposed.');
      if (members.some(member => member.closed)) { await ready; throw new Error('Nesting worker is disposed.'); }
      if (busy) throw new Error('A search is already running.');
      const { cores, preset = 'quick', portfolio = BROWSER_PORTFOLIO, ...raw } = options;
      checkPortfolio(portfolio);
      if (cores !== undefined && (!Number.isInteger(cores) || cores < 1 || cores > 8)) throw new Error('cores must be an integer between 1 and 8.');
      if (!['quick', 'production', 'overnight'].includes(preset)) throw new Error('Unknown search preset.');
      const limit = raw.time_limit_s ?? { quick: 30, production: 120, overnight: 900 }[preset];
      if (!Number.isFinite(limit) || limit < 0.001 || limit > 3600) throw new Error('time_limit_s must be between 0.001 and 3600.');
      if (raw.seed != null && (!Number.isSafeInteger(raw.seed) || raw.seed < 0)) throw new Error('seed must be a non-negative JavaScript safe integer.');
      const count = Math.min(cores ?? members.length, members.length);
      const search = { preset, time_limit_s: limit, cores: count };
      busy = true;
      stopped = false;
      let timers: ReturnType<typeof setTimeout>[] = [];
      let best: MarkerResult | undefined;
      let latest: NestProgress | undefined;
      let callbackError: unknown;
      const memory = new Map<number, number>();
      const started = performance.now();
      const decorate = (r: MarkerResult): MarkerResult => ({ ...structuredClone(r), search, runtime_s: (performance.now() - started) / 1000 });
      const emit = (p: NestProgress) => {
        if (callbackError) return;
        try { onProgress?.(structuredClone(p)); }
        catch (error) { callbackError = error instanceof Error ? error : new Error(String(error)); members.forEach(member => member.dispose()); }
      };
      try {
        const seed = raw.seed ?? Math.floor(Math.random() * 0x100000000);
        // Pruning stops the weakest helper searches; worker 0 (the base seed) always runs to the end.
        const bests = new Map<number, number>();
        const pruned = new Set<number>();
        const prune = () => {
          if (stopped) return;
          const helpers = [...Array(count).keys()].slice(1).filter(i => !pruned.has(i))
            .sort((a, b) => (bests.get(a) ?? Infinity) - (bests.get(b) ?? Infinity));
          const keep = Math.ceil(helpers.length * (portfolio.prune_keep ?? 0.5));
          for (const i of helpers.slice(keep)) { pruned.add(i); members[i]!.stop(); }
        };
        timers = (portfolio.prune_at ?? []).map(f => setTimeout(prune, f * limit * 1000));
        const outcomes = await Promise.allSettled(members.slice(0, count).map((member, index) => member.nest(job, {
          ...raw, time_limit_s: limit,
          seed: Number((BigInt(seed) + BigInt(index) * 2654435761n) % 9007199254740992n),
        }, progress => {
          memory.set(index, progress.memory_bytes ?? 0);
          bests.set(index, Math.min(bests.get(index) ?? Infinity, progress.result.length));
          const improved = !best || progress.result.length < best.length;
          if (improved) best = structuredClone(progress.result);
          latest = { ...progress, result: decorate(best!), improved, done: false, cancelled: stopped,
            seconds: (performance.now() - started) / 1000, memory_bytes: [...memory.values()].reduce((sum, bytes) => sum + bytes, 0) };
          emit(latest);
        })));
        outcomes.forEach((outcome, index) => {
          if (outcome.status !== 'fulfilled' || (best && outcome.value.length > best.length)) return;
          best = structuredClone(outcome.value);
          // A pruned helper was stopped by the pool, not by the user.
          if (pruned.has(index) && !stopped) best.warnings = (best.warnings ?? []).filter(w => !w.startsWith('Browser search stopped'));
        });
        if (callbackError) throw callbackError;
        if (disposed) throw new Error('Nesting worker is disposed.');
        if (!best) throw (outcomes.find(outcome => outcome.status === 'rejected') as PromiseRejectedResult)?.reason ?? new Error('No complete valid marker was available.');
        const result = decorate(best);
        const failures = outcomes.filter(outcome => outcome.status === 'rejected').length;
        if (failures) result.warnings = [...(result.warnings ?? []), `${failures} portfolio workers did not return a marker; best checked marker retained.`];
        if (latest) emit({ ...latest, result, done: true, cancelled: stopped, improved: false, seconds: result.runtime_s! });
        if (callbackError) throw callbackError;
        return result;
      } finally {
        timers.forEach(clearTimeout);
        busy = false;
      }
    },
    stop() { stopped = true; members.forEach(member => member.stop()); },
    dispose() { disposed = true; members.forEach(member => member.dispose()); },
  };
}

/** One-shot convenience API. Reuse createMarkerNester for repeated searches.
 * AbortSignal requests cooperative stop, retaining an available valid marker. */
export async function nest(
  job: Job,
  options: BrowserNestOptions = {},
  onProgress?: (progress: NestProgress) => void,
  config: MarkerNesterConfig & { signal?: AbortSignal } = {},
): Promise<MarkerResult> {
  if (config.signal?.aborted) throw new Error('Search cancelled before starting.');
  const nester = createMarkerNester(config);
  const stop = () => nester.stop();
  config.signal?.addEventListener('abort', stop, { once: true });
  try {
    return await nester.nest(job, options, onProgress);
  } finally {
    config.signal?.removeEventListener('abort', stop);
    nester.dispose();
  }
}
