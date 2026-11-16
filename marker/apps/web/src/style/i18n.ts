import en from './locales/en.json';

/** Style flow strings, in English. Screens use keys so the wording lives in one file (`locales/en.json`). */
export type StyleKey = keyof typeof en;

export function has(key: string): key is StyleKey { return key in en; }
/** Fill {placeholders}. */
export function t(key: StyleKey, values: Record<string, string | number> = {}): string {
  // "1 piece", "2 pieces": a key_one form is used when n is 1 (C12-20).
  const one = `${key}_one`;
  const text = (values.n === 1 && one in en ? (en as Record<string, string>)[one] : en[key]) || key;
  return text.replace(/\{(\w+)\}/g, (_, name: string) => String(values[name] ?? `{${name}}`));
}
