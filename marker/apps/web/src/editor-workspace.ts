import { apiFetch, downloadFile, isDesktop } from './transport';
import { sniffDxf } from './dxf-sniff';
import { loadProductionTools, nest as nestInBrowser, loadMarkerCore, type ProductionTools, type ImportReport, type Issue, type Job, type MarkerCore, type MarkerDrawing, type MarkerResult, type Nap, type Piece, type Placement, type Pt, type RotationRule, type ValidationReport } from '@beta/marker-wasm';
import { bbox, placed } from '@beta/marker-wasm/geometry';
import { demoJob, demoResult } from './demo';
import { changePlacement, emptyResult, History, readDocument, type DocumentState } from './state';
import { fitBox, fitLength, fitReadable, markerPoint, rulerLabel, rulerStep, screenPoint, zoomAt, type View } from './view';
import { installFeatures } from './features';
import { dxfImportPath, importedText, issueExplanation, nestPayload } from './workflows';
import { PRESETS, QUALITY, qualityText, type Quality } from './quality';
import { FOLD_EDGE_PREFIX, FOLD_EDGE_TEXT, FOOTPRINT_TIP, markerYield, YIELD_TIP } from './yield';
import { splitNotes, technicalDetailsHtml } from './engine-notes';
import { loadEditorCore, type EditorCore } from './editor-core';
import { cleanSelection } from './editor-state';
import { installEditorTools } from './editor-tools';
import { bankGroups, type BankView } from './editor-bank';
import { seamlyWarnings, warningsHtml } from './import-warnings';
import { showImportReport } from './revise/import-report';
import { SCREENS } from './shell';
import { icon } from './icons';
import { mwIcon } from './editor-icons';
import { staticMode } from './static-mode';
import { find, findAll, whenIdle } from './screens';
import { appUnit, longLength, onUnit, shortLength, shortUnit } from './units-pref';
import { compactLabels, labelsSvg, placedLabels, prepareLabels } from './marker-labels';
import { bySize } from './sizes';
import { localStore } from './browser-store';
import { BATCH_SCREEN, installBatch } from './batch/batch';
import { markerDisplayName } from './library/markers';
import { createWorkspaceSaver } from './workspace-save';
import { installPlot, titledJob } from './plot/plot';
import { markerCosting, markerLink } from './library/markers';
import './editor-workspace.css';

/** What the app frame gives the marker workspace. */
export interface WorkspaceHost {
  /** Ask for the server access token (the shell owns the dialog). */
  askToken(): void;
}

/** Nesting quality presets (time limits; nest9's engine reads the same names). Custom keeps the typed time. */
type Preset = Quality | 'custom';
const VIEW_KEY = 'beta-marker-view';
/** Markers this long are checked against the cutting table length (QA9-11). */
const LONG_MARKER_MM = 10000;
/** The marker being worked on, saved in this browser after every change (IndexedDB; part of the app backup). */
const AUTOSAVE_KEY = 'marker-workspace';
interface SavedWorkspace { format: string; saved_at: string; job: Job; result: MarkerResult }
/** Synchronous copy kept when the page goes away before the IndexedDB write finished (QA9-P5-06). */
const RESCUE_KEY = 'beta-marker-workspace-rescue';

/** Marker workspace (screen 0, #/marker), laid out like a marker-making station: a command row (files, name,
 * nesting), a tool row, the piece bank (left), the marker canvas with rulers (middle), a tabbed properties dock
 * (right: properties, fabric rules, piece rules, tools, checks) and a status line. Every element id of the 0.8 editor
 * stays, so smokes, the tour and the other screens keep working. It also installs the screens in features.ts (cut
 * plan, compare, rolls, bundles) that share its document. Returns what main.ts needs for the shell, the server status
 * and the desktop app. */
