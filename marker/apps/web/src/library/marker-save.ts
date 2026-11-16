import { localDay } from '../dates';
/** "Save marker to the job database" dialog: order, fabric group, name (naming rule), version and status.
 * Used by the marker workspace (Marker › Save to job database…, Ctrl+Shift+S) and by Batch markers when a marker is
 * approved there. The records and rules are in library/markers.ts and the Rust job database. */
import { loadProductionTools, type ProductionTools } from '@beta/marker-wasm';
import { icon } from '../icons';
import { find } from '../screens';
import { shortLength, longLength } from '../units-pref';
import { bySize } from '../sizes';
import { fabricShort, jobDb } from './jobdb';
import { currentOrderId, setCurrentOrder } from './context';
import { fittingGroups, layTypeOf, markerError, markerLink, ratioOf, saveMarker, type MarkerPayload, type MarkerStatus } from './markers';
const fabricCode = (name: string): string => fabricShort(name).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');

export interface MarkerSaveHost {
  message(text: string, error?: boolean): void;
  /** True when the marker open in the workspace passed its checks (approval needs it). */
  checksPassed(): boolean;
  /** Open the New order dialog (the first order of a new user, C12-01), with this style chosen (C16-05). */
  newOrder?(styleId?: string): void;
}
export interface MarkerSaveOptions { status?: MarkerStatus; source?: 'workspace' | 'batch';
  /** The caller already ran the Rust checks on this marker (the Style flow): approval is allowed. */
  checked?: boolean;
  /** fix16a (C16-05): the job-database style of the marker (Style and pattern): its orders come first. */
  styleId?: string }

const RULE_KEY = 'beta-marker-name-rule';
const DEFAULT_RULE = '{fabric}-{ratio}-{width}';
const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const LAY_WORDS: Record<string, string> = { open: 'open', folded: 'folded', tube: 'tube' };

