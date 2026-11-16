import { localDay } from '../dates';
import { icon } from '../icons';
import { statusLabel } from '../status-label';
import { downloadFile } from '../transport';
import { menuPointFor, openContextMenu, type MenuItems } from '../shell/contextmenu';
import { csv, xlsx, type Cell } from './xlsx';

/** Data table for production lists (orders, rolls, lays, bundles, reports).
 *  - sort: click a column heading (again to reverse); the heading has aria-sort
 *  - filter: one search box (Ctrl+F), plus optional choice filters (status …); a count of shown rows
 *  - column resize: drag the edge of a heading, or Alt+Left/Right on it
 *  - multi-select: click, Ctrl+click, Shift+click; Space, Shift+Up/Down, Ctrl+A on the keyboard
 *  - keyboard: rows are one tab stop; Up/Down/Home/End/PageUp/PageDown; Enter opens; Shift+F10 or Menu: row menu
 *  - sticky header in its own scroll box; export the shown (or selected) rows as CSV or Excel.
 * `createDataTable` draws a table from data. `enhanceTable` gives the same behaviour to a table that another
 * screen already drew, and keeps the search and sort when that screen redraws it. */

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

export interface Column<T> {
  key: string;
  label: string;
  /** Value used for sorting, filters and export. */
  value(row: T): string | number | null;
  /** Cell HTML (default: the value as text). */
  html?(row: T): string;
  align?: 'left' | 'right' | 'center';
  width?: number;
  /** Hidden on phones. */
  wide?: boolean;
  /** Buttons only (for example "Next step"): left out of copy and export. */
  action?: boolean;
  /** C14-64: the text copy and export write when the cell shows a picture (a progress bar), not its sort number. */
  exportText?(row: T): string;
}
export interface ChoiceFilter<T> { key: string; label: string; options: string[]; value(row: T): string }
export interface DataTableOptions<T> {
  id: string;
  caption: string;
  columns: Column<T>[];
  rowKey(row: T): string;
  filters?: ChoiceFilter<T>[];
  empty?: string;
  /** Extra toolbar buttons (HTML), right of the search box. */
  tools?: string;
  onOpen?(row: T): void;
  rowMenu?(row: T, selected: T[]): MenuItems;
  /** File name stem for exports. */
  exportName?: string;
  initialSort?: { key: string; dir: 'ascending' | 'descending' };
  /** Rows shown at most before "Show all" (large lists stay fast). */
  pageSize?: number;
}
export interface DataTable<T> {
  element: HTMLElement;
  setRows(rows: T[]): void;
  selected(): T[];
  select(key: string): void;
  focus(): void;
}

interface State { query: string; sort?: { col: number; dir: 'ascending' | 'descending' }; widths: Record<number, number>; filters: Record<string, string> }
const states = new Map<string, State>();
const stateFor = (id: string): State => { let s = states.get(id); if (!s) { s = { query: '', widths: {}, filters: {} }; states.set(id, s); } return s; };

const NUM = /^[-+−]?\d[\d,]*(\.\d+)?\s*(%|m|mm|cm|in|yd|kg|pts?|plies|passes)?$/i;
function sortValue(cell: Element | undefined): string | number {
  if (!cell) return '';
  const raw = (cell as HTMLElement).dataset.sort ?? cell.textContent?.trim() ?? '';
  if (NUM.test(raw)) { const n = Number(raw.replace(/[,\s%a-z]/gi, '').replace('−', '-')); if (Number.isFinite(n)) return n; }
  return raw.toLowerCase();
}
const compare = (a: string | number, b: string | number): number =>
  typeof a === 'number' && typeof b === 'number' ? a - b : String(a).localeCompare(String(b), undefined, { numeric: true, sensitivity: 'base' });
