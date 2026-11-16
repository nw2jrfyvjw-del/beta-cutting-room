/** C14-65: one paper size for every printout: the browser's print pages (CSS @page), bundle tickets and stickers,
 * Shop A4/Letter tiles and the plot profiles. A4 by default; US Letter where Letter is the usual office paper
 * (United States, Canada, Mexico, Philippines and a few others), until the user chooses in View › Paper. The
 * computer's time zone decides first: many PCs in India say "en-US" but use A4. */
export type PaperSize = 'a4' | 'letter';
const KEY = 'beta-paper';
const LETTER_REGIONS = new Set(['US', 'CA', 'MX', 'PH', 'CL', 'CO', 'VE', 'GT', 'CR', 'PA', 'DO', 'PR', 'SV', 'NI', 'BZ']);

/** Time zones of the countries that print on US Letter. */
const LETTER_ZONE = /^(America\/(New_York|Detroit|Chicago|Denver|Phoenix|Boise|Los_Angeles|Anchorage|Juneau|Adak|Indiana\/.+|Kentucky\/.+|North_Dakota\/.+|Menominee|Toronto|Montreal|Vancouver|Edmonton|Winnipeg|Regina|Halifax|St_Johns|Moncton|Whitehorse|Yellowknife|Iqaluit|Mexico_City|Monterrey|Tijuana|Merida|Chihuahua|Hermosillo|Cancun|Puerto_Rico|Bogota|Caracas|Santiago|Guatemala|Costa_Rica|Panama|Santo_Domingo|El_Salvador|Managua|Belize)|Pacific\/Honolulu|Asia\/Manila)$/;

/** The usual paper of a time zone ("Asia/Kolkata": A4, "America/Chicago": Letter), or of a browser language tag
 * ("en-US") when the time zone is not known. */
export function defaultPaper(language: string | undefined, timeZone?: string): PaperSize {
  if (timeZone) return LETTER_ZONE.test(timeZone) ? 'letter' : 'a4';
  const region = /[-_]([A-Za-z]{2})\b/.exec(language ?? '')?.[1]?.toUpperCase();
  return region && LETTER_REGIONS.has(region) ? 'letter' : 'a4';
}

export function paperSize(): PaperSize {
  try { const v = localStorage.getItem(KEY); if (v === 'a4' || v === 'letter') return v; } catch { /* private window */ }
  let zone: string | undefined;
  try { zone = Intl.DateTimeFormat().resolvedOptions().timeZone; } catch { zone = undefined; }
  return defaultPaper(typeof navigator === 'undefined' ? undefined : navigator.language, zone);
}

const listeners = new Set<(p: PaperSize) => void>();
export function onPaper(fn: (p: PaperSize) => void): void { listeners.add(fn); }

export function setPaperSize(paper: PaperSize): void {
  try { localStorage.setItem(KEY, paper); } catch { /* the choice lasts this visit */ }
  applyPaperCss();
  listeners.forEach(fn => fn(paper));
}

/** "A4" or "US Letter", for button words and messages. */
export function paperName(paper: PaperSize = paperSize()): string { return paper === 'letter' ? 'US Letter' : 'A4'; }

/** Paper width and height in millimetres. */
export function paperMm(paper: PaperSize = paperSize()): [number, number] { return paper === 'letter' ? [215.9, 279.4] : [210, 297]; }

/** The print stylesheet's page size follows the setting (the margins stay 12 mm). */
export function applyPaperCss(): void {
  if (typeof document === 'undefined') return;
  let style = document.getElementById('paper-size') as HTMLStyleElement | null;
  if (!style) { style = document.createElement('style'); style.id = 'paper-size'; document.head.append(style); }
  style.textContent = `@media print { @page { size: ${paperSize() === 'letter' ? 'letter' : 'A4'}; } }`;
  document.documentElement.dataset.paper = paperSize();
}
