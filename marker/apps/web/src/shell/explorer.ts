import { statusLabel } from '../status-label';
import { icon } from '../icons';
import { jobDb, type Lay, type Marker, type Order } from '../library/jobdb';
import { menuPointFor, openContextMenu, type MenuItems } from './contextmenu';

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

export interface ExplorerHost {
  openOrder(id: string): void;
  openStyle(id: string): void;
  openMarker(id: string): void;
  openLay(id: string): void;
  openRolls(): void;
  openLibrary(tab?: string): void;
  cutPlanFor(orderId: string): void;
  sample(): void;
  newOrder(): void;
  copy(text: string, what: string): void;
}
interface Node { id: string; label: string; detail?: string; status?: string; icon: string; children?: Node[]; open?: () => void; menu?: () => MenuItems }

const OPEN_KEY = 'beta-explorer-open';
const STATUS_TONE: Record<string, string> = { not_planned: '', part_planned: 'info', sent_to_sewing: 'ok', draft: '', confirmed: 'info', planned: 'info', in_production: 'warn', cutting: 'warn', cut: 'ok', issued: 'ok', closed: '', checked: 'info', approved: 'ok', plotted: 'ok', spreading: 'warn', spread: 'warn', bundled: 'ok', received: '', inspected: 'info', allocated: 'warn', used: '', rejected: 'bad', created: '', sewn: 'ok', archived: '', cancelled: 'bad', complete: 'ok', active: 'info', available: '', reserved: 'info', consumed: '', quarantined: 'bad', queued: 'info', running: 'warn' };
export { statusLabel };
export const statusTag = (status: string): string => `<span class="st-tag ${STATUS_TONE[status] ?? ''}">${esc(statusLabel(status))}</span>`;
/** int13 (C13-31): an order shows where it is in production (Rust `production_stage`: Planned, Cutting, Cut ...), so an
 * order with cut lays never reads "Draft". The status the user sets (draft, confirmed ...) is named as "Order status". */
export const orderStageTag = (stage: string, own: string): string => `<span class="st-tag ${STATUS_TONE[stage] ?? ''}" title="${esc(`Production: ${statusLabel(stage)}. Order status: ${statusLabel(own)}.`)}">${esc(statusLabel(stage))}</span>`;
/** "Stale" next to a marker or lay whose pattern changed after it was made (C13-12); the reason is the tooltip. */
export const staleTag = (reason?: string): string => reason ? ` <span class="st-tag bad" title="${esc(reason)}" aria-label="Stale: ${esc(reason)}">Stale</span>` : '';

/** Explorer of the job database: Orders > Style, Markers, Lays; Styles; Rolls. ARIA tree with one tab stop:
 * Up/Down move, Right opens or goes to the first child, Left closes or goes to the parent, Enter opens the record,
 * Shift+F10 or the Menu key opens the record's menu. The open/closed state of each branch is remembered. */
