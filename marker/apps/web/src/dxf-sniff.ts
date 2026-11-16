/** A quick look at a file before a DXF import: empty, binary, or without DXF sections. Rust checks the rest.
 * C14-17: BETA's own pattern DXF starts with about 180 KB of grading comments (group code 999), so the first
 * SECTION can be far from the start; the whole file is searched, a megabyte at a time. */
export type DxfSniff = 'ok' | 'empty' | 'binary' | 'not-dxf';
const SECTION = /(^|\n)\s*0\s*\r?\n\s*SECTION\b/;

export async function sniffDxf(file: Blob): Promise<DxfSniff> {
  if (!file.size) return 'empty';
  const decoder = new TextDecoder('latin1');
  const step = 1 << 20;
  let tail = '';
  for (let at = 0; at < file.size; at += step) {
    const bytes = new Uint8Array(await file.slice(at, at + step).arrayBuffer());
    const text = decoder.decode(bytes);
    if (at === 0 && /^AutoCAD Binary DXF/.test(text)) return 'binary';
    if (bytes.includes(0)) return 'not-dxf';
    if (SECTION.test(tail + text)) return 'ok';
    tail = text.slice(-64);
  }
  return 'not-dxf';
}
