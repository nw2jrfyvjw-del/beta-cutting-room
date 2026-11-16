import { beforeEach, afterEach, describe, expect, it, vi } from 'vitest';
import { browserCoreLimit, createMarkerNester } from '../src/nest';
import { installNestWorker, type NestWorkerPort, type NestRuntime } from '../src/nest-worker';
import type { NestWorkerRequest, NestWorkerResponse, NestProgress } from '../src/nest-types';
import type { Job, MarkerResult } from '../src/types';
import fixture from './fixtures/contract.json';

const job = fixture.job as unknown as Job;
const result = fixture.result as unknown as MarkerResult;
const tick = () => new Promise<void>(r => setTimeout(r, 0));
beforeEach(() => vi.stubGlobal('navigator', { hardwareConcurrency: 2 }));
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });
async function until(test: () => boolean) {
  for (let i = 0; i < 100; i++) { if (test()) return; await tick(); }
  throw new Error('Worker test timed out');
}
function runtime(doneAfter = 2) {
  const freed = vi.fn();
  let calls = 0;
  const raw: NestRuntime = {
    memory: { buffer: { byteLength: 65536 } },
    NestSession: class {
      cancelled = false;
      step() {
        calls++;
        return JSON.stringify({ round: calls, seconds: calls, round_seconds: 1, improved: true,
          done: this.cancelled || calls >= doneAfter, cancelled: this.cancelled, result });
      }
      cancel() { this.cancelled = true; }
      free() { freed(); }
    },
  };
  return { raw, freed, calls: () => calls };
}
function harness(raw: NestRuntime) {
  const messages: NestWorkerResponse[] = [];
  const port: NestWorkerPort = { onmessage: null, postMessage: m => {
    messages.push(m);
    if (m.type === 'progress' && !m.progress.done) setTimeout(() =>
      send({ type: 'continue', id: m.id, round: m.progress.round }), 0);
  } };
  installNestWorker(port, async () => raw);
  const send = (data: NestWorkerRequest) => port.onmessage!({ data } as MessageEvent<NestWorkerRequest>);
  send({ type: 'init', moduleUrl: 'http://localhost/wasm.js' });
  return { send, messages };
}
describe('nesting worker', () => {
  it('posts within-round layouts before the step returns', async () => {
    const rt = runtime(1);
    const Session = rt.raw.NestSession;
    rt.raw.NestSession = class extends Session {
      step_with_progress(callback: (json: string) => void) {
        callback(JSON.stringify({ result, round: 0, seconds: 0.1, improved: true, done: false }));
        return this.step();
      }
    };
    const h = harness(rt.raw);
    h.send({ type: 'nest', id: 1, job, options: {} });
    await until(() => h.messages.some(m => m.type === 'done'));
    const events = h.messages.filter(m => m.type === 'progress');
    expect(events).toHaveLength(2);
    expect(events[0]!.progress.checkpoint).toBe(true);
    expect(events[0]!.progress.result.placements).toEqual(result.placements);
    expect(events[1]!.progress.done).toBe(true);
  });
  it('loads once, yields, reports marker payloads and frees the session', async () => {
    const rt = runtime();
    const h = harness(rt.raw);
    h.send({ type: 'nest', id: 1, job, options: {} });
    await until(() => h.messages.some(m => m.type === 'done'));
    const progress = h.messages.filter(m => m.type === 'progress');
    expect(progress).toHaveLength(2);
    expect(progress[0]?.type === 'progress' && progress[0].progress.memory_bytes).toBe(65536);
    expect(rt.freed).toHaveBeenCalledOnce();
  });
  it('handles stop at a round boundary and ignores stale stop IDs', async () => {
    const rt = runtime(100);
    const h = harness(rt.raw);
    h.send({ type: 'nest', id: 2, job, options: {} });
    h.send({ type: 'cancel', id: 1 });
    await until(() => rt.calls() >= 1);
    h.send({ type: 'cancel', id: 2 });
    await until(() => h.messages.some(m => m.type === 'done'));
    const events = h.messages.filter(m => m.type === 'progress');
    expect(events.at(-1)?.progress.cancelled).toBe(true);
    expect(rt.calls()).toBeLessThan(100);
    expect(rt.freed).toHaveBeenCalledOnce();
  });
  it('rejects concurrent jobs and stop before the first marker', async () => {
    const rt = runtime();
    const h = harness(rt.raw);
    h.send({ type: 'nest', id: 1, job, options: {} });
    h.send({ type: 'nest', id: 2, job, options: {} });
    h.send({ type: 'cancel', id: 1 });
    await until(() => h.messages.filter(m => m.type === 'error').length === 2);
    expect(rt.calls()).toBe(0);
    expect(h.messages.some(m => m.type === 'done')).toBe(false);
  });
  it('reports Rust errors and releases memory', async () => {
    const rt = runtime();
    rt.raw.NestSession.prototype.step = () => { throw new Error('invalid job'); };
    const h = harness(rt.raw);
    h.send({ type: 'nest', id: 1, job, options: {} });
    await until(() => h.messages.some(m => m.type === 'error'));
    expect(rt.freed).toHaveBeenCalledOnce();
  });
});

