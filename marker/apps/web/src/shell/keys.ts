import { allCommands, enabled, runCommand, type Command } from './commands';

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

/** Keyboard shortcuts from the command list. A command's `keys` is the text people read ("Ctrl+K", "G then R", "?").
 * Single keys and sequences work only outside text fields, drawing canvases and open dialogs; Ctrl/Alt chords work
 * everywhere except inside dialogs. */
const TEXT = 'input:not([type=checkbox]):not([type=radio]):not([type=button]), textarea, select, [contenteditable=""], [contenteditable=true]';
const OWN_KEYS = 'svg, canvas, [role=application], [role=grid], [role=tree], [role=menu], [role=menubar], [role=listbox], .palette, .context-menu';

export function keyName(event: KeyboardEvent): string {
  const parts: string[] = [];
  if (event.ctrlKey || event.metaKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  const k = event.key.length === 1 ? event.key.toUpperCase() : event.key;
  // Shift is part of printable characters ("?"); name it only for letters, digits and named keys.
  if (event.shiftKey && (event.key.length > 1 || /[A-Z0-9]/i.test(event.key))) parts.push('Shift');
  parts.push(k === ' ' ? 'Space' : k);
  return parts.join('+');
}

export function installKeys(signal?: AbortSignal): void {
  let pending: string | null = null, timer = 0;
  const byKeys = (): Map<string, Command> => {
    const map = new Map<string, Command>();
    for (const c of allCommands()) if (c.keys) for (const k of c.keys.split(' or ')) map.set(k.trim().toUpperCase(), c);
    return map;
  };
  document.addEventListener('keydown', event => {
    if (event.defaultPrevented || event.isComposing) return;
    const target = event.target as Element | null;
    if (target?.closest('dialog[open]') && !target.closest('#shortcuts-dialog')) return;
    const name = keyName(event).toUpperCase();
    const chord = event.ctrlKey || event.metaKey || event.altKey || /^F\d+$/.test(event.key);
    const typing = !!target?.closest(TEXT);
    const own = !!target?.closest(OWN_KEYS);
    const map = byKeys();
    if (chord) {
      // Ctrl+Z / Ctrl+Y / Ctrl+A in a text field belong to the field.
      if (typing && ['CTRL+Z', 'CTRL+Y', 'CTRL+A', 'CTRL+SHIFT+Z', 'CTRL+C', 'CTRL+V', 'CTRL+X'].includes(name)) return;
      const c = map.get(name);
      if (c && enabled(c)) { event.preventDefault(); runCommand(c.id); }
      return;
    }
    if (typing || own) return;
    if (pending) {
      const c = map.get(`${pending} THEN ${name}`);
      pending = null; window.clearTimeout(timer);
      if (c && enabled(c)) { event.preventDefault(); runCommand(c.id); }
      return;
    }
    if ([...map.keys()].some(k => k.startsWith(`${name} THEN `))) { pending = name; timer = window.setTimeout(() => { pending = null; }, 1200); event.preventDefault(); return; }
    const c = map.get(name);
    if (c && enabled(c)) { event.preventDefault(); runCommand(c.id); }
  }, { signal });
  signal?.addEventListener('abort', () => window.clearTimeout(timer), { once: true });
}

/** Screen keys that live in a screen's own code (canvas tools), listed in the sheet next to the commands. */
const SCREEN_KEYS: Array<{ screen: string; keys: string; label: string }> = [
  { screen: 'Marker editor (canvas focused)', keys: 'R', label: 'Next allowed rotation' },
  { screen: 'Marker editor (canvas focused)', keys: 'L', label: 'Lock or unlock the piece' },
  { screen: 'Marker editor (canvas focused)', keys: 'Arrows', label: 'Nudge the selection (Shift: 10 mm)' },
  { screen: 'Marker editor (canvas focused)', keys: 'Alt+Arrows', label: 'Bump to contact' },
  { screen: 'Marker editor (canvas focused)', keys: '0 or = or −', label: 'Fit, zoom in, zoom out' },
  { screen: 'Marker editor (canvas focused)', keys: '?', label: 'Canvas key help' },
  { screen: 'Tables', keys: '↑ ↓ Home End', label: 'Move between rows' },
  { screen: 'Tables', keys: 'Space', label: 'Select or clear the row' },
  { screen: 'Tables', keys: 'Shift+↑ or Shift+↓', label: 'Extend the selection' },
  { screen: 'Tables', keys: 'Ctrl+A', label: 'Select all rows' },
  { screen: 'Tables', keys: 'Enter', label: 'Open the row' },
  { screen: 'Tables', keys: 'Shift+F10', label: 'Row menu' },
  { screen: 'Explorer', keys: '← →', label: 'Close or open a branch' },
  { screen: 'Menus', keys: 'F10', label: 'Go to the menu bar' },
];

/** The "?" sheet: every shortcut, grouped by menu, from the same command list. */
export function shortcutSheet(): HTMLDialogElement {
  let dialog = document.getElementById('shortcuts-dialog') as HTMLDialogElement | null;
  if (!dialog) {
    document.body.insertAdjacentHTML('beforeend', '<dialog id="shortcuts-dialog" class="shortcuts" aria-labelledby="shortcuts-title"><div class="dialog-body"><div class="sheet-head"><h2 id="shortcuts-title">Keyboard shortcuts</h2><button type="button" class="small" data-close-sheet>Close</button></div><div id="shortcuts-body" class="sheet-grid"></div></div></dialog>');
    dialog = document.getElementById('shortcuts-dialog') as HTMLDialogElement;
    dialog.querySelector('[data-close-sheet]')!.addEventListener('click', () => dialog!.close());
    dialog.addEventListener('click', event => { if (event.target === dialog) dialog!.close(); });
  }
  const groups = new Map<string, Array<{ keys: string; label: string }>>();
  const add = (group: string, keys: string, label: string) => { if (!groups.has(group)) groups.set(group, []); groups.get(group)!.push({ keys, label }); };
  for (const c of allCommands()) { const k = c.keys ?? c.keysHint; if (k) add(c.menu ? c.menu[0]!.toUpperCase() + c.menu.slice(1) : 'General', k, c.label); }
  for (const k of SCREEN_KEYS) add(k.screen, k.keys, k.label);
  const kbd = (keys: string) => keys.split(' or ').map(alt => alt.split(' then ').map(part => part.split('+').map(k => `<kbd>${esc(k)}</kbd>`).join('+')).join(' then ')).join(' or ');
  dialog.querySelector('#shortcuts-body')!.innerHTML = [...groups].map(([group, list]) => `<section><h3>${esc(group)}</h3><dl>${list.map(i => `<dt>${kbd(i.keys)}</dt><dd>${esc(i.label)}</dd>`).join('')}</dl></section>`).join('');
  return dialog;
}
