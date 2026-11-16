import { icon } from '../icons';
import { jobDb } from '../library/jobdb';
import { searchCommands, runCommand, type Command } from './commands';

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

export interface PaletteHost {
  prepareSearch?(query: string): boolean;
  openOrder(id: string): void;
  openStyle(id: string): void;
  openMarker(id: string): void;
  openLay(id: string): void;
  openRoll(id: string): void;
}
interface Hit { kind: 'command' | 'order' | 'style' | 'marker' | 'lay' | 'roll'; id: string; title: string; detail: string; keys?: string; icon: string; run(): void }

/** Command palette and global search in one box (Ctrl+K, or the search field in the header).
 * Typing finds commands, screens and records of the job database (orders, styles, markers, lays, rolls).
 * Combobox + listbox pattern: Up/Down move, Enter runs, Escape closes; focus returns where it was. */
export function installPalette(host: PaletteHost): { open(query?: string): void; dispose(): void } {
  document.body.insertAdjacentHTML('beforeend', `<dialog id="palette" class="palette" aria-label="Search and commands">
    <div class="palette-box"><span class="palette-icon">${icon('search')}</span>
      <input id="palette-input" aria-label="Search records and commands" type="text" role="combobox" aria-expanded="true" aria-controls="palette-list" aria-autocomplete="list" autocomplete="off" spellcheck="false" placeholder="Search orders, styles, markers, rolls or type a command…">
      <kbd>Esc</kbd></div>
    <ul id="palette-list" role="listbox" aria-label="Results"></ul>
    <p class="palette-foot" id="palette-foot"><span><kbd>↑</kbd><kbd>↓</kbd> move</span><span><kbd>Enter</kbd> open</span><span><kbd>Esc</kbd> close</span><span id="palette-count" aria-live="polite"></span></p></dialog>`);
  const dialog = document.getElementById('palette') as HTMLDialogElement;
  const input = document.getElementById('palette-input') as HTMLInputElement;
  const list = document.getElementById('palette-list')!;
  const count = document.getElementById('palette-count')!;
  let hits: Hit[] = [], active = 0, back: HTMLElement | null = null;

  function records(q: string): Hit[] {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return [];
    const match = (...parts: unknown[]) => { const hay = parts.join(' ').toLowerCase(); return words.every(w => hay.includes(w)); };
    const out: Hit[] = [];
    for (const o of jobDb.orders()) { const s = jobDb.style(o.styleId); if (match(o.po, o.buyer, s?.name, o.colours.join(' '), o.status, jobDb.progress(o.id).stage, 'order')) out.push({ kind: 'order', id: o.id, title: `${o.po} · ${s?.name ?? ''}`, detail: `Order · ${o.buyer || 'no buyer'} · delivery ${o.due} · ${jobDb.progress(o.id).stage.replace(/_/g, " ")}`, icon: 'file', run: () => host.openOrder(o.id) }); }
    for (const s of jobDb.styles()) if (match(s.id, s.name, 'style')) out.push({ kind: 'style', id: s.id, title: s.name, detail: `Style · ${s.pieces} pieces · ${s.status}`, icon: 'style', run: () => host.openStyle(s.id) });
    for (const m of jobDb.markers()) if (match(m.name, m.orderId, 'marker')) out.push({ kind: 'marker', id: m.id, title: m.name, detail: `Marker · ${jobDb.order(m.orderId)?.po ?? ''} · ${(m.lengthMm / 1000).toFixed(2)} m · ${(m.efficiency * 100).toFixed(1)} %`, icon: 'marker', run: () => host.openMarker(m.id) });
    for (const l of jobDb.lays()) if (match(l.id, jobDb.order(l.orderId)?.po, l.colour, l.status, 'lay')) out.push({ kind: 'lay', id: l.id, title: l.id, detail: `Lay · ${jobDb.order(l.orderId)?.po ?? ''} · ${l.colour} · ${l.plies} plies · ${l.status.replace(/_/g, " ")}`, icon: 'plan', run: () => host.openLay(l.id) });
    for (const r of jobDb.rolls()) if (match(r.id, r.lot, r.dyeLot, r.shade, 'roll')) out.push({ kind: 'roll', id: r.id, title: r.id, detail: `Roll · lot ${r.lot} · shade ${r.shade} · ${r.lengthM} m · ${r.status}`, icon: 'rolls', run: () => host.openRoll(r.id) });
    return out.slice(0, 30);
  }
  const fromCommand = (c: Command): Hit => ({ kind: 'command', id: c.id, title: c.label, detail: [c.menu ? c.menu[0]!.toUpperCase() + c.menu.slice(1) : '', c.submenu ?? ''].filter(Boolean).join(' › '), keys: c.keys, icon: c.icon ?? 'arrow-right', run: () => { runCommand(c.id); } });

  function render(): void {
    const q = input.value.trim();
    if(host.prepareSearch?.(q)){hits=[];list.setAttribute('role','status');list.removeAttribute('aria-label');list.textContent='Opening search and commands...';input.setAttribute('aria-expanded','false');input.removeAttribute('aria-activedescendant');count.textContent='';return;}
    const source=jobDb.source(),waiting=!!q&&!source.ready,unavailable=!!q&&source.ready&&!source.live;
    const empty=waiting?'Opening the job database...':unavailable?'Saved records are not available. Check the database status.':'Nothing found for '+q+'.';
    hits = [...records(q), ...searchCommands(q, q ? 30 : 24).map(fromCommand)];
    active = Math.min(active, Math.max(0, hits.length - 1));
    let last = '';
    list.innerHTML = hits.map((h, i) => {
      const group = h.kind === 'command' ? 'Commands' : 'Job database';
      const head = group !== last ? `<li role="presentation" class="palette-group">${group}</li>` : ''; last = group;
      return `${head}<li role="option" id="palette-opt-${i}" data-i="${i}" aria-selected="${i === active}" class="palette-item">${icon(h.icon)}<span class="palette-title">${esc(h.title)}</span><span class="palette-detail">${esc(h.detail)}</span>${h.keys ? `<kbd>${esc(h.keys)}</kbd>` : ''}</li>`;
    }).join('') || '<li role="presentation" class="palette-empty">'+esc(empty)+'</li>';
    list.setAttribute('role', hits.length ? 'listbox' : 'status');
    list.toggleAttribute('aria-label', !!hits.length);
    if(hits.length) list.setAttribute('aria-label','Results');
    input.setAttribute('aria-expanded', String(!!hits.length));
    input.setAttribute('aria-activedescendant', hits.length ? `palette-opt-${active}` : '');
    count.textContent = waiting?'Opening records...':unavailable?'Saved records unavailable':q ? `${hits.length} result${hits.length === 1 ? '' : 's'}` : '';
  }
  function move(to: number): void {
    if (!hits.length) return;
    active = (to + hits.length) % hits.length;
    list.querySelectorAll('[role=option]').forEach(o => o.setAttribute('aria-selected', String(Number((o as HTMLElement).dataset.i) === active)));
    input.setAttribute('aria-activedescendant', `palette-opt-${active}`);
    document.getElementById(`palette-opt-${active}`)?.scrollIntoView({ block: 'nearest' });
  }
  function choose(i: number): void { const h = hits[i]; if (!h) return; dialog.close(); h.run(); }
  input.addEventListener('input', () => { active = 0; render(); });
  input.addEventListener('keydown', event => {
    if (event.key === 'ArrowDown') { event.preventDefault(); move(active + 1); }
    else if (event.key === 'ArrowUp') { event.preventDefault(); move(active - 1); }
    else if (event.key === 'PageDown') { event.preventDefault(); move(Math.min(hits.length - 1, active + 8)); }
    else if (event.key === 'PageUp') { event.preventDefault(); move(Math.max(0, active - 8)); }
    else if (event.key === 'Enter') { event.preventDefault(); choose(active); }
  });
  list.addEventListener('click', event => { const li = (event.target as Element).closest<HTMLElement>('[role=option]'); if (li) choose(Number(li.dataset.i)); });
  list.addEventListener('pointermove', event => { const li = (event.target as Element).closest<HTMLElement>('[role=option]'); if (li && Number(li.dataset.i) !== active) move(Number(li.dataset.i)); });
  dialog.addEventListener('click', event => { if (event.target === dialog) dialog.close(); });
  // C14-72: browser Back (or a link) while the palette is open closes it; it never stays over another screen.
  const closeOnNavigation = () => { if (dialog.open) dialog.close(); };
  for (const type of ['popstate', 'hashchange']) window.addEventListener(type, closeOnNavigation);
  dialog.addEventListener('close', () => { if (back?.isConnected) back.focus(); back = null; });
  const offDb=jobDb.onChange(()=>{if(dialog.open)render();});
  return {
    dispose() { offDb(); for (const type of ['popstate', 'hashchange']) window.removeEventListener(type, closeOnNavigation); dialog.remove(); },
    open(query = '') {
      if (dialog.open) { input.select(); return; }
      back = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : document.getElementById('global-search');
      input.value = query; active = 0; render(); dialog.showModal(); input.focus(); input.select();
    },
  };
}
