import { localDay } from '../dates';
import { loadProductionTools, type Job, type MarkerTitle, type PlotPreview, type PlotterProfile, type ProductionTools, type Pt } from '@beta/marker-wasm';
import type { DocumentState } from '../state';
import { downloadFile } from '../transport';
import { icon } from '../icons';
import { mwIcon } from '../editor-icons';
import { appUnit, longLength, shortLength } from '../units-pref';
import { bySize } from '../sizes';
import { VERSION } from '../brand';
import { addUnits } from '../ux';
import { markerDisplayName, markerLink } from '../library/markers';
import './plot.css';

/** Plot and print (round 0.9): before plotting or printing, see the pages or the roll, choose a plotter profile,
 * fill the marker title block and calibrate the plotter with a test square. Pages, HPGL, calibration and the title
 * layout come from Rust (prod9 production tools); this file only shows them. */
export interface PlotHost {
  state(): DocumentState;
  /** Save a changed job (the title block lives in job.meta.beta_title) as one undo step. */
  commit(next: DocumentState): void;
  /** Placed piece outlines in marker mm (y up), for the preview drawing. */
  outlines(): Pt[][];
  /** The workspace's own full-size PDF export (Export menu), with this job (it carries the title block). C14-32: a
   * tile size makes pages of that size (office printer), as the preview shows. */
  exportPdf(job?: Job, tileMm?: number | null): void;
  message(text: string, error?: boolean): void;
}
const PROFILES_KEY = 'beta-plotter-profiles', CHOICE_KEY = 'beta-plotter-choice';
/** Title block values the job database knows for the open marker (order, fabric, style, plies). The shell sets it. */
let titleDefaults: () => Partial<MarkerTitle> | null = () => null;
export function setPlotTitleDefaults(fn: () => Partial<MarkerTitle> | null): void { titleDefaults = fn; }
/** Title fields typed in the Plot dialog for one marker (by job name). They go into every file made from it, also
 * for an approved, locked marker, without changing the marker (C12-05). */
let typed: { job: string; title: Partial<MarkerTitle> } | null = null;
/** The title block of a marker: typed fields, then the job's saved title, then the job database, then the job name.
 * Sizes, date, units and version are filled in. */
export function markerTitle(job: Job): MarkerTitle {
  const saved = { ...(titleDefaults() ?? {}), ...((job.meta?.beta_title ?? {}) as Partial<MarkerTitle>), ...(typed?.job === job.name ? typed.title : {}) } as Partial<MarkerTitle>;
  const ratio = Object.entries(job.order?.sizes ?? {}).filter(([, n]) => n > 0).sort(([a], [b]) => bySize(a, b)).map(([s, n]) => `${s}×${n}`).join(' ');
  return { style: saved.style ?? job.name, order: saved.order ?? '', fabric: saved.fabric ?? '', sizes: ratio || saved.sizes || '', plies: saved.plies ?? 1,
    date: localDay(Date.now()), units: appUnit() === 'inch' ? 'in' : 'cm', version: `BETA ${VERSION}` };
}
/** The job to export: with its title block when the marker has one (a job-database marker, a saved or a typed
 * title). Every file (PLT, PDF, DXF, SVG, ISO) prints the same title the Plot dialog shows. */
export function titledJob(job: Job): Job {
  const has = !!titleDefaults() || !!job.meta?.beta_title || typed?.job === job.name;
  return has ? { ...job, meta: { ...job.meta, beta_title: { ...markerTitle(job) } } } : job;
}
const BUILT_IN: PlotterProfile[] = [
  { name: 'Roll plotter, 160 cm paper', paper_width_mm: 1600, origin_mm: [0, 0], scale_xy: [1, 1], pens: [1, 2, 3], rotate: true, pdf_tile_mm: null },
  { name: 'Roll plotter, 183 cm paper', paper_width_mm: 1830, origin_mm: [0, 0], scale_xy: [1, 1], pens: [1, 2, 3], rotate: true, pdf_tile_mm: null },
  { name: 'Office printer, A4 tiles', paper_width_mm: 210, origin_mm: [0, 0], scale_xy: [1, 1], pens: [1, 2, 3], rotate: false, pdf_tile_mm: 210 },
  { name: 'Office printer, A3 tiles', paper_width_mm: 297, origin_mm: [0, 0], scale_xy: [1, 1], pens: [1, 2, 3], rotate: false, pdf_tile_mm: 297 },
  // C14-65: US Letter is 8.5 in (215.9 mm) wide.
  { name: 'Office printer, US Letter tiles', paper_width_mm: 215.9, origin_mm: [0, 0], scale_xy: [1, 1], pens: [1, 2, 3], rotate: false, pdf_tile_mm: 215.9 },
];
const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const errorText = (e: unknown): string => e instanceof Error ? e.message : String(e);

