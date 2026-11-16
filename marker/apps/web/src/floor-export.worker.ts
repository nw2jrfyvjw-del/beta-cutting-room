import { engineUrl } from '@beta/marker-wasm/assets';
/** C14-35: floor exports (tickets, a 2,400-sticker PDF) are made off the page's main thread, so the page stays usable
 * and the export can be cancelled. Same Rust as the page (floor WASM `floor_export`); the bytes come back transferred. */
interface RawFile { readonly name: string; readonly mime: string; readonly needed: string; readonly bytes: Uint8Array; free(): void }
interface RawFloor { default(options: { module_or_path: URL }): Promise<unknown>; floor_export(input: string): RawFile }
let ready: Promise<RawFloor> | undefined;
self.onmessage = async ({ data }: MessageEvent<{ moduleUrl: string; input: string }>) => {
  try {
    ready ??= (async () => {
      const raw = await import(/* @vite-ignore */ data.moduleUrl) as RawFloor;
      await raw.default({ module_or_path: engineUrl('./beta_marker_floor_bg.wasm', data.moduleUrl) });
      return raw;
    })();
    const raw = await ready;
    const file = raw.floor_export(data.input);
    try {
      const bytes = file.bytes;
      (self as unknown as Worker).postMessage({ type: 'done', name: file.name, mime: file.mime, needed: JSON.parse(file.needed || '[]'), bytes }, [bytes.buffer]);
    } finally { file.free(); }
  } catch (error) { self.postMessage({ type: 'error', message: error instanceof Error ? error.message : String(error) }); }
};
