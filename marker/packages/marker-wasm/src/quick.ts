import { engineUrl } from './assets';
﻿/** Offline Quick Marker contract. Geometry is computed in Rust. */
import type { Fabric, Job, Mark, MarkerResult, Piece, Pt } from './types';
import { withModuleText } from './pdf-text';
export type QuickConfidence = 'high' | 'medium' | 'low';
export interface QuickWarning { code: string; message: string; pieceId?: string; photoId?: string }
export interface QuickSuggestion<T> { value: T; confidence: QuickConfidence; reason: string }
export interface QuickSuggestions {
  name?: QuickSuggestion<string>;
  pair: 'mirror' | 'symmetric' | 'single';
  pairPieceId?: string;
  quantity?: QuickSuggestion<{ normal: number; mirrored: number }>;
  symmetryAxis?: QuickSuggestion<[Pt, Pt]>;
  cutOnFold?: QuickSuggestion<boolean>;
  grain?: QuickSuggestion<[Pt, Pt]>;
}
/** Existing Piece fields are accepted settings; suggestions never modify them. */
export interface QuickPiece extends Piece {
  photoId: string;
  suggestions: QuickSuggestions;
  expectedErrorMm: number;
  /** Convenience views of marks. Editing must update marks, the authoritative field. */
  notches: Mark[];
  drills: Mark[];
  /** Source photo link, operator changes, tape checks and approval (Rust keeps it consistent). */
  provenance?: QuickProvenance;
}
export type QuickSheet = 'a4' | 'a3' | 'letter' | 'beta-sheet';
export type QuickVerdict = 'ok' | 'warn' | 'reject';
export interface QuickReason { code: string; level: QuickVerdict; message: string; value: number }
/** Plain-language trust check of the reference sheet in one photo. */
export interface QuickReferenceCheck {
  sheet: QuickSheet; verdict: QuickVerdict; reasons: QuickReason[];
  tiltDeg: number; focalFromPhoto: boolean; edgeDeviationMm: number; edgeWidthMm: number; edgeWidthPx: number;
  shapeError: number; lensK1: number; shadeRatio: number; cornersRefined: boolean; corrected: boolean;
}
export type QuickStage = 'detected' | 'corrected';
export type QuickGeometryStatus = 'detected' | 'corrected' | 'approved';
export interface QuickSourceLink {
  photoId: string; photoName: string | null; photoHash: string; sourceSize: [number, number];
  method: 'a4-sheet' | 'beta-target'; sheet: QuickSheet; referenceCorners: Pt[]; cornersCorrected: boolean;
  imageToMm: number[]; mmPerPx: number; expectedErrorMm: number; tiltDeg: number; verdict: QuickVerdict; reasons: QuickReason[];
}
export interface QuickMeasureCheck {
  endpoints: [Pt, Pt]; measuredMm: number; digitalMm: number; errorMm: number;
  axis: 'length' | 'width'; angleDeg: number; outline: string; at?: string | null;
}
export interface QuickProvenance {
  source: QuickSourceLink | null; status: QuickGeometryStatus;
  /** One stage per outline point / per mark. */
  points: QuickStage[]; marks: QuickStage[]; grain: QuickStage | null; fold: QuickStage | null;
  checks: QuickMeasureCheck[]; approval: { geometry: string; toleranceMm: number; at?: string | null } | null;
  edits: number; history: string[];
}
/** Operator edits, in mm (y up). Indexes refer to `outline` or `marks`. */
export type QuickEditOp =
  | { op: 'move'; index: number; to: Pt }
  | { op: 'insert'; at: Pt }
  | { op: 'delete'; index: number }
  | { op: 'smooth' | 'straighten'; from: number; to: number }
  | { op: 'snap'; from: number; to: number; reach_mm?: number }
  | { op: 'add-notch' | 'add-drill'; at: Pt }
  | { op: 'move-mark'; index: number; to: Pt }
  | { op: 'delete-mark'; index: number }
  | { op: 'set-grain' | 'set-fold'; a: Pt; b: Pt }
  | { op: 'clear-fold' }
  | { op: 'add-check'; a: Pt; b: Pt; measured_mm: number; at?: string }
  | { op: 'delete-check'; index: number };
