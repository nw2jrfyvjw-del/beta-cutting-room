/** C14-29: names in other scripts on BETA's PDF labels and sheets.
 *
 * The Rust PDF writers print Latin text with the standard Helvetica font. A name the standard
 * fonts cannot show (Devanagari, Tamil, Arabic, Hebrew, Chinese, …) is reported back as
 * "text needed". This module draws each of those names with the computer's own fonts — the
 * same fonts that show the name on screen, with the browser's shaping and right-to-left
 * order — as a 1-bit picture, and the export runs again with the pictures. Rust places them. */

/** One picture, in the shape `beta_marker_core::pdf_text::TextImage` reads. */
export interface TextImage { text: string; width: number; height: number; ascent: number; left: number; em: number; advance: number; bits: string }

/** Pixels per font size: about 460 dpi for 10 pt label text. */
const EM = 64;
const FONTS = `${EM}px system-ui, "Segoe UI", "Nirmala UI", "Noto Sans", "Noto Sans Devanagari", "Noto Sans Tamil", "Noto Sans Arabic", "Noto Sans Hebrew", "Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC", "Malgun Gothic", sans-serif`;

type Ctx = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;
function context(width: number, height: number): Ctx | null {
  try {
    if (typeof OffscreenCanvas !== 'undefined') return new OffscreenCanvas(width, height).getContext('2d', { willReadFrequently: true }) as Ctx | null;
    if (typeof document === 'undefined') return null;
    const canvas = document.createElement('canvas'); canvas.width = width; canvas.height = height;
    return canvas.getContext('2d', { willReadFrequently: true });
  } catch { return null; }
}

function base64(bytes: Uint8Array): string {
  let text = '';
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

/** Pack alpha into rows of 1-bit ink (most significant bit first). */
export function packInk(alpha: (x: number, y: number) => number, width: number, height: number): Uint8Array {
  const row = Math.ceil(width / 8), out = new Uint8Array(row * height);
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) if (alpha(x, y) >= 110) out[y * row + (x >> 3)]! |= 0x80 >> (x & 7);
  return out;
}

/** Draw each text as a picture. Without a canvas (tests, old browsers) nothing is drawn. */
export function textImages(texts: readonly string[]): TextImage[] {
  const probe = context(8, 8); if (!probe) return [];
  const out: TextImage[] = [];
  for (const text of new Set(texts)) {
    probe.font = FONTS;
    const m = probe.measureText(text);
    const ascent = Math.ceil(Math.max(m.fontBoundingBoxAscent || 0, m.actualBoundingBoxAscent || 0, EM * 0.8)) + 2;
    const descent = Math.ceil(Math.max(m.fontBoundingBoxDescent || 0, m.actualBoundingBoxDescent || 0, EM * 0.2)) + 2;
    const left = Math.ceil(Math.max(0, m.actualBoundingBoxLeft || 0)) + 1;
    const width = Math.min(8192, Math.max(1, Math.ceil(left + Math.max(m.width, m.actualBoundingBoxRight || 0)) + 2));
    const height = Math.min(2048, ascent + descent);
    const ctx = context(width, height); if (!ctx) continue;
    ctx.font = FONTS; ctx.textBaseline = 'alphabetic'; ctx.fillStyle = '#000';
    ctx.fillText(text, left, ascent);
    const data = ctx.getImageData(0, 0, width, height).data;
    const bits = packInk((x, y) => data[(y * width + x) * 4 + 3]!, width, height);
    out.push({ text, width, height, ascent, left, em: EM, advance: m.width, bits: base64(bits) });
  }
  return out;
}

let missingNames: string[] = [];
/** Names the last export could not draw (they print as Unicode code points). */
export function lastMissingNames(): string[] { return [...missingNames]; }

/** Run an export; when it reports names it could not draw, draw them and run it once more.
 * `run` gets the pictures and returns its result plus the names still missing. */
export function withTextImages<T>(run: (images: TextImage[]) => { value: T; needed: string[] }): { value: T; missing: string[] } {
  const first = run([]);
  if (!first.needed.length) { missingNames = []; return { value: first.value, missing: [] }; }
  const second = run(textImages(first.needed));
  missingNames = second.needed;
  return { value: second.value, missing: second.needed };
}

/** A plain note when some names still print as code points. */
export function missingNote(missing: readonly string[]): string {
  return missing.length ? ` ${missing.length === 1 ? 'One name' : `${missing.length} names`} could not be drawn on this computer and print${missing.length === 1 ? 's' : ''} as Unicode code points: ${missing.slice(0, 3).join(', ')}${missing.length > 3 ? ', …' : ''}.` : '';
}

/** Modules whose PDF writers read pictures for the current export (WASM `pdf_text_begin/end`). */
export interface PdfTextModule { pdf_text_begin(images: string): void; pdf_text_end(): string }

/** `withTextImages` for a WASM module that exports `pdf_text_begin` and `pdf_text_end`. */
export function withModuleText<T>(mod: Partial<PdfTextModule> | undefined | null, make: () => T): { value: T; missing: string[] } {
  if (!mod?.pdf_text_begin || !mod.pdf_text_end) return { value: make(), missing: [] };
  const begin = mod.pdf_text_begin.bind(mod), end = mod.pdf_text_end.bind(mod);
  return withTextImages(images => {
    begin(JSON.stringify(images));
    let value: T;
    try { value = make(); } catch (error) { end(); throw error; }
    return { value, needed: JSON.parse(end() || '[]') as string[] };
  });
}
