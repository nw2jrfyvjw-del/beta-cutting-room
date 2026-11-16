import { SCREENS, type Screen } from './screen-catalog';
import { installFocusVisibility } from './focus-visibility';
import { icon } from './icons';
import { setAsk } from './ask';
import { switchMode } from './shop/mode';
import { installUx } from './ux';
import { CREDITS, logo, PRODUCT, VERSION } from './brand';
import { downloadFile, isDesktop, serverToken, setServerToken } from './transport';
import { staticMode } from './static-mode';
import { dateText, localDay } from './dates';
import { applyPaperCss, paperName, paperSize, setPaperSize } from './paper';
import type { DocumentState } from './state';
import { installFeedback } from './feedback';
import { installQuick, QUICK_SCREEN } from './quick/ui';
import { installStyle, STYLE_SCREEN } from './style/ui';
import { find, findAll, firstScreenShown, screenTitle } from './screens';
import { appUnit, onUnit, setAppUnit, type AppUnit } from './units-pref';
import { label, type LabelKey } from './floor-i18n';
import { bootDone } from './boot';
import { installTour } from './tour/ui';
import { recoverInterrupted } from './tour/steps';
import { addCommands, command, runCommand, type Command } from './shell/commands';
import { installMenubar } from './shell/menubar';
import { installPalette } from './shell/palette';
import { installExplorer, statusLabel } from './shell/explorer';
import { installLaySteps, installOrderBundles } from './order-floor';
import { installKeys, shortcutSheet } from './shell/keys';
import { PROCESS, processHost, type ProcessKey } from './shell/process';
import { installLongPress, openContextMenu, type MenuItems } from './shell/contextmenu';
import { connectJobDb, fabricShort, jobDb, sharedJobDb } from './library/jobdb';
import { currentOrderId, setCurrentOrder } from './library/context';
import { installHome, HOME_SCREEN } from './home';
import { installLibrary, LIBRARY_SCREEN, ORDER_SCREEN } from './library/screens';
import { installScreenReworks } from './rework';
import { rememberFile } from './shell/recent';
import { BATCH_SCREEN } from './batch/batch';
import { installStock, STOCK_SCREEN } from './stock/stock';
import { installRevise, REVISE_SCREEN } from './revise/revise';
import { installMarkerSave } from './library/marker-save';
import { setPlotTitleDefaults } from './plot/plot';
import { approveMarker, approvedMarkers, fittingGroups, markerDisplayName, markerError, markerLink, hasMarkerPayload, markerPayload, openMarker as openJobMarker, saveMarker, type MarkerPayload } from './library/markers';
import { watchSaves } from './shell/autosave';
import { demoJob } from './demo';

/** App frame of a production system:
 *  header (40 px): brand, menu bar (File … Help), current job, global search (Ctrl+K), Feedback, "⋯"
 *  explorer (left, collapsible): the job database tree and the screen list
 *  screen bar: breadcrumbs (the screen's heading) and the screen's own actions
 *  process bar: Style > Pattern > Grade > Marker > Cut plan > Rolls > Spread > Cut > Bundles > Sewing
 *  status bar (24 px): engine, autosave, data source, units, version.
 * It moves the existing screens into this frame and never changes what they do. Phones keep a simple layout:
 * one header row, the explorer as a drawer, no menu bar and no status bar. */
export interface ShellHost {
  show(index: number): void | Promise<void>;
  message(text: string, error?: boolean): void;
  recheck(): void;
  state(): DocumentState;
}

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

export { SCREENS } from './screen-catalog';

const GROUPS: Array<{ key: Screen['group']; label: string }> = [
  { key: 'work', label: 'Work' }, { key: 'design', label: 'Style and pattern' }, { key: 'marker', label: 'Marker' },
  { key: 'cutting', label: 'Cutting room' }, { key: 'reports', label: 'Reports and help' },
];

const THEME_KEY = 'beta-theme', LAST_KEY = 'beta-last-screen', RAIL_KEY = 'beta-nav-rail', SCREENS_KEY = 'beta-explorer-screens', DENSITY_KEY = 'beta-density', PROCESS_KEY = 'beta-process-bar';
/** C14-74: "system" (follow the computer's light or dark setting) until the user chooses Light or Dark; the CSS only
 * turns dark for data-theme=dark|system. */
function applyTheme(theme: string): void {
  document.documentElement.dataset.theme = theme === 'dark' || theme === 'system' ? theme : 'light';
}
const L = (key: string, text: string) => `<span data-floor-label="${key}">${esc(text)}</span>`;

