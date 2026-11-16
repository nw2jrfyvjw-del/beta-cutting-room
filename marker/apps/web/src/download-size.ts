/** C14-36: compressed download of each engine in MB, measured from the built files by vite.config.ts. Tests and the dev
 * server without built engines use the 1.0.0 figures. */
declare const __BETA_DOWNLOAD_MB__: Record<string, number> | undefined;
const FALLBACK = { pattern: 1.0, marker: 1.5, cutroom: 3.4, floor: 0.9, jobdb: 1.6, all: 8.4 };
const measured = typeof __BETA_DOWNLOAD_MB__ === 'undefined' ? undefined : __BETA_DOWNLOAD_MB__;
export const DOWNLOAD_MB: { pattern: number; marker: number; cutroom: number; floor: number; jobdb: number; all: number } =
  measured && (measured.marker ?? 0) > 0 ? { ...FALLBACK, ...measured } : FALLBACK;
