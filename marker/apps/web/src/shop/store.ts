import type { BlockKind, Job, MarkerResult } from '@beta/marker-wasm';
import { initialState, type QuickState } from '../quick/state';

/** Shop data: plain values, saved on this phone after every change (patchy power: nothing is lost on a restart),
 * with an undo list in memory. Photos themselves are never saved; their pieces are. */
export type Flow = 'calc' | 'photo';
export type WidthUnit = 'inch' | 'cm';
export interface Cloth { widthMm: number | null; unit: WidthUnit; layers: number;
  /** Length of the cutting table (C12-11): no marker of a bigger order is longer than the table. Null: not asked yet. */
  tableMm?: number | null }
export interface CalcInput { block: BlockKind | null; sizes: string[]; qty: Record<string, number> }
export interface LayView { ratio: Record<string, number>; plies: number; lengthMm: number; job: Job; result: MarkerResult }
export interface ShopResult {
  flow: Flow;
  /** Garment block id (calc) or the pattern name (photo). */
  what: string; garments: number; widthMm: number; unit: WidthUnit;
  /** Cloth to buy, from Rust: plan total, or marker length plus the end allowance. */
  buyingRounded?: boolean;
  buyMm: number; endMm: number; lays: LayView[];
  shortfall: Record<string, number>; stopped: boolean; practice: boolean; at: string;
  /** The garment's other fabrics (C13-01): rib, lining or fusing, each with its own marker and its own cloth to buy.
   * `buyMm` above is the main fabric only. */
  extras?: ExtraFabric[];
}
/** One more fabric of the garment, worked out by Rust like the main fabric (same width, same table). */
export interface ExtraFabric { label: string; pieces: string[]; buyMm: number; lays: LayView[]; shortfall: Record<string, number> }
export interface ShopData {
  calc: CalcInput;
  cloth: Record<Flow, Cloth>;
  photo: QuickState;
  /** Garments to cut per size of the photographed pattern (no 99 limit, unlike the Quick Marker screen). */
  photoQty: Record<string, number>;
  /** The built-in sample photo is a full-size size M T-shirt pattern, read for real; its result says it is the sample's. */
  sample: boolean;
  result: ShopResult | null;
  guideSeen: boolean;
}
export const SHOP_KEY = 'beta-shop-v1';
export const defaultCloth = (): Cloth => ({ widthMm: null, unit: 'inch', layers: 2, tableMm: null });
export function initialData(): ShopData {
  return { calc: { block: null, sizes: [], qty: {} }, cloth: { calc: defaultCloth(), photo: defaultCloth() }, photo: initialState(), photoQty: {}, sample: false, result: null, guideSeen: false };
}

/** Garments in an order, whole and not negative. */
export function totalOf(qty: Record<string, number>): number {
  return Object.values(qty).reduce((sum, n) => sum + (Number.isFinite(n) && n > 0 ? Math.round(n) : 0), 0);
}
/** Up to this many garments, one marker holds the whole order on one layer (a tailor's job). Above it, the Rust
 * cut planner splits the order into lays and asks how many layers are cut at once. */
export const SMALL_ORDER = 10;
export const needsLayers = (qty: Record<string, number>): boolean => totalOf(qty) > SMALL_ORDER;
export const LAYER_CHOICES = [2, 10, 20, 40] as const;
/** Cutting table lengths a small unit has, in metres (C12-11). */
export const TABLE_CHOICES = [2, 3, 4, 6] as const;
/** Marker size limit for the planner: a shop table, not a factory table. */
export const MAX_GARMENTS_PER_MARKER = 6;
/** Extra cloth at each end of a layer, mm. */
export const END_ALLOWANCE_MM = 20;

interface Storeish { getItem(key: string): string | null; setItem(key: string, value: string): void; removeItem(key: string): void }
export interface ShopStore {
  readonly data: ShopData;
  /** `undoable: false` for bookkeeping (the guide was seen) that Undo should skip. */
  change(label: string, edit: (data: ShopData) => ShopData, undoable?: boolean): void;
  /** Revert the last change. Returns its label, or null when there is nothing to undo. */
  undo(): string | null;
  canUndo(): boolean;
  clear(): void;
  onChange(listener: () => void): void;
  /** False when the last save failed (storage full or blocked). */
  saved(): boolean;
}

/** Photos lose their scans when saved; their pieces stay. */
function forStorage(data: ShopData): ShopData {
  return { ...data, photo: { ...data.photo, photos: data.photo.photos.map(({ scan: _scan, ...rest }) => rest) } };
}
export function restore(raw: string | null): ShopData {
  const base = initialData();
  if (!raw) return base;
  try {
    const saved = JSON.parse(raw) as Partial<ShopData>;
    return {
      calc: { ...base.calc, ...saved.calc },
      cloth: { calc: { ...base.cloth.calc, ...saved.cloth?.calc }, photo: { ...base.cloth.photo, ...saved.cloth?.photo } },
      photo: saved.photo ? { ...base.photo, ...saved.photo, nest: base.photo.nest } : base.photo,
      photoQty: { ...saved.photoQty },
      sample: !!saved.sample,
      result: saved.result ?? null,
      guideSeen: !!saved.guideSeen,
    };
  } catch { return base; }
}

export function createStore(storage: Storeish | null, limit = 40): ShopStore {
  let raw: string | null = null;
  try { raw = storage?.getItem(SHOP_KEY) ?? null; } catch { /* blocked */ }
  let data = restore(raw), ok = true;
  const past: { data: ShopData; label: string }[] = [];
  const listeners: (() => void)[] = [];
  const persist = () => {
    try { storage?.setItem(SHOP_KEY, JSON.stringify(forStorage(data))); ok = true; } catch { ok = false; }
  };
  const notify = () => { for (const l of listeners) l(); };
  return {
    get data() { return data; },
    change(label, edit, undoable = true) {
      const next = edit(data);
      if (next === data) return;
      if (undoable) { past.push({ data, label }); if (past.length > limit) past.shift(); }
      data = next; persist(); notify();
    },
    undo() {
      const last = past.pop();
      if (!last) return null;
      data = last.data; persist(); notify();
      return last.label;
    },
    canUndo: () => past.length > 0,
    clear() { past.length = 0; data = initialData(); try { storage?.removeItem(SHOP_KEY); } catch { /* blocked */ } notify(); },
    onChange(listener) { listeners.push(listener); },
    saved: () => ok,
  };
}