export function installShell(host: ShellHost) {
  const $ = <T extends Element = HTMLElement>(s: string, root?: ParentNode): T => (root ? root.querySelector<T>(s) : find<T>(s))!;
  const app = $<HTMLDivElement>('#app');
  let theme = 'system';
  try { theme = localStorage.getItem(THEME_KEY) ?? 'system'; } catch { /* default */ }
  applyTheme(theme);
  watchSaves();
  try { const d = localStorage.getItem(DENSITY_KEY); if (d === 'comfortable') document.documentElement.dataset.density = d; } catch { /* default */ }
  let current = -1;
  /** Set once the first screen is shown; `fromAddress` while a screen opens because the address changed. */
  let started = false, fromAddress = false;
  const phone = window.matchMedia('(max-width: 900px)');
  installFocusVisibility(app);

  // ----- Frame -----
  const header = $<HTMLElement>('header');
  const status = $<HTMLElement>('#server-status');
  const nav = $<HTMLElement>('.screen-tabs');
  const filebar = $<HTMLElement>('#editor-filebar');
  const messageEl = $<HTMLElement>('#message');
  const sections = [$<HTMLElement>('.workspace'), ...Array.from(findAll<HTMLElement>('.screen'))];

  app.classList.add('app-shell', 'shell9');
  const skip = document.createElement('a'); skip.href = '#content'; skip.className = 'skip-link'; skip.textContent = 'Skip to main content';
  // The explorer keeps the old sidebar id: other modules and tests look for #sidebar.
  const sidebar = document.createElement('aside'); sidebar.className = 'sidebar explorer'; sidebar.id = 'sidebar'; sidebar.setAttribute('aria-label', 'Explorer');
  const appMain = document.createElement('div'); appMain.className = 'app-main';
  const content = document.createElement('main'); content.id = 'content'; content.tabIndex = -1;
  content.innerHTML = `<div class="print-header" aria-hidden="true"><span>${PRODUCT} ${esc(VERSION)}</span><span id="print-title"></span><span id="print-date"></span></div>`;
  applyPaperCss();
  const statusbar = document.createElement('footer'); statusbar.className = 'statusbar'; statusbar.id = 'statusbar'; statusbar.setAttribute('aria-label', 'Status');
  app.prepend(skip, header, sidebar, appMain);
  app.append(statusbar);
  header.id = 'app-header';

  // Header: brand · menu bar · current job · search · feedback · "⋯" (theme, backup, About).
  header.innerHTML = `<button type="button" class="menu-toggle icon-btn ghost" id="menu-toggle" aria-controls="sidebar" aria-expanded="false" aria-label="Show explorer and screens">${icon('menu')}</button>
    <button type="button" class="brand" data-go="${HOME_SCREEN}" aria-label="${PRODUCT} home">${logo(22)}<span class="brand-text"><strong>BETA</strong><small>Cutting Room</small></span></button>
    <div class="menubar" id="menubar"></div>
    <div class="topbar-title" id="topbar-heading"><span class="eyebrow" id="topbar-group"></span><strong id="topbar-title">Home</strong></div>
    <button type="button" class="job-context" id="job-context" aria-haspopup="menu" hidden></button>
    <button type="button" class="global-search" id="global-search" aria-keyshortcuts="Control+K" aria-label="Search and commands (Ctrl+K)">${icon('search')}<span class="gs-text" data-floor-label="search_everything">Search orders, styles, rolls, commands…</span><kbd>Ctrl+K</kbd></button>
    <div class="topbar-tools" id="topbar-tools" role="group" aria-label="App settings"><span id="feedback-slot"></span>
      <div class="topbar-extra" id="topbar-extra" role="group" aria-label="Theme and About">
        <label class="tool-select menu-select">${icon('sun')}<span class="menu-select-text" data-floor-label="theme">Theme</span><select id="app-theme" aria-label="Colour theme"><option value="light">Light</option><option value="dark">Dark</option><option value="system">Same as computer</option></select></label>
        <button type="button" id="about-button" aria-haspopup="dialog" aria-label="About ${PRODUCT}">${icon('info')}<span data-floor-label="about">About</span></button></div></div>
    <button type="button" class="topbar-more icon-btn ghost" id="topbar-more" aria-controls="topbar-extra" aria-expanded="false" aria-label="Theme, backup and About" data-tip="Theme, backup and About" data-tip-align="end">${icon('more')}</button>`;
  const tools = $<HTMLElement>('.topbar-tools', header);

  // Status bar: engine (with the "where BETA runs" popover) · autosave · data · screen info | units · version.
  statusbar.innerHTML = `<details class="menu status-menu" id="status-menu"><summary aria-label="Engine and where BETA runs"></summary><div class="menu-panel status-panel" id="status-panel" role="group" aria-label="Where BETA runs">
      <div class="status-where" id="status-where"></div>
      ${isDesktop() ? '' : `<button type="button" id="token-button" class="small" aria-haspopup="dialog">${icon('key')}<span id="token-label">Server token</span></button>`}</div></details>
    <span class="sb-item sb-save" id="sb-save" role="status" aria-live="polite">${icon('check')}<span>Autosave on</span></span>
    <span class="sb-item sb-source" id="sb-source"></span>
    <span class="sb-item sb-screen" id="sb-screen" aria-live="polite"></span>
    <span class="push"></span>
    <div class="segmented unit-switch" role="group" aria-labelledby="unit-switch-label"><span class="sb-label" id="unit-switch-label" data-floor-label="units">Units</span><button type="button" data-app-unit="cm" aria-pressed="false">cm</button><button type="button" data-app-unit="inch" aria-pressed="false">inch</button></div>
    <span class="sb-item sb-version">v${esc(VERSION)}</span>`;
  $('#status-menu > summary', statusbar).append(status);

  // Screen bar (breadcrumbs = the screen's heading, then its actions) and the process bar.
  const screenbar = document.createElement('div'); screenbar.className = 'screenbar'; screenbar.id = 'screenbar';
  screenbar.innerHTML = `<nav class="crumbs" aria-label="Breadcrumb"><ol id="crumbs"></ol></nav>
    <div class="screen-actions" id="screen-actions" role="toolbar" aria-label="Screen actions"></div>
    <button type="button" class="icon-btn ghost sb-help" id="screen-info" aria-label="About this screen" aria-expanded="false" aria-controls="screen-info-text" data-tip="About this screen" data-tip-align="end">${icon('info')}</button>
    <button type="button" class="icon-btn ghost" id="screen-report" data-fb-open="bug" aria-label="Report a problem with this screen" data-tip="Report a problem with this screen" data-tip-align="end">${icon('chat')}</button>
    <p class="screen-info-text" id="screen-info-text" hidden></p>`;
  const processbar = document.createElement('nav'); processbar.className = 'processbar workflow'; processbar.id = 'processbar'; processbar.setAttribute('aria-label', 'Production process');
  processbar.innerHTML = `<ol class="process-steps" id="process-steps">${PROCESS.map((s, i) => `<li><button type="button" data-step="${i}" data-process="${s.key}" aria-description="${esc(s.hint)}" title="${esc(s.hint)}"><span class="step-no" aria-hidden="true">${i + 1}</span><span class="step-name" data-floor-label="${s.key === 'sewing' ? 'sewing_step' : s.key}">${esc(s.label)}</span></button></li>`).join('')}</ol>
    <ol class="process-sub" id="process-sub" aria-label="Steps inside this step" hidden></ol>
    <button type="button" class="workflow-next" id="workflow-next" hidden><span class="next-word" data-floor-label="next">Next</span><span class="next-name"></span>${icon('arrow-right')}</button>`;
  appMain.append(screenbar, processbar, content);
  content.append(...sections);
  // The marker editor's file commands sit in the screen bar while the editor is open.
  filebar.classList.add('screen-filebar');
  const toasts = document.createElement('div'); toasts.className = 'toast-region';
  toasts.append(messageEl);
  toasts.insertAdjacentHTML('beforeend', '<button type="button" class="toast-close" aria-label="Dismiss message">Dismiss</button>');
  app.append(toasts);

  // ----- Explorer: job database tree, then the screens (existing [data-screen] buttons, grouped) -----
  const existing = new Map(Array.from(nav.querySelectorAll<HTMLButtonElement>('[data-screen]'), b => [Number(b.dataset.screen), b]));
  sidebar.innerHTML = `<div class="ex-head"><span class="ex-title" id="ex-title" data-floor-label="job_database">Job database</span>
      <button type="button" class="icon-btn ghost" id="ex-new" aria-label="New order" data-tip="New order">${icon('plus')}</button>
      <button type="button" id="nav-rail-toggle" class="icon-btn ghost rail-toggle" aria-controls="sidebar" aria-keyshortcuts="Control+B">${icon('chevrons-left')}<span class="nav-label">Collapse explorer</span></button></div>
    <div class="ex-tree-box" id="explorer-tree" aria-labelledby="ex-title"></div>
    <div class="ex-screens"><button type="button" class="ex-section" id="ex-screens-toggle" aria-expanded="true" aria-controls="ex-screens">${icon('chevron-down', 'nav-chevron')}<span data-floor-label="screens">Screens</span></button><div id="ex-screens"></div></div>`;
  $('#ex-screens', sidebar).append(nav); nav.textContent = '';
  nav.setAttribute('aria-label', 'Screens');
  for (const g of GROUPS) {
    const box = document.createElement('div'); box.className = 'nav-group-box'; box.setAttribute('role', 'group'); box.setAttribute('aria-label', g.label);
    box.innerHTML = `<span class="nav-group" aria-hidden="true" data-floor-label="group_${g.key}">${esc(g.label)}</span>`;
    for (const s of SCREENS.filter(x => x.group === g.key)) {
      let button = existing.get(s.index);
      if (!button) { button = document.createElement('button'); button.type = 'button'; button.dataset.screen = String(s.index); button.setAttribute('aria-pressed', 'false'); button.setAttribute('aria-controls', 'content'); button.onclick = () => host.show(s.index); }
      button.innerHTML = `${icon(s.icon)}<span class="nav-label">${esc(s.title)}</span>`;
      if (s.listed === false) button.hidden = true;
      if (s.index === ORDER_SCREEN) button.classList.add('nav-order');
      box.append(button);
    }
    nav.append(box);
  }
  nav.addEventListener('keydown', event => {
    if (!['ArrowUp', 'ArrowDown'].includes(event.key)) return;
    const buttons = Array.from(nav.querySelectorAll<HTMLButtonElement>('[data-screen]')).filter(b => !b.closest('[hidden]') && b.offsetParent !== null), at = buttons.indexOf(event.target as HTMLButtonElement);
    if (at < 0) return; event.preventDefault();
    buttons[(at + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length]!.focus();
  });
  const screensToggle = $<HTMLButtonElement>('#ex-screens-toggle', sidebar);
  const setScreensOpen = (open: boolean) => { screensToggle.setAttribute('aria-expanded', String(open)); $('#ex-screens', sidebar).hidden = !open; try { localStorage.setItem(SCREENS_KEY, open ? 'open' : 'closed'); } catch { /* session only */ } };
  try { if (localStorage.getItem(SCREENS_KEY) === 'closed') setScreensOpen(false); } catch { /* default open */ }
  screensToggle.addEventListener('click', () => setScreensOpen(screensToggle.getAttribute('aria-expanded') !== 'true'));

  // Collapsed explorer = icon rail of the screens. Default: open from 1440 px wide, so laptops keep the work area.
  const railToggle = $<HTMLButtonElement>('#nav-rail-toggle');
  function setRail(rail: boolean, remember: boolean): void {
    app.classList.toggle('nav-rail', rail);
    railToggle.setAttribute('aria-expanded', String(!rail));
    railToggle.setAttribute('aria-label', rail ? 'Expand explorer' : 'Collapse explorer');
    railToggle.dataset.tip = `${rail ? 'Expand' : 'Collapse'} explorer · Ctrl+B`;
    railToggle.innerHTML = `${icon(rail ? 'chevrons-right' : 'chevrons-left')}<span class="nav-label">${rail ? 'Expand explorer' : 'Collapse explorer'}</span>`;
    if (remember) try { localStorage.setItem(CANVAS.has(current) ? `${RAIL_KEY}-canvas` : RAIL_KEY, rail ? 'rail' : 'full'); } catch { /* session only */ }
    // Only a user's change needs drawings to re-measure (a resize event at start forces a whole-app layout).
    if (remember) window.dispatchEvent(new Event('resize'));
  }
  // Data screens open the explorer from 1280 px wide; the canvas screens (marker editor, Style flow) start with the
  // icon rail so the drawing gets the room. Each kind remembers the user's own choice.
  const CANVAS = new Set([0, 12]);
  const railPref = (canvas: boolean): boolean => {
    let saved: string | null = null;
    try { saved = localStorage.getItem(canvas ? `${RAIL_KEY}-canvas` : RAIL_KEY); } catch { /* default */ }
    // matchMedia, not window.innerWidth: reading innerWidth here forces a layout of the whole app before screens are parked.
    return saved ? saved === 'rail' : canvas || window.matchMedia('(max-width: 1279.98px)').matches;
  };
  setRail(railPref(false), false);
  railToggle.addEventListener('click', () => setRail(!app.classList.contains('nav-rail'), true));

  // Explorer width: drag its right edge (or use the arrow keys on the edge). Remembered on this computer.
  const WIDTH_KEY = 'beta-explorer-width', MIN_W = 200, MAX_W = 520, DEFAULT_W = 252;
  const handle = document.createElement('div');
  handle.className = 'ex-resize'; handle.tabIndex = 0;
  handle.setAttribute('role', 'separator'); handle.setAttribute('aria-orientation', 'vertical'); handle.setAttribute('aria-label', 'Explorer width');
  handle.setAttribute('aria-valuemin', String(MIN_W)); handle.setAttribute('aria-valuemax', String(MAX_W));
  handle.title = 'Drag to change the explorer width. Double-click to reset.';
  sidebar.append(handle);
  const setWidth = (w: number, remember: boolean): void => {
    const width = Math.round(Math.min(MAX_W, Math.max(MIN_W, w)));
    app.style.setProperty('--explorer-w', `${width}px`); handle.setAttribute('aria-valuenow', String(width));
    if (remember) try { if (width === DEFAULT_W) localStorage.removeItem(WIDTH_KEY); else localStorage.setItem(WIDTH_KEY, String(width)); } catch { /* session only */ }
  };
  try { const saved = Number(localStorage.getItem(WIDTH_KEY)); setWidth(saved > 0 ? saved : DEFAULT_W, false); } catch { setWidth(DEFAULT_W, false); }
  handle.addEventListener('pointerdown', event => {
    if (event.button !== 0 || phone.matches) return;
    event.preventDefault(); handle.setPointerCapture(event.pointerId); app.classList.add('ex-resizing');
    const left = sidebar.getBoundingClientRect().left;
    const move = (e: PointerEvent) => setWidth(e.clientX - left, false);
    const up = (e: PointerEvent) => { setWidth(e.clientX - left, true); app.classList.remove('ex-resizing'); handle.removeEventListener('pointermove', move); handle.removeEventListener('pointerup', up); handle.removeEventListener('pointercancel', up); window.dispatchEvent(new Event('resize')); };
    handle.addEventListener('pointermove', move); handle.addEventListener('pointerup', up); handle.addEventListener('pointercancel', up);
  });
  handle.addEventListener('dblclick', () => { setWidth(DEFAULT_W, true); window.dispatchEvent(new Event('resize')); });
  handle.addEventListener('keydown', event => {
    const now = Number(handle.getAttribute('aria-valuenow')) || DEFAULT_W;
    const next = event.key === 'ArrowRight' ? now + 16 : event.key === 'ArrowLeft' ? now - 16 : event.key === 'Home' ? DEFAULT_W : event.key === 'End' ? MAX_W : null;
    if (next == null) return;
    event.preventDefault(); setWidth(next, true); window.dispatchEvent(new Event('resize'));
  });

  // ----- Screens: Home, Library, Order, Reports; Quick Marker; Style flow; tour -----
  content.insertAdjacentHTML('beforeend', reportsHtml());
  const home = installHome(content, { go: (i, page) => go(i, page), openOrder: id => openOrder(id), sample: () => openSample(), state: host.state, message: host.message });
  const library = installLibrary(content, {
    go: (i, page) => go(i, page), message: host.message, openOrder: id => openOrder(id), cutPlanFor: id => cutPlanFor(id),
    newOrder: () => newOrder(), copy: (t, w) => copy(t, w), openLay: id => openLay(id),
    openMarker: id => openMarker(id), approveMarker: id => approve(id), useMarker: id => useMarker(id),
    editorJob: () => { const job = host.state().job; return job.name === demoJob.name ? null : job; },
  });
  const stock = installStock(content, { message: host.message, go: i => go(i), openOrder: id => openOrder(id) });
  const revise = installRevise(content, { message: host.message, openMarker: id => openMarker(id) });
  installQuick({ message: host.message }, content);
  // A sample tour that was cut short (tab closed) gives the visitor's own style back before the Style screen reads it.
  try { recoverInterrupted(localStorage); } catch { /* storage blocked */ }
  const style = installStyle({ message: host.message, editorState: host.state }, content);
  const tour = installTour({ control: style.control, show: index => go(index), message: host.message, styleScreen: STYLE_SCREEN, quickScreen: QUICK_SCREEN });

  // ----- Dialogs -----
  document.body.insertAdjacentHTML('beforeend', `
  <dialog id="about-dialog" class="about" aria-labelledby="about-title"><div class="dialog-body">
    <div class="about-head">${logo(48, `${PRODUCT} logo`)}<div><h2 id="about-title">${PRODUCT}</h2><p>Version ${esc(VERSION)} · ${isDesktop() ? 'Desktop app' : staticMode() ? 'Browser edition · runs on this device' : 'Browser app with local server'}</p></div></div>
    <p class="promise">Open source · runs on your own PC or server · your data stays in your factory.</p>
    <p>Pattern, digitizing, marker making, cut planning, roll inspection, spreading, cutting and bundle tracking in one offline app. No account, no cloud service and no tracking. All garment calculations run in Rust on this device or on your own server.</p>
    <p class="about-fun">Built by Sohit and contributors, with modern AI coding tools.</p>
    <dl><dt>Licence</dt><dd>Apache-2.0</dd>${CREDITS.map(([name, licence, use]) => `<dt>${esc(name)}</dt><dd>${esc(licence)} · ${esc(use)}</dd>`).join('')}</dl>
    <p class="hint">${!isDesktop() ? `Full texts: <a href="LICENSE.txt" target="_blank" rel="noopener">licence</a> · <a href="NOTICE.txt" target="_blank" rel="noopener">notice (with the jagua-rs source)</a> · <a href="THIRD-PARTY-NOTICES.txt" target="_blank" rel="noopener">third-party notices</a> · <a href="THIRD-PARTY-LICENSES.txt" target="_blank" rel="noopener">third-party licences</a>` : 'Full texts: LICENSE, NOTICE (with the jagua-rs source) and THIRD-PARTY-NOTICES.txt are in the app folder of the desktop installer and in the source code.'}</p>
    <div class="dialog-actions"><button type="button" class="primary" data-close>Close</button></div></div></dialog>
  <dialog id="token-dialog" aria-labelledby="token-title"><div class="dialog-body">
    <h2 id="token-title">Server access token</h2>
    <p>This BETA server is protected with an access token. Ask your administrator for it. The token is kept only in this browser tab and is removed when you close the tab.</p>
    <label>Access token<input id="token-input" type="password" autocomplete="off" spellcheck="false"></label>
    <p id="token-state" class="hint"></p>
    <div class="dialog-actions"><button type="button" id="token-clear" class="danger">Forget token</button><button type="button" data-close>Cancel</button><button type="button" id="token-save" class="primary">Save and connect</button></div></div></dialog>
  <dialog id="confirm-dialog" aria-labelledby="confirm-title"><div class="dialog-body"><h2 id="confirm-title">Please confirm</h2><p id="confirm-text"></p>
    <div class="dialog-actions"><button type="button" id="confirm-no">Cancel</button><button type="button" id="confirm-yes" class="primary">Continue</button></div></div></dialog>`);
  findAll<HTMLButtonElement>('dialog [data-close]').forEach(b => b.onclick = () => b.closest('dialog')!.close());

  // Every factory screen asks through this dialog, not the browser's box (C13-22).
  setAsk((text, yes) => confirmAction(text, yes));
  function confirmAction(text: string, yes: string): Promise<boolean> {
    const dialog = $<HTMLDialogElement>('#confirm-dialog');
    $('#confirm-text').textContent = text; $('#confirm-yes').textContent = yes;
    return new Promise(resolve => {
      const done = (value: boolean) => { dialog.close(); resolve(value); };
      $<HTMLButtonElement>('#confirm-yes').onclick = () => done(true); $<HTMLButtonElement>('#confirm-no').onclick = () => done(false);
      dialog.oncancel = () => resolve(false);
      dialog.showModal(); $<HTMLButtonElement>('#confirm-no').focus();
    });
  }

  // ----- Job context: the order the user works on; cut plan, rolls and floor screens read it -----
  const jobContext = $<HTMLButtonElement>('#job-context');
  function renderContext(): void {
    const order = jobDb.order(currentOrderId() ?? '');
    jobContext.hidden = !order;
    if (!order) return;
    const s = jobDb.style(order.styleId);
    // C14-64: the style screens (Make a style, Photo to marker, pattern import, digitize) work on their own style, so
    // the order's style name beside them read as the open style. There the chip names the order only, for the
    // cutting room screens.
    const apart = SCREENS.find(x => x.index === current)?.group === 'design';
    jobContext.classList.toggle('jc-apart', apart);
    jobContext.innerHTML = `<span class="jc-label">${apart ? 'Cutting order' : 'Order'}</span><strong>${esc(order.po)}</strong>${apart ? '' : `<span class="jc-style">${esc(s?.name ?? '')}</span>`}${icon('chevron-down')}`;
    jobContext.setAttribute('aria-label', apart
      ? `Current order ${order.po} for the cutting room screens; the style here is separate. Open its menu.`
      : `Current order ${order.po}${s ? `, style ${s.code} ${s.name}` : ''}. Open its menu.`);
  }
  jobContext.addEventListener('click', () => {
    const order = jobDb.order(currentOrderId() ?? ''); if (!order) return;
    const r = jobContext.getBoundingClientRect();
    const items: MenuItems = [
      { label: `Open order ${order.po}`, run: () => openOrder(order.id) },
      { label: 'Cut plan for this order', run: () => cutPlanFor(order.id) },
      { label: 'Rolls for this order', run: () => go(6) },
      { label: 'Lays on the cutting floor', run: () => go(8, 'tracking') },
      'separator',
      ...jobDb.orders().filter(o => o.id !== order.id).slice(0, 6).map(o => ({ label: `Switch to ${o.po} · ${jobDb.style(o.styleId)?.name ?? ''}`, run: () => { setCurrentOrder(o.id); sync(current); } })),
      'separator',
      { label: 'Clear current order', run: () => { setCurrentOrder(null); sync(current); } },
    ];
    openContextMenu(items, { x: r.left, y: r.bottom + 2 }, 'Current order');
  });
  window.addEventListener('beta-order', () => { renderContext(); renderCrumbs(); });
  // C14-47: screen-bar actions that depend on the database (Home: none while it is empty) follow its changes.
  jobDb.onChange(() => { renderContext(); renderSource(); renderActions(); });
  // fix16c (C16-24): engine downloads for later screens start once the first screen shows the open job database.
  const firstReady = (): void => { if (jobDb.source().ready) firstScreenShown(); };
  jobDb.onChange(firstReady); firstReady();

  // ----- Navigation state -----
  const byIndex = new Map(SCREENS.map(s => [s.index, s]));
  const nextButton = $<HTMLButtonElement>('#workflow-next');
  let nextStep = -1;
  function sync(index: number): void {
    const changed = index !== current;
    if (changed && CANVAS.has(index) !== CANVAS.has(current)) setRail(railPref(CANVAS.has(index)), false);
    current = index;
    const s = byIndex.get(index);
    renderTitle();
    // C14-68: the app's own date words ("12 Nov 2026"), never the browser locale's 11/12/2026.
    $('#print-date').textContent = dateText(localDay(Date.now()));
    app.dataset.activeScreen = String(index);
    if (index === HOME_SCREEN) home.render();
    if (index === LIBRARY_SCREEN || index === ORDER_SCREEN) library.activate(index);
    // The editor's file commands live in the screen bar on the editor only.
    const actions = $('#screen-actions');
    if (index === 0) { if (filebar.parentElement !== actions) actions.prepend(filebar); filebar.hidden = false; }
    renderActions();
    renderProcess();
    renderContext();
    nav.querySelector('.nav-order')?.toggleAttribute('hidden', !currentOrderId() && index !== ORDER_SCREEN);
    // Each screen change is a browser history entry, so Back and Forward (and the phone back gesture) move between screens.
    const hash = index === ORDER_SCREEN && library.orderId() ? `#/order/${encodeURIComponent(library.orderId()!)}` : s ? `#/${s.hash}` : '';
    if (hash && location.hash !== hash) { if (started && !fromAddress) history.pushState(null, '', hash); else history.replaceState(null, '', hash); }
    try { localStorage.setItem(LAST_KEY, String(index)); } catch { /* optional */ }
    app.classList.remove('nav-open'); $('#menu-toggle').setAttribute('aria-expanded', 'false');
    closeTools(false);
    if (changed) { content.scrollTop = 0; $('#screen-info-text').hidden = true; $('#screen-info').setAttribute('aria-expanded', 'false'); }
    $('#sb-screen').textContent = '';
  }
  /** Breadcrumbs are the screen's heading: "Library › PO-2401 › Cut plan". The last crumb is the h1. */
  function crumbs(): Array<{ text: string; go?: () => void }> {
    const s = byIndex.get(current);
    const navName = nav.querySelector<HTMLElement>(`[data-screen="${current}"] .nav-label`)?.textContent ?? s?.title ?? '';
    const own = screenTitle(current);
    const title = own?.title ?? (s?.titleKey ? label(s.titleKey as LabelKey) : navName);
    const order = jobDb.order(currentOrderId() ?? '');
    const lib = { text: 'Library', go: () => go(LIBRARY_SCREEN) };
    if (current === HOME_SCREEN) return [{ text: navName }];
    if (current === LIBRARY_SCREEN) return [{ text: 'Library' }];
    if (current === ORDER_SCREEN) { const o = jobDb.order(library.orderId() ?? ''); return [lib, { text: o ? `${o.po} · ${jobDb.style(o.styleId)?.name ?? ''}` : 'Order' }]; }
    if (current === STYLE_SCREEN && own) return [...own.eyebrow.split(' · ').filter(Boolean).map((t, i) => ({ text: t, go: i === 0 ? undefined : undefined })), { text: own.title }];
    const group = GROUPS.find(g => g.key === s?.group)?.label;
    const job = order && [0, 1, 6, 7, 8].includes(current) ? [lib, { text: order.po, go: () => openOrder(order.id) }] : group ? [{ text: group }] : [];
    if (current === 0) return [...job, { text: title }, ...(host.state().job.name ? [{ text: markerDisplayName(host.state().job) }] : [])];
    return [...job, { text: title }];
  }
  function renderCrumbs(): void {
    const list = crumbs();
    $('#crumbs').innerHTML = list.map((c, i) => i === list.length - 1
      ? `<li><h1 id="screen-title" tabindex="-1">${esc(c.text)}</h1></li>`
      : `<li>${c.go ? `<button type="button" class="crumb" data-crumb="${i}">${esc(c.text)}</button>` : `<span class="crumb-text">${esc(c.text)}</span>`}</li>`).join('');
    $('#crumbs').querySelectorAll<HTMLButtonElement>('[data-crumb]').forEach(b => b.onclick = () => list[Number(b.dataset.crumb)]?.go?.());
  }
  /** Top-bar title (phones) and the document title follow the breadcrumbs. */
  function renderTitle(): void {
    const s = byIndex.get(current);
    const navName = nav.querySelector<HTMLElement>(`[data-screen="${current}"] .nav-label`)?.textContent ?? s?.title ?? '';
    const own = screenTitle(current);
    const title = own?.title ?? (s?.titleKey ? label(s.titleKey as LabelKey) : navName);
    $('#topbar-title').textContent = title; $('#topbar-group').textContent = own?.eyebrow ?? '';
    renderCrumbs();
    $('#print-title').textContent = title;
    document.title = `${title} · ${PRODUCT}`;
    $('#screen-info-text').textContent = screenInfo();
  }
  /** The one-line description each screen used to show under its big title, now behind the (i) button. */
  function screenInfo(): string {
    const section = current === 0 ? null : find<HTMLElement>(`#screen-${current}`);
    return section?.querySelector<HTMLElement>('.floor-heading p, .screen-head p, .floor-top p, [data-screen-info]')?.textContent?.trim()
      ?? ({ 0: 'Nest pattern pieces across the fabric width, check the marker and export files for the plotter and cutter.', 9: 'Today in the cutting room, open orders and ways to start.', 13: 'All orders, styles, markers, lays and rolls in the job database.', 14: 'One order: quantities by colour and size, fabric groups, markers, lays and progress.', 12: 'From a new style to a cut-ready marker.', 11: 'Photograph paper pattern pieces and make a marker on a phone.' } as Record<number, string>)[current] ?? '';
  }
  $('#screen-info').addEventListener('click', () => { const t = $('#screen-info-text'); t.hidden = !t.hidden || !t.textContent; $('#screen-info').setAttribute('aria-expanded', String(!t.hidden)); });
  window.addEventListener('beta-title', () => { renderTitle(); renderProcess(); });
  window.addEventListener('beta-process', () => renderProcess());
  window.addEventListener('beta-screen', event => sync((event as CustomEvent<number>).detail));
  document.addEventListener('click', event => { if ((event.target as Element).closest('[data-floor-page]')) queueMicrotask(() => { renderProcess(); renderActions(); }); });
  // A screen whose actions depend on its own state (Bundles with or without an order) asks for a redraw.
  window.addEventListener('beta-actions', () => renderActions());

  // ----- Screen actions (per screen; the shell draws them in the screen bar) -----
  const screenActions = new Map<number, () => Array<{ id: string; label: string; icon?: string; primary?: boolean; run: () => void; title?: string }>>();
  function renderActions(): void {
    const box = $('#screen-actions');
    box.querySelectorAll('.sa-btn').forEach(b => b.remove());
    if (current !== 0) filebar.hidden = true;
    const list = screenActions.get(current)?.() ?? [];
    for (const a of list) {
      const b = document.createElement('button'); b.type = 'button'; b.className = `sa-btn small${a.primary ? ' primary' : ''}`; b.id = `sa-${a.id}`;
      b.innerHTML = `${a.icon ? icon(a.icon) : ''}<span>${esc(a.label)}</span>`; if (a.title) b.title = a.title;
      b.onclick = a.run; box.append(b);
    }
  }
  function setScreenActions(index: number, provider: () => Array<{ id: string; label: string; icon?: string; primary?: boolean; run: () => void; title?: string }>): void { screenActions.set(index, provider); if (index === current) renderActions(); }

  // ----- Process bar -----
  function renderProcess(): void {
    const h = processHost(current);
    const at = h?.current() ?? null;
    processbar.hidden = !at || phoneHideProcess();
    const done = new Set(h?.done?.() ?? []);
    let active = -1;
    processbar.querySelectorAll<HTMLButtonElement>('[data-step]').forEach(b => {
      const i = Number(b.dataset.step), key = PROCESS[i]!.key;
      if (key === at) { b.setAttribute('aria-current', 'step'); active = i; } else b.removeAttribute('aria-current');
      b.classList.toggle('done', done.has(key));
    });
    const subs = h?.substeps?.() ?? [];
    const sub = $('#process-sub');
    sub.hidden = !subs.length;
    sub.innerHTML = subs.map(s => `<li><button type="button" data-sub="${esc(s.key)}"${s.current ? ' aria-current="step"' : ''}${s.disabled ? ' aria-disabled="true"' : ''} class="${s.done ? 'done' : ''}">${s.done ? icon('check') : ''}${esc(s.label)}</button></li>`).join('');
    nextStep = active >= 0 && active < PROCESS.length - 1 && current !== STYLE_SCREEN ? active + 1 : -1;
    nextButton.hidden = nextStep < 0;
    if (nextStep >= 0) {
      const next = PROCESS[nextStep]!, name = processbar.querySelector<HTMLElement>(`[data-step="${nextStep}"] .step-name`)?.textContent ?? next.label;
      $('.next-name', nextButton).textContent = name;
      nextButton.setAttribute('aria-label', `Next step: ${nextStep + 1} ${name}. ${next.hint}`);
    }
    // Keep the current step in view when the bar scrolls (narrow windows).
    const list = $('#process-steps'), cur = list.querySelector<HTMLElement>('[aria-current=step]');
    if (cur && !processbar.hidden && list.scrollWidth > list.clientWidth) { const a = cur.getBoundingClientRect(), r = list.getBoundingClientRect(); list.scrollLeft += a.left + a.width / 2 - (r.left + r.width / 2); }
  }
  function phoneHideProcess(): boolean { try { return localStorage.getItem(PROCESS_KEY) === 'hidden'; } catch { return false; } }
  function openStep(key: ProcessKey | string): void {
    const h = processHost(current);
    if (h?.go?.(key)) { renderProcess(); return; }
    const step = PROCESS.find(s => s.key === key); if (!step) return;
    // Style, Pattern and Grade open the Style flow at that step.
    if (step.screen === STYLE_SCREEN) { go(STYLE_SCREEN); queueMicrotask(() => { processHost(STYLE_SCREEN)?.go?.(key); renderProcess(); }); return; }
    go(step.screen, step.floorPage);
  }
  processbar.addEventListener('click', event => {
    const b = (event.target as Element).closest<HTMLButtonElement>('[data-step]');
    if (b) { openStep(PROCESS[Number(b.dataset.step)]!.key); return; }
    const sub = (event.target as Element).closest<HTMLButtonElement>('[data-sub]');
    if (sub && sub.getAttribute('aria-disabled') !== 'true') { processHost(current)?.go?.(sub.dataset.sub!); renderProcess(); }
  });
  nextButton.addEventListener('click', () => { const step = PROCESS[nextStep]; if (step) { openStep(step.key); content.focus({ preventScroll: true }); } });

  async function go(index: number, floorPage?: string, focus?: string): Promise<void> {
    await host.show(index);
    if (floorPage) { find<HTMLButtonElement>(`[data-floor-page="${floorPage}"]`)?.click(); sync(index); }
    if (focus) { const target = find<HTMLElement>(focus); target?.scrollIntoView({ block: 'center' }); target?.focus(); }
  }
  document.addEventListener('click', event => {
    const target = event.target as Element;
    const goButton = target.closest<HTMLElement>('[data-go]');
    if (goButton) { go(Number(goButton.dataset.go), goButton.dataset.page, goButton.dataset.focus); return; }
    const act = target.closest<HTMLElement>('[data-act]');
    if (act) void action(act.dataset.act!, act);
    if (target.closest('[data-print]')) window.print();
  });
  // A translated drawer is still keyboard accessible unless it is inert.
  function syncDrawer(): void {
    const closed = phone.matches && !app.classList.contains('nav-open');
    if (closed && sidebar.contains(document.activeElement)) $('#menu-toggle').focus();
    sidebar.inert = closed;
    sidebar.setAttribute('aria-hidden', String(closed));
    $('#menu-toggle').setAttribute('aria-expanded', String(!closed && phone.matches));
  }
  new MutationObserver(syncDrawer).observe(app, { attributes: true, attributeFilter: ['class'] });
  phone.addEventListener('change', syncDrawer);
  syncDrawer();
  $('#menu-toggle').addEventListener('click', () => {
    const open = !app.classList.contains('nav-open'); app.classList.toggle('nav-open', open);
    syncDrawer(); if (!open) $('#menu-toggle').focus(); if (open) {
      const target = Array.from(sidebar.querySelectorAll<HTMLElement>('[role=treeitem][tabindex="0"], button, a[href]')).find(e => !e.closest('[hidden]') && e.getClientRects().length && !e.hasAttribute('disabled'));
      sidebar.tabIndex = -1; (target ?? sidebar).focus();
    }
  });
  // "⋯": theme, backup and About (phones: also units and search).
  const more = $<HTMLButtonElement>('#topbar-more');
  function closeTools(focus: boolean): void { if (!header.classList.contains('tools-open')) return; header.classList.remove('tools-open'); more.setAttribute('aria-expanded', 'false'); if (focus) more.focus(); }
  more.addEventListener('click', () => {
    const open = !header.classList.contains('tools-open'); header.classList.toggle('tools-open', open); more.setAttribute('aria-expanded', String(open));
    if (open) $<HTMLElement>('#topbar-extra', header).querySelector<HTMLElement>('select, button')?.focus();
  });
  document.addEventListener('click', event => { if (header.classList.contains('tools-open') && !header.contains(event.target as Node)) closeTools(false); });
  document.addEventListener('keydown', event => {
    if (event.key !== 'Escape') return;
    if (app.classList.contains('nav-open')) { app.classList.remove('nav-open'); $('#menu-toggle').focus(); }
    closeTools(true);
  });

  async function action(name: string, element: HTMLElement): Promise<void> {
    const click = (selector: string) => find<HTMLElement>(selector)?.click();
    switch (name) {
      case 'open-file': click('#open-button'); break;
      case 'new-marker': go(0); click('#open-button'); break;
      case 'open-project': click('#project-open'); break;
      case 'demo': click('#demo'); go(0); break;
      case 'tour': tour.start(); break;
      case 'sample': openSample(); break;
      case 'new-pattern':
        if (await confirmAction('Start a blank pattern? The current pattern draft is replaced. Save it first with Save pattern file if you need it.', 'Start blank pattern')) { go(4); click('#pd-new'); }
        break;
      case 'export': {
        const button = find<HTMLButtonElement>(`[data-export="${element.dataset.format}"]`);
        if (button) { button.click(); host.message('Preparing the file from the current marker…'); }
        break;
      }
      case 'recent': {
        const recent = find<HTMLSelectElement>('#native-recent');
        if (recent) { recent.value = element.dataset.path ?? ''; recent.dispatchEvent(new Event('change')); }
        break;
      }
    }
  }

  // ----- Job database actions shared by the explorer, palette, Home and Library -----
  function openOrder(id: string): void { setCurrentOrder(id); library.showOrder(id); go(ORDER_SCREEN); explorer.reveal(id); }
  function cutPlanFor(id: string): void {
    setCurrentOrder(id);
    // C12-14: start with the approved marker of the first fabric that still has garments to plan (the main fabric
    // first), not the marker that happens to be open; keep the open one when it is already right.
    const order = jobDb.order(id), link = markerLink(host.state().job), approved = order ? approvedMarkers(order.id) : [];
    if (order && approved.length) {
      const rows = jobDb.progress(order.id).rows.filter(r => r.colour && r.size);
      const open = (g: string, i: number) => rows.reduce((a, r) => a + Math.max(0, r.ordered - (r.planned_by_group?.[g] ?? (i === 0 ? r.planned : 0))), 0);
      const group = order.fabricGroups.find((g, i) => open(g.id, i) > 0 && approved.some(m => m.fabricGroup === g.id)) ?? order.fabricGroups.find(g => approved.some(m => m.fabricGroup === g.id));
      const inGroup = approved.filter(m => m.fabricGroup === group?.id);
      const perGarment = (m: typeof approved[number]) => m.lengthMm / Math.max(1, Object.values(m.ratio).reduce((a, b) => a + b, 0));
      const best = [...inGroup].sort((a, b) => perGarment(a) - perGarment(b))[0];
      if (best && !inGroup.some(m => m.id === link?.id)) { useMarker(best.id); return; }
    }
    go(1); window.dispatchEvent(new CustomEvent('beta-plan-order', { detail: id }));
  }
  function openLay(id: string): void { const lay = jobDb.lays().find(l => l.id === id); if (lay) setCurrentOrder(lay.orderId); go(8, 'tracking'); host.message(`Lay ${id}: ${lay ? `${lay.colour}, ${lay.plies} plies, ${lay.status}.` : ''} The cutting floor shows the lays prepared on this computer.`); }
  function openSample(): void {
    const had = jobDb.orders().length && !jobDb.source().sample;
    const run = async () => {
      // A click (or a link) right after start-up waits for the job database instead of failing.
      if (!jobDb.source().ready) {
        host.message('Opening the job database…');
        await new Promise<void>(resolve => {
          const finish = () => { clearTimeout(timer); window.removeEventListener('beta-jobdb', done); resolve(); };
          const done = () => { if (jobDb.source().ready) finish(); };
          const timer = setTimeout(finish, 60000); window.addEventListener('beta-jobdb', done);
        });
      }
      try { await jobDb.openSample(); } catch (error) { host.message(`The sample factory could not open: ${error instanceof Error ? error.message : String(error)}`, true); return; }
      const first = jobDb.orders()[0];
      // The sample's rolls are in the job database already; the Rolls screen reads them there (C11-13).
      if (first) setCurrentOrder(first.id);
      // Approved sample markers: the first goes to the marker workspace (unless it holds the user's own marker), all go
      // to Batch markers as done and approved, with two new ratios waiting.
      const approved = jobDb.markers().filter(m => m.status === 'approved' && hasMarkerPayload(m.id));
      const job = host.state().job;
      const plain = !job.pieces.length || (job.meta?.source === 'Original synthetic demo' && job.name === 'Everyday shirt · demo');
      const own = approved.find(m => m.orderId === first?.id) ?? approved[0];
      if (own && plain) openJobMarker(own.id, { stay: true });
      window.dispatchEvent(new CustomEvent('beta-batch-sample', { detail: approved.map(m => ({ ...markerPayload(m.id)!, name: m.name })) }));
      const n = (k: number, w: string) => `${k} ${w}${k === 1 ? '' : 's'}`;
      host.message(`Sample factory opened: ${n(jobDb.orders().length, 'order')}, ${n(jobDb.styles().length, 'style')}, ${n(jobDb.markers().length, 'marker')}, ${n(jobDb.lays().length, 'lay')} and ${n(jobDb.rolls().length, 'roll')}. All names and numbers are invented.`);
      go(HOME_SCREEN); explorer.render();
    };
    // fix14b: on a shared server the sample replaces the job database for everyone, so it is always asked.
    if (sharedJobDb() && jobDb.orders().length) void confirmAction('Open the sample factory? It replaces the shared job database on this server for everyone: orders, styles, markers, lays, rolls and floor records. Save the job database first (File › Job database › Save) to keep it.', 'Replace for everyone').then(ok => { if (ok) void run(); });
    else if (had) void confirmAction('Open the sample factory? It replaces the orders in this browser’s job database. Save a project file first (File menu) to keep them. Your patterns, markers and floor records stay.', 'Open sample factory').then(ok => { if (ok) void run(); });
    else void run();
  }
  function newOrder(styleId?: string): void { go(LIBRARY_SCREEN); library.newOrder(styleId); }

  // ----- Markers in the job database: save, approve, open, use in the cut plan -----
  const checksPassed = (): boolean => { const c = find<HTMLElement>('#check-status'); return !!c && !c.classList.contains('bad') && !c.classList.contains('neutral') && c.textContent !== 'Checks unavailable'; };
  const markerSave = installMarkerSave({ message: host.message, checksPassed, newOrder: styleId => newOrder(styleId) });
  /** Open a saved marker in the marker workspace; a record without a layout opens its row in the Library. */
  function openMarker(id: string): void {
    const m = jobDb.markers().find(x => x.id === id);
    if (m?.orderId) setCurrentOrder(m.orderId);
    if (openJobMarker(id)) { host.message(`${m?.name ?? 'Marker'} version ${m?.version ?? 1} (${m?.status ?? 'draft'}) opened from the job database.`); return; }
    go(LIBRARY_SCREEN); library.showTab('markers', id);
    host.message(`${m?.name ?? 'This marker'} is a record without a saved layout. Nest the order's marker in the marker workspace and save it to the job database.`);
  }
  async function approve(id: string): Promise<void> {
    try { const m = await approveMarker(id); host.message(`${m.name} version ${m.version} is approved for cutting. The cut plan for ${jobDb.order(m.orderId)?.po ?? 'this order'} can use it.`); }
    catch (error) { host.message(`Not approved: ${markerError(error)}`, true); }
  }
  /** Cut plan with an approved marker of the order: open it in the workspace, then fill the plan from the order. */
  function useMarker(id: string): void {
    const m = jobDb.markers().find(x => x.id === id); if (!m) return;
    if (!['approved', 'plotted', 'cut'].includes(m.status)) { host.message('Only an approved marker can go to the cut plan. Approve it first.', true); return; }
    setCurrentOrder(m.orderId);
    if (!openJobMarker(id)) { host.message('This marker has no saved layout.', true); return; }
    go(1);
    window.dispatchEvent(new CustomEvent('beta-plan-order', { detail: m.orderId }));
    host.message(`Cut plan uses ${m.name} version ${m.version} (approved). Check the quantities, then choose Make cut plan.`);
  }
  function saveCurrentMarker(): void { markerSave.open(host.state(), { source: 'workspace' }); }
  // The Style flow's "Save to an order" (fix12): the same dialog, with the Style flow's checked marker.
  window.addEventListener('beta-save-marker', event => {
    const d = (event as CustomEvent<MarkerPayload & { checked?: boolean; styleId?: string }>).detail;
    if (d?.job && d.result) markerSave.open({ job: d.job, result: d.result }, { source: 'workspace', checked: d.checked, ...(d.styleId ? { styleId: d.styleId } : {}) });
  });
  // Plot title block: a marker from the job database brings its order, fabric group, style and lay plies.
  setPlotTitleDefaults(() => {
    const link = markerLink(host.state().job); if (!link) return null;
    const m = jobDb.markers().find(x => x.id === link.id), order = jobDb.order(link.orderId);
    const plies = Math.max(0, ...jobDb.lays().filter(l => l.markerId === link.id).map(l => l.plies));
    const group = order?.fabricGroups.find(g => g.id === m?.fabricGroup);
    return { order: order?.po, fabric: group ? fabricShort(group.name) : undefined, style: jobDb.style(order?.styleId ?? '')?.name, ...(plies ? { plies } : {}) };
  });
  /** Marker workspace chip: the job-database marker on the canvas (name, version, status), or nothing. */
  function renderJobChip(): void {
    const chip = find<HTMLElement>('#mw-job-chip'); if (!chip) return;
    const link = markerLink(host.state().job);
    chip.hidden = !link;
    if (!link) return;
    chip.textContent = `${link.name} · v${link.version} · ${statusLabel(link.status).toLowerCase()}`;
    chip.className = `tag${link.status === 'approved' ? ' ok' : ''}`;
    chip.title = `Saved in the job database under order ${jobDb.order(link.orderId)?.po ?? ''}. A change saves a new version.`;
  }
  /** Workspace title and breadcrumb: the style and marker name when the marker comes from the job database. */
  function renderMarkerTitle(): void {
    const el = find<HTMLElement>('#job-title'), text = markerDisplayName(host.state().job);
    if (el && el.textContent !== text) el.textContent = text;
    if (current === 0) renderTitle();
  }
  window.addEventListener('beta-marker-link', renderMarkerTitle);
  jobDb.onChange(renderMarkerTitle);
  window.addEventListener('beta-marker-link', renderJobChip);
  jobDb.onChange(renderJobChip);
  { const title = find<HTMLElement>('#job-title'); if (title) new MutationObserver(() => { renderJobChip(); renderMarkerTitle(); }).observe(title, { childList: true, characterData: true, subtree: true }); }
  // Screens ask for a command by id (the marker workspace's Save menu: "Save to job database…").
  window.addEventListener('beta-command', event => { runCommand(String((event as CustomEvent<string>).detail)); });
  async function approveCurrentMarker(): Promise<void> {
    const link = markerLink(host.state().job);
    if (!link) { markerSave.open(host.state(), { status: 'approved', source: 'workspace' }); return; }
    if (!checksPassed()) { host.message('The marker must pass its checks before approval. See Checks in the marker workspace.', true); return; }
    await approve(link.id);
  }
  // Batch markers: an approved marker goes into the job database. With one clear order and fabric group it is saved at
  // once; otherwise the save dialog asks.
  window.addEventListener('beta-save-marker', event => {
    const item = (event as CustomEvent<MarkerPayload & { name: string }>).detail;
    const order = jobDb.order(currentOrderId() ?? ''), groups = order ? fittingGroups(order, item.job) : [];
    if (order && groups.length === 1) {
      host.message(`Saving ${item.name} to order ${order.po}: the job database checks the marker first…`);
      void saveMarker({ orderId: order.id, fabricGroupId: groups[0]!.id, name: item.name, status: 'approved', payload: { job: item.job, result: item.result }, preset: item.result.search?.preset })
        .then(m => host.message(`${m.name} version ${m.version} approved and saved to order ${order.po} (${fabricShort(groups[0]!.name)}).`), error => host.message(`Approved in the batch, but not saved to the job database: ${markerError(error)}`, true));
    } else markerSave.open({ job: item.job, result: item.result }, { status: 'approved', source: 'batch' });
  });
  function openJobFile(): void {
    const input = document.createElement('input'); input.type = 'file'; input.accept = '.betajob,.json,application/json';
    // C11-51: check the file first (readable, passes the Rust checks), then ask in the app; plain words on failure.
    input.onchange = () => { const file = input.files?.[0]; if (!file) return; void (async () => {
      const bytes = new Uint8Array(await file.arrayBuffer());
      try { JSON.parse(new TextDecoder().decode(bytes)); } catch { host.message(`${file.name} is not a BETA job database file. Choose a .betajob file saved with File › Job database › Save.`, true); return; }
      try { const { loadJobDbWasm } = await import('./jobdb'); (await loadJobDbWasm()).jobdb_open(bytes); }
      catch (error) { host.message(`${file.name} cannot be opened: ${error instanceof Error ? error.message : String(error)}. Nothing was changed.`, true); return; }
      if (!(await confirmAction(`Open ${file.name}? It replaces the ${sharedJobDb() ? 'shared job database on this server, for everyone' : 'job database in this browser'} (orders, styles, markers, lays and rolls).`, 'Replace and open'))) return;
      await jobDb.openProject(file).then(() => host.message(`${file.name} opened.`), error => host.message(`Not opened: ${error instanceof Error ? error.message : String(error)}`, true));
    })(); };
    input.click();
  }
  function copy(text: string, what: string): void { void navigator.clipboard?.writeText(text).then(() => host.message(`${what} copied: ${text}`), () => host.message(`${what}: ${text}`)); }
  const explorer = installExplorer($('#explorer-tree'), {
    openOrder, openStyle: id => { go(LIBRARY_SCREEN); library.showTab('styles', id); }, openMarker,
    openLay, openRolls: () => go(6), openLibrary: tab => { go(LIBRARY_SCREEN); if (tab) library.showTab(tab); }, cutPlanFor, sample: openSample, newOrder: () => newOrder(), copy,
  });
  $('#ex-new').addEventListener('click', () => newOrder());
  const palette = installPalette({ openOrder, openStyle: id => { go(LIBRARY_SCREEN); library.showTab('styles', id); }, openMarker, openLay, openRoll: id => { go(LIBRARY_SCREEN); library.showTab('rolls', id); } });
  $('#global-search').addEventListener('click', () => palette.open());
  const menubar = installMenubar($('#menubar'));
  installLongPress();

  // ----- Reports -----
  function reportsHtml(): string {
    return `<section id="screen-10" class="screen reports-screen" hidden aria-labelledby="screen-title"><p class="sr-only" data-screen-info>Every report is made on this computer from checked data.</p><div id="reports-body"></div></section>`;
  }

  // ----- Commands: menus, palette, keys -----
  const screenCmd = (index: number, id: string, labelText: string, menu: Command['menu'], keys?: string, words?: string, iconName?: string, page?: string): Command =>
    ({ id, label: labelText, menu, group: 'screens', keys, words, icon: iconName, run: () => go(index, page) });
  // C14-14: `dataset` is read-only, so Object.assign(span, { dataset }) threw and every Export marker command did nothing.
  const exportCmd = (format: string, labelText: string): Command => ({ id: `export.${format}`, label: labelText, menu: 'file', group: 'export', submenu: 'Export marker', icon: 'download', when: () => !!find(`[data-export="${format}"]`), run: () => { go(0); const span = document.createElement('span'); span.dataset.format = format; void action('export', span); } });
  const screenUndo = (redo: boolean) => { const root = current === 0 ? find('.workspace') : find(`#screen-${current}`); root?.querySelector<HTMLButtonElement>(`button[id$="${redo ? 'redo' : 'undo'}"]:not([disabled])`)?.click(); };
  addCommands([
    // File
    { id: 'order.new', label: 'New order…', menu: 'file', group: 'new', keys: 'Alt+N', icon: 'plus', run: () => newOrder() },
    { id: 'style.new', label: 'New style', menu: 'file', group: 'new', icon: 'style', run: () => go(STYLE_SCREEN) },
    { id: 'sample.open', label: 'Open sample factory', menu: 'file', group: 'open', words: 'demo example data', icon: 'demo', run: openSample },
    { id: 'marker.open', label: 'Open DXF pieces or marker file…', menu: 'file', group: 'open', keys: 'Ctrl+O', icon: 'open', run: () => { go(0); find<HTMLElement>('#open-button')?.click(); } },
    { id: 'project.save', label: 'Save project file (all work)', menu: 'file', group: 'project', keys: 'Ctrl+S', words: 'backup', icon: 'save', when: () => !!find('#backup-save') || !!find('#project-save'), run: () => (find<HTMLElement>('#backup-save') ?? find<HTMLElement>('#project-save'))?.click() },
    { id: 'project.open', label: 'Open project file…', menu: 'file', group: 'project', words: 'restore backup', icon: 'upload', when: () => !!find('#backup-restore') || !!find('#project-open'), run: () => (find<HTMLElement>('#backup-restore') ?? find<HTMLElement>('#project-open'))?.click() },
    { id: 'jobdb.save', label: 'Save job database only (.betajob)', menu: 'file', group: 'project', submenu: 'Job database', icon: 'save', when: () => !!jobDb.database(), run: async () => { const blob = await jobDb.saveProject(); if (blob) { await downloadFile(blob, `factory-${localDay(Date.now())}.betajob`); host.message('Job database saved to your downloads.'); } } },
    { id: 'jobdb.open', label: 'Open job database file…', menu: 'file', group: 'project', submenu: 'Job database', icon: 'upload', when: () => !!jobDb.database(), run: () => openJobFile() },
    { id: 'floor.save', label: 'Save floor records file', menu: 'file', group: 'project', submenu: 'Floor records', icon: 'save', when: () => !!find('#floor-backup'), run: () => find<HTMLElement>('#floor-backup')?.click() },
    { id: 'floor.restore', label: 'Restore floor records file…', menu: 'file', group: 'project', submenu: 'Floor records', icon: 'upload', when: () => !!find('#floor-restore'), run: () => find<HTMLInputElement>('#floor-restore')?.click() },
    { id: 'import.orders', label: 'Import orders (CSV or Excel)…', menu: 'file', group: 'import', submenu: 'Import', icon: 'upload', run: () => go(8, 'imports') },
    { id: 'import.rolls', label: 'Import roll list (CSV)…', menu: 'file', group: 'import', submenu: 'Import', icon: 'upload', run: () => { go(6); find<HTMLInputElement>('#roll-file')?.click(); } },
    { id: 'import.plt', label: 'Compare a CAD marker (PLT)…', menu: 'file', group: 'import', submenu: 'Import', icon: 'compare', run: () => go(2) },
    { id: 'import.history', label: 'Import old floor records or backup…', menu: 'file', group: 'import', submenu: 'Import', icon: 'upload', words: 'migration history legacy old production backup', run: () => { go(REVISE_SCREEN); revise.show('history'); } },
    { id: 'import.dxf-rul', label: 'Open a graded DXF (base size + .RUL)…', menu: 'file', group: 'import', submenu: 'Import', icon: 'open', words: 'aama astm grading rules rul base size', run: () => { go(0); find<HTMLElement>('#open-button')?.click(); } },
    { id: 'import.dxf-check', label: 'Check a DXF or RUL file (round trip)…', menu: 'file', group: 'import', submenu: 'Import', icon: 'check', words: 'aama astm interchange grading rules unsupported', run: () => { go(REVISE_SCREEN); revise.show('dxf'); } },
    exportCmd('plt', 'PLT plotter file'), exportCmd('dxf', 'DXF marker'), exportCmd('pdf', 'PDF, full size'), exportCmd('mini', 'Mini-marker PDF'), exportCmd('iso', 'ISO cutter file'), exportCmd('report', 'Marker report (text)'), exportCmd('xlsx', 'Excel report'),
    { id: 'marker.plot', label: 'Plot and print marker…', menu: 'file', group: 'print', words: 'plotter title block calibration pdf tiles', icon: 'plot', run: () => { go(0); requestAnimationFrame(() => find<HTMLElement>('#mw-plot')?.click()); } },
    { id: 'print', label: 'Print this screen', menu: 'file', group: 'print', keys: 'Ctrl+P', icon: 'print', run: () => window.print() },
    // Edit
    { id: 'edit.undo', label: 'Undo', menu: 'edit', group: 'history', keysHint: 'Ctrl+Z', icon: 'undo', when: () => [0, 4, STYLE_SCREEN].includes(current), run: () => screenUndo(false) },
    { id: 'edit.redo', label: 'Redo', menu: 'edit', group: 'history', keysHint: 'Ctrl+Y', icon: 'redo', when: () => [0, 4, STYLE_SCREEN].includes(current), run: () => screenUndo(true) },
    { id: 'edit.find', label: 'Find in this table', menu: 'edit', group: 'find', keys: 'Ctrl+F', icon: 'search', when: () => !!(current === 0 ? null : find(`#screen-${current} .dt-search`)), run: () => { const i = find<HTMLInputElement>(`#screen-${current} .dt-search`); i?.focus(); i?.select(); } },
    { id: 'search', label: 'Search everything…', menu: 'edit', group: 'find', keys: 'Ctrl+K or /', icon: 'search', words: 'command palette go to', run: () => palette.open() },
    // View
    { id: 'view.explorer', label: 'Explorer', menu: 'view', group: 'panels', keys: 'Ctrl+B', checked: () => !app.classList.contains('nav-rail'), run: () => { if (phone.matches) $('#menu-toggle').click(); else setRail(!app.classList.contains('nav-rail'), true); } },
    { id: 'view.process', label: 'Process bar', menu: 'view', group: 'panels', checked: () => !phoneHideProcess(), run: () => { try { localStorage.setItem(PROCESS_KEY, phoneHideProcess() ? 'shown' : 'hidden'); } catch { /* */ } renderProcess(); } },
    { id: 'view.comfortable', label: 'Larger text and controls', menu: 'view', group: 'density', words: 'density comfortable touch', checked: () => document.documentElement.dataset.density === 'comfortable', run: () => { const on = document.documentElement.dataset.density !== 'comfortable'; if (on) document.documentElement.dataset.density = 'comfortable'; else delete document.documentElement.dataset.density; try { localStorage.setItem(DENSITY_KEY, on ? 'comfortable' : 'compact'); } catch { /* */ } window.dispatchEvent(new Event('resize')); } },
    ...(['light', 'dark', 'system'] as const).map(t => ({ id: `theme.${t}`, label: { light: 'Light theme', dark: 'Dark theme', system: 'Theme same as computer' }[t], menu: 'view' as const, group: 'theme', checked: () => theme === t, run: () => setTheme(t) })),
    ...(['cm', 'inch'] as const).map(u => ({ id: `units.${u}`, label: u === 'cm' ? 'Units: centimetres' : 'Units: inches (marker lengths in yards; rolls, cut plans and costs in metres)', menu: 'view' as const, group: 'units', checked: () => appUnit() === u, run: () => setAppUnit(u) })),
    // C14-65: one paper size for the print pages, tickets, stickers and Shop tiles.
    ...(['a4', 'letter'] as const).map(p => ({ id: `paper.${p}`, label: `Paper: ${paperName(p)}`, menu: 'view' as const, group: 'paper', words: 'print page size letter a4', checked: () => paperSize() === p, run: () => { setPaperSize(p); host.message(`Printouts and PDF labels use ${paperName(p)} paper.`); } })),
    { id: 'mode.shop', label: 'Small shop mode (phone, big buttons)', menu: 'view', group: 'mode', words: 'shop tailor phone simple cloth calculator', icon: 'photo-marker', run: () => switchMode('shop') },
    // Job
    screenCmd(HOME_SCREEN, 'go.home', 'Home', 'job', 'G then H', 'dashboard start', 'home'),
    screenCmd(LIBRARY_SCREEN, 'go.library', 'Library: orders, styles, markers', 'job', 'G then L', 'orders list', 'library'),
    screenCmd(REVISE_SCREEN, 'go.revisions', 'Pattern revisions and stale markers', 'job', undefined, 'revision approve stale pattern change compare sample note fit', 'layers'),
    { id: 'go.order', label: 'Current order', menu: 'job', group: 'screens', keys: 'G then O', icon: 'file', when: () => !!currentOrderId(), run: () => openOrder(currentOrderId()!) },
    screenCmd(STYLE_SCREEN, 'go.style', 'Make a style', 'job', 'G then S', 'pattern block grade', 'style'),
    screenCmd(QUICK_SCREEN, 'go.quick', 'Photo to marker', 'job', undefined, 'phone paper pattern scan', 'photo-marker'),
    screenCmd(4, 'go.pattern', 'Import a pattern (Seamly2D or BETA file)', 'job', undefined, 'seamly measurements formulas', 'pattern'),
    screenCmd(5, 'go.digitize', staticMode() ? 'Digitize (A3 board, desktop app or server)' : 'Digitize (A3 board)', 'job', undefined, 'scan photo', 'digitize'),
    // Marker
    screenCmd(0, 'go.marker', 'Marker editor', 'marker', 'G then M', 'nest nesting', 'marker'),
    { id: 'marker.demo', label: 'Load demo marker', menu: 'marker', group: 'file', icon: 'demo', run: () => { find<HTMLElement>('#demo')?.click(); go(0); } },
    { id: 'marker.nest', label: 'Nest marker', menu: 'marker', group: 'run', icon: 'play', when: () => !!find('#nest'), run: () => { go(0); find<HTMLElement>('#nest')?.click(); } },
    screenCmd(BATCH_SCREEN, 'go.batch', 'Batch markers', 'marker', 'G then Q', 'queue overnight many markers', 'batch'),
    { id: 'marker.save-job', label: 'Save marker to job database…', menu: 'marker', group: 'job', keys: 'Ctrl+Shift+S', words: 'library order version store', icon: 'save', when: () => current === 0, run: saveCurrentMarker },
    { id: 'marker.approve-job', label: 'Approve marker for cutting', menu: 'marker', group: 'job', words: 'release production', icon: 'check-circle', when: () => current === 0 && markerLink(host.state().job)?.status !== 'approved', run: () => approveCurrentMarker() },
    { id: 'marker.library', label: 'Open a saved marker…', menu: 'marker', group: 'job', words: 'job database library markers', icon: 'library', run: () => { go(LIBRARY_SCREEN); library.showTab('markers'); } },
    screenCmd(2, 'go.compare', 'Compare with a CAD marker', 'marker', undefined, 'plt hpgl', 'compare'),
    // Cutting
    screenCmd(1, 'go.plan', 'Cut plan', 'cutting', 'G then P', 'lays plies ratio', 'plan'),
    screenCmd(6, 'go.rolls', 'Rolls', 'cutting', 'G then R', 'fabric inspection shade', 'rolls'),
    screenCmd(STOCK_SCREEN, 'go.stock', 'Stock: rolls, remnants, colour plans', 'cutting', undefined, 'remnant return end issue overcut colour plan best fit', 'layers'),
    { id: 'stock.issue', label: 'Issue a roll to the cutting table…', menu: 'cutting', group: 'stock', icon: 'arrow-right', words: 'store cloth table lay', run: () => { go(STOCK_SCREEN); stock.openIssue(); } },
    { id: 'stock.return', label: 'Return an end to stock…', menu: 'cutting', group: 'stock', icon: 'undo', words: 'remnant end piece measured store', run: () => { go(STOCK_SCREEN); stock.openReturn(); } },
    { id: 'stock.plan-colours', label: 'Plan all colours of the order', menu: 'cutting', group: 'stock', icon: 'layers', words: 'multi colour cut plan lays stock', run: () => { const id = currentOrderId(); if (id) window.dispatchEvent(new CustomEvent('beta-stock-plan', { detail: id })); else { go(STOCK_SCREEN); stock.showTab('plan'); } } },
    { id: 'stock.overcut', label: 'Approve overcut…', menu: 'cutting', group: 'stock', icon: 'check-circle', words: 'extra garments allowance reconcile totals', run: () => { go(STOCK_SCREEN); stock.showTab('overcut'); } },
    screenCmd(8, 'go.spread', 'Spreading', 'cutting', undefined, 'lay sheet', 'spread', 'spreading'),
    screenCmd(8, 'go.track', 'Cut tracking', 'cutting', 'G then T', 'lays status', 'cut', 'tracking'),
    screenCmd(8, 'go.recuts', 'Re-cuts', 'cutting', undefined, 'damage replacement', 'cut', 'recuts'),
    screenCmd(7, 'go.bundles', 'Bundles and tickets', 'cutting', 'G then B', 'stickers', 'bundles'),
    screenCmd(8, 'go.sewing', 'Issue to sewing', 'cutting', undefined, 'scan qr line', 'sewing', 'sewing'),
    screenCmd(8, 'go.floor', 'Floor dashboard', 'cutting', 'G then F', 'today consumption', 'floor', 'dashboard'),
    // Tools
    { id: 'palette', label: 'Command palette', menu: 'tools', group: 'tools', keysHint: 'Ctrl+K', icon: 'search', run: () => palette.open() },
    screenCmd(10, 'go.reports', 'Reports', 'tools', 'G then E', 'print export', 'reports'),
    { id: 'floor.imports', label: 'Order and roll import', menu: 'tools', group: 'data', icon: 'upload', run: () => go(8, 'imports') },
    { id: 'token', label: 'Server token…', menu: 'tools', group: 'server', icon: 'key', when: () => !isDesktop() && !staticMode(), run: () => askToken() },
    { id: 'menubar', label: 'Go to the menu bar', keys: 'F10', run: () => menubar.focus() },
    // Help
    { id: 'help.keys', label: 'Keyboard shortcuts', menu: 'help', group: 'help', keys: '?', icon: 'keyboard', run: () => { const d = shortcutSheet(); if (!d.open) d.showModal(); } },
    { id: 'help.tour', label: 'See BETA work in 60 seconds', menu: 'help', group: 'help', icon: 'play', words: 'tour sample demo', run: () => tour.start() },
    // fix16c (C16-37): one Help entry for the 1.0 user manual (the Cutting floor keeps it as its User manual tab too).
    screenCmd(3, 'go.help', 'User manual', 'help', undefined, 'manual print glossary words help', 'help'),
    { id: 'help.feedback', label: 'Send feedback or report a problem…', menu: 'help', group: 'feedback', icon: 'chat', run: () => find<HTMLElement>('#feedback-button')?.click() },
    { id: 'help.about', label: `About ${PRODUCT}`, menu: 'help', group: 'about', icon: 'info', run: () => $<HTMLDialogElement>('#about-dialog').showModal() },
  ]);
  installKeys();
  // Global search also opens with "/" (outside text fields).
  void command;

  // ----- Status bar: autosave, data source, screen info -----
  const saveEl = $('#sb-save');
  let saveTimer = 0;
  // A screen is writing (the marker workspace saves every change at once): "Saving…" until its 'beta-saved'.
  window.addEventListener('beta-saving', () => {
    if (saveEl.classList.contains('pending')) return;
    window.clearTimeout(saveTimer); saveEl.classList.remove('bad', 'flash'); saveEl.classList.add('pending');
    saveEl.innerHTML = `${icon('save')}<span>Saving…</span>`; saveEl.title = 'Saving your work in this browser.';
  });
  window.addEventListener('beta-saved', event => {
    saveEl.classList.remove('pending');
    const at = new Date((event as CustomEvent<{ at?: string }>).detail?.at ?? Date.now());
    saveEl.classList.remove('bad'); saveEl.classList.add('flash');
    saveEl.innerHTML = `${icon('check')}<span>Saved ${at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span>`;
    // fix14b: on a shared server the job database is saved on the server, for everyone.
    saveEl.title = (event as CustomEvent<{ where?: string }>).detail?.where === 'server' ? 'Saved on the server in the shared job database. Everyone signed in sees it.' : 'Your work is saved in this browser automatically. Save a project file (File menu) to keep a copy.';
    window.clearTimeout(saveTimer); saveTimer = window.setTimeout(() => saveEl.classList.remove('flash'), 1200);
  });
  // C14-40: every refused write says "Not saved" and why; a change made in another tab offers Reopen.
  window.addEventListener('beta-save-failed', event => {
    const why = String((event as CustomEvent<string>).detail ?? ''), full = /storage is full|quota/i.test(why) || !why, tab = /another (tab|window)/i.test(why);
    // On a shared server: someone else changed it first (the latest data is loaded already), no connection, or the
    // sign-in ended.
    const other = /after your screen was loaded/i.test(why), offline = /no connection/i.test(why), signedOut = /sign-in has ended/i.test(why), unknown = /does not know yet/i.test(why);
    const what = full ? 'Not saved: browser storage is full' : tab ? 'Not saved: changed in another tab' : unknown ? 'Not known yet: checking with the server' : other ? 'Not saved: someone changed it first' : offline ? 'Not saved: no connection' : signedOut ? 'Not saved: sign in again' : 'Not saved';
    saveEl.classList.remove('pending', 'flash'); saveEl.classList.add('bad');
    saveEl.innerHTML = `${icon('alert')}<span>${what}</span>${tab ? '<button type="button" class="small sb-reopen">Reopen</button>' : ''}`;
    saveEl.title = why || 'Your last change was not saved.';
  });
  saveEl.addEventListener('click', event => { if ((event.target as Element).closest('.sb-reopen')) location.reload(); });
  window.addEventListener('beta-status', event => { $('#sb-screen').textContent = String((event as CustomEvent<string>).detail ?? ''); });
  function renderSource(): void {
    const s = jobDb.source(), n = jobDb.orders().length;
    if (!s.ready) { $('#sb-source').innerHTML = `${icon('library')}<span>Job database · starting…</span>`; return; }
    $('#sb-source').innerHTML = `${icon(s.sample ? 'demo' : 'library')}<span>${esc(s.sample ? 'Sample factory' : sharedJobDb() ? 'Shared job database' : 'Job database')} · ${n} order${n === 1 ? '' : 's'}</span>`;
    $('#sb-source').title = sharedJobDb() ? `Shared job database on this server, revision ${s.revision}. Everyone signed in works on the same data.` : s.live ? `Job database in this browser, revision ${s.revision}. Save a project file from the File menu to keep a copy.` : 'The job database could not start in this browser; nothing is saved.';
  }
  renderSource();

  // ----- Units: one choice (cm or inch) for every screen -----
  const showUnit = (unit: AppUnit) => statusbar.querySelectorAll<HTMLButtonElement>('[data-app-unit]').forEach(b => b.setAttribute('aria-pressed', String(b.dataset.appUnit === unit)));
  showUnit(appUnit()); document.documentElement.dataset.unit = appUnit();
  statusbar.addEventListener('click', event => { const b = (event.target as Element).closest<HTMLButtonElement>('[data-app-unit]'); if (b) setAppUnit(b.dataset.appUnit === 'inch' ? 'inch' : 'cm'); });
  onUnit(showUnit);

  // ----- Theme -----
  const themeSelect = $<HTMLSelectElement>('#app-theme');
  themeSelect.value = ['light', 'dark', 'system'].includes(theme) ? theme : 'light';
  function setTheme(next: string): void { theme = next; themeSelect.value = next; applyTheme(theme); try { localStorage.setItem(THEME_KEY, theme); } catch { /* session only */ } }
  themeSelect.addEventListener('change', () => setTheme(themeSelect.value));

  // ----- About -----
  const about = $<HTMLDialogElement>('#about-dialog');
  $('#about-button').addEventListener('click', () => about.showModal());
  document.addEventListener('click', event => { if ((event.target as Element).closest('[data-open-about]')) about.showModal(); });

  // ----- Server token (browser only; session storage; never in a URL) -----
  const tokenDialog = $<HTMLDialogElement>('#token-dialog');
  function tokenState(): void {
    const set = !!serverToken();
    if (!isDesktop()) $('#token-label').textContent = set ? 'Token set' : 'Server token';
    $('#token-state').textContent = set ? 'A token is saved for this tab.' : 'No token is saved.';
  }
  function askToken(): void {
    if (isDesktop() || tokenDialog.open) return;
    $<HTMLInputElement>('#token-input').value = ''; tokenState(); tokenDialog.showModal(); $<HTMLInputElement>('#token-input').focus();
  }
  if (!isDesktop()) {
    tokenState();
    $('#token-button').addEventListener('click', askToken);
    const save = () => { const value = $<HTMLInputElement>('#token-input').value; if (!value.trim()) { $('#token-state').textContent = 'Enter the token, or choose Cancel.'; return; } setServerToken(value); tokenState(); tokenDialog.close(); host.message('Token saved for this tab. Checking the server…'); host.recheck(); };
    $('#token-save').addEventListener('click', save);
    $('#token-input').addEventListener('keydown', event => { if (event.key === 'Enter') { event.preventDefault(); save(); } });
    $('#token-clear').addEventListener('click', () => { setServerToken(''); tokenState(); tokenDialog.close(); host.message('Token removed from this tab.'); host.recheck(); });
  }

  // ----- Toasts: info hides after a while; errors stay until dismissed -----
  let timer = 0;
  const hideToast = () => {
    if (toasts.contains(document.activeElement)) { const title = $('#screen-title'); title.tabIndex = -1; title.focus(); }
    toasts.inert = true; toasts.setAttribute('aria-hidden', 'true');
  };
  const avoidToastFocus = () => {
    const active = document.activeElement;
    if (toasts.hidden || !(active instanceof Element) || active === document.body || toasts.contains(active)) return;
    const rect = active.getBoundingClientRect(), notice = toasts.getBoundingClientRect();
    if (rect.width && rect.height && rect.left < notice.right && rect.right > notice.left && rect.top < notice.bottom && rect.bottom > notice.top) toasts.classList.toggle('toast-top', (rect.top + rect.bottom) / 2 > innerHeight / 2);
  };
  document.addEventListener('focusin', () => requestAnimationFrame(avoidToastFocus));
  document.addEventListener('scroll', event => {
    if (toasts.hidden || messageEl.classList.contains('error') || toasts.contains(document.activeElement) || (event.target instanceof Node && toasts.contains(event.target))) return;
    window.clearTimeout(timer); hideToast(); toasts.hidden = true;
  }, { capture: true, passive: true });
  const showToast = () => {
    window.clearTimeout(timer);
    const visible = !messageEl.hidden && !!messageEl.textContent?.trim();
    toasts.hidden = !visible; toasts.inert = !visible; toasts.setAttribute('aria-hidden', String(!visible)); toasts.classList.remove('fading', 'toast-top');
    avoidToastFocus();
    if (visible && !messageEl.classList.contains('error')) timer = window.setTimeout(() => { hideToast(); toasts.classList.add('fading'); timer = window.setTimeout(() => { toasts.hidden = true; }, 400); }, 9000);
  };
  new MutationObserver(showToast).observe(messageEl, { childList: true, characterData: true, subtree: true, attributes: true, attributeFilter: ['hidden', 'class'] });
  $('.toast-close', toasts).addEventListener('click', () => { window.clearTimeout(timer); hideToast(); toasts.hidden = true; });
  showToast();

  for (const [selector, kind] of [['#open-file', 'Marker'], ['#pattern-file', 'Pattern'], ['#roll-file', 'Rolls'], ['#compare-file', 'Compare'], ['#digitize-photo', 'Photo']] as const) {
    find<HTMLInputElement>(selector)?.addEventListener('change', event => { const f = (event.target as HTMLInputElement).files?.[0]; if (f) rememberFile(f.name, kind); });
  }

  // ----- Empty states for result areas filled later by each screen -----
  const empty: Record<string, string> = {
    '#digitize-pieces': 'No scan yet. Choose a photo of pieces on the A3 target.',
    '#bundle-table': 'No bundles yet. Prepare a lay and choose Make bundles.',
    '#inspection-result': 'No inspection yet. Add rolls and defects, then inspect.',
    '#spread-result': 'No allocation yet. Inspect rolls, then allocate a group to the cut plan.',
  };
  for (const [selector, text] of Object.entries(empty)) find(selector)?.setAttribute('data-empty', text);

  // ----- Units inside number fields, menus that close on Escape and outside clicks, file buttons, data tables -----
  installUx(document.body);
  // The job database (Rust WASM + IndexedDB) starts in the background; screens redraw when it is ready.
  void connectJobDb();
  window.addEventListener('beta-jobdb', () => { renderSource(); renderContext(); if (current === HOME_SCREEN) home.render(); if (current === LIBRARY_SCREEN || current === ORDER_SCREEN) library.activate(current); renderCrumbs(); });
  window.addEventListener('beta-jobdb-error', event => { $('#sb-source').innerHTML = `${icon('alert')}<span>Job database not available</span>`; $('#sb-source').title = String((event as CustomEvent<string>).detail); });
  installScreenReworks({ go, message: host.message, setScreenActions, openOrder, openSample, cutPlanFor, state: host.state, useMarker });
  // fixui11: every job-database lay has a next step where it is shown; Bundles shows the open order's bundles.
  installLaySteps({ go, message: host.message, confirm: confirmAction });
  installOrderBundles({ go, message: host.message, confirm: confirmAction });
  window.addEventListener('beta-open-order', event => openOrder((event as CustomEvent<string>).detail));

  // ----- Feedback button, screen links, welcome and one-time ask (self-contained module) -----
  installFeedback({ state: host.state, message: host.message });

  // ----- First screen: the address (#/pattern, #/order/PO-2401) or Home. Later address changes follow. -----
  const route = (): { index: number; order?: string } | null => {
    const orderMatch = /^#\/order\/(.+)$/.exec(location.hash);
    if (orderMatch) return { index: ORDER_SCREEN, order: decodeURIComponent(orderMatch[1]!) };
    const s = SCREENS.find(x => `#/${x.hash}` === location.hash);
    return s ? { index: s.index } : null;
  };
  const first = route();
  const wantsTour = location.hash === '#/tour';
  if (first?.order) { setCurrentOrder(first.order); library.showOrder(first.order); }
  host.show(first ? first.index : HOME_SCREEN);
  started = true;
  if (wantsTour) tour.start();
  // The first screen is in the page: let it paint, then fade out the loading screen from index.html.
  requestAnimationFrame(() => bootDone());
  const follow = () => {
    if (location.hash === '#/tour') { tour.start(); return; }
    const target = route();
    if (!target) {
      // An address that names no screen (old bookmark, typo such as #/plan) used to leave the last screen under a
      // different address. Show Home and say so. In-page anchors (#content) and the Shop's addresses are not screens.
      if (/^#\/(?!shop\b|tour\b)/.test(location.hash)) {
        const wrong = location.hash;
        history.replaceState(null, '', '#/home');
        if (current !== HOME_SCREEN) host.show(HOME_SCREEN);
        host.message(`There is no screen at ${wrong}. Home is open; use the menu or Ctrl+K to find a screen.`);
      }
      return;
    }
    if (target.order) library.showOrder(target.order);
    if (target.index === current && !target.order) return;
    fromAddress = true;
    try { host.show(target.index); } finally { fromAddress = false; }
  };
  window.addEventListener('hashchange', follow);
  window.addEventListener('popstate', follow);
  (window as Window & { __betaCommand?: (id: string) => boolean }).__betaCommand = runCommand;

  return { askToken, confirm: confirmAction, go, openOrder, openMarker, openLay, cutPlanFor, search:palette.open,
    openStyle: (id:string)=>{void go(LIBRARY_SCREEN).then(()=>library.showTab('styles',id));},
    openRoll: (id:string)=>{void go(LIBRARY_SCREEN).then(()=>library.showTab('rolls',id));},
    openLibrary: (tab='orders')=>{void go(LIBRARY_SCREEN).then(()=>library.showTab(['orders','styles','markers','rolls'].includes(tab)?tab as 'orders'|'styles'|'markers'|'rolls':'orders'));},
  };
}
