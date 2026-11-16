const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

/** `need`: the server permission the entry changes (`cancel_lay`, `put:order` …). On a shared job database a role
 * without it sees the entry greyed out with the reason (server/permissions.ts). */
export interface MenuEntry { label: string; keys?: string; disabled?: boolean; danger?: boolean; need?: string; run(): void }
export type MenuItems = Array<MenuEntry | 'separator'>;

let menu: HTMLElement | null = null, back: HTMLElement | null = null;
let guard: ((need: string) => string) | null = null, explainLocked: ((reason: string) => void) | null = null;
/** Set by the shared-server UI: the reason a permission is refused ('' when allowed), and how to say it. */
export function setMenuGuard(reasonFor: ((need: string) => string) | null, explain: ((reason: string) => void) | null = null): void {
  guard = reasonFor; explainLocked = explain;
}

/** Right-click menu (also Shift+F10 and the Menu key on a focused row). One at a time; Escape, Tab, a click outside
 * or scrolling closes it and focus returns to where it was. Items follow the WAI-ARIA menu pattern. */
export function openContextMenu(items: MenuItems, at: { x: number; y: number }, label = 'Actions'): void {
  closeContextMenu(false);
  back = document.activeElement as HTMLElement | null;
  menu = document.createElement('div');
  menu.className = 'context-menu'; menu.setAttribute('role', 'menu'); menu.setAttribute('aria-label', label);
  const locked = items.map(item => item !== 'separator' && item.need && guard ? guard(item.need) : '');
  menu.innerHTML = items.map((item, i) => item === 'separator' ? '<div role="separator" class="mb-sep"></div>'
    : `<button type="button" role="menuitem" class="mb-cmd${item.danger ? ' danger' : ''}${locked[i] ? ' perm-locked' : ''}" data-i="${i}" tabindex="-1"${item.disabled || locked[i] ? ' aria-disabled="true"' : ''}${locked[i] ? ` title="${esc(locked[i])}" data-perm-reason="${esc(locked[i])}"` : ''}><span class="mb-check" aria-hidden="true"></span><span class="mb-label">${esc(item.label)}${locked[i] ? `<span class="sr-only">. ${esc(locked[i])}</span>` : ''}</span>${item.keys ? `<span class="mb-keys" aria-hidden="true">${esc(item.keys)}</span>` : ''}</button>`).join('');
  document.body.append(menu);
  const r = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(at.x, innerWidth - r.width - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(at.y, innerHeight - r.height - 4))}px`;
  const buttons = Array.from(menu.querySelectorAll<HTMLButtonElement>('.mb-cmd'));
  buttons.find(b => b.getAttribute('aria-disabled') !== 'true')?.focus();
  menu.addEventListener('click', event => {
    const b = (event.target as Element).closest<HTMLButtonElement>('.mb-cmd'); if (!b) return;
    // A locked entry says why instead of acting (as a locked button does).
    if (b.dataset.permReason) { const reason = b.dataset.permReason; closeContextMenu(true); explainLocked?.(reason); return; }
    if (b.getAttribute('aria-disabled') === 'true') return;
    const item = items[Number(b.dataset.i)] as MenuEntry; closeContextMenu(true); item.run();
  });
  menu.addEventListener('keydown', event => {
    const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === 'ArrowDown') { event.preventDefault(); buttons[(i + 1) % buttons.length]?.focus(); }
    else if (event.key === 'ArrowUp') { event.preventDefault(); buttons[(i - 1 + buttons.length) % buttons.length]?.focus(); }
    else if (event.key === 'Home') { event.preventDefault(); buttons[0]?.focus(); }
    else if (event.key === 'End') { event.preventDefault(); buttons[buttons.length - 1]?.focus(); }
    else if (event.key === 'Escape') { event.preventDefault(); closeContextMenu(true); }
    else if (event.key === 'Tab') { event.preventDefault(); closeContextMenu(true); }
    else if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); (document.activeElement as HTMLButtonElement)?.click(); }
  });
}
export function closeContextMenu(restore: boolean): void {
  if (!menu) return;
  menu.remove(); menu = null;
  if (restore && back?.isConnected) back.focus();
  back = null;
}
document.addEventListener('pointerdown', event => { if (menu && !menu.contains(event.target as Node)) closeContextMenu(false); }, true);
window.addEventListener('blur', () => closeContextMenu(false));
document.addEventListener('scroll', () => closeContextMenu(false), true);

/** Where a keyboard-opened menu appears: under the focused element. */
export function menuPointFor(element: Element): { x: number; y: number } {
  const r = element.getBoundingClientRect();
  return { x: r.left + Math.min(24, r.width / 2), y: r.bottom - 2 };
}

let tip: HTMLElement | null = null, tipTimer = 0;
/** C14-73: the hover tip (title) of an element, shown after a long press on a touch screen, where nothing hovers. */
export function showTouchTip(text: string, at: { x: number; y: number }): void {
  hideTouchTip();
  tip = document.createElement('div');
  tip.className = 'touch-tip'; tip.setAttribute('role', 'tooltip'); tip.textContent = text;
  document.body.append(tip);
  const r = tip.getBoundingClientRect();
  tip.style.left = `${Math.max(4, Math.min(at.x - r.width / 2, innerWidth - r.width - 4))}px`;
  tip.style.top = `${at.y - r.height - 16 >= 4 ? at.y - r.height - 16 : Math.min(at.y + 24, innerHeight - r.height - 4)}px`;
  tipTimer = window.setTimeout(hideTouchTip, 5000);
}
export function hideTouchTip(): void { window.clearTimeout(tipTimer); tip?.remove(); tip = null; }

/** C14-73: on a touch screen a long press (about half a second without moving) opens the same menu as a right click,
 * where the browser does not do it by itself (iPad Safari, some tablets). Where there is no menu, it shows the
 * element's hover tip instead. The click that follows is dropped. */
export function installLongPress(root: Document | HTMLElement = document): void {
  let timer = 0, start: { x: number; y: number; target: EventTarget | null } | null = null, fired = false;
  const clear = () => { window.clearTimeout(timer); start = null; };
  root.addEventListener('pointerdown', event => {
    const e = event as PointerEvent;
    if (e.pointerType !== 'touch') return;
    hideTouchTip();
    fired = false; start = { x: e.clientX, y: e.clientY, target: e.target };
    timer = window.setTimeout(() => {
      if (!start?.target || !(start.target instanceof Element)) return;
      fired = true;
      const target = start.target, at = { x: start.x, y: start.y };
      const handled = !target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: at.x, clientY: at.y }));
      const titled = target.closest<HTMLElement>('[title]');
      if (!handled && titled?.title.trim()) showTouchTip(titled.title.trim(), at);
      start = null;
    }, 550);
  }, { passive: true });
  root.addEventListener('pointermove', event => { const e = event as PointerEvent; if (start && Math.hypot(e.clientX - start.x, e.clientY - start.y) > 10) clear(); }, { passive: true });
  for (const type of ['pointerup', 'pointercancel']) root.addEventListener(type, clear, { passive: true });
  // The browser's own long-press menu also arrives as "contextmenu": then ours is already open.
  root.addEventListener('contextmenu', () => window.clearTimeout(timer), { capture: true });
  root.addEventListener('click', event => { if (fired) { fired = false; event.preventDefault(); event.stopPropagation(); } }, { capture: true });
}
