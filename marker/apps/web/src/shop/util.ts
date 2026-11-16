import type { ShopResult, ShopStore } from './store';
import { t } from './i18n';

/** Types shared by the Shop screens. */
export interface View {
  title: string;
  html: string;
  /** Wire the screen after it is in the page. */
  bind?(root: HTMLElement): void;
  /** The step before this one, for the Back arrow when there is no history (a reload or a shared link). */
  parent?: string;
  /** Hide the Undo button (screens with nothing to undo, like a running search). */
  noUndo?: boolean;
}
export type Route = (ctx: ShopContext, rest: string[]) => View | { redirect: string };
export interface ShopContext {
  store: ShopStore;
  go(route: string, replace?: boolean): void;
  render(): void;
  toast(text: string, undo?: boolean): void;
  esc(value: unknown): string;
}
export const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));


/** What a result is for: the garment name (calculator) or the pattern name (photo). */
export const whatName = (r: Pick<ShopResult, 'flow' | 'what'>): string => r.flow === 'calc' ? t(`g_${r.what}`) : r.what === 'sample' ? t('sample_name') : r.what || t('your_pattern');