/** Rectified grey photo behind a piece. `bbox` is [minX, minY, maxX, maxY] mm, y up; image row 0 is maxY. */
export interface QuickPieceView { jpeg: Uint8Array; bbox: [number, number, number, number]; mmPerPx: number; width: number; height: number }
export interface QuickGatePolicy { toleranceMm: number; minSpanMm?: number; minAngleDeg?: number }
export interface QuickCheckView { pieceId: string; index: number; axis: 'length' | 'width'; angleDeg: number; measuredMm: number; digitalMm: number; errorMm: number; pass: boolean; stale: boolean; short: boolean }
export interface QuickGate {
  allowed: boolean; toleranceMm: number; reasons: string[];
  photos: { photoId: string; verdict: QuickVerdict; length: QuickCheckView | null; width: QuickCheckView | null; checks: QuickCheckView[]; ok: boolean; reasons: string[] }[];
  pieces: { pieceId: string; photoId: string; status: QuickGeometryStatus; ok: boolean; reasons: string[] }[];
}
export interface QuickScanOptions {
  reference: 'a4-sheet' | 'beta-target';
  photoId?: string;
  targetManifest?: string;
  maxPieces?: number;
  /** 640..2400, default 2000; Rust downsamples before vision. */
  maxLongEdge?: number;
  /** Optional operator-selected A4 corners in ORIGINAL photo pixels (before EXIF rotation).
   * Clockwise in image coordinates, beginning at either end of a 210 mm edge. */
  a4Corners?: [Pt, Pt, Pt, Pt];
  /** Use a second detected A4 sheet as a scale-consistency check. Default true. */
  useSecondSheet?: boolean;
  /** Paper or printed reference (paper mode). Default 'a4'. */
  sheet?: QuickSheet;
  /** Operator-selected corners in ORIGINAL photo pixels, any order. Rust refines them onto the sheet edges. */
  referenceCorners?: [Pt, Pt, Pt, Pt];
  /** Move corners onto the measured sheet edges (default true). */
  refineCorners?: boolean;
  /** Remove radial lens distortion found from the straight sheet edges (default true). */
  lensCorrection?: boolean;
}
export interface QuickScale {
  mmPerPx: number;
  confidence: QuickConfidence;
  method: 'a4-sheet' | 'beta-target';
  /** Heuristic estimate, not a statistical bound or factory accuracy guarantee. */
  expectedErrorMm: number;
  tiltScore: number;
  /** Original photo pixels. Empty for BETA target mode. */
  referenceCorners: Pt[][];
  /** Row-major projective map from original photo pixels to output mm, y up.
   * BETA mode also has lens correction; use overlay rather than this map there. */
  imageToMm: number[];
  /** Paper-mode trust check: tilt, curl, blur, shadow, shape, with plain reasons. */
  referenceCheck?: QuickReferenceCheck;
  /** Radial lens term in original pixels: undistort a pixel first, then apply imageToMm. */
  lens?: { k1: number; centre: Pt; scale: number };
}
export interface QuickScan {
  photoId: string;
  pieces: QuickPiece[];
  /** Source-photo overlay, downscaled to processedSize. */
  overlayPng: Uint8Array;
  scale: QuickScale;
  warnings: QuickWarning[];
  sourceSize: [number, number];
  processedSize: [number, number];
  /** Rust compute time; wrapper measures elapsed time including WASM crossing. */
  runtimeMs: number;
  /** FNV-1a 64-bit hash of the photo file. */
  photoHash?: string;
}
export interface QuickSession {
  pieces: QuickPiece[];
  warnings: QuickWarning[];
  /** Suggestions only. All pieces remain until the operator removes duplicates. */
  duplicates: { pieceId: string; duplicateOf: string; confidence: QuickConfidence }[];
}
export interface QuickFabric { width_mm: number; nap?: Fabric['nap']; layout?: Fabric['layout'];
  set_name?: string; material?: string; gsm?: number | null; construction?: string;
  piece_gap_mm?: number; edge_gap_mm?: number;
  /** Agreed tape-check tolerance in mm. When set, Rust refuses the job unless the two-axis gate passes. */
  tolerance_mm?: number }
