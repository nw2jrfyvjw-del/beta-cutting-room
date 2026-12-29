import { localDay } from '../dates';
import { createMarkerNester, createProductionBatch, loadProductionTools, type BatchItem, type BatchRow, type BrowserBatch, type Job, type MarkerResult, type ProductionTools } from '@beta/marker-wasm';
import type { DocumentState } from '../state';
import { readDocument } from '../state';
import { icon } from '../icons';
import { mwIcon } from '../editor-icons';
import { find } from '../screens';
import { localStore } from '../browser-store';
import { longLength, shortLength } from '../units-pref';
import { bySize } from '../sizes';
import { label, type LabelKey } from '../floor-i18n';
import './batch.css';

/** Batch markers (round 0.9): a queue of marker orders nested one after the other in this browser, with all allowed
 * cores, then checked, approved and opened in the marker workspace. State changes go through the Rust batch rules
 * (prod9 `batchStep`); the queue is saved after every change (IndexedDB) and recovered after a reload. */
export const BATCH_SCREEN = 15;
const STORE_KEY = 'marker-batch';
const NAME_KEY = 'beta-batch-name-rule';
import { PRESETS, QUALITY, qualityText, type Quality } from '../quality';
type Preset = Quality;
/** "Production · 2 min" as in the Quality list; a custom time keeps its seconds. */
const qualityCell = (preset: string, seconds?: number): string => { const q = QUALITY.find(x => x.key === preset); return q && (seconds == null || seconds === q.seconds) ? qualityText(q) : `${preset[0]!.toUpperCase()}${preset.slice(1)} · ${seconds ?? '—'} s`; };

export interface BatchHost {
  /** The marker open in the workspace (its job is added to the queue). */
  current(): DocumentState;
  /** Open a finished marker in the workspace. */
  open(doc: DocumentState): void;
  show(screen: number): void;
  message(text: string, error?: boolean): void;
  /** An approved batch marker: keep it in the job database (the shell links it to an order). */
  approved?(item: { job: Job; result: MarkerResult; name: string }): void;
}

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const errorText = (e: unknown): string => e instanceof Error ? e.message : String(e);