export function installPlot(host: PlotHost): { open(): void } {
  document.body.insertAdjacentHTML('beforeend', `<dialog id="pl-dialog" class="pl" aria-labelledby="pl-title">
    <div class="pl-head"><h2 id="pl-title">${mwIcon('plot')}<span data-floor-label="pl_title">Plot and print</span></h2><span id="pl-name" class="pl-name"></span><button type="button" class="icon-btn ghost" id="pl-close" aria-label="Close">${icon('close')}</button></div>
    <div class="pl-body">
      <form class="pl-side" id="pl-form">
        <fieldset class="pl-sec"><legend><span data-floor-label="pl_plotter">Plotter or printer</span></legend>
          <label><span data-floor-label="pl_profile">Profile</span><select id="pl-profile"></select></label>
          <div class="fields two">
            <label>Paper width (mm)<input id="pl-paper" type="number" min="11" step="any"></label>
            <label>PDF tile (mm)<input id="pl-tile" type="number" min="11" step="any" placeholder="roll"></label>
            <label>Start X (mm)<input id="pl-ox" type="number" min="0" step="any"></label>
            <label>Start Y (mm)<input id="pl-oy" type="number" min="0" step="any"></label>
          </div>
          <label class="check"><input id="pl-rotate" type="checkbox"><span data-floor-label="pl_rotate">Marker length along the paper feed</span></label>
          <p class="pl-scale" id="pl-scale"></p>
          <div class="pl-row"><button type="button" id="pl-save-profile">${icon('save')}<span data-floor-label="pl_save_profile">Save as new profile</span></button><button type="button" id="pl-delete-profile" class="danger"><span data-floor-label="pl_delete">Delete</span></button></div>
        </fieldset>
        <fieldset class="pl-sec"><legend><span data-floor-label="pl_title_block">Title block</span></legend>
          <div class="fields two">
            <label><span data-floor-label="pl_style">Style</span><input id="pl-t-style" maxlength="80"></label><label><span data-floor-label="pl_order">Order</span><input id="pl-t-order" maxlength="80"></label>
            <label><span data-floor-label="pl_fabric">Fabric</span><input id="pl-t-fabric" maxlength="80"></label><label><span data-floor-label="pl_plies">Plies</span><input id="pl-t-plies" type="number" min="1" step="1"></label>
          </div>
          <p class="hint" id="pl-t-auto"></p>
          <label class="check"><input id="pl-marks" type="checkbox" checked><span data-floor-label="pl_marks">Notches, drill holes and lines</span></label>
          <label class="check"><input id="pl-labels" type="checkbox" checked><span data-floor-label="pl_labels">Piece labels</span></label>
        </fieldset>
        <fieldset class="pl-sec"><legend><span data-floor-label="pl_calibrate">Calibrate the plotter</span></legend>
          <ol class="pl-steps"><li data-floor-label="pl_step1">Plot the test square.</li><li data-floor-label="pl_step2">Measure it with a steel rule.</li><li data-floor-label="pl_step3">Type the sizes and apply.</li></ol>
          <div class="pl-row"><label><span data-floor-label="pl_square">Test square (mm)</span><input id="pl-c-size" type="number" value="100" min="10" max="2000" step="any"></label><button type="button" id="pl-c-square">${icon('download')}<span data-floor-label="pl_square_plt">Test square (PLT)</span></button></div>
          <div class="fields two"><label><span data-floor-label="pl_across">Measured across (mm)</span><input id="pl-c-x" type="number" min="1" step="any"></label><label><span data-floor-label="pl_along">Measured along (mm)</span><input id="pl-c-y" type="number" min="1" step="any"></label></div>
          <button type="button" id="pl-c-apply"><span data-floor-label="pl_apply">Apply to this profile</span></button>
        </fieldset>
      </form>
      <div class="pl-main">
        <div class="pl-stats" id="pl-stats" role="status" aria-live="polite"></div>
        <div class="pl-preview"><svg id="pl-svg" role="img" aria-labelledby="pl-svg-title"><title id="pl-svg-title">Preview of the pages or the plotter roll</title></svg></div>
        <p class="pl-msg" id="pl-msg" role="alert"></p>
      </div>
    </div>
    <div class="pl-foot"><button type="button" id="pl-cancel"><span data-floor-label="pl_close">Close</span></button><span class="pl-push"></span><button type="button" id="pl-pdf">${icon('print')}<span data-floor-label="pl_pdf">PDF, full size</span></button><button type="button" class="primary" id="pl-plt">${icon('download')}<span data-floor-label="pl_plt">Plot file (PLT)</span></button></div>
  </dialog>`);
  const dialog = document.getElementById('pl-dialog') as HTMLDialogElement;
  // Length fields labelled (mm) show and accept the app unit (cm or inch), like every other screen.
  addUnits(dialog);
  dialog.querySelector('form')!.addEventListener('submit', event => event.preventDefault());
  const $ = <T extends HTMLElement = HTMLElement>(id: string) => dialog.querySelector<T>(`#${id}`)!;
  const num = (id: string) => Number($<HTMLInputElement>(id).value);
  let tools: ProductionTools | undefined, preview: PlotPreview | undefined;
  let custom: PlotterProfile[] = [];
  try { custom = JSON.parse(localStorage.getItem(PROFILES_KEY) ?? '[]') as PlotterProfile[]; if (!Array.isArray(custom)) custom = []; } catch { custom = []; }
  const all = () => [...BUILT_IN, ...custom];
  let profile: PlotterProfile = structuredClone(all().find(p => p.name === localStorage.getItem(CHOICE_KEY)) ?? BUILT_IN[0]!);

  function fillProfiles(): void {
    $<HTMLSelectElement>('pl-profile').innerHTML = all().map(p => `<option ${p.name === profile.name ? 'selected' : ''}>${esc(p.name)}</option>`).join('');
    $<HTMLInputElement>('pl-paper').value = String(profile.paper_width_mm);
    $<HTMLInputElement>('pl-tile').value = profile.pdf_tile_mm == null ? '' : String(profile.pdf_tile_mm);
    $<HTMLInputElement>('pl-ox').value = String(profile.origin_mm[0]); $<HTMLInputElement>('pl-oy').value = String(profile.origin_mm[1]);
    $<HTMLInputElement>('pl-rotate').checked = profile.rotate;
    $('pl-scale').textContent = `Calibration: across × ${profile.scale_xy[0].toFixed(4)}, along × ${profile.scale_xy[1].toFixed(4)}${profile.scale_xy[0] === 1 && profile.scale_xy[1] === 1 ? ' (not calibrated)' : ''}`;
    $<HTMLButtonElement>('pl-delete-profile').disabled = !custom.some(p => p.name === profile.name);
  }
  function readProfile(): PlotterProfile {
    const tile = $<HTMLInputElement>('pl-tile').value.trim();
    return { ...profile, paper_width_mm: num('pl-paper'), pdf_tile_mm: tile ? Number(tile) : null, origin_mm: [num('pl-ox'), num('pl-oy')], rotate: $<HTMLInputElement>('pl-rotate').checked };
  }
  function persist(): void { try { localStorage.setItem(PROFILES_KEY, JSON.stringify(custom)); localStorage.setItem(CHOICE_KEY, profile.name); } catch { /* this session only */ } }

  const title = (): MarkerTitle => markerTitle(host.state().job);
  /** The open marker with the title block from the dialog: the plot, PDF and preview all use it. */
  const plotJob = (): Job => ({ ...host.state().job, meta: { ...host.state().job.meta, beta_title: { ...title() } } });
  function fillTitle(): void {
    const t = title();
    $<HTMLInputElement>('pl-t-style').value = t.style; $<HTMLInputElement>('pl-t-order').value = t.order;
    $<HTMLInputElement>('pl-t-fabric').value = t.fabric; $<HTMLInputElement>('pl-t-plies').value = String(t.plies);
    $('pl-t-auto').textContent = `Also on the title: sizes ${t.sizes || '—'}, date ${t.date}, units ${t.units}, ${t.version}, marker length and efficiency.`;
  }
  /** Typed title fields count for this marker's files at once, also on an approved (locked) marker. An unlocked
   * marker keeps them in its job too, so they come back after a reload. */
  function saveTitle(): void {
    const job = host.state().job;
    const t = { style: $<HTMLInputElement>('pl-t-style').value.trim(), order: $<HTMLInputElement>('pl-t-order').value.trim(), fabric: $<HTMLInputElement>('pl-t-fabric').value.trim(), plies: Math.max(1, Math.round(num('pl-t-plies')) || 1) };
    typed = { job: job.name, title: t };
    if (!titleDefaults()) { const doc = structuredClone(host.state()); doc.job.meta = { ...doc.job.meta, beta_title: { ...title() } }; host.commit(doc); }
    draw();
  }
  const options = () => ({ marks: $<HTMLInputElement>('pl-marks').checked, labels: $<HTMLInputElement>('pl-labels').checked, pdf_tile_mm: readProfile().pdf_tile_mm ?? undefined });

  /** Pages (PDF tiles) or the roll, over the marker drawing; every number from Rust. */
  function draw(): void {
    const { result } = host.state(), job = plotJob(); const msg = $('pl-msg'); msg.textContent = '';
    if (!tools) return;
    if (!result.placements.length) { $('pl-stats').textContent = 'Nest the marker first: there is nothing to plot.'; $('pl-svg').innerHTML = ''; return; }
    try { preview = tools.plotPreview(job, result, options()); } catch (error) { preview = undefined; msg.textContent = errorText(error); }
    const p = readProfile(), width = job.fabric.width, length = result.length;
    const sceneLength = preview ? Math.max(length, ...preview.pages.map(t => t.x_mm + t.paper_width_mm - 10)) : length;
    const sceneHeight = preview ? Math.max(width, ...preview.pages.map(t => t.y_mm + t.paper_length_mm - 10)) : width;
    let fits = '';
    if (p.pdf_tile_mm == null) {
      try { tools.plotterHpgl(job, result, options(), p); fits = `Fits the ${shortLength(p.paper_width_mm)} paper.`; } catch (error) { fits = errorText(error); msg.textContent = fits; }
    }
    const pages = preview?.pages.length ?? 0, paper = preview?.total_paper_length_mm ?? 0, L = longLength(paper);
    $('pl-stats').innerHTML = p.pdf_tile_mm == null
      ? `<span><b>Roll plotter</b> · ${esc(p.name)}</span><span>Plot length <b>${longLength(sceneLength).value} ${longLength(sceneLength).unit}</b></span><span>${esc(fits)}</span>`
      : `<span><b>${pages}</b> page${pages === 1 ? '' : 's'} of ${shortLength(p.pdf_tile_mm)}</span><span>Paper ${L.value} ${L.unit}</span><span>Tape the pages edge to edge; each page has a 5 mm overlap margin.</span>`;
    const pad = Math.max(sceneLength, sceneHeight) * 0.02, outlines = host.outlines();
    const tiles = p.pdf_tile_mm != null && preview ? preview.pages.map((t, i) => `<g class="pl-tile"><rect x="${t.x_mm}" y="${t.y_mm}" width="${t.paper_width_mm - 10}" height="${t.paper_length_mm - 10}"/><text x="${t.x_mm + 8}" y="${t.y_mm + Math.min(60, (t.paper_length_mm - 10) * 0.3)}" font-size="${Math.min(60, (t.paper_length_mm - 10) * 0.22)}">${i + 1}</text></g>`).join('') : '';
    const roll = p.pdf_tile_mm == null ? `<rect class="pl-roll" x="${-pad / 2}" y="${-pad / 2}" width="${sceneLength + pad}" height="${Math.max(sceneHeight, p.rotate ? p.paper_width_mm : sceneHeight) + pad}"/>` : '';
    const titleBlock = sceneLength > length + 1 ? `<g class="pl-title-block"><rect x="${length}" y="0" width="${sceneLength - length}" height="${Math.min(width, sceneHeight)}"/><text x="${length + (sceneLength - length) / 2}" y="${Math.min(width, sceneHeight) / 2}" text-anchor="middle" font-size="${Math.max(12, (sceneLength - length) / 9)}">Title</text></g>` : '';
    $('pl-svg').setAttribute('viewBox', `${-pad} ${-pad} ${sceneLength + pad * 2} ${sceneHeight + pad * 2}`);
    $('pl-svg').innerHTML = `<title id="pl-svg-title">Preview: ${pages || 1} page${pages === 1 ? '' : 's'}</title>${roll}<rect class="pl-fabric" x="0" y="0" width="${length}" height="${width}"/>${outlines.map(o => `<polygon class="pl-piece" points="${o.map(([x, y]) => `${x},${width - y}`).join(' ')}"/>`).join('')}${titleBlock}${tiles}`;
  }

  // ----- Events -----
  $('pl-profile').addEventListener('change', () => { profile = structuredClone(all().find(p => p.name === $<HTMLSelectElement>('pl-profile').value) ?? BUILT_IN[0]!); persist(); fillProfiles(); draw(); });
  for (const id of ['pl-paper', 'pl-tile', 'pl-ox', 'pl-oy', 'pl-rotate', 'pl-marks', 'pl-labels']) $(id).addEventListener('change', () => { profile = readProfile(); fillProfiles(); draw(); });
  for (const id of ['pl-t-style', 'pl-t-order', 'pl-t-fabric', 'pl-t-plies']) $(id).addEventListener('change', saveTitle);
  $('pl-save-profile').addEventListener('click', () => {
    const name = window.prompt('Name of the plotter profile', `${profile.name} (copy)`)?.trim(); if (!name) return;
    if (BUILT_IN.some(p => p.name === name)) { host.message('Choose another name: this one is built in.', true); return; }
    profile = { ...readProfile(), name }; custom = [...custom.filter(p => p.name !== name), profile]; persist(); fillProfiles(); host.message(`Plotter profile "${name}" saved in this browser.`);
  });
  $('pl-delete-profile').addEventListener('click', () => { custom = custom.filter(p => p.name !== profile.name); profile = structuredClone(BUILT_IN[0]!); persist(); fillProfiles(); draw(); });
  $('pl-c-square').addEventListener('click', () => {
    try { const mm = num('pl-c-size'); void downloadFile(new Blob([tools!.calibrationSquare(mm)], { type: 'application/vnd.hp-hpgl' }), `calibration-square-${mm}mm.plt`); }
    catch (error) { $('pl-msg').textContent = errorText(error); }
  });
  $('pl-c-apply').addEventListener('click', () => {
    try {
      const next = tools!.calibrate(readProfile(), num('pl-c-size'), [num('pl-c-x'), num('pl-c-y')]);
      // A built-in profile is copied, so the factory default stays as shipped.
      const name = BUILT_IN.some(p => p.name === next.name) ? `${next.name} (calibrated)` : next.name;
      profile = { ...next, name }; custom = [...custom.filter(p => p.name !== name), profile]; persist(); fillProfiles(); draw();
      host.message(`Calibration saved in profile "${name}".`);
    } catch (error) { $('pl-msg').textContent = errorText(error); }
  });
  $('pl-plt').addEventListener('click', () => {
    try {
      const { result } = host.state(), job = plotJob(), p = readProfile();
      if (p.pdf_tile_mm != null) { host.exportPdf(job, p.pdf_tile_mm); return; }
      // fix13a (C13-25): the PLT takes the marker's name, like its PDF (not the style name).
      const base = (markerLink(host.state().job)?.name || job.name || 'marker').replace(/[^\w.-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 80) || 'marker';
      void downloadFile(new Blob([tools!.plotterHpgl(job, result, options(), p)], { type: 'application/vnd.hp-hpgl' }), `${base}.plt`);
    } catch (error) { $('pl-msg').textContent = errorText(error); }
  });
  $('pl-pdf').addEventListener('click', () => { const job = plotJob(), tile = readProfile().pdf_tile_mm; dialog.close(); host.exportPdf(job, tile); });
  $('pl-close').addEventListener('click', () => dialog.close()); $('pl-cancel').addEventListener('click', () => dialog.close());
  return {
    open(): void {
      $('pl-name').textContent = markerDisplayName(host.state().job);
      let chosen: string | null = null;
      try { chosen = localStorage.getItem(CHOICE_KEY); } catch { /* none */ }
      if (!chosen) { const width = host.state().job.fabric.width, fits = all().find(p => p.rotate && p.paper_width_mm >= width); if (fits) profile = structuredClone(fits); }
      fillProfiles(); fillTitle(); dialog.showModal();
      if (tools) { draw(); return; }
      $('pl-stats').textContent = 'Loading the plot engine…';
      void loadProductionTools().then(t => { tools = t; draw(); }).catch(error => { $('pl-stats').textContent = ''; $('pl-msg').textContent = `Plot preview needs the 0.9 marker engine: ${errorText(error)}`; });
    },
  };
}
