import { afterEach, describe, expect, it, vi } from 'vitest';

afterEach(() => { vi.unstubAllGlobals(); vi.resetModules(); });

function page(initial: string | null) {
  const elements = new Map<string, unknown>();
  const element = () => ({ id: '', textContent: '', innerHTML: '', setAttribute() {}, querySelector: () => ({ addEventListener() {} }) });
  vi.stubGlobal('document', { getElementById: (id: string) => elements.get(id), createElement: element,
    head: { append: (e: { id: string }) => elements.set(e.id, e) }, body: { append: (e: { id: string }) => elements.set(e.id, e) } });
  class Channel {
    port1 = { onmessage: null as null | ((e: { data: string }) => void) };
    port2 = { postMessage: (data: string) => queueMicrotask(() => this.port1.onmessage?.({ data })) };
  }
  vi.stubGlobal('MessageChannel', Channel);
  const worker = (version: string) => ({ postMessage: (_: string, ports: Array<{ postMessage(v: string): void }>) => ports[0]!.postMessage(version) });
  let changed = () => {};
  const sw = { controller: initial ? worker(initial) : null, addEventListener: (_: string, fn: () => void) => { changed = fn; } };
  vi.stubGlobal('navigator', { serviceWorker: sw });
  return { notice: () => elements.has('update-ready'), async control(version: string) { sw.controller = worker(version); changed(); await new Promise<void>(resolve => setTimeout(resolve, 0)); } };
}

describe('offline updates on a page that stays open', () => {
  it('ignores first installation, then offers the later version without a page reload', async () => {
    const p = page(null);
    (await import('./offline-update')).watchForUpdate();
    await p.control('first'); expect(p.notice()).toBe(false);
    await p.control('second'); expect(p.notice()).toBe(true);
  });
  it('keeps mode switches quiet, but still offers a different version afterward', async () => {
    const p = page('first');
    (await import('./offline-update')).watchForUpdate();
    await p.control('first'); expect(p.notice()).toBe(false);
    await p.control('second'); expect(p.notice()).toBe(true);
  });
});
