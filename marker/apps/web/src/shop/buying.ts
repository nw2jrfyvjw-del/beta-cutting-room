import type { ShopResult } from './store';

/** Apply Rust's buying minimum to a result saved by an older version, including extra fabrics. */
export function normalizeBuying(result: ShopResult, round: (mm: number) => number): ShopResult {
  return { ...result, buyMm: round(result.buyMm), buyingRounded: true,
    ...(result.extras ? { extras: result.extras.map(extra => ({ ...extra, buyMm: round(extra.buyMm) })) } : {}) };
}
