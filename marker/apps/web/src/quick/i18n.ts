import en from './locales/en.json';

/** Quick Marker strings, in English. Screens use keys so the wording lives in one file (`locales/en.json`). */
export type QuickKey = keyof typeof en;
const table: Record<string, string> = en;
const plurals = new Intl.PluralRules('en');

/** Fill {placeholders}. With a number `n`, `key_one` / `key_other` choose the plural form. */
export function t(key: QuickKey, values: Record<string, string | number> = {}): string {
  const count = typeof values.n === 'number' ? values.n : undefined;
  const text = (count === undefined ? undefined : table[`${key}_${plurals.select(count)}`]) || table[key] || key;
  return text.replace(/\{(\w+)\}/g, (_, name: string) => String(values[name] ?? `{${name}}`));
}
/** Piece names from the engine's shape classifier: known names get their plain word, others a capital letter. */
export function pieceName(name: string): string {
  const key = `piece_${name.trim().toLowerCase()}` as QuickKey;
  return key in en ? t(key) : name.charAt(0).toUpperCase() + name.slice(1);
}
export function sizeName(size: string): string {
  return size === 'FREE' ? t('size_FREE') : size;
}
/** Plain words and a fix for an engine warning code. Unknown codes keep the engine's message. */
export function warningText(code: string, message: string): { title: string; fix: string } {
  const key = `w_${code}` as QuickKey;
  if (key in en) return { title: t(key), fix: t(`w_${code}_fix` as QuickKey) };
  return { title: message, fix: t('w_other_fix') };
}
