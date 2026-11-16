import { engineUrl } from './assets';
import type { ImportReport, Units } from './types';

export interface DxfImportOptions { units?: Units; pairs?: boolean }
/** beta-marker-dxf::roundtrip::PieceCheck. Distances are millimetres. */
export interface RoundTripPiece {
  id: string; name: string; size: string | null; outline_mm: number; grain_deg: number | null; marks_mm: number;
  /** Mark kind -> [before, after] counts. */
  marks: Record<string, [number, number]>;
  /** [[min, max] before, [min, max] after] distance from the sew line to the cut line. */
  allowance_mm: [[number, number], [number, number]] | null;
  ok: boolean; problems: string[];
}
/** beta-marker-dxf::RoundTrip: import, export in the same units, import again, compare. */
export interface RoundTrip {
  tolerance_mm: number; units: Units; dialect: string; pieces: RoundTripPiece[];
  max_outline_mm: number; max_marks_mm: number; ok: boolean; problems: string[]; report: ImportReport;
}
export interface MarkerImportCore {
  /** Optional .rul text uses the existing experimental Rust grading rules. */
  importDxf(bytes: Uint8Array, options?: DxfImportOptions, rules?: string): ImportReport;
  /** One request body: the first `rulesBytes` bytes are a .RUL file, the rest the base-size DXF (round 1.1).
   * Throws an Error whose message is a plain sentence; `detail` holds the parser text. */
  importDxfBody?(body: Uint8Array, options?: DxfImportOptions, rulesBytes?: number): ImportReport;
  /** Round-trip check in Rust. Present in WASM builds from round 1.0. */
  roundTrip?(bytes: Uint8Array, options?: DxfImportOptions, rules?: string, toleranceMm?: number): RoundTrip;
}
interface RawImport {
  default(options: { module_or_path: URL }): Promise<unknown>;
  import_dxf(bytes: Uint8Array, options: string, rules?: string): string;
  dxf_roundtrip?(bytes: Uint8Array, options: string, rules: string | undefined, tolerance: number): string;
  import_dxf_request?(body: Uint8Array, options: string, rulesBytes?: number): string;
}
/** A failed import: `message` is the plain sentence, `detail` the parser text. */
export class DxfImportError extends Error {
  constructor(message: string, readonly detail: string) { super(message); this.name = 'DxfImportError'; }
}
export async function loadMarkerImportCore(moduleUrl?: string | URL): Promise<MarkerImportCore> {
  const base = typeof document === 'undefined' ? globalThis.location.href : document.baseURI;
  const url = engineUrl(moduleUrl ?? 'wasm/beta_marker_wasm.js', base);
  const raw = await import(/* @vite-ignore */ url.href) as RawImport;
  await raw.default({ module_or_path: engineUrl('./beta_marker_wasm_bg.wasm', url) });
  const roundtrip = raw.dxf_roundtrip?.bind(raw);
  const request = raw.import_dxf_request?.bind(raw);
  return {
    ...(request ? { importDxfBody: (body: Uint8Array, options: DxfImportOptions = {}, rulesBytes?: number) => {
      try { return JSON.parse(request(body, JSON.stringify(options), rulesBytes)) as ImportReport; }
      catch (error) {
        const text = String(error instanceof Error ? error.message : error);
        let parsed: { error?: string; detail?: string } = {};
        try { parsed = JSON.parse(text) as typeof parsed; } catch { /* plain text from an older module */ }
        throw new DxfImportError(parsed.error ?? text, parsed.detail ?? text);
      }
    } } : {}),
    importDxf: (bytes, options = {}, rules) => JSON.parse(raw.import_dxf(bytes, JSON.stringify(options), rules)),
    ...(roundtrip ? { roundTrip: (bytes: Uint8Array, options: DxfImportOptions = {}, rules?: string, tolerance = 0.01) => JSON.parse(roundtrip(bytes, JSON.stringify(options), rules, tolerance)) as RoundTrip } : {}),
  };
}