class FakeWorker {
  onmessage: ((event: MessageEvent<NestWorkerResponse>) => void) | null = null;
  onerror: ((event: ErrorEvent) => void) | null = null;
  onmessageerror: (() => void) | null = null;
  messages: NestWorkerRequest[] = [];
  terminate = vi.fn();
  postMessage(m: NestWorkerRequest) { this.messages.push(m); }
  emit(data: NestWorkerResponse) { this.onmessage?.({ data } as MessageEvent<NestWorkerResponse>); }
}
function client() {
  const worker = new FakeWorker();
  const nester = createMarkerNester({ moduleUrl: 'http://localhost/wasm.js', workerFactory: () => worker as unknown as Worker });
  return { worker, nester };
}
describe('typed worker helper', () => {
  const checkpoint = (): NestProgress => ({ round: 0, seconds: 0.1, round_seconds: 0.1,
    done: false, cancelled: false, improved: true, memory_bytes: 65536, result: structuredClone(result) });
  it('does not acknowledge within-round checkpoints or let callbacks corrupt recovery', async () => {
    vi.useFakeTimers();
    const { worker, nester } = client();
    worker.emit({ type: 'ready' }); await nester.ready;
    const pending = nester.nest(job, { time_limit_s: 1 }, p => { p.result.placements.length = 0; });
    worker.emit({ type: 'progress', id: 1, progress: { ...checkpoint(), checkpoint: true } });
    expect(worker.messages.filter(m => m.type === 'continue')).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(6000);
    expect((await pending).placements).toEqual(result.placements);
  });
  it('terminates a stalled worker and returns an untouched private checkpoint at the budget', async () => {
    vi.useFakeTimers();
    const { worker, nester } = client();
    worker.emit({ type: 'ready' }); await nester.ready;
    const pending = nester.nest(job, { time_limit_s: 1 }, progress => {
      progress.result.placements[0]!.translate[0] = 999;
    });
    worker.emit({ type: 'progress', id: 1, progress: checkpoint() });
    await vi.advanceTimersByTimeAsync(6000);
    const saved = await pending;
    expect(saved.placements).toEqual(result.placements);
    expect(saved.warnings?.at(-1)).toContain('time limit');
    expect(nester.closed).toBe(true);
    expect(worker.terminate).toHaveBeenCalledOnce();
  });
  it('bounds Stop latency even if the running round never yields', async () => {
    vi.useFakeTimers();
    const { worker, nester } = client();
    worker.emit({ type: 'ready' }); await nester.ready;
    const progress = vi.fn();
    const pending = nester.nest(job, { time_limit_s: 60 }, progress);
    worker.emit({ type: 'progress', id: 1, progress: checkpoint() });
    nester.stop();
    await vi.advanceTimersByTimeAsync(5000);
    expect((await pending).placements).toEqual(result.placements);
    expect(progress.mock.calls.at(-1)?.[0].cancelled).toBe(true);
  });
  it('rejects a watchdog expiry when no complete checkpoint exists', async () => {
    vi.useFakeTimers();
    const { worker, nester } = client();
    worker.emit({ type: 'ready' }); await nester.ready;
    const observed = nester.nest(job, { time_limit_s: 1 }).catch(error => error as Error);
    await vi.advanceTimersByTimeAsync(6000);
    expect(await observed).toBeInstanceOf(Error);
    expect(nester.closed).toBe(true);
  });
  it('retains the checked checkpoint if the worker fails during improvement', async () => {
    const { worker, nester } = client();
    worker.emit({ type: 'ready' }); await nester.ready;
    const pending = nester.nest(job);
    worker.emit({ type: 'progress', id: 1, progress: checkpoint() });
    worker.emit({ type: 'error', id: 1, message: 'optimizer trapped' });
    const saved = await pending;
    expect(saved.placements).toEqual(result.placements);
    expect(saved.warnings?.at(-1)).toContain('optimizer trapped');
    expect(nester.closed).toBe(true);
    expect(worker.terminate).toHaveBeenCalledOnce();
  });
  it("routes progress, ignores stale responses, stops and returns the worker's incumbent", async () => {
    const { worker, nester } = client();
    worker.emit({ type: 'ready' });
    await nester.ready;
    const progress = vi.fn();
    const promise = nester.nest(job, {}, progress);
    const p = { result } as NestProgress;
    worker.emit({ type: 'progress', id: 99, progress: p });
    worker.emit({ type: 'progress', id: 1, progress: p });
    expect(progress).toHaveBeenCalledOnce();
    nester.stop();
    expect(worker.messages.at(-1)).toEqual({ type: 'cancel', id: 1 });
    worker.emit({ type: 'done', id: 1, result });
    expect(await promise).toMatchObject({ ...result, runtime_s: expect.any(Number), search: { preset: 'quick', time_limit_s: 30, cores: 1 } });
    nester.dispose();
    expect(worker.terminate).toHaveBeenCalledOnce();
  });
  it('rejects overlapping work, unsafe seeds and disposal during work', async () => {
    const { nester } = client();
    await expect(nester.nest(job, { seed: 2 ** 53 })).rejects.toThrow('safe integer');
    const pending = nester.nest(job);
    await expect(nester.nest(job)).rejects.toThrow('already running');
    nester.dispose();
    await expect(pending).rejects.toThrow('disposed');
    await expect(nester.nest(job)).rejects.toThrow('disposed');
  });
  it('propagates initialization failure and rejects later jobs', async () => {
    const { worker, nester } = client();
    worker.emit({ type: 'error', message: 'WASM unavailable' });
    await expect(nester.ready).rejects.toThrow('WASM unavailable');
    await expect(nester.nest(job)).rejects.toThrow('WASM unavailable');
    nester.dispose();
  });
  it('terminates and rejects if a progress callback throws', async () => {
    const { worker, nester } = client();
    const pending = nester.nest(job, {}, () => { throw new Error('callback failed'); });
    worker.emit({ type: 'progress', id: 1, progress: { result } as NestProgress });
    await expect(pending).rejects.toThrow('callback failed');
    expect(worker.terminate).toHaveBeenCalledOnce();
  });
});