export interface TapeRequest { endpoints: [Pt, Pt]; measured_mm: number; tolerance_mm: number }
export interface TapeReport extends TapeRequest { digital_mm: number; error_mm: number; pass: boolean }
/** `units`: distances written on the pages in centimetres (default) or inches (fix13a C13-25; the Shop passes the tailor's unit). */
export interface TiledMarkerOptions { paper: 'A4' | 'A3' | 'Letter'; overlap_mm?: number; units?: 'cm' | 'inch' }
/** One A4 page for a tailor; distances in cm (rounded to 0.5) or inch (rounded to 1/4). */
export interface ChalkGuideOptions { units?: 'cm' | 'inch' }
export interface ProjectorLayout {
  format: 'beta-marker.projector/v1';
  units: 'mm';
  lengthMm: number;
  widthMm: number;
  calibrationSquareMm: number;
  pieces: { pieceId: string; name: string; size: string | null; copy: number; outline: Pt[];
    referencePoint: Pt; rotationDeg: number; mirrored: boolean; onFold: boolean }[];
}
export interface QuickMarkerCore {
  checkTape?(piece: QuickPiece, request: TapeRequest): TapeReport;
  /** Digitizing round 1.0. Optional so older builds still load. */
  quickEdit?(piece: QuickPiece, op: QuickEditOp): QuickPiece;
  pieceView?(piece: QuickPiece, options?: { padMm?: number; maxPx?: number }): QuickPieceView;
  gate?(pieces: QuickPiece[], policy: QuickGatePolicy): QuickGate;
  approve?(pieces: QuickPiece[], policy: QuickGatePolicy, at: string): { pieces: QuickPiece[]; gate: QuickGate };
  photoHash?(photo: Uint8Array): string;
  hasPhoto?(photoId: string): boolean;
  forgetPhoto?(photoId: string): void;
  calibrationSheetPdf?(): Uint8Array;
  quickScan(photo: Uint8Array, options: QuickScanOptions): QuickScan;
  quickAssist(pieces: QuickPiece[]): QuickPiece[];
  quickMerge(scans: Pick<QuickScan, 'photoId' | 'pieces' | 'warnings'>[]): QuickSession;
  /** Requires explicit size on every piece. Never grades or copies one outline into other sizes. */
  quickPiecesToJob(pieces: QuickPiece[], fabric: QuickFabric, garments: Record<string, number>): Job;
  tiledMarkerPdf(job: Job, result: MarkerResult, options: TiledMarkerOptions): Uint8Array;
  chalkGuidePdf(job: Job, result: MarkerResult, options?: ChalkGuideOptions): Uint8Array;
  projectorLayout(job: Job, result: MarkerResult): ProjectorLayout;
}
interface RawQuick {
  quick_check_tape?(piece: string, request: string): string;
  quick_edit?(piece: string, op: string): string;
  quick_piece_view?(piece: string, options: string): string;
  quick_gate?(pieces: string, policy: string): string;
  quick_approve?(pieces: string, policy: string, at: string): string;
  quick_photo_hash?(photo: Uint8Array): string;
  quick_has_photo?(photoId: string): boolean;
  quick_forget_photo?(photoId: string): void;
  calibration_sheet_pdf?(): Uint8Array;
  default(options: { module_or_path: URL }): Promise<unknown>;
  quick_scan(photo: Uint8Array, options: string): string;
  quick_assist(pieces: string): string;
  quick_merge(scans: string): string;
  quick_pieces_to_job(pieces: string, fabric: string, garments: string): string;
  tiled_marker_pdf(job: string, result: string, options: string): Uint8Array;
  chalk_guide_pdf(job: string, result: string, options?: string): Uint8Array;
  projector_layout(job: string, result: string): string;
  pdf_text_begin?(images: string): void;
  pdf_text_end?(): string;
}
/** Adapt wasm-bindgen's wire representation; exported for contract tests. */
export function bindQuickMarkerCore(raw: Omit<RawQuick, 'default'>): QuickMarkerCore {
  const json = JSON.stringify;
  const need = <T>(f: T | undefined): T => { if (!f) throw new Error('Update the local photo engine to use this digitizing step.'); return f; };
  return {
    quickEdit: (piece, op) => JSON.parse(need(raw.quick_edit)(json(piece), json(op))),
    pieceView(piece, options = {}) {
      const v = JSON.parse(need(raw.quick_piece_view)(json(piece), json(options))) as Omit<QuickPieceView, 'jpeg'> & { jpeg: number[] };
      return { ...v, jpeg: Uint8Array.from(v.jpeg) };
    },
    gate: (pieces, policy) => JSON.parse(need(raw.quick_gate)(json(pieces), json(policy))),
    approve: (pieces, policy, at) => JSON.parse(need(raw.quick_approve)(json(pieces), json(policy), at)),
    photoHash: photo => need(raw.quick_photo_hash)(photo),
    hasPhoto: id => raw.quick_has_photo ? raw.quick_has_photo(id) : false,
    forgetPhoto: id => { raw.quick_forget_photo?.(id); },
    calibrationSheetPdf: () => need(raw.calibration_sheet_pdf)(),
    checkTape: (piece, request) => {
      if (!raw.quick_check_tape) throw new Error('Update the local photo engine to use the tape check.');
      return JSON.parse(raw.quick_check_tape(json(piece), json(request)));
    },
    quickScan(photo, options) {
      const start = performance.now();
      const scan = JSON.parse(raw.quick_scan(photo, json(options))) as Omit<QuickScan, 'overlayPng'> & { overlayPng: number[] };
      return { ...scan, overlayPng: Uint8Array.from(scan.overlayPng), runtimeMs: performance.now() - start };
    },
    quickAssist: pieces => JSON.parse(raw.quick_assist(json(pieces))),
    // Do not serialize large PNG arrays when combining scans.
    quickMerge: scans => JSON.parse(raw.quick_merge(json(scans.map(({photoId, pieces, warnings}) => ({photoId, pieces, warnings}))))),
    quickPiecesToJob: (pieces, fabric, garments) => JSON.parse(raw.quick_pieces_to_job(json(pieces), json(fabric), json(garments))),
    // C14-29: names in other scripts are drawn as pictures (a second run only when needed).
    tiledMarkerPdf: (job, result, options) => withModuleText(raw, () => raw.tiled_marker_pdf(json(job), json(result), json(options))).value,
    chalkGuidePdf: (job, result, options) => withModuleText(raw, () => raw.chalk_guide_pdf(json(job), json(result), options ? json(options) : '')).value,
    projectorLayout: (job, result) => JSON.parse(raw.projector_layout(json(job), json(result))),
  };
}
/** Loads local assets. Pass a module URL in Web Workers (where document is absent). */
export async function loadQuickMarkerCore(moduleUrl?: string | URL): Promise<QuickMarkerCore> {
  const base = typeof document === 'undefined' ? globalThis.location.href : document.baseURI;
  const url = engineUrl(moduleUrl ?? 'wasm/beta_marker_wasm.js', base);
  const raw = await import(/* @vite-ignore */ url.href) as RawQuick;
  await raw.default({ module_or_path: engineUrl('./beta_marker_wasm_bg.wasm', url) });
  return bindQuickMarkerCore(raw);
}
