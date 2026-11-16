/// <reference lib="webworker" />
/** Photo scans can take seconds on a mid-range phone, so the Rust WASM scan runs here, off the main thread.
 * The Rust engine in this worker keeps the processed photos, so snapping to photo edges and the photo view
 * behind a piece also run here. The adapter falls back to the main thread if this worker cannot start. */
import * as markerWasm from '@beta/marker-wasm';
import type { QuickMarkerCore } from '@beta/marker-wasm';
import type { WorkerMethod } from './adapter';

type Loader = (moduleUrl?: string | URL) => Promise<QuickMarkerCore>;
export interface WorkerRequest { id: number; method?: WorkerMethod; args?: unknown[]; moduleUrl: string;
  /** Older request shape (scan only). */ bytes?: Uint8Array; options?: unknown }
let core: Promise<QuickMarkerCore> | undefined;
const scope = self as unknown as DedicatedWorkerGlobalScope;
const need = <T>(f: T | undefined, what: string): T => { if (!f) throw new Error(`Update the local photo engine to use ${what}.`); return f; };

scope.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const { id, moduleUrl } = event.data;
  const method = event.data.method ?? 'scan';
  const args = event.data.args ?? [event.data.bytes, event.data.options];
  try {
    const loader = (markerWasm as unknown as Record<string, unknown>).loadQuickMarkerCore as Loader | undefined;
    if (typeof loader !== 'function') throw new Error('This build has no photo reader yet.');
    // The package loaders resolve URLs against document.baseURI; a worker has no document.
    const g = globalThis as unknown as { document?: { baseURI: string } };
    g.document ??= { baseURI: moduleUrl };
    core ??= loader(moduleUrl);
    const c = await core;
    switch (method) {
      case 'scan': {
        const scan = c.quickScan(args[0] as Uint8Array, args[1] as Parameters<QuickMarkerCore['quickScan']>[1]);
        scope.postMessage({ id, scan }, [scan.overlayPng.buffer as ArrayBuffer]);
        return;
      }
      case 'edit': scope.postMessage({ id, ok: true, value: need(c.quickEdit, 'outline editing')(args[0] as never, args[1] as never) }); return;
      case 'view': {
        const v = need(c.pieceView, 'the photo view')(args[0] as never, args[1] as never);
        scope.postMessage({ id, ok: true, value: v }, [v.jpeg.buffer as ArrayBuffer]);
        return;
      }
      case 'has': scope.postMessage({ id, ok: true, value: c.hasPhoto?.(args[0] as string) ?? false }); return;
      case 'forget': c.forgetPhoto?.(args[0] as string); scope.postMessage({ id, ok: true, value: undefined }); return;
    }
  } catch (error) {
    if (method === 'scan') core = undefined;
    scope.postMessage({ id, error: error instanceof Error ? error.message : String(error) });
  }
};