describe('worker portfolio', () => {
  afterEach(() => vi.unstubAllGlobals());
  it('reuses a worker cancelled before its first marker for the next offline job', async () => {
    const { nester, worker } = client();
    worker.emit({ type: 'ready' });
    await nester.ready;
    const cancelled = nester.nest(job).catch(error => error as Error);
    nester.stop();
    worker.emit({ type: 'error', id: 1, message: 'Error: Search cancelled before a complete marker was available.' });
    expect(await cancelled).toBeInstanceOf(Error);
    expect(nester.closed).toBe(false);
    const next = nester.nest(job);
    worker.emit({ type: 'done', id: 2, result });
    expect((await next).placements).toEqual(result.placements);
    expect(worker.messages.filter(m => m.type === 'init')).toHaveLength(1);
    nester.dispose();
  });
  it('loads the entire pool before ready and reuses workers between jobs', async () => {
    vi.stubGlobal('navigator', { hardwareConcurrency: 4 });
    const workers: FakeWorker[] = [];
    const nester = createMarkerNester({ cores: 2, moduleUrl: 'http://localhost/wasm.js', workerFactory: () => {
      const worker = new FakeWorker(); workers.push(worker); return worker as unknown as Worker;
    } });
    let ready = false;
    void nester.ready.then(() => { ready = true; });
    workers[0]!.emit({ type: 'ready' });
    await tick();
    expect(ready).toBe(false);
    workers[1]!.emit({ type: 'ready' });
    await nester.ready;
    for (let id = 1; id <= 2; id++) {
      const pending = nester.nest(job, { cores: 1 });
      workers[0]!.emit({ type: 'done', id, result });
      expect((await pending).search?.cores).toBe(1);
    }
    expect(workers).toHaveLength(2);
    expect(workers[1]!.messages.filter(m => m.type === 'nest')).toHaveLength(0);
    nester.dispose();
    expect(workers.every(w => w.terminate.mock.calls.length === 1)).toBe(true);
  });
  it('bounds initialization and rejects when no worker produces a layout', async () => {
    vi.useFakeTimers();
    const { nester, worker } = client();
    const pending = nester.nest(job).catch(error => error as Error);
    await vi.advanceTimersByTimeAsync(30000);
    expect(await pending).toBeInstanceOf(Error);
    expect(worker.terminate).toHaveBeenCalledOnce();
    expect(nester.closed).toBe(true);
  });
  it('rejects invalid pool settings before dispatch', async () => {
    const { nester, worker } = client();
    for (const cores of [0, -1, 1.5, 9, NaN]) await expect(nester.nest(job, { cores })).rejects.toThrow('cores');
    expect(worker.messages.filter(m => m.type === 'nest')).toHaveLength(0);
    nester.dispose();
  });
  it('caps CPU, phone and low-memory devices conservatively', () => {
    expect(browserCoreLimit({ hardwareConcurrency: 16 })).toBe(8);
    expect(browserCoreLimit({ hardwareConcurrency: 1 })).toBe(1);
    expect(browserCoreLimit({ hardwareConcurrency: 8, userAgent: 'Android' })).toBe(2);
    expect(browserCoreLimit({ hardwareConcurrency: 16, deviceMemory: 4 })).toBe(2);
    expect(browserCoreLimit({ hardwareConcurrency: 16, deviceMemory: 2 })).toBe(1);
  });
  it('uses independent seeds, strips host options and keeps global best on Stop', async () => {
    vi.stubGlobal('navigator', { hardwareConcurrency: 8 });
    const workers: FakeWorker[] = [];
    const nester = createMarkerNester({ cores: 3, moduleUrl: 'http://localhost/wasm.js', workerFactory: () => {
      const worker = new FakeWorker(); workers.push(worker); return worker as unknown as Worker;
    } });
    workers[0]!.emit({ type: 'ready' });
    const seen: NestProgress[] = [];
    const pending = nester.nest(job, { cores: 3, preset: 'production', seed: 42 }, p => seen.push(p));
    expect(workers).toHaveLength(3);
    const requests = workers.map(w => w.messages.find(m => m.type === 'nest')!);
    expect(new Set(requests.map(r => r.type === 'nest' && r.options.seed)).size).toBe(3);
    for (const r of requests) {
      expect(r.type === 'nest' && r.options.time_limit_s).toBe(120);
      expect(r.type === 'nest' && r.options.cores).toBeUndefined();
      expect(r.type === 'nest' && r.options.preset).toBeUndefined();
    }
    for (let i = 0; i < workers.length; i++) {
      workers[i]!.emit({ type: 'ready' });
      workers[i]!.emit({ type: 'progress', id: 1, progress: { result: { ...result, length: [100, 80, 120][i]! }, round: 1, done: false } as NestProgress });
    }
    expect(seen.map(p => p.result.length)).toEqual([100, 80, 80]);
    expect(seen.every(p => !p.done)).toBe(true);
    nester.stop();
    for (const worker of workers) expect(worker.messages.at(-1)?.type).toBe('cancel');
    workers[0]!.emit({ type: 'done', id: 1, result: { ...result, length: 100 } });
    workers[1]!.emit({ type: 'done', id: 1, result: { ...result, length: 80 } });
    workers[2]!.emit({ type: 'error', id: 1, message: 'failed' });
    const saved = await pending;
    expect(saved.length).toBe(80);
    expect(saved.search).toEqual({ preset: 'production', time_limit_s: 120, cores: 3 });
    expect(seen.at(-1)?.cancelled).toBe(true);
    expect(seen.at(-1)?.done).toBe(true);
    expect(workers[1]!.terminate).not.toHaveBeenCalled();
    nester.dispose();
    expect(workers[1]!.terminate).toHaveBeenCalledOnce();
  });
  it('prunes the weakest helper workers on schedule and keeps worker 0', async () => {
    vi.useFakeTimers();
    vi.stubGlobal('navigator', { hardwareConcurrency: 8 });
    const workers: FakeWorker[] = [];
    const nester = createMarkerNester({ cores: 4, moduleUrl: 'http://localhost/wasm.js', workerFactory: () => {
      const worker = new FakeWorker(); workers.push(worker); return worker as unknown as Worker;
    } });
    for (const worker of workers) worker.emit({ type: 'ready' });
    await vi.advanceTimersByTimeAsync(0);
    await expect(nester.nest(job, { portfolio: { prune_at: [0.5, 0.4] } })).rejects.toThrow('prune_at');
    const pending = nester.nest(job, { cores: 4, time_limit_s: 10, seed: 1, portfolio: { prune_at: [0.2], prune_keep: 0.5 } });
    await vi.advanceTimersByTimeAsync(0);
    for (let i = 0; i < 4; i++) {
      workers[i]!.emit({ type: 'progress', id: 1, progress: { result: { ...result, length: [130, 90, 120, 100][i]! }, round: 1, done: false } as NestProgress });
    }
    await vi.advanceTimersByTimeAsync(2100);
    // Helpers 1..3 ranked 90, 100, 120: keep two, stop worker 2. Worker 0 (130) keeps running.
    expect(workers.map(w => w.messages.some(m => m.type === 'cancel'))).toEqual([false, false, true, false]);
    workers[2]!.emit({ type: 'done', id: 1, result: { ...result, length: 120 } });
    for (const i of [0, 1, 3]) workers[i]!.emit({ type: 'done', id: 1, result: { ...result, length: [130, 90, 120, 100][i]! } });
    const saved = await pending;
    expect(saved.length).toBe(90);
    nester.dispose();
  });
});
