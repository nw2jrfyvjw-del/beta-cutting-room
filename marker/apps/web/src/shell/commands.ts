/** One list of commands for the whole app. The menu bar, the command palette (Ctrl+K), keyboard shortcuts, the
 * shortcut sheet (?) and screen actions all read it, so a command has one name, one key and one place to change.
 * Screens add their own commands with `addCommands`; `when` hides a command that does not apply now. */

export type MenuName = 'file' | 'edit' | 'view' | 'job' | 'marker' | 'cutting' | 'tools' | 'help';
export const MENUS: Array<{ name: MenuName; label: string; key: string }> = [
  { name: 'file', label: 'File', key: 'F' }, { name: 'edit', label: 'Edit', key: 'E' }, { name: 'view', label: 'View', key: 'V' },
  { name: 'job', label: 'Job', key: 'J' }, { name: 'marker', label: 'Marker', key: 'M' }, { name: 'cutting', label: 'Cutting', key: 'C' },
  { name: 'tools', label: 'Tools', key: 'T' }, { name: 'help', label: 'Help', key: 'H' },
];

export interface Command {
  id: string;
  label: string;
  /** Menu and group inside it (a separator shows between groups). No menu: palette and keys only. */
  menu?: MenuName;
  group?: string;
  /** Submenu label inside the menu (for example File > Export > PLT plotter file). */
  submenu?: string;
  /** Key shown in menus and the sheet, in the form the user presses: "Ctrl+K", "G then R", "?". */
  keys?: string;
  /** Key shown in menus only; the screen's own code handles it (Ctrl+Z in the marker canvas). */
  keysHint?: string;
  /** Words the palette also matches ("lay plan" finds Cut plan). */
  words?: string;
  icon?: string;
  /** Checked state for toggles (View > Explorer). */
  checked?: () => boolean;
  /** Shown only when this returns true (for example Undo only where a screen has history). */
  when?: () => boolean;
  /** Greyed out (shown, but not usable) when this returns true. */
  disabled?: () => boolean;
  run: () => void | Promise<void>;
}

const commands = new Map<string, Command>();
const listeners = new Set<() => void>();

export function addCommands(list: Command[]): void {
  for (const c of list) commands.set(c.id, c);
  listeners.forEach(fn => fn());
}
export function command(id: string): Command | undefined { return commands.get(id); }
export function removeCommands(ids: string[]): void { for (const id of ids) commands.delete(id); listeners.forEach(fn => fn()); }
export function allCommands(): Command[] { return [...commands.values()]; }
export function visible(c: Command): boolean { try { return !c.when || c.when(); } catch { return false; } }
export function enabled(c: Command): boolean { try { return visible(c) && !c.disabled?.(); } catch { return false; } }
export function onCommands(fn: () => void): void { listeners.add(fn); }

/** Run a command by id. Returns false when it does not exist or does not apply now. */
export function runCommand(id: string): boolean {
  const c = commands.get(id);
  if (!c || !enabled(c)) return false;
  void Promise.resolve().then(() => c.run()).catch(error => console.error(error));
  return true;
}

/** Commands of one menu, in their groups, in the order they were added. */
export function menuItems(menu: MenuName): Command[][] {
  const groups = new Map<string, Command[]>();
  for (const c of commands.values()) {
    if (c.menu !== menu || !visible(c)) continue;
    const g = c.group ?? '';
    if (!groups.has(g)) groups.set(g, []);
    groups.get(g)!.push(c);
  }
  return [...groups.values()];
}

/** Palette search: every word must match the label, its menu or its extra words. Label starts rank first. */
export function searchCommands(query: string, limit = 40): Command[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const hits: Array<{ c: Command; score: number }> = [];
  for (const c of commands.values()) {
    if (!visible(c)) continue;
    const label = c.label.toLowerCase();
    const hay = `${label} ${c.menu ?? ''} ${c.submenu ?? ''} ${c.words ?? ''}`.toLowerCase();
    if (!words.every(w => hay.includes(w))) continue;
    const score = !words.length ? 0 : label.startsWith(words[0]!) ? 0 : label.includes(words[0]!) ? 1 : 2;
    hits.push({ c, score });
  }
  return hits.sort((a, b) => a.score - b.score).slice(0, limit).map(h => h.c);
}

/** Key text for screen readers and the aria-keyshortcuts attribute ("Control+K"). Sequences ("G then R") have none. */
export function ariaKeys(keys?: string): string | undefined {
  if (!keys || keys.includes(' then ')) return undefined;
  return keys.replace(/\bCtrl\b/g, 'Control');
}