export function installBatch(parent: HTMLElement, host: BatchHost): { root: HTMLElement } {
  // The shell draws the heading (breadcrumbs); the screen starts with its toolbar.
  parent.insertAdjacentHTML('beforeend', `<section id="screen-${BATCH_SCREEN}" class="screen bt" hidden aria-labelledby="screen-title">
    <p class="sr-only" data-screen-info>A queue of marker orders, nested one after the other, then checked and approved for the cut plan.</p>
    <div class="bt-head">
      <div class="bt-title"><span id="bt-summary" class="bt-summary" role="status"></span></div>
      <div class="bt-actions" role="toolbar" aria-label="Batch">
        <button type="button" id="bt-back" aria-label="Marker workspace" class="mw-cmd" data-tip="Back to the marker workspace">${icon('arrow-left')}<span data-floor-label="bt_back">Marker</span></button>
        <button type="button" id="bt-add-current" aria-label="Add current marker" data-tip="Add the marker open in the workspace">${icon('plus')}<span data-floor-label="bt_add_current">Add current marker</span></button>
        <button type="button" id="bt-add-files" aria-label="Add marker files" data-tip="Add saved BETA marker files">${icon('open')}<span data-floor-label="bt_add_files">Add marker files</span></button><input id="bt-files" type="file" accept=".json" multiple hidden>
        <label class="bt-field"><span data-floor-label="bt_quality">Quality</span><select id="bt-preset">${QUALITY.map(q => `<option value="${q.key}"${q.key === 'production' ? ' selected' : ''}>${qualityText(q)}</option>`).join('')}</select></label>
        <label class="bt-field bt-name"><span data-floor-label="bt_name_rule">Name rule</span><input id="bt-name-rule" value="{style}-{ratio}-{width}" spellcheck="false" autocomplete="off" title="Fields: {style} {ratio} {sizes} {width} {date}"></label>
        <span class="bt-push"></span>
        <button type="button" id="bt-run" aria-label="Run all batch markers" class="primary">${icon('play')}<span data-floor-label="bt_run">Run all</span></button>
        <button type="button" id="bt-stop" aria-label="Stop batch" disabled>${icon('stop')}<span data-floor-label="bt_stop">Stop</span></button>
      </div>
    </div>
    <p id="bt-engine" class="notice warn bt-engine" role="alert" hidden></p>
    <div class="bt-table-wrap"><table class="bt-table" aria-describedby="bt-foot">
      <thead><tr><th scope="col" class="num">#</th><th scope="col"><span data-floor-label="bt_col_marker">Marker</span></th><th scope="col"><span data-floor-label="bt_col_quality">Quality</span></th><th scope="col"><span data-floor-label="bt_col_status">Status</span></th><th scope="col" class="num"><span data-floor-label="bt_col_length">Marker length</span></th><th scope="col" class="num">Length per pass</th><th scope="col" class="num"><span data-floor-label="bt_col_efficiency">Efficiency</span></th><th scope="col" class="num"><span data-floor-label="bt_col_yield">Useful yield</span></th><th scope="col" class="num"><span data-floor-label="bt_col_pieces">Pieces</span></th><th scope="col" class="num"><span data-floor-label="bt_col_time">Time</span></th><th scope="col"><span class="sr-only">Actions</span></th></tr></thead>
      <tbody id="bt-rows"></tbody></table>
      <div id="bt-empty" class="bt-empty"><strong data-floor-label="bt_empty_title">No marker orders in the batch</strong><span data-floor-label="bt_empty_text">Add the marker open in the workspace, or saved marker files. Run all nests them one after the other.</span></div>
    </div>
    <p id="bt-foot" class="bt-foot" data-floor-label="bt_foot">Runs in this browser, one marker after the other, with all allowed processor cores. Every result is checked by the independent validator. The queue is saved after each change: after a reload, press Run all to continue. Approved markers go to the job database and are ready for the cut plan.</p>
  </section>`);
  const root = find<HTMLElement>(`#screen-${BATCH_SCREEN}`)!;
  const $ = <T extends HTMLElement = HTMLElement>(selector: string) => root.querySelector<T>(selector)!;
  let tools: ProductionTools | undefined, toolsError = '';
  let state: BrowserBatch = { paused: true, items: [] };
  let controller: ReturnType<typeof createProductionBatch> | undefined;
  let initializing = true;
  let loading: Promise<void> | undefined;
  let running = false, started = 0, timer = 0;
  /** Live best checked marker of the running item (prod9 onProgress). Shown only; never saved or approved. */
  let live: { id: string; length: number; efficiency: number; round: number } | undefined;
  try { const saved = localStorage.getItem(NAME_KEY); if (saved) $<HTMLInputElement>('#bt-name-rule').value = saved; } catch { /* default rule */ }

  async function ready(): Promise<ProductionTools> {
    if (tools) return tools;
    try { tools = await loadProductionTools(); }
    catch (error) { toolsError = errorText(error); throw new Error('Batch tools could not load. Reload the page or reconnect to finish loading this build.'); }
    // An older engine build has no batch rules.
    if (typeof (tools as unknown as { batchStep?: unknown }).batchStep !== 'function') throw new Error('This build has no batch tools. Reload the page or install the full build.');
    return tools;
  }
  function failedInitialization(error: unknown): void {
    toolsError = errorText(error);
    $('#bt-engine').hidden = false; $('#bt-engine').textContent = `Batch markers could not open: ${toolsError}`;
  }
  /** Saved queue first (recover marks a running item as queued again), then a controller over it. */
  function load(): Promise<void> { return loading ??= initialize(); }
  async function initialize(): Promise<void> {
    try {
      const t = await ready();
      const saved = await localStore().get<BrowserBatch>(STORE_KEY);
      state = saved ? t.batchStep(saved, { kind: 'recover' }) : state;
      controller = createProductionBatch(t, state, () => createMarkerNester(), save, (id, progress) => {
        if (!progress.result?.placements?.length) return;
        live = { id, length: progress.result.length, efficiency: progress.result.efficiency, round: progress.round };
        renderLive();
      });
      $('#bt-engine').hidden = true;
      if (sample) await seedSample();
    } catch (error) { failedInitialization(error); }
    initializing = false;
    render();
  }
  async function save(next: BrowserBatch): Promise<void> {
    state = next;
    if (live && next.items.find(i => i.id === live!.id)?.status !== 'running') live = undefined;
    await localStore().set(STORE_KEY, next).catch(() => host.message('This browser did not save the batch (storage full or blocked).', true));
    render();
  }
  async function command(run: () => Promise<void>): Promise<void> {
    try { if (initializing || toolsError) return; await run(); } catch (error) { host.message(errorText(error), true); render(); }
  }

  // ----- Adding marker orders -----
  function nameFor(job: Job): string {
    const rule = $<HTMLInputElement>('#bt-name-rule').value.trim() || '{style}';
    const sizes = Object.entries(job.order?.sizes ?? {}).filter(([, n]) => n > 0).sort(([a], [b]) => bySize(a, b));
    const fields = {
      style: job.name.replace(/\s*·\s*/g, ' ').trim() || 'marker',
      // C14-77: the C13-15 rule (a dash between sizes, "M2-L2-XL1"), as in Save marker and Rust names.rs.
      ratio: sizes.map(([s, n]) => `${s}${n}`).join('-') || 'pieces',
      sizes: sizes.map(([s]) => s).join('-') || 'all',
      width: shortLength(job.fabric.width).replace(/\s+/g, ''),
      date: localDay(Date.now()),
    };
    return tools!.markerName(rule, fields);
  }
  async function add(jobs: Job[]): Promise<void> {
    const t = await ready(); if (!controller) await load();
    const preset = $<HTMLSelectElement>('#bt-preset').value as Preset;
    try { localStorage.setItem(NAME_KEY, $<HTMLInputElement>('#bt-name-rule').value); } catch { /* this session only */ }
    for (const source of jobs) {
      const job = { ...structuredClone(source), name: nameFor(source) };
      await controller!.change({ kind: 'add', id: crypto.randomUUID(), job, options: { preset, time_limit_s: PRESETS[preset] } });
    }
    host.message(`${jobs.length} marker order${jobs.length === 1 ? '' : 's'} added to the batch.`);

  }
  $('#bt-add-current').addEventListener('click', () => void command(async () => {
    const job = host.current().job;
    if (!job.pieces.length) throw new Error('The marker workspace has no pieces. Open a job first.');
    await add([job]);
  }));
  $('#bt-add-files').addEventListener('click', () => $<HTMLInputElement>('#bt-files').click());
  $<HTMLInputElement>('#bt-files').addEventListener('change', event => void command(async () => {
    const input = event.target as HTMLInputElement, files = Array.from(input.files ?? []); input.value = '';
    const jobs: Job[] = [];
    for (const file of files) {
      if (file.size > 50 * 1024 * 1024) throw new Error(`${file.name}: choose a file smaller than 50 MB.`);
      const doc = readDocument(await file.text());
      if (!('pieces' in doc)) throw new Error(`${file.name} is a finished marker. Add a marker job file (pieces and order), or open it in the marker workspace.`);
      jobs.push(doc);
    }
    if (jobs.length) await add(jobs);
  }));

  // ----- Running -----
  $('#bt-run').addEventListener('click', () => void command(async () => {
    if (!controller) await load();
    if (!controller || running) return;
    if (!state.items.some(i => i.status === 'queued')) { host.message('Nothing is waiting. Add marker orders, or Retry a failed one.'); return; }
    running = true; started = performance.now(); render();
    timer = window.setInterval(renderClock, 500);
    try { await controller.run(); host.message(state.paused ? 'Batch stopped. Run all continues with the next marker.' : 'Batch finished. Check and approve the markers.'); }
    finally { running = false; window.clearInterval(timer); render(); }
  }));
  $('#bt-stop').addEventListener('click', () => void command(async () => { await controller?.stop(); host.message('Stopping: the running marker keeps its best checked result.'); }));
  $('#bt-back').addEventListener('click', () => host.show(0));
  $('#bt-rows').addEventListener('click', event => {
    const b = (event.target as Element).closest<HTMLButtonElement>('[data-bt]'); if (!b || !controller) return;
    const id = b.dataset.id!, item = state.items.find(i => i.id === id); if (!item) return;
    if (b.dataset.bt === 'open' && item.result) { host.open({ job: structuredClone(item.job), result: structuredClone(item.result) }); return; }
    if (b.dataset.bt === 'approve') void command(async () => {
      await controller!.change({ kind: 'approve', id });
      const done = state.items.find(i => i.id === id);
      if (done?.result) host.approved?.({ job: structuredClone(done.job), result: structuredClone(done.result), name: done.job.name });
    });
    if (b.dataset.bt === 'retry') void command(() => controller!.change({ kind: 'retry', id }));
    // Only a waiting marker order can be removed; Rust refuses running, finished and approved ones.
    if (b.dataset.bt === 'remove') void command(async () => { await controller!.change({ kind: 'remove', id }); host.message(`${item.job.name} removed from the batch.`); });
  });

  // ----- Table -----
  const word = (key: LabelKey): string => label(key);
  const STATUS: Record<BatchItem['status'], LabelKey> = { queued: 'bt_st_queued', running: 'bt_st_running', completed: 'bt_st_completed', failed: 'bt_st_failed', approved: 'bt_st_approved' };
  function renderClock(): void {
    const cell = root.querySelector<HTMLElement>('tr.bt-running .bt-time');
    if (cell) cell.textContent = `${((performance.now() - started) / 1000).toFixed(0)} s`;
  }
  /** Running row: best length and efficiency so far (checked layouts only), without redrawing the table. */
  function renderLive(): void {
    if (!live) return;
    const row = root.querySelector<HTMLElement>(`tr.bt-running[data-id="${CSS.escape(live.id)}"]`); if (!row) return;
    const len = longLength(live.length);
    row.querySelector<HTMLElement>('.bt-len')!.innerHTML = `<span class="bt-live">${esc(`${len.value} ${len.unit}`)}</span>`;
    row.querySelector<HTMLElement>('.bt-eff')!.innerHTML = `<span class="bt-live">${(live.efficiency * 100).toFixed(1)} %</span>`;
    row.querySelector<HTMLElement>('.bt-state')!.textContent = word('bt_best');
  }
  function render(): void {
    let rows: BatchRow[] = [];
    try { rows = tools ? tools.batchRows(state) : []; } catch (error) { host.message(errorText(error), true); }
    const items = new Map(state.items.map(i => [i.id, i]));
    $('#bt-rows').innerHTML = rows.map((r, n) => {
      const item = items.get(r.id), preset = item?.options.preset ?? 'custom', length = r.length_mm == null ? '—' : `${longLength(r.length_mm).value} ${longLength(r.length_mm).unit}`;
      const pct = (v: number | null) => v == null ? '—' : `${(v * 100).toFixed(1)} %`;
      const actions = [
        r.status === 'completed' || r.status === 'approved' ? `<button type="button" class="small" data-bt="open" data-id="${esc(r.id)}">${icon('marker')}${esc(word('bt_open'))}</button>` : '',
        r.status === 'completed' ? `<button type="button" class="small primary" data-bt="approve" data-id="${esc(r.id)}">${icon('check')}${esc(word('bt_approve'))}</button>` : '',
        r.status === 'failed' ? `<button type="button" class="small" data-bt="retry" data-id="${esc(r.id)}">${icon('undo')}${esc(word('bt_retry'))}</button>` : '',
        r.status === 'queued' ? `<button type="button" class="small ghost" data-bt="remove" data-id="${esc(r.id)}" aria-label="Remove ${esc(r.name)} from the batch">${icon('trash')}${esc(word('bt_remove'))}</button>` : '',
      ].join('');
      return `<tr class="bt-${r.status}${r.status === 'running' ? ' bt-running' : ''}" data-id="${esc(r.id)}"><td class="num">${n + 1}</td><th scope="row" title="${esc(r.name)}">${esc(r.name)}</th>
        <td>${esc(qualityCell(preset, item?.options.time_limit_s))}</td>
        <td><span class="bt-status">${r.status === 'running' ? '<span class="bt-dot" aria-hidden="true"></span>' : ''}<span class="bt-state">${esc(word(STATUS[r.status]))}</span></span>${r.error ? `<small class="bt-error">${esc(r.error)}</small>` : ''}</td>
        <td class="num bt-len">${length}</td><td class="num">${r.pass_length_mm == null ? '&mdash;' : `${longLength(r.pass_length_mm).value} ${longLength(r.pass_length_mm).unit}`}</td><td class="num bt-eff">${pct(r.efficiency)}</td><td class="num">${pct(r.useful_yield)}</td><td class="num">${r.pieces || '—'}</td>
        <td class="num bt-time">${!r.runtime_s ? '—' : `${r.runtime_s.toFixed(0)} s`}</td><td class="bt-act">${actions}</td></tr>`;
    }).join('');
    $('#bt-empty').hidden = initializing || !!toolsError || rows.length > 0;
    const count = (s: BatchItem['status']) => state.items.filter(i => i.status === s).length;
    $('#bt-summary').textContent = initializing ? 'Opening batch...' : toolsError ? 'Batch unavailable' : state.items.length ? `${state.items.length} markers · ${count('queued')} waiting · ${count('completed')} to check · ${count('approved')} approved${count('failed') ? ` · ${count('failed')} failed` : ''}` : '';
    $<HTMLButtonElement>('#bt-run').disabled = initializing || running || !!toolsError;
    $<HTMLButtonElement>('#bt-stop').disabled = !running;
    for (const id of ['#bt-add-current', '#bt-add-files']) $<HTMLButtonElement>(id).disabled = initializing || !!toolsError;
    root.setAttribute('aria-busy', String(initializing));
    for (const button of Array.from(root.querySelectorAll<HTMLButtonElement>('[data-bt]'))) button.disabled = initializing || !!toolsError;
    renderLive();
  }
  // Sample factory: its approved markers (done and approved) plus two marker orders waiting to run. Applied when the
  // batch loads, and only to an empty batch, so a user's own queue is never replaced.
  let sample: Array<{ job: Job; result: MarkerResult; name: string }> | undefined;
  async function seedSample(): Promise<void> {
    if (!sample || !controller || state.items.length) { sample = undefined; return; }
    const entries = sample; sample = undefined;
    const preset: Preset = 'production';
    // Rust starts an item only in a running batch: resume, record the finished sample markers, pause again.
    await controller.change({ kind: 'resume' });
    for (const e of entries) {
      const id = crypto.randomUUID(), job = { ...structuredClone(e.job), name: e.name };
      await controller.change({ kind: 'add', id, job, options: { preset, time_limit_s: PRESETS[preset] } });
      await controller.change({ kind: 'begin', id });
      await controller.change({ kind: 'finish', id, result: structuredClone(e.result) });
      await controller.change({ kind: 'approve', id });
    }
    // Two new size ratios of the first marker wait in the queue (Run all nests them).
    const first = entries[0];
    if (first) for (const sizes of [{ M: 2, L: 2, XL: 1 }, { S: 1, M: 1, L: 2, XL: 2 }]) {
      const known = Object.keys(first.job.order?.sizes ?? {});
      const ratio = Object.fromEntries(Object.entries(sizes).filter(([s]) => known.includes(s)));
      if (!Object.keys(ratio).length) continue;
      const job: Job = { ...structuredClone(first.job), order: { sizes: ratio } };
      job.name = nameFor(job);
      await controller.change({ kind: 'add', id: crypto.randomUUID(), job, options: { preset, time_limit_s: PRESETS[preset] } });
    }
    await controller.change({ kind: 'pause' });
  }
  window.addEventListener('beta-batch-sample', event => {
    sample = (event as CustomEvent<Array<{ job: Job; result: MarkerResult; name: string }>>).detail;
    if (controller && !initializing) { initializing = true; render(); void seedSample().catch(failedInitialization).finally(() => { initializing = false; render(); }); }
  });
    // Step 2: Receive oversized manual-cut lays and split mat lays from editor-workspace
  window.addEventListener('beta-batch-split', event => {
    const jobs = (event as CustomEvent<Job[]>).detail;
    if (!jobs?.length) return;
    loaded = true;
    void (async () => {
      await load();
      await add(jobs);
      $('#bt-run').click();
    })();
  });
  // The engine loads when the screen first opens (not at start-up).
  let loaded = false;
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === BATCH_SCREEN && !loaded) { loaded = true; void load(); } });
  render();
  return { root };
}
