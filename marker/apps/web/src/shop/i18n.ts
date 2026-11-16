import en from './locales/en.json';
import { paperName } from '../paper';

/** Shop strings, in English. Screens use keys so the wording lives in one file (`locales/en.json`). */
export type ShopKey = Exclude<keyof typeof en, '_status'>;
const table: Record<string, string> = en;
const plurals = new Intl.PluralRules('en');

/** Fill {placeholders}. With a number `n`, `key_one` / `key_other` choose the plural form. */
export function t(key: ShopKey | string, values: Record<string, string | number> = {}): string {
  const n = values.n;
  let text: string | undefined;
  if (typeof n === 'number') text = table[`${key}_${plurals.select(n)}`] ?? table[`${key}_other`];
  text ??= table[key] ?? key;
  return text.replace(/\{(\w+)\}/g, (_, name: string) => {
    // C14-65: {paper} is the paper chosen for printing (A4 or US Letter).
    const v = values[name] ?? (name === 'paper' ? paperName() : undefined);
    if (v === undefined) return `{${name}}`;
    return typeof v === 'number' ? whole(v) : v;
  });
}
/** Numbers use standard grouping (100,000) and digits 0-9. */
const formats = new Map<number, Intl.NumberFormat>();
function format(digits: number): Intl.NumberFormat {
  let f = formats.get(digits);
  if (!f) { f = new Intl.NumberFormat('en-US', { minimumFractionDigits: digits, maximumFractionDigits: digits }); formats.set(digits, f); }
  return f;
}
/** Whole numbers: 100,000. */
export const whole = (value: number): string => format(0).format(Math.round(value));
/** Metres with two decimals: 1,234.50. */
export const metresText = (mm: number): string => format(2).format(mm / 1000);
/** A decimal with up to `digits` places, no trailing zeros. */
export function decimal(value: number, digits = 1): string {
  const rounded = Number(value.toFixed(digits));
  return format(Number.isInteger(rounded) ? 0 : digits).format(rounded);
}
/** Piece names from the photo reader: "piece 3" becomes "Piece 3"; known names get their plain word. */
export function pieceName(name: string): string {
  const numbered = /^(?:scanned )?piece (\d+)$/i.exec(name.trim());
  if (numbered) return t('piece_n', { n: Number(numbered[1]) });
  const key = `piece_${name.trim().toLowerCase()}`;
  return key in table ? t(key) : name.charAt(0).toUpperCase() + name.slice(1);
}
/** fix14a (C14-12): the photo reader numbers pieces per photo ("Scanned piece 1" in photo A and in photo B). Number
 * them across all photos (Piece 1-4), in photo order, so the piece screen, the A4 tiles and the chalk guide never give
 * two different pieces one name. Named pieces (Front, Sleeve) keep their plain word. */
export function pieceNames(pieces: readonly { id: string; name: string }[]): Map<string, string> {
  const out = new Map<string, string>();
  let k = 0;
  for (const p of pieces) {
    if (/^(?:scanned )?piece \d+$/i.test(p.name.trim())) out.set(p.id, t('piece_n', { n: ++k }));
    else out.set(p.id, pieceName(p.name));
  }
  return out;
}
/** Plain words for a photo-reader warning code; unknown codes keep the engine's text. */
export function warningName(code: string, message: string): string {
  const key = `w_${code}`;
  return key in table ? t(key) : message;
}