export function installMarkerWorkspace(app: HTMLElement, host: WorkspaceHost) {
  // C11-70: piece labels use the marker engine (1.5 MB). Ask for them only once the marker screen is used, so the
  // hidden first drawing of the workspace never downloads the engine before Home appears.
  let labelsWanted = isDesktop() || /^#\/(marker|plot)/.test(location.hash);
  // The marker drawing is also made only when the marker screen first opens: on Home it was the biggest part of the
  // start-up work (about 0.6 s on a slow laptop) for a screen nobody sees yet.
  let viewWanted = labelsWanted;
  window.addEventListener('beta-screen', event => {
    if ((event as CustomEvent<number>).detail !== 0 || (labelsWanted && viewWanted)) return;
    labelsWanted = viewWanted = true;
    requestAnimationFrame(() => { renderView(); fit(); });
  });
  const tool = (id: string, name: string, label: string, tip: string, keys = '', extra = '', svg = icon(name)): string =>
    `<button type="button" id="${id}" class="icon-btn" aria-label="${label}"${keys ? ` aria-keyshortcuts="${keys}"` : ''} data-tip="${tip}" ${extra}>${svg}<span class="btn-label">${label}</span></button>`;
  const tab = (key: string, label: string, svg: string, controls: string) =>
    `<button type="button" role="tab" id="mw-tab-${key}" data-mw-tab="${key}" aria-controls="${controls}" aria-selected="false" tabindex="-1">${svg}<span>${label}</span></button>`;
  app.insertAdjacentHTML('beforeend', `
  <div class="filebar mw-legacy-filebar" id="editor-filebar" aria-hidden="true"></div>
  <div id="message" class="message" role="status" aria-live="polite" hidden></div>
  <dialog id="dxf-dialog" aria-labelledby="dxf-title"><form method="dialog" class="dialog-body">
    <h2 id="dxf-title">Open DXF pieces</h2><p id="dxf-file" class="hint"></p>
    <fieldset><legend>A piece says "Cut 2". What does it mean?</legend>
      <label class="check"><input type="radio" name="dxf-pairs" value="pair" checked>A left and a right piece (a pair) · usual</label>
      <label class="check"><input type="radio" name="dxf-pairs" value="same">Two pieces the same way up</label><p class="hint">Pieces that are their own mirror (for example cuffs) are never split.</p></fieldset>
    <label>Units in the file<select id="dxf-units"><option value="auto">Find out from the file</option><option value="mm">Millimetres</option><option value="cm">Centimetres</option><option value="inch">Inches</option></select></label>
    <fieldset class="dxf-rules"><legend>Grade rules (.RUL) · optional</legend>
      <p class="hint" id="dxf-rules-hint">Only for a DXF with the base size alone: the rules make every size.</p>
      <div class="dxf-rules-row"><button type="button" class="small" id="dxf-rules-choose">${icon('open')}Choose a .RUL file</button><span id="dxf-rules-name" class="dxf-rules-name" aria-live="polite">No rules file</span><button type="button" class="small ghost" id="dxf-rules-clear" hidden>Remove</button></div>
      <input type="file" id="dxf-rules-file" accept=".rul,.RUL" hidden aria-describedby="dxf-rules-hint"></fieldset>
    <div class="dialog-actions"><button type="submit" value="cancel">Cancel</button><button type="submit" value="open" class="primary" id="dxf-open">Open pieces</button></div></form></dialog>
  <div class="workspace mw">
  <div class="mw-command" role="group" aria-label="Marker files and nesting">
    <div class="mw-files" role="group" aria-label="Marker files">
      <button type="button" id="open-button" class="mw-cmd" data-tip="Open DXF pieces (with a .RUL grade rules file if you have one) or a BETA marker file">${icon('open')}<span>Open</span></button><input id="open-file" type="file" accept=".dxf,.rul,.json" multiple hidden>
      <button type="button" id="demo" class="mw-cmd" data-tip="Load the sample shirt marker">${icon('demo')}<span>Sample</span></button>
      <details class="menu" id="save-menu"><summary class="mw-cmd">${icon('save')}<span>Save</span></summary><div class="menu-panel" role="group" aria-label="Save marker files">
        <button id="save-jobdb">Save to job database…<small>Order, fabric group, version, approval · Ctrl+Shift+S</small></button>
        <button id="save-job">Save marker job<small>Pieces, sizes and rules (BETA file)</small></button><button id="save-result">Save placements<small>The laid-out marker (BETA file)</small></button></div></details>
      <details class="menu" id="export-menu"><summary class="mw-cmd">${icon('download')}<span>Export</span></summary><div class="menu-panel export-panel" role="group" aria-label="Export marker">
        <span class="menu-label">Plotter and cutter</span><button data-export="plt">Plotter file (PLT / HPGL)</button><button data-export="iso">Cutter file (ISO)</button><button data-export="dxf">DXF marker</button>
        <span class="menu-label">Print and share</span><button data-export="pdf">PDF, full size</button><button data-export="mini">Mini-marker PDF</button><button data-export="labels">Piece labels PDF</button><button data-export="svg">SVG picture</button>
        <span class="menu-label">Reports</span><button data-export="report">Marker report (text)</button><button data-export="xlsx">Excel report (XLSX)</button></div></details>
      <button type="button" id="mw-plot" class="mw-cmd" data-tip="Plot and print: pages, plotter profile, title block, calibration">${mwIcon('plot')}<span>Plot</span></button>
      <button type="button" id="mw-batch" class="mw-cmd" data-tip="Batch markers: nest many marker orders one after the other">${mwIcon('batch')}<span>Batch</span></button>
      <span class="file-hint" hidden>DXF pieces or a BETA marker file</span>
    </div>
    <div class="mw-title"><span class="mw-eyebrow">Marker</span><strong id="job-title" class="mw-job-title"></strong><span id="mw-title-meta" class="mw-title-meta"></span></div>
    <form id="nest-form" class="mw-nest" aria-label="Nesting" novalidate>
      <label class="mw-field mw-preset" data-tip="Quick for a first look, Production for the marker you cut, Overnight for the best length">${mwIcon('quality')}<span class="sr-only">Nesting quality</span><select id="mw-preset" aria-label="Nesting quality">${QUALITY.map(q => `<option value="${q.key}">${qualityText(q)}</option>`).join('')}<option value="custom">Custom time</option></select></label>
      <span class="mw-cores" id="mw-cores" data-tip="Browser nesting runs one search per processor core and keeps the best checked marker"></span>
      <label class="mw-field mw-time"><span class="mw-field-label">Time</span><input id="time" type="number" value="30" min="0.1" step="0.1" required aria-label="Time limit (seconds)"><span class="mw-field-unit" aria-hidden="true">s</span></label>
      <button class="primary" id="nest" type="submit" aria-keyshortcuts="Control+Enter" data-tip="Nest the marker · Ctrl+Enter">${icon('play')}<span class="btn-label">Nest marker</span></button>
      <details class="menu mw-nest-more" id="mw-nest-more"><summary class="mw-cmd mw-icon-only" aria-label="More nesting options" data-tip="More nesting options">${icon('chevron-down')}</summary><div class="menu-panel mw-nest-panel" role="group" aria-label="More nesting options">
        <div class="fields two"><label>Seed<input id="seed" type="number" value="42" min="0" max="9007199254740991" step="1" required></label><label>Portfolio runs<input id="runs" type="number" value="1" min="1" max="100" step="1" required></label></div>
        <label class="check"><input id="warm-start" type="checkbox">Start from current marker</label>
        <label class="check"><input id="adaptive-search" type="checkbox" ${staticMode() ? 'disabled' : ''}>Compare search methods (experimental)</label><p class="hint">Strategy comparison needs the desktop app or local server and at least 12 seconds.</p>
        <button id="renest" type="submit" class="wide">${icon('lock')}Re-nest unlocked pieces</button><p class="hint">Lock pieces with L, then re-nest around them. With no server, BETA nests in this browser.</p></div></details>
    </form>
  </div>
  <div class="toolbar mw-toolbar" role="toolbar" aria-label="Marker tools" aria-orientation="horizontal">
    ${tool('toggle-setup', 'panel-left', 'Piece bank', 'Show or hide the piece bank · B', 'B', 'aria-controls="mw-bank" aria-pressed="true" data-tip-align="start"', mwIcon('bank'))}
    <div class="toolgroup" role="group" aria-label="History">${tool('undo', 'undo', 'Undo', 'Undo · Ctrl+Z', 'Control+Z')}${tool('redo', 'redo', 'Redo', 'Redo · Ctrl+Y', 'Control+Y')}</div>
    <div class="toolgroup segmented" id="tool-modes" role="group" aria-label="Pointer mode"></div>
    <div class="toolgroup" id="tool-actions" role="group" aria-label="Piece actions">${tool('rotate', 'rotate', 'Rotate', 'Next allowed rotation · R', 'R')}${tool('lock', 'lock', 'Lock', 'Lock or unlock · L', 'L')}</div>
    <div class="toolgroup" id="tool-tidy" role="group" aria-label="Tidy the marker"></div>
    <div class="push"></div>
    <div class="toolgroup" id="mw-view-tools" role="group" aria-label="View">
      ${tool('mw-grid', 'grid', 'Grid', 'Show or hide the grid · Shift+G', 'Shift+G', 'aria-pressed="true"', mwIcon('grid'))}${tool('mw-labels', 'tag', 'Labels', 'Show or hide piece labels · T', 'T', 'aria-pressed="true"', mwIcon('tag'))}
      <label class="tool-select colour-by" data-tip="Colour pieces by size or by bundle">${icon('swatches')}<span class="label-text">Colour</span><select id="colour-mode" aria-label="Colour pieces by"><option value="size">Size</option><option value="bundle">Bundle</option></select></label></div>
    <div class="toolgroup" role="group" aria-label="Zoom">${tool('zoom-out', 'zoom-out', 'Zoom out', 'Zoom out · −', '-')}${tool('fit', 'fit', 'Fit', 'Fit the whole marker · 0', '0')}${tool('mw-zoom-sel', 'zoom-select', 'Zoom to selection', 'Zoom to the selected pieces · Z', 'Z', '', mwIcon('zoom-select'))}${tool('zoom-in', 'zoom-in', 'Zoom in', 'Zoom in · +', '+')}</div>
    ${tool('toggle-inspector', 'panel-right', 'Properties', 'Show or hide the properties panel · P', 'P', 'aria-controls="setup-panel" aria-pressed="true" data-tip-align="end"', mwIcon('props'))}
  </div>
  <aside id="mw-bank" class="mw-bank" aria-labelledby="mw-bank-title">
    <div class="mw-dock-head"><h2 id="mw-bank-title">Piece bank</h2><span id="mw-bank-count" class="mw-count" role="status"></span></div>
    <div class="mw-bank-tools">
      <input id="mw-bank-filter" type="search" placeholder="Filter: name or size" aria-label="Filter pieces by name or size" autocomplete="off" spellcheck="false">
      <div class="mw-seg" role="group" aria-label="Group pieces by"><button type="button" data-bank-view="size" aria-pressed="true">Size</button><button type="button" data-bank-view="piece" aria-pressed="false">Piece</button></div>
    </div>
    <div id="mw-bank-list" class="mw-bank-list" role="tree" aria-label="Pieces: placed and required copies" aria-describedby="mw-bank-help"></div>
    <p id="mw-bank-help" class="mw-bank-help"><span class="on-mouse">Click: select on the marker. Double-click or Enter: place a missing copy.</span><span class="on-touch">Tap: select on the marker. Double-tap: place a missing copy.</span> Drag a row onto the marker to place it there.</p>
    <div id="mw-bank-foot" class="mw-bank-foot"></div>
  </aside>
  <div class="editor-main mw-main">
    <h2 id="marker-title" class="sr-only">Marker layout</h2>
    <section id="import-warnings" class="notice warn" aria-labelledby="import-warnings-heading" hidden></section>
    <div class="canvas-card mw-canvas">
      <div class="mw-corner" aria-hidden="true"><span id="mw-ruler-unit">cm</span></div>
      <svg id="mw-ruler-x" class="mw-ruler mw-ruler-x" aria-hidden="true" focusable="false"></svg>
      <svg id="mw-ruler-y" class="mw-ruler mw-ruler-y" aria-hidden="true" focusable="false"></svg>
      <div class="canvas-stage">
        <svg id="canvas" role="group" aria-label="Marker. Tab to select pieces. Arrows nudge the selected group. Alt plus arrows bump. R rotates, L locks, Z zooms to the selection. Question mark opens keyboard help." aria-describedby="mw-status-text" tabindex="0"></svg>
        <div id="canvas-empty" class="canvas-empty" hidden>${icon('marker')}<strong>No pieces on the marker yet</strong><span>Check the fabric width and size ratio in Properties, then press <b>Nest marker</b>. You can also place pieces by hand from the piece bank.</span></div>
        <div id="nest-progress" class="nest-progress mw-progress" aria-label="Nesting progress" role="status" aria-live="polite" hidden><div class="nest-progress-row"><span id="nest-progress-time">Starting…</span><button type="button" id="nest-cancel" class="small" hidden>${icon('stop')}Stop</button></div><progress id="nest-progress-bar" max="1" value="0" aria-label="Search time used"></progress><div class="nest-progress-row"><span>Best so far</span><strong id="nest-progress-best">No valid marker yet</strong></div><span id="nest-cancel-note" class="hint" hidden>The search stops at the time limit.</span></div>
      </div>
    </div>
    <div class="under-canvas"><p>Wheel to zoom · drag to move or pan · Alt+arrows: bump · <kbd>?</kbd> all shortcuts</p></div>
    <p class="help">Marker efficiency = piece area / (width × length). Gaps and buffers do not count as piece area. Lengths are shown in the unit chosen in the top bar (cm or inch); saved files always use millimetres.</p>
  </div>
  <aside id="setup-panel" class="mw-props" aria-label="Properties and rules">
    <div class="panel-heading" hidden><span class="eyebrow">Marker setup</span></div>
    <div class="mw-tabs" role="tablist" aria-label="Marker panels">
      ${tab('props', 'Properties', mwIcon('props'), 'mw-pane-props')}${tab('fabric', 'Fabric', icon('layers'), 'fabric-v2')}${tab('piece', 'Rules', icon('pattern'), 'piece-v2')}${tab('tools', 'Tools', icon('settings'), 'inspector')}${tab('checks', 'Checks', mwIcon('checks'), 'mw-pane-checks')}
    </div>
    <div id="mw-pane-props" class="mw-pane" role="tabpanel" aria-labelledby="mw-tab-props" tabindex="0">
      <section id="mw-sel" class="mw-sec" aria-label="Selected pieces"></section>
      <section id="mw-marker" class="mw-sec" aria-label="Marker"></section>
      <form id="job-form" class="mw-job-form" novalidate></form>
      <details class="import-settings advanced mw-sec"><summary>DXF import options</summary><label>Source units<select id="units"><option value="auto">Detect automatically</option><option value="mm">Millimetres</option><option value="cm">Centimetres</option><option value="inch">Inches</option></select></label><label class="check"><input id="pairs" type="checkbox" checked>Even quantities are left/right pairs</label><p class="hint">Splits an even quantity into left and right pieces: Quantity 2 becomes 1 normal + 1 mirrored copy.</p></details>
    </div>
    <div id="inspector" class="mw-pane mw-tools-pane" role="tabpanel" aria-labelledby="mw-tab-tools" tabindex="0" hidden>
      <section class="inspector-section" aria-labelledby="inspector-selected"><h3 id="inspector-selected">Selected</h3><div id="inspector-summary"></div>
        <div class="inspector-row">${tool('pack', 'compact', 'Pack left', 'Bump the selection left to contact')}</div></section>
      <div id="inspector-tools"></div>
    </div>
    <div id="mw-pane-checks" class="mw-pane" role="tabpanel" aria-labelledby="mw-tab-checks" tabindex="0" hidden>
      <section class="validation-panel" aria-labelledby="validation-heading"><div class="validation-heading"><h2 id="validation-heading">Live checks</h2></div><p id="wasm-status" role="status">Loading the marker engine…</p><ul id="issues" aria-live="polite"></ul></section>
    </div>
  </aside>
  <div class="statusbar mw-status" role="group" aria-label="Status">
    <span id="mw-cursor" class="mw-st mw-st-pos" aria-label="Pointer position" data-tip="Pointer position: X along the length, Y across the width">X —  Y —</span>
    <span id="zoom-label" class="mw-st mw-st-zoom"></span>
    <span id="selection" class="mw-st mw-st-sel">Select a piece to edit</span>
    <span id="mw-status-text" class="sr-only"></span>
    <div id="legend" class="legend mw-legend" aria-label="Piece colours"></div>
    <span id="fabric-label" class="mw-st mw-st-fabric"></span><span id="ruler-name" hidden>Ruler in metres</span>
    <section id="stats" class="stats mw-stats" aria-label="Marker statistics"></section>
    <div class="status-chips"><a class="check-link" href="#validation-heading" data-mw-open="checks"><span id="check-status" class="tag"></span></a><a class="check-link" href="#ed-supply" id="ed-unplaced-chip" hidden></a><span class="tag warn" id="mw-table-chip" hidden title="Set the table length in Properties, Fabric and gaps, if the marker must fit your cutting table"></span><span class="tag" id="mw-job-chip" hidden></span><span id="engine" class="tag engine-tag"></span></div>
  </div>
  </div>`);
  const $ = <T extends Element = HTMLElement>(selector: string): T => find<T>(selector)!;
  const canvas = $<SVGSVGElement>('#canvas');
  const workspace = $('.workspace');
  let state: DocumentState = structuredClone({ job: demoJob, result: demoResult });
  let history = new History(state);
  let selected = -1;
  let selection: number[] = [];
  let editorCore: EditorCore | undefined;
  let editorTools: ReturnType<typeof installEditorTools> | undefined;
  let core: MarkerCore | undefined;
  let drawing: MarkerDrawing | undefined;
  let report: ValidationReport | undefined;
  let jobIssues: Issue[] = [];
  let wasmProblem = '';
  let dirtyWithoutChecks = false;
  let nesting = false;
  let serverOnline = false;
  let browserStop: AbortController | undefined;
  let exporting = false;
  let features: ReturnType<typeof installFeatures> | undefined;
  let view: View = { x: 0, y: 0, width: 2000, height: 1500 };
  // View options and the bank grouping are remembered on this computer.
  const viewPrefs = (() => { try { return { grid: true, labels: true, bank: 'size' as BankView, ...JSON.parse(localStorage.getItem(VIEW_KEY) ?? '{}') as Record<string, unknown> }; } catch { return { grid: true, labels: true, bank: 'size' as BankView }; } })();
  let showGrid = viewPrefs.grid !== false, showLabels = viewPrefs.labels !== false;
  let bankView: BankView = viewPrefs.bank === 'piece' ? 'piece' : 'size';
  let bankFilter = '', bankFocus = '';
  const bankClosed = new Set<string>();
  let cursorAt: Pt | null = null;
  const saveViewPrefs = () => { try { localStorage.setItem(VIEW_KEY, JSON.stringify({ grid: showGrid, labels: showLabels, bank: bankView })); } catch { /* this session only */ } };
  const colours = [0, 1, 2, 3, 4, 5].map(i => `var(--fill-${i})`);
  const esc = (value: unknown): string => String(value ?? '').replace(/[&<>"']/g, char => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[char]!));
  const errorText = (error: unknown): string => error instanceof Error ? error.message : String(error);
  /** The status message (shown as a toast). An error may carry the reader's own text in a Details box (C11-46). */
  function message(text: string, error = false, detail = ''): void {
    const element = $('#message'); element.hidden = !text; element.textContent = text; element.classList.toggle('error', error);
    if (detail && detail.trim() !== text.trim()) {
      const box = document.createElement('details'); box.className = 'message-detail';
      const summary = document.createElement('summary'); summary.textContent = 'Details from the file reader';
      const pre = document.createElement('pre'); pre.textContent = detail.length > 4000 ? `${detail.slice(0, 4000)}…` : detail;
      box.append(summary, pre); element.append(box);
    }
  }
  function sizes(): string[] { return [...new Set([...Object.keys(state.job.order?.sizes ?? {}), ...state.job.pieces.flatMap(p => p.size ? [p.size] : [])])].sort(bySize); }
  function colour(size: string | null | undefined): string { return colours[Math.max(0, sizes().indexOf(size ?? '')) % colours.length]!; }
  const pieceOf = (p: Placement | undefined): Piece | undefined => p ? state.job.pieces.find(piece => piece.id === p.piece_id) : undefined;
  function outline(p: MarkerResult['placements'][number], index: number): Pt[] {
    if (drawing?.outlines[index]) return drawing.outlines[index]!;
    return placed(pieceOf(p)?.outline ?? [], p);
  }
  function displayLength(): number {
    return Math.max(100, editorTools?.inspection()?.table_length ?? 0, ...state.result.placements.map((p,i) => bbox(outline(p,i))?.[2] ?? 0));
  }
  /** Canvas size in screen pixels (0 while the screen is hidden). */
  const stageSize = (): [number, number] => { const r = canvas.getBoundingClientRect(); return [r.width, r.height]; };
  let fitPending = false, readableNext = false;
  /** Fit the whole marker length (the default view). Pressed again (Fit button, 0), a long marker fills the height
   * from its start so pieces are easier to read; pressed once more, the whole length shows again. */
  function fit(toggle = false): void {
    if (!viewWanted) { fitPending = true; return; }
    const [w, h] = stageSize();
    // A hidden editor has no size yet; fit when it is first shown.
    if (!w || !h) { fitPending = true; return; }
    fitPending = false;
    const whole = fitLength(displayLength(), state.job.fabric.width, w, h), readable = fitReadable(displayLength(), state.job.fabric.width, Math.max(0.3, w / Math.max(1, h)), 0.82);
    const useReadable = toggle && readableNext && readable.width < whole.width * 0.8;
    view = useReadable ? readable : whole; readableNext = !useReadable;
    renderView();
  }
  /** C14-31: File › Print this screen prints the whole marker, whatever the zoom on screen; the view comes back after. */
  let printView: View | null = null;
  window.addEventListener('beforeprint', () => {
    if (workspace.hasAttribute('hidden') || !workspace.isConnected || !state.result.placements.length) return;
    printView = view;
    view = fitLength(displayLength(), state.job.fabric.width, 1860, 1500);
    renderView();
  });
  window.addEventListener('afterprint', () => { if (printView) { view = printView; printView = null; renderView(); } });
  /** Zoom to the selected pieces (Z). With nothing selected, fit the marker. */
  function zoomToSelection(): void {
    const boxes = selection.map(i => { const p = state.result.placements[i]; return p ? bbox(outline(p, i)) : undefined; }).filter((b): b is [number, number, number, number] => !!b);
    const [w, h] = stageSize();
    if (!boxes.length || !w || !h) { fit(); return; }
    const width = state.job.fabric.width;
    const x0 = Math.min(...boxes.map(b => b[0])), x1 = Math.max(...boxes.map(b => b[2])), y0 = Math.min(...boxes.map(b => b[1])), y1 = Math.max(...boxes.map(b => b[3]));
    view = fitBox([x0, width - y1, x1, width - y0], w, h); renderView();
  }
  /** Long lengths (marker, per garment) in the unit chosen in the top bar: metres for cm, yards for inch. */
  function longText(mm: number): string { const v = longLength(mm); return `${v.value}<small>${v.unit}</small>`; }
  /** A position or distance on the marker in cm or inch. */
  const at = (mm: number) => shortLength(mm, appUnit(), false);
  /** Rust production helpers (prod9), loaded with the marker engine: fractional inches for read-outs. */
  let prodTools: ProductionTools | undefined;
  /** A length to read (not to type): fractional inches to 1/16 when the unit is inch, else cm with one decimal. */
  function fine(mm: number, withUnit = true): string {
    if (appUnit() === 'inch' && prodTools) { try { const text = prodTools.formatInches(mm, 16); return withUnit ? text : text.replace(/ in$/, ''); } catch { /* fall back to decimals */ } }
    return shortLength(mm, appUnit(), withUnit);
  }
  /** Common fabric widths (sold by the inch). On a folded or tube lay the marker uses the width on the table (half).Custom addition: Singer Momento cutting mat presets (width and max length in mm) */
  function widthPresets(): string {
    const folded = state.job.fabric.layout === 'folded' || state.job.fabric.layout === 'tubular';
    const chips = [36, 44, 58, 60].map(inch => { const mm = inch * 25.4 / (folded ? 2 : 1); return `<button type="button" class="small" data-width-mm="${mm}" aria-pressed="${Math.abs(mm - state.job.fabric.width) < 0.5 && !state.job.fabric.max_length}">${inch}″${appUnit() === 'cm' ? ` <small>${shortLength(inch * 25.4)}</small>` : ''}</button>`; }).join('');
    const momentoPresets = [
      { label: '24x24', w: 609.6, l: 609.6 },
      { label: '12x24', w: 609.6, l: 304.8 }
    ].map(m => `<button type="button" class="small" data-width-mm="${m.w}" data-length-mm="${m.l}" aria-pressed="${Math.abs(m.w - state.job.fabric.width) < 0.5 && Math.abs(m.l - (state.job.fabric.max_length ?? 0)) < 0.5}">${m.label}${appUnit() === 'cm' ? ` <small>${shortLength(m.w)}×${shortLength(m.l)}</small>` : ''}</button>`).join('');
    const table = folded ? `<p class="hint">Folded lay: the width on the table is ${shortLength(state.job.fabric.width)} (open width ${shortLength(state.job.fabric.width * 2)}). Type the folded width, or choose the open width below.</p>` : '';
    return `<div class="width-presets" role="group" aria-label="Common fabric widths${folded ? ' (folded to half on the table)' : ''}">${chips}${momentoPresets}</div>${table}`;
  }
  function numberField(label: string, field: string, value: number, min = 0, step = 'any'): string {
    return `<label>${label}<input data-field="${field}" type="number" value="${esc(value)}" min="${min}" max="${step === '1' ? 100000 : 100000000}" step="${step}" required></label>`;
  }
  const openSections = new Map<string, boolean>([['fabric', true], ['ratio', true], ['types', false]]);
  function renderForm(): void {
    findAll<HTMLDetailsElement>('#job-form details[data-sec]').forEach(element => openSections.set(element.dataset.sec!, element.open));
    const openPieces = Array.from($('#job-form').querySelectorAll<HTMLDetailsElement>('.piece-list details'), element => element.open);
    const active = document.activeElement as HTMLInputElement | HTMLSelectElement | null;
    const activeField = active?.dataset.field;
    const activePiece = active?.dataset.piece;
    const activeKey = active?.dataset.key;
    const { job } = state;
    $('#job-title').textContent = markerDisplayName(job);
    $('#marker-title').textContent = job.name;
    const sec = (key: string, title: string, extra: string, body: string) => `<details class="mw-sec setup-step" data-sec="${key}" ${openSections.get(key) ? 'open' : ''}><summary class="mw-sec-title"><span>${title}</span>${extra ? `<span class="mw-sec-extra">${extra}</span>` : ''}</summary>${body}</details>`;
    $('#job-form').innerHTML =
      sec('fabric', 'Fabric and gaps', shortLength(job.fabric.width), `${widthPresets()}<div class="fields two">${numberField('Fabric width (mm)', 'width', job.fabric.width, 1)}
      <label>Nap<select data-field="nap"><option value="none" ${(job.fabric.nap ?? 'none') === 'none' ? 'selected' : ''}>None</option><option value="one_way_per_bundle" ${job.fabric.nap === 'one_way_per_bundle' ? 'selected' : ''}>One way per garment</option><option value="one_way" ${job.fabric.nap === 'one_way' ? 'selected' : ''}>One-way</option></select></label>
      ${numberField('Piece gap (mm)', 'piece_gap', job.spacing?.piece_gap ?? 0)}${numberField('Edge gap (mm)', 'edge_gap', job.spacing?.edge_gap ?? 0)}${numberField('Tilt (degrees)', 'tilt', job.fabric.tilt_deg ?? 0)}
      <label>Table length (mm)<input data-field="max_length" type="number" value="${job.fabric.max_length ?? ''}" min="1" max="1000000" step="any" placeholder="no limit"></label></div>
            <div class="field-row"><label>Hand-cut roll width (for oversized)<select id="hand-cut-width"><option value="0">Same as table</option><option value="914.4">36″ (91.4 cm)</option><option value="1117.6">44″ (111.8 cm)</option><option value="1473.2">58″ (147.3 cm)</option><option value="1524" selected>60″ (152.4 cm)</option></select></label></div>
      <p class="hint">Table length is the longest marker your cutting table takes. Empty means no limit: nesting may then make a marker longer than the table.</p>
      <p class="hint">Fold, shrinkage, shade bands, stripes and defects are in the Fabric tab.</p>`)
      + sec('ratio', 'Size ratio', 'garments per marker', `<div class="ratio">${sizes().map(size => numberField(esc(size), `ratio:${esc(size)}`, job.order ? job.order.sizes[size] ?? 0 : 1, 0, '1')).join('') || '<p class="hint">No sizes in this job. Each piece uses its own quantity.</p>'}</div>`)
      + sec('types', 'Piece types', `${job.pieces.length}`, `<div class="piece-list">${job.pieces.map((piece, i) => `
      <details><summary><span class="swatch" style="background:${colour(piece.size)}"></span><span>${esc(piece.name)}</span><span class="piece-count">${esc(piece.size || 'No size')} · ${piece.quantity ?? 1}+${piece.mirror_quantity ?? 0}</span></summary>
      <div class="fields piece-fields"><label>Name<input data-piece="${i}" data-key="name" value="${esc(piece.name)}" required></label><label>Size<input data-piece="${i}" data-key="size" value="${esc(piece.size)}"></label>
      <label>Quantity<input data-piece="${i}" data-key="quantity" type="number" value="${piece.quantity ?? 1}" min="0" max="100000" step="1" required></label><label>Mirror quantity<input data-piece="${i}" data-key="mirror_quantity" type="number" value="${piece.mirror_quantity ?? 0}" min="0" max="100000" step="1" required></label>
      <label>Rotation<select data-piece="${i}" data-key="rotation">${(['inherit', 'fixed', 'flip180', 'quarter', 'free'] as const).map(rule => `<option value="${rule}" ${(piece.rotation ?? 'inherit') === rule ? 'selected' : ''}>${ROTATION_TEXT[rule]}</option>`).join('')}</select></label>
      <label>Buffer (mm)<input data-piece="${i}" data-key="buffer" type="number" value="${piece.buffer ?? 0}" min="0" step="any" required></label></div></details>`).join('')}</div>`);
    $('#job-form').querySelectorAll<HTMLDetailsElement>('.piece-list details').forEach((element, i) => element.open = openPieces[i] ?? false);
    const selector = activeField ? `[data-field="${CSS.escape(activeField)}"]` : activePiece !== undefined && activeKey ? `[data-piece="${Number(activePiece)}"][data-key="${CSS.escape(activeKey)}"]` : '';
    if (selector) $('#job-form').querySelector<HTMLElement>(selector)?.focus({ preventScroll: true });
  }
  const notNestedYet = () => state.result.placements.length === 0;
  function refreshChecks(): void {
    report = undefined; jobIssues = []; drawing = undefined;
    if (!core) return;
    try {
      jobIssues = core.check_job(state.job);
      drawing = core.drawing(state.job, state.result.placements);
      const metrics = core.metrics(state.job, state.result.placements);
      state.result = { ...state.result, ...metrics, width: state.job.fabric.width };
      report = core.validate(state.job, state.result);
      dirtyWithoutChecks = false; wasmProblem = '';
    } catch (error) { dirtyWithoutChecks = true; wasmProblem = `Live checks failed: ${errorText(error)}`; }
  }
  /** Footprint efficiency, useful yield and surplus copies, read from Rust (validator report first). */
  const yieldNow = () => markerYield(state.job.fabric.layout, state.result, report);
  /** Rust demand list, computed once per job object (the stats line and the piece bank both read it). */
  const demandCache = new WeakMap<Job, ReturnType<MarkerCore['demands']>>();
  function demandsOf(job: Job): ReturnType<MarkerCore['demands']> | undefined {
    if (!core) return undefined;
    let value = demandCache.get(job);
    if (!value) { value = core.demands(job); demandCache.set(job, value); }
    return value;
  }
  /** Copies the order needs (Rust demand count); '—' until the engine has loaded. */
  function requiredCopies(): number | '—' {
    try { const d = demandsOf(state.job); return d ? d.reduce((count, demand) => count + demand.count, 0) : '—'; } catch { return '—'; }
  }
  let errorCount = 0;
  function renderStats(): void {
    const required = requiredCopies();
    const cut: string | number = drawing ? drawing.cut_copies : '—';
    const garments = Object.values(state.job.order?.sizes ?? {}).reduce((sum, count) => sum + count, 0);
    const usable = !dirtyWithoutChecks, y = yieldNow();
    const values: string[][] = [
      ['Length', usable ? longText(state.result.length) : '—', 'mw-stat-length'],
      // Folded and tube lays: useful yield (fabric that ends up in garments, both layers) is the headline; the footprint
      // (table area the pieces cover, unused copies included) stays as a smaller second figure (fold7).
      ...(usable && y.headline === 'yield'
        ? [[`<abbr title="${YIELD_TIP}">Yield</abbr>`, `${(y.usefulYield! * 100).toFixed(1)}<small>%</small>`, 'mw-stat-eff'], [`<abbr title="${FOOTPRINT_TIP}">Footprint</abbr>`, `${(y.efficiency * 100).toFixed(1)}<small>%</small>`, 'secondary']]
        : [['Efficiency', usable ? `${(state.result.efficiency * 100).toFixed(1)}<small>%</small>` : '—', 'mw-stat-eff']]),
      ['Copies', `${cut}<small>/ ${required}</small>`, ''],
      ['Per garment', usable && garments > 0 ? longText(state.result.length / garments) : '—', ''],
    ];
    $('#stats').innerHTML = values.map(([label, value, cls]) => `<div${cls ? ` class="${cls}"` : ''}><span>${label}</span><strong>${value}</strong></div>`).join('');
    $('#engine').textContent = nestSummary(state.result);
    let copies = 0; try { copies = (demandsOf(state.job) ?? []).reduce((a, d) => a + d.count, 0); } catch { copies = 0; }
    $('#mw-title-meta').textContent = `${state.job.pieces.length} piece${state.job.pieces.length === 1 ? '' : 's'}${copies > state.job.pieces.length ? ` (${copies} cut parts)` : ''} · ${sizes().length} size${sizes().length === 1 ? '' : 's'} · width ${fine(state.job.fabric.width)}`;
    const imported = seamlyWarnings(state.job.meta);
    $('#import-warnings').hidden = !imported.length;
    $('#import-warnings').innerHTML = warningsHtml(imported, `This marker was made from the Seamly2D pattern "${String(state.job.meta?.seamly_source_pattern ?? 'unknown')}". These import warnings are still open. Check each piece before cutting. Fix them in Pattern and send the pattern again to clear this list.`, 'import-warnings-heading', esc);
    const editInspection = editorTools?.inspection();
    const editorIssues: Issue[] = editInspection && !editInspection.geometry_ok ? [{code:'editor_geometry',message:'Resolve the clearance, cut-line or table-end checks below before cutting.',piece_ids:[]}] : [];
    const errors = [...jobIssues, ...report?.errors ?? [], ...editorIssues].filter(issue => !(notNestedYet() && issue.code === 'missing_piece')).filter((issue, i, all) =>
      all.findIndex(other => other.code === issue.code && other.message === issue.message && JSON.stringify(other.piece_ids) === JSON.stringify(issue.piece_ids)) === i);
    const warnings = [...report?.warnings ?? []];
    // Before nesting, "missing piece" is expected (nothing is placed yet). Codes stay in a tooltip, not in the text.
    const shown = notNestedYet() ? [...errors, ...warnings].filter(issue => issue.code !== 'missing_piece') : [...errors, ...warnings];
    // Search log lines (passes, timings) go under a closed "Technical details"; cutting-room notes stay visible.
    const engineNotes = splitNotes(state.result.warnings);
    $('#issues').innerHTML = shown.map(issue => `<li class="${errors.includes(issue) ? 'issue-error' : ''}" title="${esc(issue.code)}">${esc(issueExplanation(issue.code))} ${esc(issue.message)}</li>`).join('') + engineNotes.shown.map(warning => warning.startsWith(FOLD_EDGE_PREFIX) ? `<li class="fold-edge"><strong>${esc(FOLD_EDGE_TEXT)}</strong> <span class="hint">${esc(warning)}</span></li>` : `<li>${esc(warning)}</li>`).join('')
      + (engineNotes.technical.length ? `<li class="tech-notes-item">${technicalDetailsHtml(engineNotes.technical, esc)}</li>` : '');
    const unavailable = !core || Boolean(wasmProblem);
    $('#wasm-status').textContent = unavailable ? (wasmProblem || 'WASM is unavailable. The viewer and manual moves still work. Build @beta/marker-wasm and reload to enable live checks, rotations and packing.') : 'Checks are on: every edit recomputes the numbers and runs the independent validator.';
    const surplus = y.surplus;
    const notNested = state.result.placements.length === 0;
    errorCount = errors.length;
    const noTable = !notNested && state.job.fabric.max_length == null && state.result.length >= LONG_MARKER_MM;
    $('#mw-table-chip').hidden = !noTable;
    $('#mw-table-chip').textContent = noTable ? `No table length set · ${lengthWords(state.result.length)}` : '';
    $('#check-status').textContent = unavailable ? 'Checks unavailable' : notNested ? `${required === '—' ? '' : `${required} `}piece${required === 1 ? '' : 's'} ready to nest` : errors.length ? `${errors.length} issue${errors.length === 1 ? '' : 's'}` : surplus ? `${surplus} piece${surplus === 1 ? '' : 's'} cut but not used` : 'Checks passed';
    $('#check-status').classList.toggle('bad', !notNested && (unavailable || errors.length > 0));
    $('#check-status').classList.toggle('warn', !notNested && !errors.length && surplus > 0);
    $('#check-status').classList.toggle('neutral', notNested && !unavailable);
    $('#mw-tab-checks').classList.toggle('mw-tab-bad', !notNested && errors.length > 0);
    $('#mw-tab-checks').setAttribute('aria-label', `Checks${!notNested && errors.length ? `, ${errors.length} issue${errors.length === 1 ? '' : 's'}` : ''}`);
    renderMarkerProps(required, cut, y);
  }
  function renderSelection(): void {
    selection = cleanSelection(selection, state.result.placements.length);
    if (!selection.includes(selected)) selected = selection[0] ?? -1;
    const p = state.result.placements[selected];
    canvas.querySelectorAll<SVGGElement>('[data-index]').forEach(element => {
      const active = selection.includes(Number(element.dataset.index));
      element.classList.toggle('selected', active); element.setAttribute('aria-pressed', String(active));
    });
    const name = (q: Placement | undefined) => pieceOf(q)?.name ?? q?.piece_id ?? '';
    $('#selection').textContent = p ? `${selection.length > 1 ? `${selection.length} selected · ` : ''}${name(p)} ${pieceOf(p)?.size ?? ''} · ${p.translate.map(at).join(', ')} ${shortUnit()} · ${p.rotation_deg.toFixed(1)}°${p.mirrored ? ' · mirrored' : ''}${p.locked ? ' · locked' : ''}` : 'Select a piece to edit';
    $<HTMLButtonElement>('#rotate').disabled = !p || !!p.locked || !core || nesting;
    $<HTMLButtonElement>('#pack').disabled = !p || !!p.locked || !core || nesting;
    $<HTMLButtonElement>('#lock').disabled = !p || nesting;
    $<HTMLButtonElement>('#mw-zoom-sel').disabled = !p;
    const lockLabel = p?.locked ? 'Unlock' : 'Lock';
    $('#lock').innerHTML = `${icon(p?.locked ? 'unlock' : 'lock')}<span class="btn-label">${lockLabel}</span>`; $('#lock').setAttribute('aria-label', lockLabel);
    renderInspector(p);
    renderPieceProps();
    renderBank();
    $<HTMLButtonElement>('#undo').disabled = !history.canUndo || nesting;
    $<HTMLButtonElement>('#redo').disabled = !history.canRedo || nesting;
    editorTools?.selection();
  }
  /** Tools tab summary of the selected placements. Read-only; editing is in Properties, the tools and the keyboard. */
  function renderInspector(p: MarkerResult['placements'][number] | undefined): void {
    const box = $('#inspector-summary');
    if (!p) { box.innerHTML = '<p class="hint">Click a piece on the marker, or press Tab on the marker to reach one. Shift+click adds more pieces.</p>'; return; }
    const piece = pieceOf(p);
    const more = selection.length > 1 ? `<p class="inspector-more">${selection.length} pieces selected. Tools act on the whole group.</p>` : '';
    box.innerHTML = `<p class="inspector-piece"><span class="swatch" style="background:${colour(piece?.size)}"></span><strong>${esc(piece?.name ?? p.piece_id)}</strong><span class="chip">${esc(piece?.size || 'No size')}</span></p>${more}`;
  }

  // ----- Properties: selected pieces -----
  /** Turns a piece rule allows, as people say them. "inherit" follows the fabric (nap). */
  const ROTATION_TEXT: Record<RotationRule, string> = { inherit: 'Fabric rule', fixed: 'Fixed', flip180: '0° / 180°', quarter: 'Quarter turns', free: 'Any angle' };
  function grainText(piece: Piece | undefined): string {
    const rule = piece?.rotation ?? 'inherit';
    const nap = state.job.fabric.nap ?? 'none';
    const inherited = nap === 'none' ? '0° / 180° (no nap)' : 'Fixed (one-way nap)';
    return rule === 'inherit' ? inherited : ROTATION_TEXT[rule];
  }
  /** Bounding box of the selection on the marker, mm with y up: [left, bottom, right, top]. */
  function selectionBox(): [number, number, number, number] | undefined {
    const boxes = selection.map(i => { const p = state.result.placements[i]; return p ? bbox(outline(p, i)) : undefined; }).filter((b): b is [number, number, number, number] => !!b);
    if (!boxes.length) return undefined;
    return [Math.min(...boxes.map(b => b[0])), Math.min(...boxes.map(b => b[1])), Math.max(...boxes.map(b => b[2])), Math.max(...boxes.map(b => b[3]))];
  }
  function renderPieceProps(): void {
    const sec = $('#mw-sel');
    const p = state.result.placements[selected];
    // Keep focus in a field while the panel redraws after its own change.
    const active = document.activeElement as HTMLElement | null, activeProp = sec.contains(active) ? active?.dataset.mwProp : undefined;
    if (!p) {
      sec.innerHTML = `<h3 class="mw-sec-title"><span>Selection</span></h3><p class="mw-empty">No piece selected. Click a piece on the marker or a row in the piece bank. <kbd>A</kbd> selects all.</p>`;
      return;
    }
    const piece = pieceOf(p), box = selectionBox(), group = selection.length > 1;
    const disabled = nesting || !editorCore ? 'disabled' : '';
    const lockedAll = selection.every(i => state.result.placements[i]?.locked);
    const facts = group
      ? `<dl class="mw-facts"><div><dt>Pieces</dt><dd>${selection.length}</dd></div><div><dt>Size</dt><dd>${box ? `${fine(box[2] - box[0], false)} × ${fine(box[3] - box[1])}` : '—'}</dd></div></dl>`
      : `<dl class="mw-facts"><div><dt>Size</dt><dd>${esc(piece?.size || '—')}</dd></div><div><dt>Copy</dt><dd>${p.copy + 1}${p.mirrored ? ' · mirrored' : ''}</dd></div><div><dt>Bundle</dt><dd>${p.bundle == null ? '—' : p.bundle + 1}</dd></div><div><dt>Grain</dt><dd title="Turns this piece may take">${esc(grainText(piece))}</dd></div><div><dt>Bounds</dt><dd>${box ? `${fine(box[2] - box[0], false)} × ${fine(box[3] - box[1], false)}` : '—'}</dd></div><div><dt>Tilt</dt><dd>${(piece?.tilt_deg ?? 0).toFixed(1)}°</dd></div></dl>`;
    sec.innerHTML = `<h3 class="mw-sec-title"><span>${group ? 'Selection' : 'Piece'}</span>${p.locked ? '<span class="mw-chip">Locked</span>' : ''}</h3>
      <p class="mw-piece-name"><span class="swatch" style="background:${colour(piece?.size)}"></span><strong>${group ? `${selection.length} pieces` : esc(piece?.name ?? p.piece_id)}</strong>${group ? '' : `<span class="chip">${esc(piece?.size || 'No size')}</span>`}</p>
      ${facts}
      <div class="fields two mw-prop-fields">
        <label>X, from start (mm)<input type="number" data-mw-prop="x" value="${box ? box[0].toFixed(2) : ''}" step="any" ${disabled}></label>
        <label>Y, from edge (mm)<input type="number" data-mw-prop="y" value="${box ? box[1].toFixed(2) : ''}" step="any" ${disabled}></label>
        <label>Rotation (degrees)<input type="number" data-mw-prop="rotation" value="${group ? '' : p.rotation_deg.toFixed(1)}" placeholder="${group ? 'turn by' : ''}" step="any" ${disabled}></label>
        <label>Buffer (mm)<input type="number" data-mw-prop="buffer" value="${piece?.buffer ?? 0}" min="0" step="any" ${disabled}></label>
      </div>
      <div class="mw-prop-actions">
        <button type="button" data-mw-act="rotate" ${disabled}>${icon('rotate')}Next turn</button>
        <button type="button" data-mw-act="flip" ${disabled} title="Flip face down when the fabric allows (faceless fabric)">${icon('flip')}Flip</button>
        <label class="check mw-lock"><input type="checkbox" data-mw-prop="lock" ${lockedAll ? 'checked' : ''} ${nesting ? 'disabled' : ''}>Locked</label>
      </div>
      <p class="hint mw-prop-hint">X and Y are the left and bottom edges of the ${group ? 'group' : 'piece'} on the marker. Buffer applies to every copy of the ${group ? 'selected piece types' : 'piece type'}.</p>`;
    if (activeProp) sec.querySelector<HTMLElement>(`[data-mw-prop="${CSS.escape(activeProp)}"]`)?.focus({ preventScroll: true });
  }
  $('#mw-sel').addEventListener('change', event => {
    const input = event.target as HTMLInputElement, prop = input.dataset.mwProp; if (!prop || nesting) return;
    const box = selectionBox(); if (!box && prop !== 'lock') return;
    if (prop === 'lock') { const want = input.checked; if (selection.every(i => !!state.result.placements[i]?.locked) !== want) toggleLock(); return; }
    if (input.value.trim() === '' || !Number.isFinite(Number(input.value))) { renderPieceProps(); return; }
    const value = Number(input.value);
    if (prop === 'x' || prop === 'y') {
      const delta: Pt = prop === 'x' ? [value - box![0], 0] : [0, value - box![1]];
      if (Math.abs(delta[0]) + Math.abs(delta[1]) > 1e-6) editorTools?.run({ op: 'move', delta });
    } else if (prop === 'rotation') {
      const p = state.result.placements[selected]; if (!p) return;
      const turn = selection.length > 1 ? value : value - p.rotation_deg;
      if (Math.abs(turn) > 1e-6) editorTools?.run({ op: 'rotate', degrees: turn });
    } else if (prop === 'buffer') {
      if (value < 0) { message('Buffer must be zero or more.', true); renderPieceProps(); return; }
      const next = structuredClone(state); const ids = new Set(selection.map(i => next.result.placements[i]?.piece_id));
      next.job.pieces.forEach(piece => { if (ids.has(piece.id)) piece.buffer = value; }); commit(next, true);
    }
    renderPieceProps();
  });
  $('#mw-sel').addEventListener('click', event => {
    const b = (event.target as Element).closest<HTMLButtonElement>('[data-mw-act]'); if (!b || nesting) return;
    if (b.dataset.mwAct === 'rotate') rotate(); else editorTools?.run({ op: 'flip' });
  });
  // Enter in a property field applies it at once (change fires on Enter for number fields in most browsers, not all).
  $('#mw-sel').addEventListener('keydown', event => { const e = event as KeyboardEvent; if (e.key === 'Enter' && (e.target as HTMLElement).matches('input[type=number]')) { e.preventDefault(); (e.target as HTMLInputElement).dispatchEvent(new Event('change', { bubbles: true })); } });

  // ----- Properties: marker facts -----
  function renderMarkerProps(required: number | '—', cut: number | string, y: ReturnType<typeof yieldNow>): void {
    const sec = $('#mw-marker');
    const usable = !dirtyWithoutChecks, job = state.job, layout = job.fabric.layout ?? 'open';
    const ratio = Object.entries(job.order?.sizes ?? {}).filter(([, n]) => n > 0).sort(([a], [b]) => bySize(a, b)).map(([s, n]) => `${esc(s)}×${n}`).join(' ') || '—';
    const garments = Object.values(job.order?.sizes ?? {}).reduce((sum, count) => sum + count, 0);
    const nameFocused = document.activeElement?.id === 'mw-marker-name';
    const fact = (label: string, value: string, tip = '') => `<div${tip ? ` title="${esc(tip)}"` : ''}><dt>${label}</dt><dd>${value}</dd></div>`;
    sec.innerHTML = `<h3 class="mw-sec-title"><span>Marker</span><span class="mw-sec-extra">${placedCount()} placed</span></h3>
      <label class="mw-name">Marker name<input id="mw-marker-name" value="${esc(job.name)}" maxlength="120" autocomplete="off" ${nesting ? 'disabled' : ''}></label>
      <dl class="mw-facts mw-facts-marker">
        ${fact('Width', fine(job.fabric.width))}${fact('Length', usable ? longText(state.result.length) : '—')}
        ${fact('Efficiency', usable ? `${(state.result.efficiency * 100).toFixed(1)}%` : '—', 'Piece area / (width × length)')}
        ${fact('Useful yield', usable && y.usefulYield != null ? `${(y.usefulYield * 100).toFixed(1)}%` : usable ? `${(state.result.efficiency * 100).toFixed(1)}%` : '—', YIELD_TIP)}
        ${fact('Copies', `${cut} / ${required}`, 'Copies cut / copies the size ratio needs')}${fact('Per garment', usable && garments > 0 ? longText(state.result.length / garments) : '—')}
        ${fact('Layout', layout === 'open' ? 'Open, 1 layer' : layout === 'folded' ? 'Folded, 2 layers' : 'Tube, 2 layers')}${fact('Ratio', ratio)}
      </dl>`;
    if (nameFocused) $<HTMLInputElement>('#mw-marker-name').focus({ preventScroll: true });
  }
  $('#mw-marker').addEventListener('change', event => {
    const input = event.target as HTMLInputElement; if (input.id !== 'mw-marker-name' || nesting) return;
    const name = input.value.trim(); if (!name || name === state.job.name) { input.value = state.job.name; return; }
    const next = structuredClone(state); next.job.name = name; next.result.job_name = name; commit(next, true);
  });
  const placedCount = () => state.result.placements.length;

  // ----- Piece bank -----
  /** Placed and required copies per piece, grouped by size or by piece; unplaced copies come from the Rust editor. */
  function renderBank(): void {
    const list = $('#mw-bank-list');
    let demands: { piece_id: string; count: number }[] | undefined;
    try { demands = demandsOf(state.job); } catch { demands = undefined; }
    const groups = bankGroups(state.job, state.result.placements, demands, editorTools?.inspection()?.unplaced ?? [], bankView, bankFilter, bySize);
    const chosen = new Set(selection.map(i => state.result.placements[i]?.piece_id));
    const total = groups.reduce((s, g) => s + g.required, 0), placedTotal = groups.reduce((s, g) => s + g.placed, 0);
    // C14-46: the bank counts cut copies, the header counts pattern pieces; both say which.
    $('#mw-bank-count').textContent = demands ? `${placedTotal} / ${total} copies` : `${placedCount()} placed`;
    $('#mw-bank-count').title = demands ? `${placedTotal} of ${total} copies placed` : '';
    const focusKey = bankFocus || (groups[0] ? `g:${groups[0].key}` : '');
    const status = (placedN: number, requiredN: number | null) => requiredN == null ? '' : placedN === requiredN ? 'done' : placedN < requiredN ? 'missing' : 'over';
    list.innerHTML = groups.map(g => {
      const open = !bankClosed.has(g.key), gid = `g:${g.key}`;
      return `<div role="treeitem" class="mw-group mw-${status(g.placed, demands ? g.required : null)}" data-bank-group="${esc(g.key)}" data-key="${esc(gid)}" aria-expanded="${open}" aria-level="1" tabindex="${gid === focusKey ? 0 : -1}" aria-label="${esc(g.label)}: ${g.placed} of ${demands ? g.required : '?'} placed">
        <span class="mw-twisty" aria-hidden="true">${icon(open ? 'chevron-down' : 'chevron-right')}</span>${g.swatchSize !== undefined ? `<span class="swatch" style="background:${colour(g.swatchSize)}"></span>` : ''}<span class="mw-g-name">${esc(g.label)}</span><span class="mw-n">${g.placed}<small>/${demands ? g.required : '?'}</small></span></div>
        <div role="group" ${open ? '' : 'hidden'}>${g.rows.map(r => {
          const key = `r:${r.pieceId}`, state_ = status(r.placed, demands ? r.required : null);
          return `<div role="treeitem" class="mw-row mw-${state_}${chosen.has(r.pieceId) ? ' mw-chosen' : ''}" data-bank-piece="${esc(r.pieceId)}" data-key="${esc(key)}" aria-level="2" aria-selected="${chosen.has(r.pieceId)}" tabindex="${key === focusKey ? 0 : -1}" draggable="${r.unplaced.length ? 'true' : 'false'}"
            aria-label="${esc(r.label)}: ${r.placed} of ${demands ? r.required : '?'} placed${r.unplaced.length ? `, ${r.unplaced.length} to place` : ''}${r.mirrored ? `, ${r.mirrored} mirrored` : ''}">
            <span class="swatch" style="background:${colour(r.size)}"></span><span class="mw-r-name">${esc(r.label)}</span>${r.mirrored ? `<span class="mw-mirror" title="Mirrored copies (left/right pairs)">${r.mirrored}M</span>` : ''}<span class="mw-n">${r.placed}<small>/${demands ? r.required : '?'}</small></span>${r.unplaced.length ? `<button type="button" class="mw-place" data-bank-place="${esc(r.pieceId)}" tabindex="-1" aria-label="Place ${esc(r.label)}" title="Place a missing copy">${icon('plus')}</button>` : ''}</div>`;
        }).join('')}</div>`;
    }).join('') || `<p class="mw-empty">${bankFilter ? 'No piece matches the filter.' : 'No pieces in this marker job.'}</p>`;
    if (list.contains(document.activeElement) || bankWantsFocus) { bankWantsFocus = false; list.querySelector<HTMLElement>(`[data-key="${CSS.escape(focusKey)}"]`)?.focus({ preventScroll: true }); }
  }
  let bankWantsFocus = false;
  const bankItems = () => Array.from($('#mw-bank-list').querySelectorAll<HTMLElement>('[role=treeitem]')).filter(e => !e.closest('[role=group][hidden]'));
  function focusBank(item: HTMLElement | undefined): void {
    if (!item) return;
    $('#mw-bank-list').querySelectorAll<HTMLElement>('[role=treeitem]').forEach(e => e.tabIndex = -1);
    item.tabIndex = 0; bankFocus = item.dataset.key ?? ''; item.focus({ preventScroll: false });
  }
  /** Select every placed copy of a piece on the marker (Shift or Ctrl adds to the selection). */
  function selectPiece(pieceId: string, add: boolean): void {
    const indices = state.result.placements.flatMap((p, i) => p.piece_id === pieceId ? [i] : []);
    if (!indices.length) { message(`No copy of this piece is on the marker yet. ${matchMedia('(pointer: coarse)').matches ? 'Double-tap' : 'Double-click or press Enter'} to place one.`); return; }
    selection = add ? [...new Set([...selection, ...indices])] : indices; selected = indices[0]!;
    renderSelection();
  }
  /** Place the first missing copy of a piece: at a point (drag and drop), or armed for the next click on the marker. */
  function placePiece(pieceId: string, point?: Pt): void {
    if (nesting || features?.busy()) return;
    const unplaced = editorTools?.inspection()?.unplaced ?? [];
    const index = unplaced.findIndex(u => u.piece_id === pieceId);
    if (index < 0) { message('Every copy of this piece is already on the marker.'); return; }
    if (point) { editorTools?.placeAt(index, point); return; }
    editorTools?.arm(index);
    const piece = state.job.pieces.find(q => q.id === pieceId);
    message(`Click a clear point on the marker to place ${piece?.name ?? pieceId} ${piece?.size ?? ''}. It moves left to the nearest free place. Escape cancels.`);
    canvas.focus();
  }
  $('#mw-bank-list').addEventListener('click', event => {
    const target = event.target as Element;
    const place = target.closest<HTMLElement>('[data-bank-place]'); if (place) { placePiece(place.dataset.bankPlace!); return; }
    const row = target.closest<HTMLElement>('[data-bank-piece]');
    if (row) { focusBank(row); selectPiece(row.dataset.bankPiece!, (event as MouseEvent).shiftKey || (event as MouseEvent).ctrlKey); return; }
    const group = target.closest<HTMLElement>('[data-bank-group]'); if (group) { focusBank(group); toggleGroup(group.dataset.bankGroup!); }
  });
  $('#mw-bank-list').addEventListener('dblclick', event => { const row = (event.target as Element).closest<HTMLElement>('[data-bank-piece]'); if (row) placePiece(row.dataset.bankPiece!); });
  function toggleGroup(key: string, open?: boolean): void { const want = open ?? bankClosed.has(key); if (want) bankClosed.delete(key); else bankClosed.add(key); bankWantsFocus = true; renderBank(); }
  $('#mw-bank-list').addEventListener('keydown', event => {
    const e = event as KeyboardEvent, item = (e.target as Element).closest<HTMLElement>('[role=treeitem]'); if (!item) return;
    const items = bankItems(), i = items.indexOf(item);
    const group = item.dataset.bankGroup, piece = item.dataset.bankPiece;
    const handled = () => { e.preventDefault(); e.stopPropagation(); };
    switch (e.key) {
      case 'ArrowDown': handled(); focusBank(items[Math.min(items.length - 1, i + 1)]); break;
      case 'ArrowUp': handled(); focusBank(items[Math.max(0, i - 1)]); break;
      case 'Home': handled(); focusBank(items[0]); break;
      case 'End': handled(); focusBank(items[items.length - 1]); break;
      case 'ArrowRight': handled(); if (group && bankClosed.has(group)) toggleGroup(group, true); else if (group) focusBank(items[i + 1]); break;
      case 'ArrowLeft': handled(); if (group && !bankClosed.has(group)) toggleGroup(group, false); else if (piece) { const parent = items.slice(0, i).reverse().find(x => x.dataset.bankGroup); focusBank(parent); } break;
      case 'Enter': handled(); if (piece) placePiece(piece); else if (group) toggleGroup(group); break;
      case ' ': handled(); if (piece) selectPiece(piece, e.shiftKey || e.ctrlKey); else if (group) toggleGroup(group); break;
    }
  });
  $('#mw-bank-list').addEventListener('dragstart', event => {
    const row = (event.target as Element).closest<HTMLElement>('[data-bank-piece]'); const e = event as DragEvent;
    if (!row || !e.dataTransfer) return;
    e.dataTransfer.setData('application/x-beta-piece', row.dataset.bankPiece!); e.dataTransfer.setData('text/plain', row.dataset.bankPiece!); e.dataTransfer.effectAllowed = 'copy';
  });
  canvas.addEventListener('dragover', event => { if (event.dataTransfer?.types.includes('application/x-beta-piece')) { event.preventDefault(); event.dataTransfer.dropEffect = 'copy'; } });
  canvas.addEventListener('drop', event => {
    const id = event.dataTransfer?.getData('application/x-beta-piece'); if (!id) return;
    event.preventDefault(); placePiece(id, markerPoint(pointer(event), state.job.fabric.width));
  });
  $<HTMLInputElement>('#mw-bank-filter').addEventListener('input', event => { bankFilter = (event.target as HTMLInputElement).value.trim().toLowerCase(); bankFocus = ''; renderBank(); });
  $<HTMLInputElement>('#mw-bank-filter').addEventListener('keydown', event => { if ((event as KeyboardEvent).key === 'ArrowDown') { event.preventDefault(); focusBank(bankItems()[0]); } });
  findAll<HTMLButtonElement>('[data-bank-view]').forEach(b => b.addEventListener('click', () => {
    bankView = b.dataset.bankView === 'piece' ? 'piece' : 'size'; bankFocus = ''; bankClosed.clear(); saveViewPrefs();
    findAll<HTMLButtonElement>('[data-bank-view]').forEach(x => x.setAttribute('aria-pressed', String(x === b)));
    $('#mw-bank-list').setAttribute('aria-label', `Pieces by ${bankView}: placed and required copies`); renderBank();
  }));
  findAll<HTMLButtonElement>('[data-bank-view]').forEach(x => x.setAttribute('aria-pressed', String(x.dataset.bankView === bankView)));

  // ----- Canvas -----
  function renderView(): void {
    if (!viewWanted) return;
    const focused = document.activeElement?.getAttribute('data-index');
    canvas.setAttribute('viewBox', `${view.x} ${view.y} ${view.width} ${view.height}`);
    const width = state.job.fabric.width;
    const length = displayLength();
    const unit = view.width / Math.max(1, canvas.clientWidth);
    const badIds = new Set([...jobIssues, ...report?.errors ?? []].flatMap(issue => issue.piece_ids ?? []));
    // Overlaps (any area) and gaps closer than the required distance, from the Rust editor check.
    const overlap = new Set<number>(), tight = new Set<number>();
    for (const pair of editorTools?.inspection()?.pairs ?? []) {
      const set = pair.overlap_mm2 > 1e-7 ? overlap : tight; set.add(pair.a); set.add(pair.b);
    }
    const unitMm = appUnit() === 'inch' ? 25.4 : 10;
    const step = rulerStep(1 / unit, unitMm, 70);
    canvas.classList.toggle('mw-no-grid', !showGrid);
    canvas.innerHTML = `<defs><pattern id="grid" x="0" y="${width}" width="${step.minor}" height="${step.minor}" patternUnits="userSpaceOnUse"><path class="fabric-grid" d="M ${step.minor} 0 L 0 0 0 ${step.minor}" stroke-width="${unit * 0.6}"/></pattern>
      <pattern id="grid-major" x="0" y="${width}" width="${step.major}" height="${step.major}" patternUnits="userSpaceOnUse"><path class="fabric-grid mw-grid-major" d="M ${step.major} 0 L 0 0 0 ${step.major}" stroke-width="${unit}"/></pattern>
      <pattern id="mw-hatch" width="${8 * unit}" height="${8 * unit}" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><path d="M0 0V${8 * unit}" stroke="var(--piece-bad-stroke)" stroke-width="${2.2 * unit}"/></pattern></defs>
    <rect class="fabric" x="0" y="0" width="${length}" height="${width}" stroke-width="${unit}"/>${showGrid ? `<rect class="mw-grid" x="0" y="0" width="${length}" height="${width}" fill="url(#grid)"/><rect class="mw-grid" x="0" y="0" width="${length}" height="${width}" fill="url(#grid-major)"/>` : ''}
    ${features?.overlay(length, width, unit) ?? ''}
    ${state.result.placements.map((p, index) => {
      const piece = pieceOf(p);
      if (!piece) return '';
      const points = outline(p,index);
      if (!bbox(points)) return '';
      const cls = `${badIds.has(piece.id) ? ' invalid' : ''}${overlap.has(index) ? ' mw-overlap' : tight.has(index) ? ' mw-tight' : ''}${p.locked ? ' mw-locked' : ''}`;
      const flags = `${p.mirrored ? ', mirrored' : ''}${p.locked ? ', locked' : ''}${overlap.has(index) ? ', overlaps another piece' : tight.has(index) ? ', closer than the piece gap' : ''}`;
      const poly = points.map(([px, py]) => `${px},${width - py}`).join(' ');
      return `<g class="piece${cls}" data-index="${index}" tabindex="0" role="button" aria-pressed="false" aria-label="${esc(piece.name)} ${esc(piece.size)} copy ${p.copy + 1}${flags}${p.bundle != null ? `, bundle ${p.bundle + 1}` : ', bundle unassigned'}"><title>${esc(piece.name)} · ${esc(piece.size)}${p.mirrored ? ' · mirrored' : ''}${p.locked ? ' · locked' : ''}${overlap.has(index) ? ' · overlap' : tight.has(index) ? ' · gap too small' : ''}${p.bundle != null ? ` · bundle ${p.bundle + 1}` : ''}</title><polygon points="${poly}" style="fill:${features?.colourByBundle() ? colours[(p.bundle ?? 0) % colours.length] : colour(piece.size)}"/>${overlap.has(index) ? `<polygon class="mw-hatch" points="${poly}" fill="url(#mw-hatch)"/>` : ''}</g>`;
    }).join('')}
    ${!showLabels || (drag && drag.index >= 0 && drag.moved) ? '' : `<g class="piece-labels" aria-hidden="true">${pieceLabels(width, unit)}</g>`}
    ${editorTools?.overlay(width,unit) ?? ''}`;
    $('#fabric-label').textContent = `Width ${fine(width)} · grain →`;
    $('#ruler-name').textContent = appUnit() === 'inch' ? 'Ruler in inches' : 'Ruler in centimetres';
    $('#mw-ruler-unit').textContent = shortUnit();
    $('#canvas-empty').hidden = state.result.placements.length > 0;
    // Zoom: 100 % is real size on a 96 dpi screen (3.78 px per mm).
    $('#zoom-label').textContent = `Zoom ${Math.max(1, Math.round(100 / unit / 3.7795))} %`;
    $('#zoom-label').title = `${(1 / unit).toFixed(2)} screen pixels per mm`;
    $('#legend').innerHTML = features?.colourByBundle() ? [...new Set(state.result.placements.map(p => p.bundle))].map(bundle => `<span><i class="swatch" style="background:${colours[(bundle ?? 0) % colours.length]}"></i>${bundle == null ? 'Unassigned' : `Bundle ${bundle + 1}`}</span>`).join('') : sizes().map(size => `<span><i class="swatch" style="background:${colour(size)}"></i>${esc(size)}</span>`).join('') + '<span class="mirror-key" title="M = mirrored copy">M = mirrored</span>';
    renderRulers();
    renderSelection();
    if (focused !== null && focused !== undefined) canvas.querySelector<SVGGElement>(`[data-index="${Number(focused)}"]`)?.focus({ preventScroll: true });
  }
  /** Rulers outside the drawing: length along the top, width down the left side, in the app unit. */
  function renderRulers(): void {
    const rx = $<SVGSVGElement>('#mw-ruler-x'), ry = $<SVGSVGElement>('#mw-ruler-y');
    const [w, h] = stageSize(); if (!w || !h) return;
    const scale = w / view.width, unitMm = appUnit() === 'inch' ? 25.4 : 10, step = rulerStep(scale, unitMm, 64), width = state.job.fabric.width;
    const ticks = (from: number, to: number, s: number) => { const out: number[] = []; for (let v = Math.ceil(from / s) * s; v <= to && out.length < 600; v += s) out.push(v); return out; };
    const maj = (v: number) => Math.abs(v / step.major - Math.round(v / step.major)) < 1e-6;
    const label = (v: number) => unitMm === 25.4 && step.major < 25.4 && prodTools ? fine(v, false) : rulerLabel(v, step.major, unitMm);
    const xs = ticks(Math.max(0, view.x), view.x + view.width, step.minor);
    rx.setAttribute('viewBox', `0 0 ${w} 22`); rx.setAttribute('width', String(w));
    rx.innerHTML = xs.map(v => { const px = (v - view.x) * scale; return maj(v) ? `<line x1="${px}" x2="${px}" y1="8" y2="22"/><text x="${px + 3}" y="11">${label(v)}</text>` : `<line x1="${px}" x2="${px}" y1="16" y2="22"/>`; }).join('')
      + (cursorAt ? `<line class="mw-cursor-tick" x1="${(cursorAt[0] - view.x) * scale}" x2="${(cursorAt[0] - view.x) * scale}" y1="0" y2="22"/>` : '');
    // Across the width: 0 at the bottom selvedge (marker y up), drawn y down.
    const ys = ticks(Math.max(0, width - (view.y + view.height)), Math.min(width, width - view.y), step.minor);
    ry.setAttribute('viewBox', `0 0 22 ${h}`); ry.setAttribute('height', String(h));
    ry.innerHTML = ys.map(v => { const py = (width - v - view.y) * scale; return maj(v) ? `<line x1="8" x2="22" y1="${py}" y2="${py}"/><text x="11" y="${py - 3}" transform="rotate(-90 11 ${py - 3})">${label(v)}</text>` : `<line x1="16" x2="22" y1="${py}" y2="${py}"/>`; }).join('')
      + (cursorAt ? `<line class="mw-cursor-tick" x1="0" x2="22" y1="${(width - cursorAt[1] - view.y) * scale}" y2="${(width - cursorAt[1] - view.y) * scale}"/>` : '');
  }
  /** Name and size (· mirrored, · locked) on each piece where they fit at this zoom; where only a short text fits,
   * the size alone at a readable size (never below 10 px). Hidden while a piece is dragged. */
  function pieceLabels(width: number, unit: number): string {
    if (labelsWanted) prepareLabels(() => renderView());
    const detail = (i: number) => { const p = state.result.placements[i], piece = pieceOf(p); return `${piece?.size ?? ''}${p?.mirrored ? ' · mirrored' : ''}${p?.locked ? ' · locked' : ''}`; }; // C13-31: "M · M" read as two sizes
    const outlines = state.result.placements.map((p, i) => outline(p, i));
    const full = placedLabels(state.job, state.result, 1 / unit, outlines, detail);
    const short = compactLabels(state.job, state.result, 1 / unit, outlines, new Set(full.map(l => l.placement)), i => pieceOf(state.result.placements[i])?.size ?? '');
    return labelsSvg([...full, ...short], width, unit, esc);
  }
  function render(form = false): void { if (form) { renderForm(); features?.refresh(); window.dispatchEvent(new Event('beta-editor-document')); } refreshChecks(); editorTools?.refresh(); renderStats(); renderView(); autosave(); }
  // ----- Autosave and recovery (QA9-04, QA9-P5-06): the marker survives a reload or a closed tab on this device -----
  // Every change is saved at once (workspace-save.ts); only a drag that is still moving waits for a pause. A finished
  // nest re-enables Nest only after its marker is written. The status bar shows Saving… / Saved.
  let restoreDone = false, touched = false, restoreNote = '', saveProblem = false;
  const isSample = () => JSON.stringify(state.job) === JSON.stringify(demoJob) && JSON.stringify(state.result.placements) === JSON.stringify(demoResult.placements);
  const saver = createWorkspaceSaver<SavedWorkspace>({
    // The plain sample is never stored: a fresh visit and "Sample" show it anyway.
    snapshot: () => isSample() ? null : { format: 'beta-marker.workspace/v1', saved_at: new Date().toISOString(), job: state.job, result: state.result },
    write: value => value ? localStore().set(AUTOSAVE_KEY, value) : localStore().remove(AUTOSAVE_KEY),
    rescue: value => { try { if (value) localStorage.setItem(RESCUE_KEY, JSON.stringify(value)); else localStorage.removeItem(RESCUE_KEY); return true; } catch { return false; } },
    clearRescue: () => { try { localStorage.removeItem(RESCUE_KEY); } catch { /* nothing kept */ } },
    blocked: () => !restoreDone || nesting,
    status: status => {
      if (status === 'saving') { window.dispatchEvent(new CustomEvent('beta-saving', { detail: { what: 'marker' } })); return; }
      if (status === 'saved') { saveProblem = false; window.dispatchEvent(new CustomEvent('beta-saved', { detail: { at: new Date().toISOString(), what: 'marker' } })); return; }
      window.dispatchEvent(new CustomEvent('beta-save-failed', { detail: 'marker' }));
      if (!saveProblem) message('This browser did not save the marker (storage full or blocked). Save the job and result files.', true);
      saveProblem = true;
    },
  });
  function autosave(): void { saver.changed(drag?.moved ? 'drag' : 'edit'); }
  /** Wait (at most 2 s) until the marker on screen is written. */
  const savedNow = (): Promise<void> => Promise.race([saver.flush(), new Promise<void>(resolve => window.setTimeout(resolve, 2000))]);
  // Leaving: start the write when the tab is hidden; keep a synchronous copy if it is not finished; warn only when
  // even that copy cannot be kept.
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') void saver.flush(); });
  window.addEventListener('pagehide', () => { saver.leave(); });
  window.addEventListener('beforeunload', event => { if (saver.leave()) { event.preventDefault(); event.returnValue = ''; } });
  function restoreSaved(): Promise<void> {
    let rescued: SavedWorkspace | null = null;
    try { rescued = JSON.parse(localStorage.getItem(RESCUE_KEY) ?? 'null') as SavedWorkspace | null; } catch { rescued = null; }
    let fromRescue = false;
    return localStore().get<SavedWorkspace>(AUTOSAVE_KEY).then(stored => {
      // The newer copy wins: the rescue copy exists only when the page went away before the durable write ended.
      const time = (s: SavedWorkspace | null | undefined) => s ? Date.parse(s.saved_at) || 0 : -1;
      const saved = rescued && rescued.job && rescued.result && time(rescued) > time(stored) ? rescued : stored;
      fromRescue = !!saved && saved === rescued;
      if (!saved || touched || nesting || features?.busy()) return;
      const job = readDocument(JSON.stringify(saved.job)), result = readDocument(JSON.stringify(saved.result));
      if (!('pieces' in job) || !('placements' in result)) return;
      state = { job, result }; selected = -1; selection = []; dirtyWithoutChecks = !core;
      render(true); history = new History(state); fit();
      const when = new Date(saved.saved_at);
      restoreNote = `Restored the marker you were working on: ${job.name} (saved ${Number.isNaN(when.getTime()) ? 'earlier' : when.toLocaleString('en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })}). Sample opens the sample marker.`;
      if (workspace.isConnected && !workspace.hasAttribute('hidden')) { message(restoreNote); restoreNote = ''; }
    }).catch(() => { /* storage blocked: start with the sample */ }).finally(() => {
      restoreDone = true;
      // A rescued marker is written durably now; an older rescue copy is dropped.
      if (fromRescue) saver.changed(); else try { localStorage.removeItem(RESCUE_KEY); } catch { /* nothing kept */ }
    });
  }
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === 0 && restoreNote) { message(restoreNote); restoreNote = ''; } });
  function commit(next: DocumentState, form = false): void {
    if (nesting || features?.busy()) return;
    touched = true; state = next; dirtyWithoutChecks = !core; render(form); history.commit(state); renderSelection();
  }
  function select(index: number, additive = false): void {
    selection = index < 0 ? [] : additive ? selection.includes(index) ? selection.filter(i => i !== index) : [...selection,index] : [index];
    selected = selection.includes(index) ? index : selection[0] ?? -1; renderSelection();
  }
  function updateSelected(patch: Parameters<typeof changePlacement>[2]): void { commit(changePlacement(state, selected, patch)); }
  function rotate(): void {
    editorTools?.run({ op:'next_rotation' });
  }
  function toggleLock(): void {
    const placements = selection.map(i => state.result.placements[i]).filter(p => !!p);
    if (!placements.length) return;
    const locked = !placements.every(p => p.locked);
    let next = state; for (const i of selection) next = changePlacement(next,i,{locked}); commit(next);
  }
  function packLeft(): void {
    editorTools?.run({ op:'bump',direction:'left' });
  }
  function historyAction(redo: boolean): void { if (nesting || features?.busy()) return; touched = true; state = redo ? history.redo() : history.undo(); dirtyWithoutChecks = !core; render(true); }
  async function save(name: string, data: BlobPart, type: string): Promise<void> {
    const path = await downloadFile(new Blob([data], { type }), name);
    message(path ? `Saved: ${path}` : 'Save cancelled.');
  }

  /** While the browser search runs, draw its best marker so far (not kept in undo history; editing waits for the end). */
  let liveFrame = 0, liveBest: MarkerResult | undefined, liveFitted = false;
  function showLive(best: MarkerResult | undefined): void {
    if (!best?.placements?.length || !core) return;
    liveBest = best;
    if (liveFrame) return;
    liveFrame = requestAnimationFrame(() => {
      liveFrame = 0; if (!nesting || !liveBest) return;
      const kept = { result: state.result, drawing };
      try {
        state = { ...state, result: { ...state.result, ...liveBest } };
        try { drawing = core!.drawing(state.job, liveBest.placements); } catch { drawing = undefined; }
        if (!liveFitted) { liveFitted = true; fit(); } else renderView();
      } finally { state = { ...state, result: kept.result }; drawing = kept.drawing; }
    });
  }
  async function api(path: string, body: BodyInit): Promise<Response> {
    let response: Response;
    try { response = await apiFetch(`/api/${path}`, { method: 'POST', body, headers: { 'Content-Type': path.startsWith('import') || path === 'digitize' ? 'application/octet-stream' : 'application/json' } }); }
    catch (error) { throw new Error(isDesktop() ? errorText(error) : 'Local server is unavailable. Start beta-marker serve. Marker files, editing and browser nesting work without it.'); }
    if (response.status === 401 && !isDesktop()) {
      host.askToken();
      throw new Error('This BETA server needs an access token. Enter the token from your administrator, then try again.');
    }
    if (!response.ok) {
      const payload = await response.json().catch(() => ({ error: `Server returned ${response.status}. Use the desktop app or server for this operation.` })) as { error?: string; detail?: string };
      // Rust import errors are {error: plain sentence, detail: reader text} (fixrust11, C11-46).
      throw Object.assign(new Error(payload.error || `Server error ${response.status}`), payload.detail ? { detail: payload.detail } : {});
    }
    return response;
  }

  let searchCores = 0;
  /** Search progress: elapsed time against the budget, plus the best valid marker reported so far. */
  function showProgress(elapsed: number, budget: number, bestLength: number | null, bestEfficiency: number | null): void {
    $('#nest-progress').hidden = false;
    $<HTMLProgressElement>('#nest-progress-bar').value = budget > 0 ? Math.min(1, elapsed / budget) : 0;
    if (searchCores) $('#mw-cores').textContent = `${searchCores} core${searchCores === 1 ? '' : 's'}`;
    $('#nest-progress-time').textContent = `Searching: ${elapsed.toFixed(1)} s of about ${budget.toFixed(budget < 10 ? 1 : 0)} s${searchCores > 1 ? ` · ${searchCores} cores` : ''}`;
    $('#nest-progress-best').textContent = bestLength == null ? 'No valid marker yet' : `${longLength(bestLength).value} ${longLength(bestLength).unit}${bestEfficiency == null ? '' : ` · ${(bestEfficiency * 100).toFixed(1)}% efficiency`}`;
    $('#nest-cancel').hidden = !isDesktop() && !browserStop && !serverOnline; $('#nest-cancel-note').hidden = isDesktop() || !!browserStop || serverOnline;
  }
  $('#nest-cancel').addEventListener('click', async () => {
    if (browserStop) { browserStop.abort(); message('Stopping after this round; keeping the best valid marker.'); return; }
    if (!isDesktop() && serverOnline) {
      try { await api('nest/cancel', '{}'); message('Stopping; keeping the best valid marker.'); }
      catch (error) { message(errorText(error)); }
      return;
    }
    const native = find<HTMLButtonElement>('#native-cancel'); if (native) { native.disabled = false; native.click(); }
  });
  $('#job-form').addEventListener('submit', event => event.preventDefault());
  $('#job-form').addEventListener('click', event => {
        const b = (event.target as Element).closest<HTMLButtonElement>('[data-width-mm]'); if (!b || nesting) return;
    const next = structuredClone(state);
    /**Custom addition: Set fabric width and optional mat length limit (reset to null for standard roll widths). */
    next.job.fabric.width = Number(b.dataset.widthMm);
    next.job.fabric.max_length = b.dataset.lengthMm ? Number(b.dataset.lengthMm) : null;
    commit(next, true);
  });
  $('#job-form').addEventListener('change', event => {
    if (nesting) return;
    const input = event.target as HTMLInputElement | HTMLSelectElement;
    if (!input.checkValidity()) { input.reportValidity(); return; }
    const next = structuredClone(state);
    const field = input.dataset.field;
    const value = Number(input.value);
    if (field === 'width') next.job.fabric.width = value;
    if (field === 'nap') next.job.fabric.nap = input.value as Nap;
    if (field === 'tilt') next.job.fabric.tilt_deg = value;
    if (field === 'max_length') next.job.fabric.max_length = input.value.trim() === '' ? null : value;
    if (field === 'piece_gap' || field === 'edge_gap') next.job.spacing = { ...next.job.spacing, [field]: value };
    if (field?.startsWith('ratio:')) {
      next.job.order ??= { sizes: Object.fromEntries(sizes().map(size => [size, 1])) };
      next.job.order.sizes[field.slice(6)] = value;
    }
    if (input.dataset.piece !== undefined) {
      const piece = next.job.pieces[Number(input.dataset.piece)]!;
      switch (input.dataset.key) {
        case 'name': piece.name = input.value; break;
        case 'size': piece.size = input.value || null; break;
        case 'quantity': piece.quantity = value; break;
        case 'mirror_quantity': piece.mirror_quantity = value; break;
        case 'buffer': piece.buffer = value; break;
        case 'rotation': piece.rotation = input.value as RotationRule; break;
      }
    }
    // Refresh summaries and newly edited sizes while preserving the active field.
    commit(next, true);
  });
  $('#open-button').addEventListener('click', () => $<HTMLInputElement>('#open-file').click());
  /** A quick look at the file before any question: empty, binary or without DXF sections. Rust checks the rest. */
  async function dxfFileProblem(file: File): Promise<string> {
    // C14-17: the whole file is searched for a DXF section (BETA's own DXF starts with long grading comments).
    const kind = await sniffDxf(file);
    if (kind === 'empty') return `${file.name} is empty. Export the pattern again from your CAD as DXF (AAMA or ASTM).`;
    if (kind === 'binary') return `${file.name} is a binary DXF. Save it as an ASCII DXF (AAMA or ASTM) in your CAD and open that file.`;
    if (kind === 'not-dxf') return `${file.name} is not a DXF pattern file. Choose a DXF exported from your CAD (AAMA or ASTM).`;
    return '';
  }
  /** Before a DXF import: "Cut 2" as a left/right pair (usual) or two same pieces, and the file units. The choices
   * fill the DXF import options (kept in Properties for later imports). */
  let rulesFile: File | null = null;
  const showRules = () => {
    $('#dxf-rules-name').textContent = rulesFile ? rulesFile.name : 'No rules file';
    $('#dxf-rules-clear').hidden = !rulesFile;
    $('#dxf-open').textContent = rulesFile ? 'Open and grade' : 'Open pieces';
  };
  $('#dxf-rules-choose').addEventListener('click', () => $<HTMLInputElement>('#dxf-rules-file').click());
  $('#dxf-rules-file').addEventListener('change', event => {
    const input = event.target as HTMLInputElement, file = input.files?.[0];
    if (file) rulesFile = file;
    input.value = ''; showRules();
  });
  $('#dxf-rules-clear').addEventListener('click', () => { rulesFile = null; showRules(); $<HTMLButtonElement>('#dxf-rules-choose').focus(); });
  function askDxf(name: string, rules: File | null, read?: ImportReport): Promise<boolean> {
    const dialog = $<HTMLDialogElement>('#dxf-dialog');
    // Only the questions that change this file's result (the file was read once already).
    const pairsAsked = !read || !!read.pairs_assumed;
    dialog.querySelector<HTMLElement>('fieldset:not(.dxf-rules)')!.hidden = !pairsAsked;
    $('#dxf-file').textContent = !read ? name : `${name}: ${read.pieces.length} ${read.pieces.length === 1 ? 'piece' : 'pieces'} in ${read.sizes.length <= 1 ? `one size${read.sizes[0] ? ` (${read.sizes[0]})` : ''}` : `sizes ${read.sizes.join(', ')}`}.${read.sizes.length <= 1 && !rules ? ' If it is a base size, add its .RUL grade rules to make every size.' : ''}`;
    rulesFile = rules; showRules();
    dialog.querySelector<HTMLInputElement>(`[name=dxf-pairs][value=${$<HTMLInputElement>('#pairs').checked ? 'pair' : 'same'}]`)!.checked = true;
    $<HTMLSelectElement>('#dxf-units').value = $<HTMLSelectElement>('#units').value;
    return new Promise(resolve => {
      dialog.addEventListener('close', () => {
        const open = dialog.returnValue === 'open';
        if (open) { $<HTMLInputElement>('#pairs').checked = dialog.querySelector<HTMLInputElement>('[name=dxf-pairs]:checked')?.value !== 'same'; $<HTMLSelectElement>('#units').value = $<HTMLSelectElement>('#dxf-units').value; }
        resolve(open);
      }, { once: true });
      dialog.returnValue = ''; dialog.showModal(); $<HTMLButtonElement>('#dxf-open').focus();
    });
  }
  // Files open one after another (a job, then its result), even when the second is chosen before the first is read.
  let opening: Promise<void> = Promise.resolve();
  $('#open-file').addEventListener('change', event => {
    const input = event.target as HTMLInputElement, files = Array.from(input.files ?? []); if (!files.length || nesting || features?.busy()) return;
    // A DXF and its .RUL chosen together open as one graded import (C11-74).
    const ext = (f: File) => f.name.toLowerCase().split('.').pop() ?? '';
    const dxf = files.find(f => ext(f) === 'dxf'), rules = files.find(f => ext(f) === 'rul') ?? null;
    if (!dxf && rules) { input.value = ''; message('A .RUL file holds grade rules only. Choose the base-size DXF and the .RUL file together, or open the DXF and add the rules in its dialog.', true); return; }
    const file = dxf ?? files[0]!;
    opening = opening.then(() => openFile(input, file, rules));
  });
  async function openFile(input: HTMLInputElement, file: File, rules: File | null = null): Promise<void> {
    try {
      if (file.size > 50 * 1024 * 1024) throw new Error('Choose a file smaller than 50 MB.');
      if (file.name.toLowerCase().endsWith('.dxf')) {
        // C11-46: a file that cannot be a DXF pattern is refused before the import questions are asked.
        const problem = await dxfFileProblem(file);
        if (problem) throw new Error(problem);
        // Read the file first with the usual options (C11-46): a broken file shows its error and no question. The
        // questions come only when they change the result: "Cut 2" pieces were read as pairs, or the file holds one
        // size (a base size that grade rules can grade), or a .RUL file came with it.
        const importDxf = async (units: string, pairs: boolean, withRules: File | null): Promise<ImportReport> => {
          const ruleBytes = withRules ? new Uint8Array(await withRules.arrayBuffer()) : null;
          const body = ruleBytes ? new Blob([ruleBytes, file]) : file;
          return ((await (await api(dxfImportPath(state.job.fabric.width, units, pairs, ruleBytes?.length), body)).json()) as { report: ImportReport }).report;
        };
        const units0 = $<HTMLSelectElement>('#units').value, pairs0 = $<HTMLInputElement>('#pairs').checked;
        message('Reading DXF…');
        let report = await importDxf(units0, pairs0, null);
        let withRules: File | null = null;
        if (rules || report.pairs_assumed || report.sizes.length <= 1) {
          if (!(await askDxf(file.name, rules, report))) { message('Import cancelled.'); return; }
          withRules = rulesFile;
          const units = $<HTMLSelectElement>('#units').value, pairs = $<HTMLInputElement>('#pairs').checked;
          if (withRules || units !== units0 || pairs !== pairs0) {
            message(withRules ? `Importing ${file.name} and grading it with ${withRules.name}…` : 'Importing DXF…');
            report = await importDxf(units, pairs, withRules);
          }
        }
        const job: Job = { format: 'beta-marker.job/v1', name: file.name.replace(/\.dxf$/i, ''), fabric: { ...state.job.fabric }, spacing: { ...state.job.spacing }, pieces: report.pieces, order: report.sizes.length ? { sizes: Object.fromEntries(report.sizes.map(size => [size, 1])) } : null };
        readDocument(JSON.stringify(job)); state = { job, result: emptyResult(job) };
        message([importedText(report.pieces, report.sizes, !!withRules), ...report.warnings].join(' '));
        showImportReport(report, file.name);
      } else {
        const document = readDocument(await file.text());
        if ('pieces' in document) { state = { job: document, result: emptyResult(document) }; message('Job loaded. Open its placements file or nest the job.'); }
        else {
          if (document.job_name !== state.job.name) throw new Error('Open the matching marker job file before these placements. Job names must match.');
          state = { ...state, result: document }; message('Result loaded.');
        }
      }
      selected = -1; selection = []; dirtyWithoutChecks = false; render(true); touched = true; history = new History(state); fit(); renderSelection();
    } catch (error) { message(errorText(error), true, error instanceof Error && 'detail' in error ? String((error as { detail: unknown }).detail) : ''); }
    finally { if (input.files?.[0] === file) input.value = ''; }
  }
  $('#demo').addEventListener('click', () => {
    if (nesting || features?.busy()) return;
    state = structuredClone({ job: demoJob, result: demoResult }); selected = -1; selection = []; dirtyWithoutChecks = false;
    render(true); touched = true; history = new History(state); fit(); renderSelection(); message('Original synthetic demo loaded.');
  });
  // fix13a (C13-25): the job file takes the marker's name ("pique-S1-M2-175cm.job.json"), not "marker.job.json".
  // fix16c (C16-19): the saved job carries the same title block as the files made here, so `beta-marker export` of
  // this file titles the marker exactly as the browser does (one Rust title rule, one input).
  $('#save-job').addEventListener('click', () => { void save(exportFileName('job', 'job.json'), JSON.stringify(titledJob(state.job), null, 2), 'application/json').catch(error => message(errorText(error), true)); });
  // C14-64: the placements file is named after the marker ("jersey-SXXL-175-placements.json"), not marker.result.json.
  $('#save-result').addEventListener('click', () => { void save(exportFileName('placements', 'json'), JSON.stringify(state.result, null, 2), 'application/json').catch(error => message(errorText(error), true)); });
  // Quality presets fill the time limit; typing another time switches to Custom.
  const presetSelect = $<HTMLSelectElement>('#mw-preset'), timeInput = $<HTMLInputElement>('#time');
  const syncPreset = () => { const t = Number(timeInput.value); presetSelect.value = (Object.entries(PRESETS).find(([, s]) => s === t)?.[0] ?? 'custom') as Preset; };
  presetSelect.addEventListener('change', () => { const p = presetSelect.value as Preset; if (p !== 'custom') timeInput.value = String(PRESETS[p]); else timeInput.focus(); });
  timeInput.addEventListener('input', syncPreset); syncPreset();
  /** Processor cores: the browser search runs one WASM worker per core (nest9 caps it for the device, at most 8). The
   * count shown before a search is the upper bound; during a search it is the number the engine reports. */
  const coreHint = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 2) - 1));
  $('#mw-cores').textContent = `up to ${coreHint} cores`;
  $('#nest-form').addEventListener('submit', async event => {
    event.preventDefault(); if (nesting || features?.busy()) return;
            // Step 3 (Improved): Keep 100% of all pieces across sizes/orders, separate oversized pieces
    // to a manual-cut lay, and pack all fitting pieces tightly onto the minimum number of mats.
    const maxLen = state.job.fabric.max_length;
    if (maxLen) {
      const margin = (state.job.spacing?.edge_gap ?? 0) * 2;
      const gap = state.job.spacing?.piece_gap ?? 0;
      const usableW = Math.max(10, state.job.fabric.width - margin);
      const usableL = Math.max(10, maxLen - margin);

      // Calculate exact total count per piece (including order multipliers and mirrored pieces)
      const orderDemands = demandsOf(state.job);
      const demandMap = new Map<string, number>();
      if (orderDemands && orderDemands.length > 0) {
        for (const d of orderDemands) {
          demandMap.set(d.piece_id, (demandMap.get(d.piece_id) ?? 0) + d.count);
        }
      } else {
        for (const p of state.job.pieces) {
          const total = (p.quantity ?? 1) + (p.mirror_quantity ?? 0);
          if (total > 0) demandMap.set(p.id, total);
        }
      }

      const oversizedPieces: { piece: Piece; count: number }[] = [];
      const fittingUnits: { piece: Piece; w: number; l: number; polyArea: number }[] = [];

      // Helper to calculate true polygon area so curved sleeves/cuffs nest much tighter than bounding boxes
      const polygonArea = (pts: number[][]) => {
     let a = 0;
     for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
       const xj = pts[j]?.[0] ?? 0, yj = pts[j]?.[1] ?? 0;
       const xi = pts[i]?.[0] ?? 0, yi = pts[i]?.[1] ?? 0;
       a += (xj + xi) * (yj - yi);
     }
     return Math.abs(a) / 2;
   };
      for (const piece of state.job.pieces) {
        const count = demandMap.get(piece.id) ?? 0;
        if (count <= 0) continue;
        const b = bbox(piece.outline);
        const pw = b ? (b[2] - b[0]) + (piece.buffer ?? 0) * 2 : 0;
        const pl = b ? (b[3] - b[1]) + (piece.buffer ?? 0) * 2 : 0;
        const canRotate90 = (piece.rotation ?? 'inherit') === 'quarter' || (piece.rotation ?? 'inherit') === 'free';
        const fitsNormal = pw <= usableW + 0.5 && pl <= usableL + 0.5;
        const fitsRotated = canRotate90 && pl <= usableW + 0.5 && pw <= usableL + 0.5;

        if (!fitsNormal && !fitsRotated) {
          oversizedPieces.push({ piece, count });
        } else {
          const effW = fitsNormal ? pw : pl;
          const effL = fitsNormal ? pl : pw;
          const trueArea = polygonArea(piece.outline) + (pw + pl) * (gap + (piece.buffer ?? 0));
          for (let i = 0; i < count; i++) {
            fittingUnits.push({ piece, w: effW, l: effL, polyArea: trueArea });
          }
        }
      }

      // Use true polygon nesting capacity (~80% of usable mat area) so sleeves & cuffs pack efficiently together
      const matCapacity = usableW * usableL * 0.80;
      const totalTrueArea = fittingUnits.reduce((sum, u) => sum + u.polyArea, 0);
      const needsSplit = oversizedPieces.length > 0 || totalTrueArea > matCapacity;

      if (needsSplit) {
        const splitJobs: Job[] = [];

        // 1. All oversized pieces (across all 4 shirts) -> Manual-cut lay on selected roll width
        if (oversizedPieces.length > 0) {
          const manualJob = structuredClone(state.job);
          const customRollW = Number((document.querySelector<HTMLSelectElement>('#hand-cut-width'))?.value ?? 0);
          if (customRollW > 0) manualJob.fabric.width = customRollW;
          manualJob.name = `${state.job.name} (Käsinleikkuu - ${shortLength(manualJob.fabric.width)})`;
          manualJob.fabric.max_length = null;
          manualJob.order = null;
          manualJob.pieces = oversizedPieces.map(({ piece, count }) => ({
            ...structuredClone(piece),
            quantity: count,
            mirror_quantity: 0
          }));
          splitJobs.push(manualJob);
        }

        // 2. Pack ALL fitting pieces (e.g. all 8 sleeves + 8 cuffs) into minimum number of mats
        if (fittingUnits.length > 0) {
          // Sort largest pieces first (First-Fit Decreasing) for maximum packing efficiency
          fittingUnits.sort((a, b) => b.polyArea - a.polyArea);
          const bins: { usedArea: number; counts: Map<string, number> }[] = [];

          for (const u of fittingUnits) {
            // Find the tightest existing mat where this piece still fits
            let bestBin: { usedArea: number; counts: Map<string, number> } | null = null;
            let minRemaining = Infinity;
            for (const b of bins) {
              const rem = matCapacity - (b.usedArea + u.polyArea);
              if (rem >= 0 && rem < minRemaining) {
                minRemaining = rem;
                bestBin = b;
              }
            }
            if (!bestBin) {
              bestBin = { usedArea: 0, counts: new Map() };
              bins.push(bestBin);
            }
            bestBin.usedArea += u.polyArea;
            bestBin.counts.set(u.piece.id, (bestBin.counts.get(u.piece.id) ?? 0) + 1);
          }

          bins.forEach((bin, idx) => {
            const matJob = structuredClone(state.job);
            matJob.name = `${state.job.name} (Matto ${idx + 1}/${bins.length})`;
            matJob.order = null;
            matJob.pieces = [];
            for (const [pid, qty] of bin.counts.entries()) {
              const orig = state.job.pieces.find(p => p.id === pid);
              if (orig) matJob.pieces.push({ ...structuredClone(orig), quantity: qty, mirror_quantity: 0 });
            }
            splitJobs.push(matJob);
          });
        }

        const totalOversizedCount = oversizedPieces.reduce((s, o) => s + o.count, 0);
        const matCount = splitJobs.length - (oversizedPieces.length > 0 ? 1 : 0);
        message(`Valmis: ${totalOversizedCount} isoa palaa käsinleikkuuseen ja kaikki ${fittingUnits.length} mattopalaa (hihat, kalvosimet ym.) pakattu mahdollisimman tiiviisti ${matCount} matolle!`);

        features?.show(BATCH_SCREEN);
        window.dispatchEvent(new CustomEvent<Job[]>('beta-batch-split', { detail: splitJobs }));
        return;
      }
    }

    // C11-72: a wrong value in a folded "More" field no longer blocks the button silently: open it and say why.
    const bad = Array.from($('#nest-form').querySelectorAll<HTMLInputElement>('input')).find(i => !i.checkValidity());
    if (bad) {
      const more = bad.closest('details'); if (more) more.open = true;
      const name = bad.getAttribute('aria-label') ?? bad.labels?.[0]?.textContent?.trim() ?? 'A nesting setting';
      message(`${name}: ${bad.validationMessage || 'check this value.'}`, true); bad.focus(); return;
    }
    $<HTMLDetailsElement>('#mw-nest-more').open = false;
    const unlocked = (event as SubmitEvent).submitter?.id === 'renest';
    nesting = true; const button = $<HTMLButtonElement>('#nest'); button.disabled = true; $('#nest .btn-label').textContent = 'Nesting…';
    app.setAttribute('aria-busy', 'true'); workspace.classList.add('mw-nesting'); renderSelection();
    $('#job-form').querySelectorAll<HTMLInputElement | HTMLSelectElement>('input, select').forEach(input => input.disabled = true);
    for (const id of ['demo', 'open-file', 'open-button']) $<HTMLButtonElement | HTMLInputElement>(`#${id}`).disabled = true;
    const local = !isDesktop() && (staticMode() || !serverOnline);
    browserStop = local ? new AbortController() : undefined; liveBest = undefined; liveFitted = false;
    message(local ? 'Nesting in this browser. Stop keeps the best checked marker.' : 'Nesting the marker…');
    const limit = Number($<HTMLInputElement>('#time').value), runs = Number($<HTMLInputElement>('#runs').value);
    showProgress(0, limit, null, null);
    let lastLength: number | null = null, lastEfficiency: number | null = null; searchCores = 0;
    const started = performance.now();
    const progressTimer = window.setInterval(() => {
      if (local) { showProgress((performance.now() - started) / 1000, limit, lastLength, lastEfficiency); return; }
      void apiFetch('/api/nest/status').then(r => r.json()).then((p: {elapsed_s:number;best_length_mm:number|null;best_efficiency:number|null;result?:MarkerResult|null}) => {
        if (nesting) { searchCores = p.result?.search?.cores ?? searchCores; showProgress(p.elapsed_s, limit, p.best_length_mm, p.best_efficiency); showLive(p.result ?? undefined); }
      }).catch(() => {});
    }, 500);
    try {
      const preset = presetSelect.value === 'custom' ? undefined : presetSelect.value as Exclude<Preset, 'custom'>;
      const basePayload = nestPayload(state, { time_limit_s: limit, seed: Number($<HTMLInputElement>('#seed').value), workers: 2, runs }, unlocked, $<HTMLInputElement>('#warm-start').checked);
      const payload = { ...basePayload, options: { ...basePayload.options, preset }, adaptive: $<HTMLInputElement>('#adaptive-search').checked };
      if (payload.adaptive && (limit < 12 || (!isDesktop() && !serverOnline))) throw new Error('Strategy comparison needs the desktop app or local server and at least 12 seconds. Use ordinary search here.');
      let result: MarkerResult;
      if (local) {
        if (runs !== 1) throw new Error('Browser nesting uses one run. Set Portfolio runs to 1, or connect the desktop app/server.');
        // Quality preset and cores (nest9): the typed time limit wins over the preset time.
        const preset = presetSelect.value === 'custom' ? undefined : presetSelect.value as Exclude<Preset, 'custom'>;
        result = await nestInBrowser(payload.job, {
          time_limit_s: limit, seed: payload.options.seed, fixed: payload.options.fixed, warm_start: payload.options.warm_start, preset,
        }, progress => {
          lastLength = progress.result.length; lastEfficiency = progress.result.efficiency; searchCores = progress.result.search?.cores ?? searchCores;
          showProgress(progress.seconds, limit, lastLength, lastEfficiency);
          showLive(progress.result);
        }, { signal: browserStop!.signal });
      } else {
        const response = await api('nest', JSON.stringify(payload));
        const decoded = readDocument(await response.text());
        if (!('placements' in decoded)) throw new Error('The server did not return a marker result.');
        result = decoded;
      }
      // The final checks of a big marker take a moment on the main thread: show it first, then check.
      $('#nest-progress-time').textContent = 'Search finished. Checking the marker…'; $('#nest-cancel').hidden = true;
      await new Promise<void>(resolve => requestAnimationFrame(() => window.setTimeout(resolve, 0)));
      const choice = editorCore?.chooseSearch?.(state, result, payload.options.fixed ?? []);
      const found = result;
      if (choice) result = choice.result;
      const editCheck = editorCore?.inspect({job:state.job,result});
      if (editCheck && (editCheck.section_violations.length || editCheck.end_violations.length)) throw new Error('The new nest crosses a saved cut line or marker end. The current marker is kept. Adjust the cut lines or table end before nesting again.');
      nesting = false; commit({ ...state, result }); fit(); message(choice?.retained ? `Kept the previous marker. It is ${lengthWords(result.length)} long and still passes every check; the new search only found ${lengthWords(found.length)}.` : 'Nesting finished. Review the validation checks before cutting.');
    } catch (error) { message(errorText(error), true); }
    finally {
      window.clearInterval(progressTimer);
      if (!nesting) await savedNow();
      browserStop = undefined; $('#nest-progress').hidden = true; nesting = false; button.disabled = false; $('#nest .btn-label').textContent = 'Nest marker'; app.removeAttribute('aria-busy'); workspace.classList.remove('mw-nesting');
      $('#job-form').querySelectorAll<HTMLInputElement | HTMLSelectElement>('input, select').forEach(input => input.disabled = false);
      for (const id of ['demo', 'open-file', 'open-button']) $<HTMLButtonElement | HTMLInputElement>(`#${id}`).disabled = false;
      renderSelection(); renderStats();
    }
  });
  /** C12-16: files are named after the marker (its job-database name, else the job name), not "marker-pdf.pdf". */
  function exportFileName(format: string, extension: string): string {
    const name = (markerLink(state.job)?.name || state.job.name || 'marker').replace(/[^\w.-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 80) || 'marker';
    const suffix: Record<string, string> = { mini: '-mini', labels: '-labels', report: '-report', placements: '-placements' };
    return `${name}${suffix[format] ?? ''}.${extension}`;
  }
  async function exportMarkerFile(format: string, job: Job = titledJob(state.job), tileMm?: number | null): Promise<void> {
    const inspection = editorTools?.inspection();
    if (state.job.meta?.editor_v1 && !inspection) throw new Error('Editor checks must load and pass before exporting this saved marker.');
    if (inspection && (!inspection.validation.ok || !inspection.geometry_ok)) throw new Error('Resolve validation, clearance, section and table-end issues before exporting.');
    // C12-05: the title block the Plot dialog shows goes into every file (PLT, PDF, DXF, SVG, ISO).
    // C14-32: the plot dialog's tile size (office printer) makes pages of that size, as its preview counts them.
    // C14-64: files and reports carry the marker's job-database name (as the editor title and the file name do).
    const link = markerLink(state.job), named = link?.name ? { ...job, name: link.name } : job;
    // fix15a (C15-10): the Excel report's costing sheet uses the GSM and price of the marker's fabric in its order.
    const costing = format === 'xlsx' ? markerCosting(link?.id) : null;
    const options = tileMm || costing ? { ...(tileMm ? { pdf_tile_mm: tileMm } : {}), ...(costing ? { costing } : {}) } : undefined;
    const response = await api(`export?format=${format}`, JSON.stringify({ job: named, result: state.result, options }));
    const blob = await response.blob(); const extension = response.headers.get('X-Beta-Extension') || format; await save(exportFileName(format, extension), blob, blob.type);
  }
  findAll<HTMLButtonElement>('[data-export]').forEach(button => button.addEventListener('click', async () => {
    if (exporting) return; exporting = true;
    const format = button.dataset.export!; const previous = button.textContent; button.textContent = 'Exporting…';
    try {
      await exportMarkerFile(format);
      const open = seamlyWarnings(state.job.meta).length;
      if (open) message(`${$('#message').textContent} ${open} Seamly2D import warning${open === 1 ? ' is' : 's are'} still open. See the warning panel before cutting.`);
    } catch (error) { message(errorText(error), true); }
    finally { exporting = false; button.textContent = previous; }
  }));
  $('#undo').addEventListener('click', () => historyAction(false)); $('#redo').addEventListener('click', () => historyAction(true));
  $('#rotate').addEventListener('click', rotate); $('#lock').addEventListener('click', toggleLock); $('#pack').addEventListener('click', packLeft); $('#fit').addEventListener('click', () => fit(true));
  $('#mw-zoom-sel').addEventListener('click', zoomToSelection);
  const toggleGrid = () => { showGrid = !showGrid; $('#mw-grid').setAttribute('aria-pressed', String(showGrid)); saveViewPrefs(); renderView(); };
  const toggleLabels = () => { showLabels = !showLabels; $('#mw-labels').setAttribute('aria-pressed', String(showLabels)); saveViewPrefs(); renderView(); };
  $('#mw-grid').addEventListener('click', toggleGrid); $('#mw-labels').addEventListener('click', toggleLabels);
  $('#mw-grid').setAttribute('aria-pressed', String(showGrid)); $('#mw-labels').setAttribute('aria-pressed', String(showLabels));
  function zoom(factor: number, point: Pt = [view.x + view.width / 2, view.y + view.height / 2]): void { view = zoomAt(view, point, factor); renderView(); }
  $('#zoom-in').addEventListener('click', () => zoom(1 / 1.25)); $('#zoom-out').addEventListener('click', () => zoom(1.25));
  function pointer(event: PointerEvent | WheelEvent | DragEvent | MouseEvent): Pt {
    const rect = canvas.getBoundingClientRect();
    return screenPoint(view, [event.clientX - rect.left, event.clientY - rect.top], rect.width, rect.height);
  }
  canvas.addEventListener('wheel', event => { event.preventDefault(); zoom(Math.exp(Math.max(-0.3, Math.min(0.3, event.deltaY * 0.001))), pointer(event)); }, { passive: false });
  // Pointer position in the user's unit (X along the length from the start, Y across the width from the bottom edge).
  let cursorFrame = 0;
  canvas.addEventListener('pointermove', event => {
    cursorAt = markerPoint(pointer(event), state.job.fabric.width);
    if (cursorFrame) return;
    cursorFrame = requestAnimationFrame(() => { cursorFrame = 0; showCursor(); renderRulers(); });
  });
  canvas.addEventListener('pointerleave', () => { cursorAt = null; showCursor(); renderRulers(); });
  function showCursor(): void {
    $('#mw-cursor').textContent = cursorAt ? `X ${fine(cursorAt[0], false)}  Y ${fine(cursorAt[1], false)} ${shortUnit()}` : `X —  Y — ${shortUnit()}`;
  }
  type Drag = { pointer: number; index: number; start: Pt; end: Pt; original: DocumentState; view: View; moved: boolean };
  let drag: Drag | undefined;
  canvas.addEventListener('pointerdown', event => {
    if (event.button !== 0 || nesting || features?.busy()) return;
    const at = markerPoint(pointer(event), state.job.fabric.width);
    if (editorTools?.point(at)) { event.preventDefault(); return; }
    if (features?.canvasPoint(markerPoint(pointer(event), state.job.fabric.width), displayLength(), state.job.fabric.width)) { event.preventDefault(); renderView(); return; }
    const group = (event.target as Element).closest<SVGGElement>('[data-index]');
    const index = (event.target as Element).hasAttribute('data-length-handle') ? -3 : editorTools?.mode() === 'select' && !group ? -2 : group ? Number(group.dataset.index) : -1;
    if (index >= 0) { if (event.shiftKey) {select(index,true); group?.focus(); event.preventDefault(); return;} if (!selection.includes(index)) select(index); }
    else if (index === -1) select(-1);
    if (group) group.focus(); else canvas.focus();
    if (index >= 0 && state.result.placements[index]?.locked) return;
    drag = { pointer: event.pointerId, index, start: pointer(event), end: pointer(event), original: structuredClone(state), view: { ...view }, moved: false };
    canvas.setPointerCapture(event.pointerId); event.preventDefault();
  });
  canvas.addEventListener('pointermove', event => {
    if (!drag || drag.pointer !== event.pointerId) return;
    const rect = canvas.getBoundingClientRect();
    const current = screenPoint(drag.view, [event.clientX - rect.left, event.clientY - rect.top], rect.width, rect.height);
    const dx = current[0] - drag.start[0], dy = current[1] - drag.start[1];
    if (Math.hypot(dx, dy) < 0.5 && !drag.moved) return;
    drag.moved = true;
    drag.end = current;
    if (drag.index === -2) {
      renderView();
      const box = document.createElementNS('http://www.w3.org/2000/svg','rect');
      for (const [key,value] of Object.entries({x:Math.min(current[0],drag.start[0]),y:Math.min(current[1],drag.start[1]),width:Math.abs(dx),height:Math.abs(dy),fill:'#226fbd22',stroke:'#226fbd','stroke-width':view.width/Math.max(1,canvas.clientWidth)*2,'pointer-events':'none'})) box.setAttribute(key,String(value));
      canvas.append(box);
    }
    else if (drag.index === -1) { view = { ...drag.view, x: drag.view.x - dx, y: drag.view.y - dy }; renderView(); }
    else {
      const [x, y] = markerPoint([dx, dy], 0);
      try {
        if (editorTools && editorCore) {
          state = editorTools.preview(drag.original, drag.index === -3 ? {op:'length',length:current[0]} : {op:'move',delta:[x,y]});
          dirtyWithoutChecks = !core; render();
        }
      } catch (e) { message(errorText(e),true); }
    }
  });
  function finishDrag(cancel: boolean): void {
    if (!drag) return;
    if (drag.index === -2 && drag.moved && !cancel) {
      editorTools?.run({op:'rectangle',from:markerPoint(drag.start,state.job.fabric.width),to:markerPoint(drag.end,state.job.fabric.width)});
    }
    if ((drag.index >= 0 || drag.index === -3) && drag.moved) {
      if (cancel) { state = drag.original; render(); } else { history.commit(state); renderSelection(); }
    }
    const moved = drag.moved;
    drag = undefined;
    renderView();
    if (moved) autosave();
  }
  canvas.addEventListener('pointerup', () => finishDrag(false)); canvas.addEventListener('pointercancel', () => finishDrag(true));
  canvas.addEventListener('focusin', event => { const index = (event.target as Element).getAttribute('data-index'); if (index !== null && !selection.includes(Number(index))) select(Number(index)); });
  // The status line says what the keyboard can do on the canvas (read by screen readers with the canvas name).
  $('#mw-status-text').textContent = 'Zoom with plus and minus, 0 fits the whole marker, Z zooms to the selection.';
  document.addEventListener('keydown', event => {
    if ((event.target as Element).closest('input, select, textarea')) return;
    const onMarker = !workspace.hasAttribute('hidden') && workspace.isConnected;
    if (onMarker && (event.ctrlKey || event.metaKey) && ['z', 'y'].includes(event.key.toLowerCase())) {
      event.preventDefault(); historyAction(event.key.toLowerCase() === 'y' || event.shiftKey); return;
    }
    if (onMarker && (event.ctrlKey || event.metaKey) && event.key === 'Enter') { event.preventDefault(); $<HTMLButtonElement>('#nest').click(); return; }
    // Panel keys work anywhere in the workspace (not inside fields and not in open dialogs or menus).
    const inWorkspace = workspace.contains(event.target as Node) || event.target === document.body;
    if (onMarker && inWorkspace && !event.ctrlKey && !event.metaKey && !event.altKey && !(event.target as Element).closest('[role=tree], details.menu, dialog')) {
      const k = event.key.toLowerCase();
      if (k === 'b' && !canvasKey(event)) { event.preventDefault(); setPanel('setup', workspace.classList.contains('mw-hide-bank')); return; }
      if (k === 'p' && !canvasKey(event)) { event.preventDefault(); setPanel('inspector', workspace.classList.contains('mw-hide-props')); return; }
    }
    if (!canvasKey(event)) return;
    const key = event.key.toLowerCase();
    if (event.shiftKey && key === 'g') { event.preventDefault(); toggleGrid(); return; }
    if (key === 't' && !event.ctrlKey && !event.metaKey) { event.preventDefault(); toggleLabels(); return; }
    if (key === 'z' && !event.ctrlKey && !event.metaKey) { event.preventDefault(); zoomToSelection(); return; }
    if (key === 'b' && !event.ctrlKey && !event.metaKey) { event.preventDefault(); setPanel('setup', workspace.classList.contains('mw-hide-bank')); return; }
    if (key === 'p' && !event.ctrlKey && !event.metaKey) { event.preventDefault(); setPanel('inspector', workspace.classList.contains('mw-hide-props')); return; }
    if (editorTools?.key(event)) {event.preventDefault();return;}
    if (key === 'r') { event.preventDefault(); rotate(); }
    if (key === 'l') { event.preventDefault(); toggleLock(); }
    if (key === '0' || key === 'home') { event.preventDefault(); fit(true); }
    if (key === '+' || key === '=') { event.preventDefault(); zoom(1 / 1.25); }
    if (key === '-') { event.preventDefault(); zoom(1.25); }
    if (key === 'escape') { features?.cancel(); renderView(); finishDrag(true); select(-1); canvas.focus(); }
    const delta: Record<string, Pt> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };
    const direction = delta[event.key];
    if (direction) {
      event.preventDefault(); const p = state.result.placements[selected]; const step = event.shiftKey ? 10 : 1;
      if (p) updateSelected({ translate: [p.translate[0] + direction[0] * step, p.translate[1] + direction[1] * step] });
      else { view = { ...view, x: view.x + direction[0] * view.width * 0.05, y: view.y - direction[1] * view.height * 0.05 }; renderView(); }
    }
  });
  function canvasKey(event: KeyboardEvent): boolean { return canvas.contains(event.target as Node) || event.target === canvas; }
  new ResizeObserver(() => {
    if (!canvas.clientWidth || !canvas.clientHeight) return;
    if (fitPending) { fit(); return; }
    const aspect = canvas.clientWidth / Math.max(1, canvas.clientHeight); view.height = view.width / aspect; renderView();
  }).observe(canvas);
  features = installFeatures({ get: () => state, core: () => core, busy: () => nesting, api, message, redraw: renderView,
    commit: next => commit(next, true), open: next => { if (nesting) return; state = structuredClone(next); selected = -1; selection = []; dirtyWithoutChecks = !core; render(true); touched = true; history = new History(state); fit(); } });
  editorTools = installEditorTools({get:()=>state,core:()=>editorCore,busy:()=>nesting||!!features?.busy(),selection:()=>selection,
    select: indices=>{selection=cleanSelection(indices,state.result.placements.length);selected=selection[0]??-1;renderSelection();},commit,redraw:renderView,message,save});
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === 0 && fitPending) requestAnimationFrame(() => fit()); });
  // Batch markers: its own screen (the shell moves every .screen into the content area).
  installBatch(app, { current: () => state, open: doc => window.dispatchEvent(new CustomEvent<DocumentState>('beta-open-document', { detail: doc })), show: index => features?.show(index), message,
    approved: item => window.dispatchEvent(new CustomEvent('beta-save-marker', { detail: item })) });
  $('#mw-batch').addEventListener('click', () => features?.show(BATCH_SCREEN));
  // Job database (shell): Save to job database… and the chip that names the saved marker, its version and status.
  $('#save-jobdb').addEventListener('click', () => { find<HTMLDetailsElement>('#save-menu')?.removeAttribute('open'); window.dispatchEvent(new CustomEvent('beta-command', { detail: 'marker.save-job' })); });
  const plot = installPlot({ state: () => state, commit: next => commit(next, true), outlines: () => state.result.placements.map((p, i) => outline(p, i)), exportPdf: (job, tileMm) => { if (exporting) return; exporting = true; void exportMarkerFile('pdf', job ?? titledJob(state.job), tileMm).then(() => { if (tileMm) message(`PDF saved as pages of ${tileMm} x ${tileMm} mm. Print at 100 % (actual size) and tape the pages edge to edge.`); }).catch(error => message(errorText(error), true)).finally(() => { exporting = false; }); }, message });
  $('#mw-plot').addEventListener('click', () => { if (!nesting) plot.open(); });
  // Other screens (Quick Marker, Style) hand a finished job and marker to the editor.
  window.addEventListener('beta-open-document', event => {
    if (nesting || features?.busy()) { message('Wait for the current operation to finish.', true); return; }
    // `stay`: load it in the background (the sample factory), the current screen stays.
    const { stay, ...doc } = (event as CustomEvent<DocumentState & { stay?: boolean }>).detail;
    state = structuredClone(doc); selected = -1; selection = []; dirtyWithoutChecks = !core;
    render(true); touched = true; history = new History(state);
    if (stay) { fitPending = true; return; }
    features?.show(0); fit(); message('Marker opened in the editor. Check it before cutting.');
  });
  $('#colour-mode').addEventListener('change', event => { features?.setColourByBundle((event.target as HTMLSelectElement).value === 'bundle'); renderView(); });

  // ----- Docks: piece bank (left) and the tabbed properties panel (right) -----
  // features.ts adds its own "Basics / Fabric rules / Piece rules" switch; the tabs below replace it.
  find<HTMLElement>('#setup-panel .settings-tabs')?.setAttribute('hidden', '');
  // The piece bin (unplaced copies, Fill gaps) sits under the bank; the marker library under Tools.
  const PANES: Record<string, string> = { props: '#mw-pane-props', fabric: '#fabric-v2', piece: '#piece-v2', tools: '#inspector', checks: '#mw-pane-checks' };
  for (const [key, pane] of Object.entries(PANES)) { const el = $(pane); el.setAttribute('role', 'tabpanel'); el.setAttribute('aria-labelledby', `mw-tab-${key}`); el.classList.add('mw-pane'); el.tabIndex = 0; }
  let currentTab = 'props';
  function showTab(key: string, focus = false, resetScroll = true): void {
    if (!PANES[key]) return;
    currentTab = key;
    for (const [k, pane] of Object.entries(PANES)) $(pane).hidden = k !== key;
    findAll<HTMLButtonElement>('[data-mw-tab]').forEach(b => { const on = b.dataset.mwTab === key; b.setAttribute('aria-selected', String(on)); b.tabIndex = on ? 0 : -1; if (on && focus) b.focus(); });
    // Setting scrollTop makes the browser lay out the whole page; at start-up the panel is at the top anyway.
    if (resetScroll) $('#setup-panel').scrollTop = 0;
  }
  $('.mw-tabs').addEventListener('click', event => { const b = (event.target as Element).closest<HTMLButtonElement>('[data-mw-tab]'); if (b) showTab(b.dataset.mwTab!); });
  $('.mw-tabs').addEventListener('keydown', event => {
    const e = event as KeyboardEvent, keys = Object.keys(PANES), i = keys.indexOf(currentTab);
    const next = e.key === 'ArrowRight' ? keys[(i + 1) % keys.length] : e.key === 'ArrowLeft' ? keys[(i + keys.length - 1) % keys.length] : e.key === 'Home' ? keys[0] : e.key === 'End' ? keys[keys.length - 1] : undefined;
    if (next) { e.preventDefault(); showTab(next, true); }
  });
  showTab('props', false, false);
  // Links in the status line open their tab.
  workspace.addEventListener('click', event => {
    const link = (event.target as Element).closest<HTMLElement>('[data-mw-open]'); if (!link) return;
    event.preventDefault(); setPanel('inspector', true); showTab(link.dataset.mwOpen!); $(PANES[link.dataset.mwOpen!]!).focus();
  });
  $('#ed-unplaced-chip').addEventListener('click', event => { event.preventDefault(); setPanel('setup', true); find<HTMLElement>('#ed-supply summary')?.focus(); });
  /** The bank and the properties panel can be hidden to give the canvas more room. Remembered on this computer. */
  const PANELS_KEY = 'beta-marker-docks';
  function setPanel(name: 'setup' | 'inspector', open: boolean, remember = true): void {
    workspace.classList.toggle(name === 'setup' ? 'mw-hide-bank' : 'mw-hide-props', !open);
    $(`#toggle-${name}`).setAttribute('aria-pressed', String(open));
    if (remember) try { const saved = JSON.parse(localStorage.getItem(PANELS_KEY) ?? '{}') as Record<string, boolean>; localStorage.setItem(PANELS_KEY, JSON.stringify({ ...saved, [name]: open })); } catch { /* session only */ }
    requestAnimationFrame(() => { if (canvas.clientWidth) { const aspect = canvas.clientWidth / Math.max(1, canvas.clientHeight); view.height = view.width / aspect; renderView(); } });
  }
  {
    let saved: Record<string, boolean> = {};
    try { saved = JSON.parse(localStorage.getItem(PANELS_KEY) ?? '{}') as Record<string, boolean>; } catch { /* defaults */ }
    // Wide screens show both docks; phones and small tablets start with the canvas alone (docks open below or over it).
    const wide = window.matchMedia('(min-width: 1100px)').matches, phone = window.matchMedia('(max-width: 700px)').matches;
    setPanel('setup', saved.setup ?? wide, false);
    // On a phone the properties sit below the canvas (the page scrolls), so they are open.
    setPanel('inspector', saved.inspector ?? (wide || phone), false);
    $('#toggle-setup').addEventListener('click', () => setPanel('setup', workspace.classList.contains('mw-hide-bank')));
    $('#toggle-inspector').addEventListener('click', () => setPanel('inspector', workspace.classList.contains('mw-hide-props')));
    // The editor tools ask for the Tools tab (measure mode, exact placement).
    window.addEventListener('beta-inspector', () => { setPanel('inspector', true); showTab('tools'); });
  }
  render(true); fit(); showCursor();
  const restored = restoreSaved();
  onUnit(() => { render(true); showCursor(); });
  // The marker engine (1.4 MB compressed) loads when a screen that uses it opens, not on Home: a phone visitor who only
  // looks at Home or takes the sample tour does not download it twice. Desktop and a direct #/marker link load it at once.
  let coreLoading: Promise<void> | undefined;
  function ensureCore(): Promise<void> {
    return coreLoading ??= loadMarkerCore().then(async loaded => { core = loaded; editorCore = await loadEditorCore(); prodTools = await loadProductionTools().catch(() => undefined); render(); history = new History(state); }).catch(error => { wasmProblem = `WASM could not load: ${errorText(error)} Build @beta/marker-wasm and reload to enable editing and checks.`; renderStats(); renderSelection(); });
  }
  // Batch markers (15) loads the marker engine itself when it opens.
  const LIGHT_SCREENS = new Set([9, 11, 12, 13, 14, BATCH_SCREEN]);
  if (isDesktop() || !LIGHT_SCREENS.has(SCREENS.find(s => `#/${s.hash}` === location.hash)?.index ?? 9)) void ensureCore();
  else whenIdle(() => void ensureCore());
  window.addEventListener('beta-screen', event => { if (!LIGHT_SCREENS.has((event as CustomEvent<number>).detail)) void ensureCore(); });
  /** Status line: how the marker was nested, in plain words ("Nested 120 s · Production · 8 cores"); empty when unknown. */
  function nestSummary(result: MarkerResult): string {
    if (!result.placements.length) return '';
    const s = result.search, seconds = result.runtime_s ?? s?.time_limit_s;
    const parts = [seconds ? `Nested ${Math.max(1, Math.round(seconds))} s` : 'Nested'];
    if (s?.preset) parts.push(s.preset[0]!.toUpperCase() + s.preset.slice(1));
    if (s?.cores) parts.push(`${s.cores} core${s.cores === 1 ? '' : 's'}`);
    return seconds || s ? parts.join(' · ') : '';
  }
  /** A marker length in the app unit, for messages: "3.059 m" or "3.345 yd". */
  function lengthWords(mm: number): string { const v = longLength(mm, appUnit()); return `${v.value} ${v.unit}`; }

  return {
    ready: restored,
    state: () => state,
    message,
    show: (index: number) => features!.show(index),
    busy: () => nesting || !!features?.busy(),
    setServerOnline: (online: boolean) => { serverOnline = online; },
    /** Open a document from outside (desktop app). Throws while a search or plan runs. */
    open(next: DocumentState): void {
      if (nesting || features?.busy()) throw new Error('Wait for the current operation.');
      state = structuredClone(next); selected = -1; dirtyWithoutChecks = !core; render(true); touched = true; history = new History(state); fit();
    },
    planning: () => features?.desktopSnapshot(),
    saved: () => features?.desktopSaved(),
    restorePlanning: (value: Parameters<NonNullable<typeof features>['desktopRestore']>[0]) => features?.desktopRestore(value),
  };
}