export function installExplorer(root: HTMLElement, host: ExplorerHost): { render(): void; reveal(id: string): void; dispose(): void } {
  let expanded = new Set<string>(['orders']);
  try { const saved = JSON.parse(localStorage.getItem(OPEN_KEY) ?? 'null') as string[] | null; if (Array.isArray(saved)) expanded = new Set(saved); } catch { /* defaults */ }
  let focusId = 'orders';
  const remember = () => { try { localStorage.setItem(OPEN_KEY, JSON.stringify([...expanded])); } catch { /* session only */ } };

  const orderMenu = (o: Order): MenuItems => [
    { label: 'Open order', keys: 'Enter', run: () => host.openOrder(o.id) },
    { label: 'Make cut plan from this order', run: () => host.cutPlanFor(o.id) },
    { label: 'Open style', run: () => host.openStyle(o.styleId) },
    'separator',
    { label: 'Copy order number', run: () => host.copy(o.po, 'Order number') },
  ];
  const markerMenu = (m: Marker): MenuItems => [
    { label: 'Open in marker editor', keys: 'Enter', run: () => host.openMarker(m.id) },
    { label: 'Open order', run: () => host.openOrder(m.orderId) },
    'separator', { label: 'Copy marker name', run: () => host.copy(m.name, 'Marker name') },
  ];
  const layMenu = (l: Lay): MenuItems => [
    { label: 'Open lay on the cutting floor', keys: 'Enter', run: () => host.openLay(l.id) },
    { label: 'Open order', run: () => host.openOrder(l.orderId) },
    'separator', { label: 'Copy lay id', run: () => host.copy(l.id, 'Lay id') },
  ];
  function tree(): Node[] {
    const orders = jobDb.orders(), styles = jobDb.styles(), rolls = jobDb.rolls();
    return [
      { id: 'orders', label: 'Orders', detail: String(orders.length), icon: 'file', open: () => host.openLibrary('orders'), children: orders.map(o => {
        const style = jobDb.style(o.styleId), markers = jobDb.markers().filter(m => m.orderId === o.id), lays = jobDb.lays().filter(l => l.orderId === o.id);
        return { id: `o:${o.id}`, label: o.po, detail: style?.name, status: jobDb.progress(o.id).stage, icon: 'file', open: () => host.openOrder(o.id), menu: () => orderMenu(o), children: [
          ...(style ? [{ id: `o:${o.id}:s`, label: style.code, detail: style.name, icon: 'style', open: () => host.openStyle(style.id) }] : []),
          { id: `o:${o.id}:m`, label: 'Markers', detail: String(markers.length), icon: 'marker', open: () => host.openOrder(o.id), children: markers.map(m => ({ id: `m:${m.id}`, label: `${m.name} v${m.version}`, status: m.status, icon: 'marker', open: () => host.openMarker(m.id), menu: () => markerMenu(m) })) },
          { id: `o:${o.id}:l`, label: 'Lays', detail: String(lays.length), icon: 'plan', open: () => host.openOrder(o.id), children: lays.map(l => ({ id: `l:${l.id}`, label: l.id.replace(/^LAY-\d+-/, 'Lay '), detail: `${l.colour} · ${l.plies}`, status: l.status, icon: 'plan', open: () => host.openLay(l.id), menu: () => layMenu(l) })) },
        ] };
      }) },
      { id: 'styles', label: 'Styles', detail: String(styles.length), icon: 'style', open: () => host.openLibrary('styles'), children: styles.map(s => ({ id: `s:${s.id}`, label: s.code, detail: s.name, status: s.status, icon: 'style', open: () => host.openStyle(s.id) })) },
      { id: 'rolls', label: 'Rolls', detail: String(rolls.length), icon: 'rolls', open: () => host.openRolls() },
    ];
  }
  let nodes = new Map<string, { node: Node; parent?: string }>();
  function render(): void {
    const data = tree();
    nodes = new Map();
    const walk = (list: Node[], parent?: string) => list.forEach(n => { nodes.set(n.id, { node: n, parent }); if (n.children) walk(n.children, n.id); });
    walk(data);
    if (!nodes.has(focusId)) focusId = 'orders';
    const item = (n: Node, level: number): string => {
      const branch = !!n.children?.length, open = branch && expanded.has(n.id);
      return `<li role="treeitem" id="ex-${esc(n.id)}" data-node="${esc(n.id)}" aria-level="${level}"${branch ? ` aria-expanded="${open}"` : ''} tabindex="${n.id === focusId ? 0 : -1}" aria-selected="false">
        <div class="ex-row" style="--level:${level - 1}" title="${esc([n.label, n.detail, n.status ? statusLabel(n.status) : ''].filter(Boolean).join(' · '))}"><span class="ex-twisty" aria-hidden="true">${branch ? icon('chevron-right') : ''}</span>${icon(n.icon)}<span class="ex-label">${esc(n.label)}</span>${n.detail ? `<span class="ex-detail">${esc(n.detail)}</span>` : ''}${n.status ? statusTag(n.status) : ''}</div>
        ${branch && open ? `<ul role="group">${n.children!.map(c => item(c, level + 1)).join('')}</ul>` : ''}</li>`;
    };
    const emptyDb = jobDb.source().ready && !jobDb.orders().length && !jobDb.styles().length;
    root.innerHTML = `<ul role="tree" class="ex-tree" aria-label="Job database">${data.map(n => item(n, 1)).join('')}</ul>${emptyDb ? `<div class="ex-empty"><p>No orders yet. Add an order, or open the sample factory to see every screen with data.</p><button type="button" class="small primary" data-ex-act="sample">${icon('demo')}Open sample factory</button><button type="button" class="small" data-ex-act="new">${icon('plus')}New order</button></div>` : ''}`;
  }
  const visibleItems = (): HTMLElement[] => Array.from(root.querySelectorAll<HTMLElement>('[role=treeitem]'));
  function focusNode(id: string): void {
    const el = root.querySelector<HTMLElement>(`[data-node="${CSS.escape(id)}"]`); if (!el) return;
    root.querySelectorAll<HTMLElement>('[role=treeitem][tabindex="0"]').forEach(e => e.tabIndex = -1);
    el.tabIndex = 0; focusId = id; el.focus(); el.querySelector('.ex-row')?.scrollIntoView({ block: 'nearest' });
  }
  function toggle(id: string, open?: boolean): void {
    const want = open ?? !expanded.has(id);
    if (want) expanded.add(id); else expanded.delete(id);
    remember(); render(); focusNode(id);
  }
  function activate(id: string): void { nodes.get(id)?.node.open?.(); }
  root.addEventListener('click', event => {
    const act = (event.target as Element).closest<HTMLElement>('[data-ex-act]');
    if (act) { if (act.dataset.exAct === 'sample') host.sample(); else host.newOrder(); return; }
    const li = (event.target as Element).closest<HTMLElement>('[role=treeitem]'); if (!li) return;
    const id = li.dataset.node!, n = nodes.get(id)?.node;
    if ((event.target as Element).closest('.ex-twisty') && n?.children?.length) { toggle(id); return; }
    focusNode(id); activate(id);
  });
  root.addEventListener('dblclick', event => { const li = (event.target as Element).closest<HTMLElement>('[role=treeitem]'); if (li && nodes.get(li.dataset.node!)?.node.children?.length) toggle(li.dataset.node!); });
  root.addEventListener('keydown', event => {
    const li = (event.target as Element).closest<HTMLElement>('[role=treeitem]'); if (!li || event.target !== li) return;
    const id = li.dataset.node!, entry = nodes.get(id)!, items = visibleItems(), i = items.indexOf(li);
    const branch = !!entry.node.children?.length, open = expanded.has(id);
    switch (event.key) {
      case 'ArrowDown': event.preventDefault(); if (items[i + 1]) focusNode(items[i + 1]!.dataset.node!); break;
      case 'ArrowUp': event.preventDefault(); if (items[i - 1]) focusNode(items[i - 1]!.dataset.node!); break;
      case 'Home': event.preventDefault(); focusNode(items[0]!.dataset.node!); break;
      case 'End': event.preventDefault(); focusNode(items[items.length - 1]!.dataset.node!); break;
      case 'ArrowRight': event.preventDefault(); if (branch && !open) toggle(id, true); else if (branch) focusNode(entry.node.children![0]!.id); break;
      case 'ArrowLeft': event.preventDefault(); if (branch && open) toggle(id, false); else if (entry.parent) focusNode(entry.parent); break;
      case 'Enter': event.preventDefault(); activate(id); break;
      case ' ': event.preventDefault(); if (branch) toggle(id); else activate(id); break;
      case 'ContextMenu': event.preventDefault(); showMenu(id, menuPointFor(li.querySelector('.ex-row')!)); break;
      case 'F10': if (event.shiftKey) { event.preventDefault(); showMenu(id, menuPointFor(li.querySelector('.ex-row')!)); } break;
    }
  });
  root.addEventListener('contextmenu', event => {
    const li = (event.target as Element).closest<HTMLElement>('[role=treeitem]'); if (!li) return;
    event.preventDefault(); focusNode(li.dataset.node!); showMenu(li.dataset.node!, { x: event.clientX, y: event.clientY });
  });
  function showMenu(id: string, at: { x: number; y: number }): void {
    const n = nodes.get(id)?.node; if (!n) return;
    const items: MenuItems = n.menu?.() ?? [{ label: 'Open', keys: 'Enter', run: () => activate(id) }];
    if (n.children?.length) items.push('separator', { label: expanded.has(id) ? 'Collapse' : 'Expand', run: () => toggle(id) });
    openContextMenu(items, at, `${n.label} actions`);
  }
  const off = jobDb.onChange(render);
  window.addEventListener('beta-jobdb', render);
  render();
  return {
    render,
    dispose() { off(); window.removeEventListener('beta-jobdb', render); },
    /** Open the branches above a record and mark it (after a screen opened it). */
    reveal(id: string) {
      const key = [...nodes.keys()].find(k => k.endsWith(`:${id}`)); if (!key) return;
      let p = nodes.get(key)?.parent; while (p) { expanded.add(p); p = nodes.get(p)?.parent; }
      remember(); focusId = key; render();
      root.querySelectorAll('[aria-selected=true]').forEach(e => e.setAttribute('aria-selected', 'false'));
      root.querySelector(`[data-node="${CSS.escape(key)}"]`)?.setAttribute('aria-selected', 'true');
    },
  };
}