export function installMarkerSave(host: MarkerSaveHost): { open(payload: MarkerPayload, options?: MarkerSaveOptions): void } {
  document.body.insertAdjacentHTML('beforeend', `<dialog id="ms-dialog" class="ms-dialog" aria-labelledby="ms-title" aria-describedby="ms-what"><form method="dialog" class="dialog-body" id="ms-form">
    <h2 id="ms-title">Save marker to the job database</h2>
    <p id="ms-what" class="ms-what"></p>
    <div class="fields two">
      <label>Order<select id="ms-order" required></select></label>
      <label>Fabric group<select id="ms-fabric" aria-describedby="ms-fit"></select></label>
    </div>
    <p id="ms-fit" class="hint" role="status"></p>
    <p class="ms-new-order"><button type="button" class="small" id="ms-new-order" hidden>${icon('plus')}<span></span></button></p>
    <label>Marker name<input id="ms-name" required maxlength="120" spellcheck="false" autocomplete="off"></label>
    <details class="ms-rule"><summary>Naming rule</summary>
      <label>Rule<input id="ms-rule" spellcheck="false" autocomplete="off" aria-describedby="ms-rule-help"></label>
      <p id="ms-rule-help" class="hint">Fields: {po} {style} {fabric} {ratio} {sizes} {width} {lay} {date}. The same rule names every marker you save.</p></details>
    <fieldset class="ms-status"><legend>Status</legend>
      <label class="check"><input type="radio" name="ms-status" value="draft" checked> Draft: can still change</label>
      <label class="check"><input type="radio" name="ms-status" value="approved" id="ms-approved"> Approved for cutting: locked, the cut plan can use it</label>
      <p id="ms-approve-note" class="hint" hidden></p></fieldset>
    <p id="ms-version" class="hint" role="status"></p>
    <p id="ms-error" class="error-text" role="alert"></p>
    <div class="dialog-actions"><button type="submit" value="cancel" formnovalidate>Cancel</button><button type="submit" value="save" class="primary" id="ms-save">${icon('save')}Save marker</button></div>
  </form></dialog>`);
  const dialog = find<HTMLDialogElement>('#ms-dialog')!;
  const $ = <T extends HTMLElement = HTMLElement>(s: string) => dialog.querySelector<T>(s)!;
  let payload: MarkerPayload | null = null, tools: ProductionTools | undefined, source: MarkerSaveOptions['source'] = 'workspace';
  let opened: MarkerSaveOptions = {};
  let savingMarker = false;
  dialog.addEventListener('cancel', event => { if (savingMarker) event.preventDefault(); });
  try { $<HTMLInputElement>('#ms-rule').value = localStorage.getItem(RULE_KEY) || DEFAULT_RULE; } catch { $<HTMLInputElement>('#ms-rule').value = DEFAULT_RULE; }

  const order = () => jobDb.order($<HTMLSelectElement>('#ms-order').value);
  function fillFabric(): void {
    const o = order(), job = payload!.job, fits = o ? new Set(fittingGroups(o, job).map(g => g.id)) : new Set<string>();
    const select = $<HTMLSelectElement>('#ms-fabric'), keep = select.value;
    select.innerHTML = '<option value="">Choose the marker material</option>' + (o?.fabricGroups ?? []).map(g => `<option value="${esc(g.id)}"${fits.has(g.id) ? '' : ' disabled'}>${esc(g.name)} · ${esc(shortLength(g.widthMm))} ${esc(LAY_WORDS[g.layType] ?? g.layType)}${fits.has(g.id) ? '' : g.layType !== layTypeOf(job) ? ' · other lay' : ' · too narrow'}</option>`).join('');
    const first = Array.from(select.options).find(x => x.value && !x.disabled);
    const materials = [...new Set(job.pieces.map(piece => piece.material).filter(Boolean))];
    const matching = materials.length === 1 ? Array.from(select.options).find(x => x.value === materials[0] && !x.disabled)?.value : undefined;
    select.value = Array.from(select.options).some(x => x.value === keep && keep && !x.disabled) ? keep : matching ?? '';
    // fix16a (C16-05): say in words why no fabric group fits, and offer a new order of the marker's own style.
    const own = opened.styleId ? jobDb.style(opened.styleId) : undefined, orderStyle = jobDb.style(o?.styleId ?? '');
    const fit = $('#ms-fit');
    if (o && !first) {
      const groups = o.fabricGroups.map(g => `${g.name} ${shortLength(g.widthMm)} ${LAY_WORDS[g.layType] ?? g.layType}`).join('; ');
      fit.textContent = `${o.po} is for ${orderStyle?.name ?? 'another style'}: its fabric is ${groups || 'not set'}; this marker is ${shortLength(job.fabric.width)} ${LAY_WORDS[layTypeOf(job)]}. `
        + (own && own.id !== o.styleId ? `Choose an order of ${own.name}, or make a new order for it.` : 'Add a fabric group of this width and lay on the order screen, or choose another order.');
      fit.className = 'error-text';
    } else { fit.textContent = own && o && own.id !== o.styleId ? `${o.po} is an order of ${orderStyle?.name ?? 'another style'}, not of ${own.name}.` : ''; fit.className = 'hint'; }
    const button = $<HTMLButtonElement>('#ms-new-order');
    button.hidden = !own || !host.newOrder || (!!o && own.id === o.styleId && !!first);
    button.querySelector('span')!.textContent = own ? `New order for ${own.name}` : '';
  }
  async function fillName(): Promise<void> {
    const o = order(), job = payload!.job, ratio = Object.entries(ratioOf(job)).sort(([a], [b]) => bySize(a, b));
    const group = o?.fabricGroups.find(g => g.id === $<HTMLSelectElement>('#ms-fabric').value);
    const fields: Record<string, string> = {
      // C11-68: the fabric field is a short code ("pique", "single-jersey"), not the whole description with
      // spaces and commas, because the name becomes a file and plot name.
      po: o?.po ?? '', style: jobDb.style(o?.styleId ?? '')?.name ?? job.name, fabric: fabricCode(group?.name ?? ''),
      // fix13a (C13-15): a dash between sizes, so "XXL1-3XL1" never reads as "XXL 13".
      ratio: ratio.map(([s, n]) => `${s}${n}`).join('-'), sizes: ratio.map(([s]) => s).join('-'),
      width: shortLength(job.fabric.width).replace(/\s+/g, ''), lay: layTypeOf(job), date: localDay(Date.now()),
    };
    const rule = $<HTMLInputElement>('#ms-rule').value.trim() || DEFAULT_RULE;
    try { tools ??= await loadProductionTools(); $<HTMLInputElement>('#ms-name').value = tools.markerName(rule, fields); $('#ms-error').textContent = ''; }
    catch (error) { $('#ms-error').textContent = error instanceof Error ? `Naming rule: ${error.message}` : String(error); }
    showVersion();
  }
  function showVersion(): void {
    const o = order(), name = $<HTMLInputElement>('#ms-name').value.trim(), fabric = $<HTMLSelectElement>('#ms-fabric').value;
    const same = jobDb.markers().filter(m => m.orderId === o?.id && m.fabricGroup === fabric && m.name === name);
    const draft = same.find(m => m.status === 'draft');
    $('#ms-version').textContent = !name ? '' : draft ? `Updates draft version ${draft.version} of ${name}.` : same.length ? `Saves version ${Math.max(...same.map(m => m.version)) + 1} of ${name}; version ${Math.max(...same.map(m => m.version))} stays as it is.` : `Saves version 1 of ${name}.`;
  }
  $('#ms-order').addEventListener('change', () => { fillFabric(); void fillName(); });
  $('#ms-new-order').addEventListener('click', () => {
    if (!payload) return;
    waitFor(payload, opened); dialog.close('cancel'); host.newOrder?.(opened.styleId);
  });
  $('#ms-fabric').addEventListener('change', () => void fillName());
  $('#ms-rule').addEventListener('change', () => { try { localStorage.setItem(RULE_KEY, $<HTMLInputElement>('#ms-rule').value); } catch { /* session only */ } void fillName(); });
  $('#ms-name').addEventListener('input', showVersion);

  async function persistMarker(): Promise<void> {
    if (!payload) return;
    const o = order(), status = (dialog.querySelector<HTMLInputElement>('input[name="ms-status"]:checked')?.value ?? 'draft') as MarkerStatus;
    const name = $<HTMLInputElement>('#ms-name').value.trim(), fabricGroupId = $<HTMLSelectElement>('#ms-fabric').value;
    if (!o || !fabricGroupId || !name) return;
    const saving = payload;
    await saveMarker({ orderId: o.id, fabricGroupId, name, status, payload: saving, preset: saving.result.search?.preset })
      .then(m => {
        dialog.close('saved');
        setCurrentOrder(o.id);
        host.message(`${m.name} version ${m.version} saved to order ${o.po} as ${m.status === 'approved' ? 'approved for cutting' : 'a draft'}.${m.status === 'approved' ? ' The cut plan for this order can use it now.' : ''}`);
      })
      .catch(error => { $('#ms-error').textContent = `The marker was not saved: ${markerError(error)}`; });
  }
  // Validate before closing, so the dialog stays open with the reason.
  $('#ms-form').addEventListener('submit', event => {
    const submitter = (event as SubmitEvent).submitter as HTMLButtonElement | null;
    if (savingMarker) { event.preventDefault(); return; }
    if (submitter?.value !== 'save') return;
    const error = !order() ? 'Choose an order. Add one in the Library, or open the sample factory.' : !$<HTMLSelectElement>('#ms-fabric').value ? 'No fabric group of this order fits the marker (lay or width). Choose another order, or add a fabric group on the order screen.' : !$<HTMLInputElement>('#ms-name').value.trim() ? 'Enter a marker name.' : '';
    event.preventDefault();
    if (error) { $('#ms-error').textContent = error; return; }
    const button = $<HTMLButtonElement>('#ms-save');
    if (button.disabled) return;
    const controls = Array.from(dialog.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLButtonElement>('input,select,button')).map(control => [control, control.disabled] as const);
    savingMarker = true;
    for (const [control] of controls) control.disabled = true;
    button.textContent = 'Saving marker?';
    void persistMarker().finally(() => {
      savingMarker = false;
      for (const [control, disabled] of controls) control.disabled = disabled;
      button.textContent = 'Save marker';
    });
  });

  let waiting: { payload: MarkerPayload; options: MarkerSaveOptions } | null = null;
  const waitFor = (p: MarkerPayload, options: MarkerSaveOptions) => { waiting = { payload: structuredClone(p), options }; };
  window.addEventListener('beta-order-created', () => {
    const w = waiting; waiting = null;
    if (w) window.setTimeout(() => api.open(w.payload, w.options), 300);
  });
  const api = {
    open(next: MarkerPayload, options: MarkerSaveOptions = {}) {
      if (savingMarker) { host.message('Wait for the marker save to finish before opening another save dialog.'); return; }
      waiting = null; opened = options;
      if (!jobDb.source().ready) { host.message('The job database is still starting. Try again in a moment.', true); return; }
      if (!next.result.placements.length) { host.message('Nest the marker first, then save it.', true); return; }
      payload = structuredClone(next); source = options.source ?? 'workspace';
      const orders = jobDb.orders();
      if (!orders.length) {
        // The first order: make it, then this dialog comes back for the same marker.
        if (host.newOrder) { waiting = { payload: structuredClone(next), options }; host.newOrder(options.styleId); host.message('There is no order yet. Make the first order in this dialog; then the marker can be saved to it.'); }
        else host.message('There are no orders in the job database. Make an order first (File › New order), or open the sample factory.', true);
        return;
      }
      const link = markerLink(payload.job);
      // fix16a (C16-05): a marker of a style goes to that style's newest order that takes it, before the current order.
      const own = options.styleId ? orders.filter(o => o.styleId === options.styleId && fittingGroups(o, next.job).length).sort((a, b) => b.updated.localeCompare(a.updated))[0] : undefined;
      const preferred = link?.orderId ?? own?.id ?? (options.styleId && jobDb.order(currentOrderId() ?? '')?.styleId !== options.styleId ? orders.find(o => o.styleId === options.styleId)?.id : undefined) ?? currentOrderId();
      $<HTMLSelectElement>('#ms-order').innerHTML = orders.map(o => `<option value="${esc(o.id)}"${o.id === preferred ? ' selected' : ''}>${esc(o.po)} · ${esc(jobDb.style(o.styleId)?.name ?? '')}</option>`).join('');
      $<HTMLSelectElement>('#ms-fabric').value = '';
      fillFabric();
      const job = payload.job, len = longLength(payload.result.length);
      $('#ms-what').textContent = `${job.name} · ${len.value} ${len.unit} · ${(payload.result.efficiency * 100).toFixed(1)} % · ${shortLength(job.fabric.width)} wide, ${LAY_WORDS[layTypeOf(job)]} lay · sizes ${Object.entries(ratioOf(job)).sort(([a], [b]) => bySize(a, b)).map(([s, n]) => `${s}:${n}`).join(' ') || 'none'}`;
      // Approval needs a checked marker: batch results are checked by the Rust validator; the workspace shows its checks.
      const canApprove = source === 'batch' || options.checked === true || host.checksPassed();
      $<HTMLInputElement>('#ms-approved').disabled = !canApprove;
      $('#ms-approve-note').hidden = canApprove;
      $('#ms-approve-note').textContent = canApprove ? '' : 'To approve, the marker must pass its checks first (see Checks in the marker workspace).';
      (dialog.querySelector<HTMLInputElement>(`input[name="ms-status"][value="${canApprove && options.status === 'approved' ? 'approved' : 'draft'}"]`)!).checked = true;
      $('#ms-error').textContent = '';
      $<HTMLInputElement>('#ms-name').value = link?.name ?? '';
      if (link?.name) showVersion(); else void fillName();
      dialog.showModal();
      $<HTMLSelectElement>('#ms-order').focus();
    },
  };
  return api;
}