const cellValue = (cell: Element): Cell => { const own = (cell as HTMLElement).dataset.export; if (own !== undefined) return own; const v = sortValue(cell); return typeof v === 'number' ? v : cell.textContent?.trim().replace(/\s+/g, ' ') ?? ''; };

function status(text: string): void { window.dispatchEvent(new CustomEvent('beta-status', { detail: text })); }

/** fix16c (C16-35): a click made by a finger or a pen. A keyboard "click" (detail 0) is not one. */
export function touchClick(event: MouseEvent): boolean {
  const type = (event as PointerEvent).pointerType;
  if (type) return type === 'touch' || type === 'pen';
  return event.detail > 0 && typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)').matches;
}

/** Behaviour shared by both kinds of table. `box` holds the toolbar, the scroll box and the table. */
function wire(box: HTMLElement, table: HTMLTableElement, id: string, opts: { caption: string; exportName?: string; onOpen?(row: HTMLTableRowElement): void; rowMenu?(row: HTMLTableRowElement, selected: HTMLTableRowElement[]): MenuItems; filters?: Array<{ key: string; label: string; options: string[]; cell(row: HTMLTableRowElement): string }>; tools?: string }): { refresh(): void; rows(): HTMLTableRowElement[]; selected(): HTMLTableRowElement[] } {
  const st = stateFor(id);
  table.classList.add('dt-table');
  table.setAttribute('role', 'grid');
  table.setAttribute('aria-multiselectable', 'true');
  if (!table.getAttribute('aria-label') && !table.caption) table.setAttribute('aria-label', opts.caption);
  const body = table.tBodies[0]!;
  const heads = Array.from(table.tHead?.rows[0]?.cells ?? []);
  const toolbar = document.createElement('div'); toolbar.className = 'dt-toolbar no-print';
  const filterHtml = (opts.filters ?? []).map(f => `<label class="dt-choice"><span class="sr-only">${esc(f.label)}</span><select data-filter="${esc(f.key)}" aria-label="${esc(f.label)}"><option value="">${esc(f.label)}: all</option>${f.options.map(o => `<option value="${esc(o)}"${st.filters[f.key] === o ? ' selected' : ''}>${esc(f.key === 'status' || f.key === 'kind' ? statusLabel(o) : o)}</option>`).join('')}</select></label>`).join('');
  toolbar.innerHTML = `<label class="dt-find">${icon('search')}<span class="sr-only">Filter ${esc(opts.caption)}</span><input type="search" class="dt-search" placeholder="Filter…" value="${esc(st.query)}" aria-label="Filter rows in ${esc(opts.caption)}" aria-keyshortcuts="Control+F"></label>${filterHtml}
    <output class="dt-count" aria-live="polite"></output><span class="push"></span>${opts.tools ?? ''}
    <button type="button" class="dt-row-actions" aria-haspopup="menu">${icon('more')}Row actions</button>
    <details class="menu dt-export"><summary aria-label="Export ${esc(opts.caption)}">${icon('download')}Export</summary><div class="menu-panel" role="group" aria-label="Export">
      <button type="button" data-export-table="csv">CSV (all shown rows)</button><button type="button" data-export-table="xlsx">Excel (all shown rows)</button>
      <button type="button" data-export-table="csv-selected">CSV (selected rows)</button><button type="button" data-export-table="xlsx-selected">Excel (selected rows)</button></div></details>`;
  const scroll = table.parentElement!;
  scroll.classList.add('dt-scroll');
  scroll.before(toolbar);
  const search = toolbar.querySelector<HTMLInputElement>('.dt-search')!;
  const count = toolbar.querySelector<HTMLOutputElement>('.dt-count')!;
  const rows = () => Array.from(body.rows).filter(r => !r.classList.contains('dt-empty-row'));
  const shown = () => rows().filter(r => !r.hidden);
  const selected = () => rows().filter(r => r.getAttribute('aria-selected') === 'true');
  let anchor: HTMLTableRowElement | null = null;

  // Headings: sort buttons and resize grips.
  heads.forEach((th, i) => {
    if (th.querySelector('.dt-sort')) return;
    // A column without a heading (buttons only) gets a spoken name and no sort button (C11-64).
    if (!th.textContent?.trim()) { th.innerHTML = '<span class="sr-only">Actions</span>'; th.setAttribute('scope', 'col'); return; }
    // A labelled heading (data-floor-label) keeps its key on the inner text, so relabelling changes the text and
    // leaves the sort button in place.
    const key = th.dataset.floorLabel;
    const text = `<span class="dt-head"${key ? ` data-floor-label="${esc(key)}"` : ''}>${th.innerHTML}</span>`;
    if (key) th.removeAttribute('data-floor-label');
    th.innerHTML = `<button type="button" class="dt-sort">${text}<span class="dt-arrow" aria-hidden="true"></span></button><span class="dt-grip" aria-hidden="true"></span>`;
    th.setAttribute('scope', 'col');
    if (st.widths[i]) { th.style.width = `${st.widths[i]}px`; table.classList.add('dt-fixed'); }
  });
  const applySortMark = () => heads.forEach((th, i) => { if (st.sort?.col === i) th.setAttribute('aria-sort', st.sort.dir); else th.removeAttribute('aria-sort'); });
  function sort(): void {
    applySortMark();
    if (!st.sort) return;
    const { col, dir } = st.sort, m = dir === 'ascending' ? 1 : -1;
    const list = rows().map((r, i) => ({ r, v: sortValue(r.cells[col]), i }));
    list.sort((a, b) => compare(a.v, b.v) * m || a.i - b.i);
    const frag = document.createDocumentFragment(); list.forEach(x => frag.append(x.r)); body.append(frag);
  }
  /** `said`: the user filtered or selected, so the status bar reports this table's count. A table that refreshes on its
   * own stays quiet (several tables on one screen made the status bar show another table's "0 rows"). */
  function filter(said = false): void {
    const words = st.query.toLowerCase().split(/\s+/).filter(Boolean);
    let n = 0;
    for (const r of rows()) {
      const text = r.textContent!.toLowerCase();
      const okText = words.every(w => text.includes(w));
      const okChoice = (opts.filters ?? []).every(f => !st.filters[f.key] || f.cell(r) === st.filters[f.key]);
      r.hidden = !(okText && okChoice);
      if (!r.hidden) n++;
    }
    const total = rows().length, sel = selected().length;
    count.textContent = `${n === total ? `${total} row${total === 1 ? '' : 's'}` : `${n} of ${total} rows`}${sel ? ` · ${sel} selected` : ''}`;
    if (said && box.isConnected && box.closest('.screen:not([hidden]), .workspace:not([hidden])')) status(count.textContent);
  }
  function refresh(): void {
    rows().forEach((r, i) => { r.tabIndex = -1; if (!r.hasAttribute('aria-selected')) r.setAttribute('aria-selected', 'false'); r.dataset.dtIndex = String(i); });
    const first = shown()[0]; if (first && !rows().some(r => r.tabIndex === 0)) first.tabIndex = 0;
    sort(); filter();
  }
  toolbar.addEventListener('input', event => { if (event.target === search) { st.query = search.value; filter(true); } });
  toolbar.addEventListener('change', event => { const s = (event.target as Element).closest<HTMLSelectElement>('[data-filter]'); if (s) { st.filters[s.dataset.filter!] = s.value; filter(true); } });
  search.addEventListener('keydown', event => { if (event.key === 'ArrowDown') { event.preventDefault(); focusRow(shown()[0]); } if (event.key === 'Escape' && search.value) { event.stopPropagation(); search.value = ''; st.query = ''; filter(); } });
  table.tHead?.addEventListener('click', event => {
    const b = (event.target as Element).closest('.dt-sort'); if (!b) return;
    const col = heads.indexOf(b.closest('th')!);
    st.sort = st.sort?.col === col ? (st.sort.dir === 'ascending' ? { col, dir: 'descending' } : undefined) : { col, dir: 'ascending' };
    if (!st.sort) { const list = rows().sort((a, b) => Number(a.dataset.dtIndex) - Number(b.dataset.dtIndex)); body.append(...list); }
    sort();
  });
  // Column resize: drag a grip, or Alt+Left/Right on a heading.
  const setWidth = (i: number, w: number) => { const th = heads[i]!; const width = Math.max(48, Math.round(w)); if (!table.classList.contains('dt-fixed')) { heads.forEach((h, j) => { if (!st.widths[j]) st.widths[j] = h.getBoundingClientRect().width; h.style.width = `${st.widths[j]}px`; }); table.classList.add('dt-fixed'); } th.style.width = `${width}px`; st.widths[i] = width; };
  table.tHead?.addEventListener('pointerdown', event => {
    const grip = (event.target as Element).closest<HTMLElement>('.dt-grip'); if (!grip) return;
    event.preventDefault();
    const th = grip.closest('th')!, i = heads.indexOf(th), x0 = event.clientX, w0 = th.getBoundingClientRect().width;
    grip.setPointerCapture(event.pointerId);
    const move = (e: PointerEvent) => setWidth(i, w0 + e.clientX - x0);
    const up = () => { grip.removeEventListener('pointermove', move); grip.removeEventListener('pointerup', up); };
    grip.addEventListener('pointermove', move); grip.addEventListener('pointerup', up);
  });
  table.tHead?.addEventListener('keydown', event => {
    const b = (event.target as Element).closest('.dt-sort'); if (!b || !event.altKey || !['ArrowLeft', 'ArrowRight'].includes(event.key)) { if (b && event.key === 'ArrowDown') { event.preventDefault(); focusRow(shown()[0]); } return; }
    event.preventDefault(); const th = b.closest('th')!; setWidth(heads.indexOf(th), th.getBoundingClientRect().width + (event.key === 'ArrowRight' ? 16 : -16));
  });

  // Rows: focus, selection, open, menu.
  function focusRow(r: HTMLTableRowElement | undefined): void {
    if (!r) return;
    rows().forEach(x => x.tabIndex = -1); r.tabIndex = 0; r.focus({ preventScroll: true });
    r.scrollIntoView({ block: 'nearest' });
  }
  function setSelected(list: HTMLTableRowElement[]): void { rows().forEach(r => r.setAttribute('aria-selected', String(list.includes(r)))); filter(true); }
  function toggle(r: HTMLTableRowElement): void { r.setAttribute('aria-selected', String(r.getAttribute('aria-selected') !== 'true')); filter(true); }
  function range(to: HTMLTableRowElement): void { const list = shown(), a = list.indexOf(anchor ?? to), b = list.indexOf(to); setSelected(list.slice(Math.min(a, b), Math.max(a, b) + 1)); }
  body.addEventListener('click', event => {
    const r = (event.target as Element).closest<HTMLTableRowElement>('tr'); if (!r || r.classList.contains('dt-empty-row')) return;
    // A click on a control inside a row keeps the focus in that control (C13-13: a size-chart cell must take typing);
    // the row only becomes the row that Tab and the arrow keys come back to.
    if ((event.target as Element).closest('button, a, input, select, textarea, label, summary, [contenteditable="true"]')) { rows().forEach(x => x.tabIndex = -1); r.tabIndex = 0; return; }
    if (event.shiftKey) range(r); else if (event.ctrlKey || event.metaKey) { toggle(r); anchor = r; } else { setSelected([r]); anchor = r; }
    focusRow(r);
    // fix16c (C16-35): on a touch screen one tap opens the row (a mouse still needs a double-click; press and hold
    // opens the row menu, and that long press never arrives here as a click).
    if (opts.onOpen && !event.shiftKey && !event.ctrlKey && !event.metaKey && touchClick(event)) opts.onOpen(r);
  });
  body.addEventListener('dblclick', event => { const r = (event.target as Element).closest<HTMLTableRowElement>('tr'); if (r && opts.onOpen && !(event.target as Element).closest('button, a, input, select')) opts.onOpen(r); });
  body.addEventListener('keydown', event => {
    const r = (event.target as Element).closest<HTMLTableRowElement>('tr'); if (!r || event.target !== r) return;
    const list = shown(), i = list.indexOf(r);
    const to = (j: number) => { const next = list[Math.max(0, Math.min(list.length - 1, j))]; if (!next) return; if (event.shiftKey) { anchor ??= r; range(next); } focusRow(next); };
    switch (event.key) {
      case 'ArrowDown': event.preventDefault(); to(i + 1); break;
      case 'ArrowUp': event.preventDefault(); if (i === 0 && !event.shiftKey) { heads[0]?.querySelector<HTMLElement>('.dt-sort')?.focus(); } else to(i - 1); break;
      case 'Home': event.preventDefault(); to(0); break;
      case 'End': event.preventDefault(); to(list.length - 1); break;
      case 'PageDown': event.preventDefault(); to(i + 10); break;
      case 'PageUp': event.preventDefault(); to(i - 10); break;
      case ' ': event.preventDefault(); toggle(r); anchor = r; break;
      // Enter opens the row; a row of fields (a size chart) puts the cursor in its first field instead.
      case 'Enter': event.preventDefault(); if (opts.onOpen) opts.onOpen(r); else { const go = r.querySelector<HTMLElement>('button, a'); if (go) go.click(); else r.querySelector<HTMLElement>('input:not([type=hidden]):not([disabled]), select:not([disabled]), textarea')?.focus(); } break;
      case 'Escape': if (selected().length) { event.preventDefault(); setSelected([]); } break;
      case 'ContextMenu': event.preventDefault(); rowMenu(r, menuPointFor(r)); break;
      case 'F10': if (event.shiftKey) { event.preventDefault(); rowMenu(r, menuPointFor(r)); } break;
      case 'a': case 'A': if (event.ctrlKey || event.metaKey) { event.preventDefault(); setSelected(shown()); } break;
      case 'c': case 'C': if (event.ctrlKey || event.metaKey) { event.preventDefault(); copyRows(selected().length ? selected() : [r]); } break;
    }
  });
  body.addEventListener('contextmenu', event => {
    const r = (event.target as Element).closest<HTMLTableRowElement>('tr'); if (!r || r.classList.contains('dt-empty-row')) return;
    event.preventDefault();
    if (r.getAttribute('aria-selected') !== 'true') { setSelected([r]); anchor = r; }
    focusRow(r); rowMenu(r, { x: event.clientX, y: event.clientY });
  });
  const kept = (i: number) => !heads[i]?.hasAttribute('data-no-export');
  const headerText = () => heads.filter((_, i) => kept(i)).map(h => h.querySelector('.dt-sort')?.textContent?.trim() ?? h.textContent?.trim() ?? '');
  const values = (list: HTMLTableRowElement[]) => list.map(r => Array.from(r.cells).filter((_, i) => kept(i)).map(cellValue));
  function copyRows(list: HTMLTableRowElement[]): void {
    const text = [headerText(), ...values(list)].map(r => r.map(v => String(v ?? '')).join('\t')).join('\n');
    void navigator.clipboard?.writeText(text);
    status(`${list.length} row${list.length === 1 ? '' : 's'} copied. Paste into Excel or a sheet.`);
  }
  function exportRows(kind: 'csv' | 'xlsx', list: HTMLTableRowElement[]): void {
    const stem = (opts.exportName ?? opts.caption).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'table';
    const name = `${stem}-${localDay(Date.now())}`;
    if (kind === 'csv') void downloadFile(new Blob([csv(headerText(), values(list))], { type: 'text/csv' }), `${name}.csv`);
    else void downloadFile(new Blob([xlsx(opts.caption, headerText(), values(list)) as BlobPart], { type: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet' }), `${name}.xlsx`);
    status(`${list.length} row${list.length === 1 ? '' : 's'} exported as ${kind === 'csv' ? 'CSV' : 'Excel'}.`);
  }
  toolbar.addEventListener('click', event => {
    // C14-73: the row menu (Copy, Export row …) from a visible button too, for touch screens and anyone who does not
    // know the right-click menu.
    const ra = (event.target as Element).closest<HTMLElement>('.dt-row-actions');
    if (ra) {
      const r = selected().find(x => !x.hidden) ?? shown().find(x => x.tabIndex === 0 && x === document.activeElement);
      if (!r) { status('Select a row first (tap or click it), then Row actions.'); return; }
      const box = ra.getBoundingClientRect(); rowMenu(r, { x: box.left, y: box.bottom + 2 }); return;
    }
    const b = (event.target as Element).closest<HTMLElement>('[data-export-table]'); if (!b) return;
    const kind = b.dataset.exportTable!, list = kind.endsWith('selected') ? selected() : shown();
    (b.closest('details') as HTMLDetailsElement).open = false;
    if (!list.length) { status(kind.endsWith('selected') ? 'Select rows first (click, Ctrl+click or Shift+click).' : 'No rows to export.'); return; }
    exportRows(kind.startsWith('csv') ? 'csv' : 'xlsx', list);
  });
  function rowMenu(r: HTMLTableRowElement, at: { x: number; y: number }): void {
    const sel = selected().length ? selected() : [r];
    const own = opts.rowMenu?.(r, sel) ?? [];
    const firstAction = r.querySelector<HTMLElement>('button:not(.dt-sort), a');
    const items: MenuItems = [
      ...own,
      ...(!own.length && opts.onOpen ? [{ label: 'Open', keys: 'Enter', run: () => opts.onOpen!(r) }] : []),
      ...(!own.length && !opts.onOpen && firstAction ? [{ label: firstAction.textContent?.trim() || 'Open', keys: 'Enter', run: () => firstAction.click() }] : []),
      ...(own.length || opts.onOpen || firstAction ? ['separator' as const] : []),
      { label: sel.length > 1 ? `Copy ${sel.length} rows` : 'Copy row', keys: 'Ctrl+C', run: () => copyRows(sel) },
      { label: `Export ${sel.length > 1 ? `${sel.length} rows` : 'row'} to Excel`, run: () => exportRows('xlsx', sel) },
      'separator',
      { label: 'Select all rows', keys: 'Ctrl+A', run: () => setSelected(shown()) },
      { label: 'Clear selection', keys: 'Esc', disabled: !selected().length, run: () => setSelected([]) },
    ];
    openContextMenu(items, at, `Row actions`);
  }
  refresh();
  return { refresh, rows, selected };
}

/** A table drawn from data. */
export function createDataTable<T>(opts: DataTableOptions<T>): DataTable<T> {
  const element = document.createElement('div'); element.className = 'dt'; element.id = opts.id;
  let data: T[] = [], limit = opts.pageSize ?? 500, api: ReturnType<typeof wire> | undefined;
  const byKey = new Map<string, T>();
  const st = stateFor(opts.id);
  if (opts.initialSort && !st.sort) { const col = opts.columns.findIndex(c => c.key === opts.initialSort!.key); if (col >= 0) st.sort = { col, dir: opts.initialSort.dir }; }
  function render(): void {
    const keep = new Set(api?.selected().map(r => r.dataset.key!) ?? []);
    byKey.clear(); data.forEach(r => byKey.set(opts.rowKey(r), r));
    const list = data.slice(0, limit);
    element.innerHTML = `<div class="dt-box"><table aria-label="${esc(opts.caption)}"><thead><tr>${opts.columns.map(c => `<th class="${c.align === 'right' ? 'num' : ''}${c.wide ? ' wide' : ''}"${c.width ? ` style="width:${c.width}px"` : ''}${c.action ? ' data-no-export' : ''}>${esc(c.label)}</th>`).join('')}</tr></thead><tbody>${
      list.map(r => { const key = opts.rowKey(r); return `<tr data-key="${esc(key)}" aria-selected="${keep.has(key)}">${opts.columns.map(c => { const v = c.value(r); return `<td class="${c.align === 'right' ? 'num' : c.align === 'center' ? 'mid' : ''}${c.wide ? ' wide' : ''}" data-sort="${esc(v ?? '')}"${c.exportText ? ` data-export="${esc(c.exportText(r))}"` : ''}>${c.html ? c.html(r) : esc(v ?? '')}</td>`; }).join('')}</tr>`; }).join('')
      || `<tr class="dt-empty-row"><td colspan="${opts.columns.length}">${esc(opts.empty ?? 'No rows.')}</td></tr>`}</tbody></table></div>${data.length > limit ? `<p class="dt-more"><button type="button" class="small" data-dt-more>Show all ${data.length} rows</button> Showing the first ${limit}.</p>` : ''}`;
    const table = element.querySelector('table')!;
    api = wire(element, table, opts.id, {
      caption: opts.caption, exportName: opts.exportName, tools: opts.tools,
      onOpen: opts.onOpen ? r => { const row = byKey.get(r.dataset.key!); if (row) opts.onOpen!(row); } : undefined,
      rowMenu: opts.rowMenu ? (r, sel) => { const row = byKey.get(r.dataset.key!); return row ? opts.rowMenu!(row, sel.map(s => byKey.get(s.dataset.key!)!).filter(Boolean)) : []; } : undefined,
      filters: opts.filters?.map(f => ({ key: f.key, label: f.label, options: f.options, cell: r => { const row = byKey.get(r.dataset.key!); return row ? f.value(row) : ''; } })),
    });
    element.querySelector('[data-dt-more]')?.addEventListener('click', () => { limit = Infinity; render(); });
  }
  return {
    element,
    setRows(rows) { data = rows; render(); },
    selected: () => (api?.selected() ?? []).map(r => byKey.get(r.dataset.key!)!).filter(Boolean),
    select(key) { const r = element.querySelector<HTMLTableRowElement>(`tr[data-key="${CSS.escape(key)}"]`); if (!r) return; element.querySelectorAll('tbody tr').forEach(x => x.setAttribute('aria-selected', String(x === r))); r.tabIndex = 0; r.scrollIntoView({ block: 'center' }); r.focus({ preventScroll: true }); },
    focus() { element.querySelector<HTMLElement>('tbody tr[tabindex="0"]')?.focus(); },
  };
}

/** Give the data-table behaviour to tables other screens draw (`.table-scroll table`, `.floor-scroll table`).
 * Redrawn tables are upgraded again and keep their search, sort and column widths (keyed by the container). */
export function enhanceTables(root: HTMLElement): void {
  let pending = 0;
  const run = () => {
    pending = 0;
    root.querySelectorAll<HTMLTableElement>('.table-scroll > table:not(.dt-table), .floor-scroll > table:not(.dt-table)').forEach(table => {
      if (!table.tBodies[0] || !table.tHead) return;
      const box = table.parentElement!.parentElement as HTMLElement;
      const caption = table.caption?.textContent?.trim() || box.getAttribute('aria-label') || 'table';
      const key = `${box.id || box.className}:${caption}`;
      wire(box, table, key, { caption, exportName: caption });
    });
  };
  new MutationObserver(() => { if (!pending) pending = requestAnimationFrame(run); }).observe(root, { childList: true, subtree: true });
  run();
}
