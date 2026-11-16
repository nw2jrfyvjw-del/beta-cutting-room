import en from './locales/en.json';

/** Tour strings, in English. Screens use keys so the wording lives in one file (`locales/en.json`). */
export type TourKey = keyof typeof en;
export const tourText: Record<TourKey, string> = en;

/** Fill {placeholders}. */
export function t(key: TourKey, values: Record<string, string | number> = {}): string {
  const text = en[key] || key;
  return text.replace(/\{(\w+)\}/g, (_, name: string) => String(values[name] ?? `{${name}}`));
}
