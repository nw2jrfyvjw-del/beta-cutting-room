import { staticMode } from './static-mode';
import type { LabelKey } from './floor-i18n';
const HOME_SCREEN=9, LIBRARY_SCREEN=13, ORDER_SCREEN=14, REVISE_SCREEN=18, STYLE_SCREEN=12, QUICK_SCREEN=11, BATCH_SCREEN=15, STOCK_SCREEN=16;
export interface Screen { index: number; key: string; title: string; group: 'work' | 'design' | 'marker' | 'cutting' | 'reports'; icon: string; hash: string; titleKey?: string; listed?: false }
/** Screen indexes are fixed by existing modules: 0 editor, 1 plan, 2 compare, 3 help, 4 pattern, 5 digitize, 6 rolls,
 * 7 bundles, 8 floor, 9 home, 10 reports, 11 quick marker, 12 style flow, 13 library, 14 order, 15 batch markers, 16 stock.
 * Addresses (#/marker, #/pattern …) never change; #/order/<id> opens one order. */
export const SCREENS: Screen[] = [
  { index: HOME_SCREEN, key: 'home', title: 'Home', group: 'work', icon: 'home', hash: 'home' },
  { index: LIBRARY_SCREEN, key: 'library', title: 'Library', group: 'work', icon: 'library', hash: 'library' },
  { index: ORDER_SCREEN, key: 'order', title: 'Order', group: 'work', icon: 'file', hash: 'order' },
  { index: REVISE_SCREEN, key: 'revisions', title: 'Revisions and imports', group: 'work', icon: 'layers', hash: 'revisions' },
  { index: STYLE_SCREEN, key: 'make_style', title: 'Make a style', group: 'design', icon: 'style', hash: 'style' },
  { index: QUICK_SCREEN, key: 'quick', title: 'Photo to marker', group: 'design', icon: 'photo-marker', hash: 'quick' },
  // Formula patterns live in Style > Pattern (workspace9); this screen stays for Seamly2D import at #/pattern.
  { index: 4, key: 'pattern_import', title: 'Pattern import', group: 'design', icon: 'pattern', hash: 'pattern', listed: false },
  // C14-76: the browser edition cannot digitize (it needs the desktop app or a server); the name says so.
  { index: 5, key: 'digitize', title: staticMode() ? 'Digitize (desktop app)' : 'Digitize', group: 'design', icon: 'digitize', hash: 'digitize' },
  { index: 0, key: 'marker_files', title: 'Marker editor', group: 'marker', icon: 'marker', hash: 'marker', titleKey: 'editor' },
  { index: BATCH_SCREEN, key: 'batch', title: 'Batch markers', group: 'marker', icon: 'batch', hash: 'batch' },
  { index: 2, key: 'compare', title: 'Compare', group: 'marker', icon: 'compare', hash: 'compare' },
  { index: 1, key: 'cut_plan', title: 'Cut plan', group: 'cutting', icon: 'plan', hash: 'cut-plan' },
  { index: 6, key: 'rolls', title: 'Rolls', group: 'cutting', icon: 'rolls', hash: 'rolls' },
  { index: STOCK_SCREEN, key: 'stock', title: 'Stock', group: 'cutting', icon: 'layers', hash: 'stock' },
  { index: 8, key: 'cutting_floor', title: 'Cutting floor', group: 'cutting', icon: 'floor', hash: 'floor' },
  { index: 7, key: 'bundles', title: 'Bundles', group: 'cutting', icon: 'bundles', hash: 'bundles' },
  { index: 10, key: 'reports', title: 'Reports', group: 'reports', icon: 'reports', hash: 'reports' },
  { index: 3, key: 'help', title: 'Help', group: 'reports', icon: 'help', hash: 'help' },
];
