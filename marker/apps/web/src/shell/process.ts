import { find } from '../screens';

/** One production process for the whole app:
 *   Style > Pattern > Grade > Marker > Cut plan > Rolls > Spread > Cut > Bundles > Sewing
 * The Style flow's own steps sit inside it (Style, Pattern, Grade are main steps; Lay, Gaps, Stripes, Marker and Cut
 * files are sub-steps of Marker). The bar is drawn by the shell; a screen tells it where the user is through a
 * `ProcessHost` (registerProcessHost). Screens without a host use the default mapping below. */

export type ProcessKey = 'style' | 'pattern' | 'grade' | 'marker' | 'cut_plan' | 'rolls' | 'spread' | 'cut' | 'bundles' | 'sewing';
export interface ProcessStep { key: ProcessKey; label: string; hint: string; screen: number; floorPage?: string }
export interface ProcessSub { key: string; label: string; current?: boolean; done?: boolean; disabled?: boolean }
export interface ProcessHost {
  /** The main step the screen is at now, or null when this screen is not part of the process. */
  current(): ProcessKey | null;
  /** Sub-steps shown under the current main step (Style flow inside Marker: Lay, Gaps, Stripes, Marker, Cut files). */
  substeps?(): ProcessSub[];
  /** Go to a main step or a sub-step from this screen. Return false to let the shell open the step's screen. */
  go?(key: string): boolean;
  /** Main steps that are done for the current job (shown with a tick). */
  done?(): ProcessKey[];
}

export const STYLE_SCREEN_INDEX = 12;
export const PROCESS: ProcessStep[] = [
  { key: 'style', label: 'Style', hint: 'Name the style, choose sizes and a block.', screen: STYLE_SCREEN_INDEX },
  { key: 'pattern', label: 'Pattern', hint: 'Draft or import the pattern pieces.', screen: STYLE_SCREEN_INDEX },
  { key: 'grade', label: 'Grade', hint: 'Grade the pieces to every size.', screen: STYLE_SCREEN_INDEX },
  { key: 'marker', label: 'Marker', hint: 'Nest the pieces across the fabric width.', screen: 0 },
  { key: 'cut_plan', label: 'Cut plan', hint: 'Split the order into lays and plies.', screen: 1 },
  { key: 'rolls', label: 'Rolls', hint: 'Inspect cloth and group shades.', screen: 6 },
  { key: 'spread', label: 'Spread', hint: 'Release a lay with its rolls.', screen: 8, floorPage: 'spreading' },
  { key: 'cut', label: 'Cut', hint: 'Record what was cut.', screen: 8, floorPage: 'tracking' },
  { key: 'bundles', label: 'Bundles', hint: 'Number parts and print tickets.', screen: 7 },
  { key: 'sewing', label: 'Sewing', hint: 'Issue bundles to sewing lines.', screen: 8, floorPage: 'sewing' },
];

const hosts = new Map<number, ProcessHost>();
export function registerProcessHost(screen: number, host: ProcessHost): void { hosts.set(screen, host); refreshProcess(); }
export function processHost(screen: number): ProcessHost | undefined { return hosts.get(screen) ?? defaults.get(screen); }
/** Ask the shell to redraw the process bar (after a step change inside a screen). */
export function refreshProcess(): void { window.dispatchEvent(new Event('beta-process')); }

/** Style flow steps as sub-steps (labels come from the Style flow's own buttons). */
const STYLE_SUBSTEPS = ['lay', 'gaps', 'stripes', 'marker', 'cut'];
const styleStep = (): string | undefined => find<HTMLElement>('[data-st-step][aria-current=step]')?.dataset.stStep;
const styleButton = (key: string) => find<HTMLButtonElement>(`#st-step-${key}`);
export const BATCH_SCREEN_INDEX = 15;
function markerHost(screen: number): ProcessHost {
  const subs: Array<{ key: string; label: string; screen: number }> = [{ key: 'marker_editor', label: 'Marker editor', screen: 0 }, { key: 'marker_batch', label: 'Batch markers', screen: BATCH_SCREEN_INDEX }];
  return {
    current: () => 'marker',
    substeps: () => subs.map(s => ({ key: s.key, label: find<HTMLElement>(`[data-screen="${s.screen}"] .nav-label`)?.textContent?.trim() || s.label, current: s.screen === screen })),
    go(key) {
      const s = subs.find(x => x.key === key); if (!s) return false;
      if (s.screen !== screen) find<HTMLButtonElement>(`[data-screen="${s.screen}"]`)?.click();
      return true;
    },
  };
}
const defaults = new Map<number, ProcessHost>([
  [STYLE_SCREEN_INDEX, {
    current() { const s = styleStep() ?? 'style'; return s === 'style' || s === 'pattern' || s === 'grade' ? s : 'marker'; },
    substeps() {
      const s = styleStep() ?? 'style';
      if (!STYLE_SUBSTEPS.includes(s)) return [];
      const at = STYLE_SUBSTEPS.indexOf(s);
      return STYLE_SUBSTEPS.map((key, i) => {
        const b = styleButton(key);
        return { key, label: b?.querySelector('.step-name')?.textContent?.trim() || key, current: key === s, done: i < at, disabled: b?.getAttribute('aria-disabled') === 'true' };
      });
    },
    go(key) {
      const target = key === 'marker' ? 'lay' : key;
      if (!['style', 'pattern', 'grade', ...STYLE_SUBSTEPS].includes(target)) return false;
      const b = styleButton(target); if (!b) return false;
      b.click(); return true;
    },
    done() { const order = ['style', 'pattern', 'grade']; const s = styleStep() ?? 'style'; const at = order.indexOf(s); return (at < 0 ? order : order.slice(0, at)) as ProcessKey[]; },
  }],
  // Marker step: the marker workspace and the batch queue are its two sub-steps.
  [0, markerHost(0)],
  [BATCH_SCREEN_INDEX, markerHost(BATCH_SCREEN_INDEX)],
  [4, { current: () => 'pattern' }],
  [5, { current: () => 'pattern' }],
  [11, { current: () => 'pattern' }],
  [1, { current: () => 'cut_plan' }],
  [6, { current: () => 'rolls' }],
  [7, { current: () => 'bundles' }],
  [8, { current() { const page = find<HTMLElement>('[data-floor-page][aria-pressed=true]')?.dataset.floorPage; return page === 'spreading' ? 'spread' : page === 'tracking' || page === 'recuts' ? 'cut' : page === 'sewing' ? 'sewing' : null; } }],
]);
