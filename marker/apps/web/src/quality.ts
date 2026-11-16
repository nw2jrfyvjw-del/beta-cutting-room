/** Nesting quality: one list for every screen (C11-17). Marker editor, Batch markers, Style > Marker and Photo to
 * marker offer the same three names and times; the engine reads the same keys (nest9). */
export const QUALITY = [
  { key: 'quick', name: 'Quick', seconds: 30, time: '30 s', use: 'a first look' },
  { key: 'production', name: 'Production', seconds: 120, time: '2 min', use: 'the marker you cut' },
  { key: 'overnight', name: 'Overnight', seconds: 900, time: '15 min', use: 'the shortest marker' },
] as const;
export type Quality = typeof QUALITY[number]['key'];
export const PRESETS: Record<Quality, number> = { quick: 30, production: 120, overnight: 900 };
/** "Production · 2 min". */
export const qualityText = (q: typeof QUALITY[number]): string => `${q.name} · ${q.time}`;
