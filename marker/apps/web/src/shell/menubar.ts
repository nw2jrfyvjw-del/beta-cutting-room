import { ariaKeys, enabled, MENUS, menuItems, onCommands, runCommand, type Command, type MenuName } from './commands';

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

/** Desktop-style menu bar (WAI-ARIA menubar pattern). F10 focuses it; Left/Right move between menus; Down, Enter or
 * Space open a menu; Up/Down move in it; Right opens a submenu; Escape closes; a letter jumps to the next item.
 * Menus are rebuilt from the command list each time they open, so they always show what applies to this screen. */
export function installMenubar(bar: HTMLElement): { focus(): void; close(): void } {
  bar.setAttribute('role', 'menubar');
  bar.setAttribute('aria-label', 'Main menu');
  bar.innerHTML = MENUS.map((m, i) => `<div class="mb-item"><button type="button" class="mb-top" role="menuitem" id="mb-${m.name}" data-menu="${m.name}" aria-haspopup="menu" aria-expanded="false" tabindex="${i ? -1 : 0}"><span data-floor-label="menu_${m.name}">${esc(m.label)}</span></button><div class="mb-menu" role="menu" id="mb-menu-${m.name}" aria-labelledby="mb-${m.name}" hidden></div></div>`).join('');
  const tops = Array.from(bar.querySelectorAll<HTMLButtonElement>('.mb-top'));
  let open: MenuName | null = null;
  let returnFocus: HTMLElement | null = null;

  const item = (c: Command): string => {
    const on = enabled(c), checked = c.checked?.();
    const shown = c.keys ?? c.keysHint, keys = shown ? `<span class="mb-keys" aria-hidden="true">${esc(shown)}</span>` : '';
    const role = c.checked ? 'menuitemcheckbox' : 'menuitem';
    const aria = ariaKeys(shown);
    return `<button type="button" role="${role}" class="mb-cmd" data-command="${esc(c.id)}" tabindex="-1"${on ? '' : ' aria-disabled="true"'}${c.checked ? ` aria-checked="${!!checked}"` : ''}${aria ? ` aria-keyshortcuts="${esc(aria)}"` : ''}><span class="mb-check" aria-hidden="true">${checked ? '✓' : ''}</span><span class="mb-label">${esc(c.label)}</span>${keys}</button>`;
  };
  function render(name: MenuName): HTMLElement {
    const panel = bar.querySelector<HTMLElement>(`#mb-menu-${name}`)!;
    const groups = menuItems(name);
    panel.innerHTML = groups.map(group => {
      // Items with a submenu label are collected into one submenu entry.
      const plain = group.filter(c => !c.submenu), subs = new Map<string, Command[]>();
      group.filter(c => c.submenu).forEach(c => { if (!subs.has(c.submenu!)) subs.set(c.submenu!, []); subs.get(c.submenu!)!.push(c); });
      const subHtml = [...subs].map(([label, list], i) => `<div class="mb-sub"><button type="button" role="menuitem" class="mb-cmd mb-subtop" aria-haspopup="menu" aria-expanded="false" tabindex="-1" id="mb-sub-${name}-${i}"><span class="mb-check" aria-hidden="true"></span><span class="mb-label">${esc(label)}</span><span class="mb-keys mb-arrow" aria-hidden="true">›</span></button><div class="mb-menu mb-submenu" role="menu" aria-labelledby="mb-sub-${name}-${i}" hidden>${list.map(item).join('')}</div></div>`).join('');
      return `<div role="group" class="mb-group">${plain.map(item).join('')}${subHtml}</div>`;
    }).join('<div role="separator" class="mb-sep"></div>') || '<p class="mb-empty">Nothing here on this screen.</p>';
    return panel;
  }
  const items = (menu: HTMLElement): HTMLButtonElement[] => Array.from(menu.querySelectorAll<HTMLButtonElement>(':scope > .mb-group > .mb-cmd, :scope > .mb-group > .mb-sub > .mb-cmd'));
  function openMenu(name: MenuName, focusFirst: boolean): void {
    if (open && open !== name) closeMenus(false);
    if (!returnFocus && !bar.contains(document.activeElement)) returnFocus = document.activeElement as HTMLElement | null;
    const panel = render(name), top = bar.querySelector<HTMLButtonElement>(`#mb-${name}`)!;
    panel.hidden = false; top.setAttribute('aria-expanded', 'true'); open = name;
    tops.forEach(t => t.tabIndex = t === top ? 0 : -1);
    if (focusFirst) items(panel)[0]?.focus(); else top.focus();
  }
  function closeSubs(menu: ParentNode): void { menu.querySelectorAll<HTMLElement>('.mb-submenu').forEach(s => { s.hidden = true; s.previousElementSibling?.setAttribute('aria-expanded', 'false'); }); }
  function closeMenus(restore: boolean): void {
    if (!open) return;
    const top = bar.querySelector<HTMLButtonElement>(`#mb-${open}`)!;
    const panel = bar.querySelector<HTMLElement>(`#mb-menu-${open}`)!;
    panel.hidden = true; closeSubs(panel); top.setAttribute('aria-expanded', 'false'); open = null;
    if (restore) { (returnFocus?.isConnected ? returnFocus : top).focus(); }
    returnFocus = null;
  }
  function activate(button: HTMLButtonElement): void {
    if (button.classList.contains('mb-subtop')) { openSub(button, true); return; }
    if (button.getAttribute('aria-disabled') === 'true') return;
    const id = button.dataset.command!;
    closeMenus(true);
    runCommand(id);
  }
  function openSub(button: HTMLButtonElement, focus: boolean): void {
    const sub = button.nextElementSibling as HTMLElement;
    closeSubs(button.closest('.mb-menu')!);
    sub.hidden = false; button.setAttribute('aria-expanded', 'true');
    if (focus) sub.querySelector<HTMLButtonElement>('.mb-cmd')?.focus();
  }

  bar.addEventListener('click', event => {
    const target = event.target as Element;
    const top = target.closest<HTMLButtonElement>('.mb-top');
    if (top) { const name = top.dataset.menu as MenuName; if (open === name) closeMenus(false); else openMenu(name, false); return; }
    const cmd = target.closest<HTMLButtonElement>('.mb-cmd');
    if (cmd) activate(cmd);
  });
  // Moving the pointer across the bar while a menu is open switches menus, like a desktop application.
  bar.addEventListener('pointerover', event => {
    const top = (event.target as Element).closest<HTMLButtonElement>('.mb-top');
    if (top && open && open !== top.dataset.menu) openMenu(top.dataset.menu as MenuName, false);
    const sub = (event.target as Element).closest<HTMLButtonElement>('.mb-subtop');
    if (sub) openSub(sub, false);
  });
  bar.addEventListener('keydown', event => {
    const target = event.target as HTMLElement;
    const top = target.closest<HTMLButtonElement>('.mb-top');
    const at = tops.indexOf(top ?? bar.querySelector<HTMLButtonElement>(`#mb-${open}`)!);
    const move = (d: number) => { const next = tops[(at + d + tops.length) % tops.length]!; if (open) openMenu(next.dataset.menu as MenuName, !top); else { tops.forEach(t => t.tabIndex = -1); next.tabIndex = 0; next.focus(); } };
    if (top) {
      if (event.key === 'ArrowRight') { event.preventDefault(); move(1); }
      else if (event.key === 'ArrowLeft') { event.preventDefault(); move(-1); }
      else if (['ArrowDown', 'Enter', ' '].includes(event.key)) { event.preventDefault(); openMenu(top.dataset.menu as MenuName, true); }
      else if (event.key === 'ArrowUp') { event.preventDefault(); openMenu(top.dataset.menu as MenuName, false); const list = items(bar.querySelector<HTMLElement>(`#mb-menu-${top.dataset.menu}`)!); list[list.length - 1]?.focus(); }
      else if (event.key === 'Escape') { event.preventDefault(); if (open) closeMenus(false); else { (returnFocus ?? document.getElementById('content'))?.focus(); returnFocus = null; } }
      return;
    }
    const cmd = target.closest<HTMLButtonElement>('.mb-cmd'); if (!cmd) return;
    const menu = cmd.closest<HTMLElement>('.mb-menu')!, list = items(menu), i = list.indexOf(cmd), inSub = menu.classList.contains('mb-submenu');
    if (event.key === 'ArrowDown') { event.preventDefault(); list[(i + 1) % list.length]?.focus(); }
    else if (event.key === 'ArrowUp') { event.preventDefault(); list[(i - 1 + list.length) % list.length]?.focus(); }
    else if (event.key === 'Home') { event.preventDefault(); list[0]?.focus(); }
    else if (event.key === 'End') { event.preventDefault(); list[list.length - 1]?.focus(); }
    else if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); activate(cmd); }
    else if (event.key === 'ArrowRight') { event.preventDefault(); if (cmd.classList.contains('mb-subtop')) openSub(cmd, true); else move(1); }
    else if (event.key === 'ArrowLeft') { event.preventDefault(); if (inSub) { const up = menu.previousElementSibling as HTMLButtonElement; menu.hidden = true; up.setAttribute('aria-expanded', 'false'); up.focus(); } else move(-1); }
    else if (event.key === 'Escape') { event.preventDefault(); if (inSub) { const up = menu.previousElementSibling as HTMLButtonElement; menu.hidden = true; up.setAttribute('aria-expanded', 'false'); up.focus(); } else closeMenus(true); }
    else if (event.key === 'Tab') closeMenus(false);
    else if (/^[a-z0-9]$/i.test(event.key) && !event.ctrlKey && !event.altKey && !event.metaKey) {
      const k = event.key.toLowerCase(), order = [...list.slice(i + 1), ...list.slice(0, i + 1)];
      order.find(b => b.querySelector('.mb-label')?.textContent?.trim().toLowerCase().startsWith(k))?.focus();
    }
  });
  document.addEventListener('pointerdown', event => { if (open && !bar.contains(event.target as Node)) closeMenus(false); });
  window.addEventListener('blur', () => closeMenus(false));
  // A menu that is open when the command list changes is redrawn in place.
  onCommands(() => { if (open) render(open).hidden = false; });
  return {
    focus() { if (!returnFocus) returnFocus = document.activeElement as HTMLElement | null; const first = tops.find(t => t.tabIndex === 0) ?? tops[0]!; first.focus(); },
    close() { closeMenus(false); },
  };
}
