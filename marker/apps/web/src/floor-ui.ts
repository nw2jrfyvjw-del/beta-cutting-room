import { engineUrl } from '@beta/marker-wasm/assets';
import { issueScanFeedback } from './floor-scan-feedback';
import { jobDb } from './library/jobdb';
import type { CutPlan, Job, MarkerResult, RollRegister } from '@beta/marker-wasm';
import type { Editor } from './features';
import { emptyResult } from './state';
import { downloadFile, isDesktop } from './transport';
import { missingNote, textImages, withTextImages } from '@beta/marker-wasm';
import { paperSize } from './paper';
import { bdi } from './bidi';
import { JobFloorStore, FLOOR_STORAGE, importFormat, loadFloorCore, scannerPayload, STALE_WINDOW } from './floor-state';
import type { Dashboard, FloorCore, FloorFile, FloorLay, Preview } from './floor-types';
import { applyLabels, label, type LabelKey } from './floor-i18n';
import { acceptOverOrder, askDecision, isOverOrder } from './library/corrections';
import { manualHtml, selfContainedManual } from './manual';
import './floor-ui.css';
import { byId, find, findAll } from './screens';
import { headCell, pliesAndPasses } from './plies';
import { dateText } from './dates';
import { jobDashboardHtml, jobLayOptions, jobLaySource, jobLaysHtml, takeWantedSource } from './order-floor';
import { readJobDb, sharedJobDb } from './library/jobdb';
import { legacyImportChosen, repairWidths } from './upgrade';
import { currentOrderId } from './library/context';
import { readRollRegister } from './rolls-store';
import { END_ALLOWANCE_MM, appUnit, shortLength, shortUnit } from './units-pref';

interface FloorHost {
  planning():{plan:CutPlan|undefined;job:Job|undefined;endAllowance:number};
  loadOrder(quantities:Record<string,number>):void;
  getRegister():RollRegister;
  /** Rolls received on the floor go into the job database; the answer says what Rust added, updated or kept. */
  receiveRegister(register:RollRegister):Promise<string>;
  screen(index:number):void;
}
const esc=(v:unknown):string=>String(v??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]!));
const $=<T extends HTMLElement=HTMLElement>(id:string):T=>byId(id) as T;
const value=(id:string):string=>$<HTMLInputElement>(id).value;
const n=(id:string):number=>{const e=$<HTMLInputElement>(id);if(!e.value.trim()||!e.checkValidity()||!Number.isFinite(Number(e.value)))throw new Error(`Check ${e.labels?.[0]?.textContent??id}.`);return Number(e.value);};
/** "back-XL" (size XL) -> "Back", "neck_rib-M" -> "Neck rib": the part as people say it (Rust tickets::part_name). */
const partName=(id:string,size:string):string=>{const base=(size&&id.endsWith(size)?id.slice(0,-size.length).replace(/[-_ ]$/,''):id)||id;const w=base.replace(/[_-]/g,' ').trim();return w?w.charAt(0).toUpperCase()+w.slice(1):id;};
const localDate=():string=>{const d=new Date();return `${d.getFullYear()}-${String(d.getMonth()+1).padStart(2,'0')}-${String(d.getDate()).padStart(2,'0')}`;};
const field=(id:string,title:string,v:string|number='',type='text',extra=''):string=>`<label>${title}<input id="${id}" type="${type}" value="${esc(v)}" ${extra}></label>`;
const translated=(key:LabelKey):string=>`<span data-floor-label="${key}">${label(key)}</span>`;
const button=(id:string,key:LabelKey,extra=''):string=>`<button id="${id}" type="button" ${extra}>${translated(key)}</button>`;
const table=(caption:string,headers:string[],rows:string[][]):string=>`<div class="floor-scroll"><table><caption>${esc(caption)}</caption><thead><tr>${headers.map(h=>headCell(h,esc)).join('')}</tr></thead><tbody>${rows.map(row=>`<tr>${row.map((c,i)=>`<${i?'td':'th scope="row"'}>${c}</${i?'td':'th'}>`).join('')}</tr>`).join('')}</tbody></table></div>`;

/** New floor tab. Rust owns all production calculations and accepted state changes. */
export function installFloor(editor:Editor,host:FloorHost) {
  let core:FloorCore|undefined,store:JobFloorStore|undefined,working=false,ready=false;
  let preview:Preview|undefined,importBytes:Uint8Array|undefined,format='csv',importKind='orders';
  let pendingRestore:unknown;
  find('.screen-tabs')!.insertAdjacentHTML('beforeend','<button data-screen="8" aria-pressed="false" aria-controls="content">Floor</button>');
  find('.workspace')!.insertAdjacentHTML('afterend',`<section class="screen floor-workbench" id="screen-8" hidden aria-labelledby="floor-heading">
  <div class="floor-top"><div><span class="eyebrow">BETA CUTTING ROOM</span><h1 id="floor-heading">${translated('floor')}</h1><p>Receive an order. Release a lay. Record the cut. Issue traceable bundles.</p></div></div>
  <nav class="floor-nav" aria-label="Floor workflow">${(['dashboard','imports','spreading','tracking','recuts','sewing','manual'] as const).map((key,i)=>`<button type="button" data-floor-page="${key}" aria-controls="floor-page-${key}" aria-pressed="${i===0}">${translated(key)}</button>`).join('')}</nav>
  <p id="floor-status" role="status" aria-live="polite">Loading the local floor engine…</p>
  <div class="floor-backups">${button('floor-backup','save_backup')}<label class="floor-file">${translated('restore')}<input id="floor-restore" type="file" accept=".json"></label></div>
  <section id="floor-page-dashboard" class="floor-page"><div class="floor-actions">${field('floor-day',translated('date'),localDate(),'date')}${button('floor-refresh','refresh')}${button('floor-consumption','download_consumption')}</div><div id="floor-dashboard"></div></section>
  <section id="floor-page-imports" class="floor-page" hidden><h2>${translated('imports')}</h2><p>Use one row per purchase order, style, colour and size. A roll packing list is receiving data; check inspection, shade and shrinkage in Rolls before release.</p>
  <div class="floor-actions"><label>Template<select id="floor-import-kind"><option value="orders">Purchase orders</option><option value="rolls">Roll packing list</option></select></label>${button('floor-template-csv','template_csv')}${button('floor-template-xlsx','template_xlsx')}<label>CSV UTF-8 or XLSX, up to 5 MB<input id="floor-import-file" type="file" accept=".csv,.xlsx"></label>${button('floor-preview','preview')}</div>
  <details><summary>Column mapping</summary><p>Map each canonical column to one source header. Units do not change with the column name.</p><div id="floor-mapping" class="floor-fields"></div></details><div id="floor-preview-result"></div>${button('floor-import-commit','import','disabled')}
  <p class="hint">Imported orders go into the job database (Library, Orders); a style named in the file must be in the job database first. Imported rolls go into the one roll store and wait for inspection in Rolls.</p>
  <h3>Rolls of the current order</h3><div id="floor-stock"></div><div class="floor-actions"><button id="floor-send-rolls" type="button">Inspect rolls in Rolls</button><button type="button" data-go="13">Orders in the job database</button></div></section>
  <section id="floor-page-spreading" class="floor-page" hidden><h2>${translated('spreading')}</h2><p><button type="button" id="floor-release-jump">Go to release files for a saved lay</button></p><p>Prepare only a checked marker. Opened rolls are reserved for this lay. Measured returned ends need new remnant IDs before reuse; the app does not assume a return happened.</p>
  <form id="floor-prepare-form" novalidate><div class="floor-fields"><label class="floor-source-field">Marker source<select id="floor-source"><option value="editor">Current marker editor marker</option></select></label>${field('floor-lay-id',translated('lay'),'','text','required placeholder="L-101"')}${field('floor-order',translated('order'),'','text','required placeholder="PO-2401"')}${field('floor-colour',translated('colour'),'','text','required placeholder="Navy"')}${field('floor-date',translated('date'),localDate(),'date','required')}${field('floor-table','Cutting table','','text','required placeholder="T1"')}${field('floor-plies',`<span title="${esc(label('pass_tip'))}" data-floor-title="pass_tip">${translated('passes')}</span>`,2,'number','min="1" max="10000" step="1" required')}${field('floor-end','Allowance at each end (mm)',END_ALLOWANCE_MM,'number','min="0" step="any" required')}${field('floor-bundle-size','Pieces per bundle',20,'number','min="1" max="10000" step="1" required')}</div>
  <p class="hint floor-source-note" id="floor-source-note" role="status"></p>
  <p class="hint" data-floor-label="pass_tip">${label('pass_tip')}</p>
  <fieldset><legend>Rolls available to this lay</legend><div id="floor-roll-choices"></div></fieldset>
  <details><summary>Optional safe splice zones</summary><p>Enter table coordinates in metres, including head allowance. A full-width zone must clear all cut pieces. Blank means whole passes only.</p><div class="floor-fields">${field('floor-splice-start','Safe zone start (m)','','number','min="0" step="any"')}${field('floor-splice-end','Safe zone end (m)','','number','min="0" step="any"')}${field('floor-overlap','Splice overlap (m)',0.1,'number','min="0" step="any"')}</div></details><button id="floor-prepare" class="primary" type="submit">${translated('prepare')}</button><p id="floor-prepare-error" class="error-text floor-prepare-error" role="alert"></p></form>
  <h3 id="floor-release-files">Release files</h3><label>Saved lay<select id="floor-sheet-lay"></select></label><div id="floor-sheet-summary"></div><div class="floor-actions">${button('floor-sheet','sheet')}<button id="floor-machine-csv">Spreader CSV</button><button id="floor-machine-json">Spreader data file</button><button id="floor-sticker-order">Ply sticker order CSV</button>${button('floor-tickets','tickets')}${button('floor-stickers','stickers')}</div><p class="floor-note">Spreader files are generic instructions. A factory-approved adapter and dry run are required for machine use. No speed or tension commands are supplied.</p></section>
  <section id="floor-page-tracking" class="floor-page" hidden><h2>${translated('tracking')}</h2><p>Planned → spread → cut → bundled. Record measured issue and reusable returns at spread completion. The issued quantity includes returned ends; do not subtract them twice.</p><label>Lay<select id="floor-track-lay"></select></label><div id="floor-tracking"></div></section>
  <section id="floor-page-recuts" class="floor-page" hidden><h2>${translated('recuts')}</h2><p>Record an exact damaged part after cutting. Replacement jobs keep its original lot, dye lot and shade identity. Open a replacement job in Editor, nest and validate it, then prepare a separate floor lay using matching stock.</p><label>Original lay<select id="floor-recut-lay"></select></label><div id="floor-recut-content"></div></section>
  <section id="floor-page-sewing" class="floor-page" hidden><h2>${translated('sewing')}</h2><p>Scan the whole-bundle QR with a keyboard or USB scanner, then press Enter. The bundle must be registered and bundled. An identical scan on the same line is a no-op; another line is a conflict.</p><form id="floor-scan-form"><div class="floor-fields">${field('floor-line',translated('line'),'LINE-1','text','required')}${field('floor-scan-date',translated('date'),localDate(),'date','required')}${field('floor-scan-operator',translated('operator'),'','text','required')}</div><label>Bundle QR payload<input id="floor-scan" type="text" autocomplete="off" spellcheck="false" required placeholder='Scan the QR code on a bundle ticket'></label><button type="submit" id="floor-issue" class="primary">${translated('issue')}</button></form><p id="floor-scan-feedback" role="status" aria-live="polite"></p>${button('floor-wip','download_wip')}<p class="floor-note">WIP means work in progress. This CSV records issued parts, not complete garments, sewing receipt, or an accounting posting. BETA Time import mapping is documented in the manual.</p><div id="floor-issues"></div><details><summary>Correct scan sewing line</summary><form id="floor-line-correction"><label>Saved scan<select id="floor-correct-scan"></select></label>${field('floor-correct-line','Correct sewing line','','text','required')}<button type="submit">Correct sewing line</button><button type="button" id="floor-void-scan">Void mistaken scan</button></form></details><details><summary>Correct floor event</summary><p>Choose a saved manual issue or sewn event and enter the corrected quantity. Zero voids a duplicate. The original value stays in Audit. Floor ticket issues must be corrected at their original scan.</p><form id="floor-event-correction"><div class="floor-fields"><label>Saved manual event<select id="floor-event-id" required></select></label>${field('floor-event-quantity','Correct quantity',0,'number','min="0" step="1" required')}${field('floor-event-date','Correct date',localDate(),'date','required')}</div><button type="submit">Correct floor event</button></form></details></section>
  <section id="floor-page-manual" class="floor-page" hidden><h2>${translated('manual')}</h2><div class="floor-actions">${button('floor-manual-print','print')}<button id="floor-manual-save">Download self-contained HTML</button></div><iframe id="floor-manual-frame" title="BETA Cutting Room printable user manual"></iframe></section>
  </section>`);
  // The manual page loads its document when it is first opened, not at start-up (C11-70).
  const showManual=():void=>{const f=$<HTMLIFrameElement>('floor-manual-frame');if(!f.srcdoc)void manualHtml().then(html=>{f.srcdoc=html;}).catch(e=>say(String(e),true));};
  applyLabels();
  function say(text:string,error=false):void {$('floor-status').textContent=text;$('floor-status').classList.toggle('floor-error',error);}
  function page(key:string):void {if(key==='manual')showManual();if(key==='imports')void renderStock();if(key==='spreading')void renderRollChoices();findAll<HTMLElement>('.floor-page').forEach(e=>e.hidden=e.id!==`floor-page-${key}`);findAll<HTMLButtonElement>('[data-floor-page]').forEach(e=>e.setAttribute('aria-pressed',String(e.dataset.floorPage===key)));if(key==='sewing')$('floor-scan').focus();}
  findAll<HTMLButtonElement>('[data-floor-page]').forEach(e=>e.onclick=()=>page(e.dataset.floorPage!));
  // Buttons inside a page that open another floor page (the shell redraws its process bar on the tab's click).
  $('screen-8').addEventListener('click',event=>{const b=(event.target as Element).closest<HTMLElement>('[data-floor-page-go]');if(b)find<HTMLButtonElement>(`[data-floor-page="${b.dataset.floorPageGo}"]`)?.click();});
  async function task(action:()=>Promise<void>|void,button?:HTMLButtonElement|null):Promise<void> {
    // fix14a (C14-10): an entry made while the last one is still saving is refused with a message, never dropped.
    if(working){say('Still saving the last entry. Wait for "recorded", then enter the next one.',true);return;}
    if(!store||!core){say('Floor engine is not ready. Reload the page.',true);return;}
    working=true;$('screen-8').setAttribute('aria-busy','true');say('Saving…');if(button)button.disabled=true;
    try{await action();}catch(e){say(e instanceof Error?e.message:String(e),true);}finally{working=false;$('screen-8').removeAttribute('aria-busy');if(button?.isConnected)button.disabled=false;}
  }
  /** fix14a (C14-03): the floor refuses a lay that cuts more than its order still needs (Rust). A person may accept it
   * with a name and a reason, which Rust keeps in the lay's history. */
  async function applyGuarded(op:string,data:Record<string,unknown>):Promise<void> {
    try{await store!.apply(op,data);}
    catch(error){const text=error instanceof Error?error.message:String(error);if(!isOverOrder(text))throw error;
      const d=await acceptOverOrder(text);if(!d)throw error;
      await store!.apply(op,{...data,over_order:{by:d.by,reason:d.reason}});}
  }
  /** fix14a (C13-16, C14-09): after Prepare the form is cleared, never moved to another order's lay. */
  let clearSource=false,recutLay='';
  const click=(id:string,action:()=>Promise<void>|void):void=>{$(id).onclick=()=>void task(action);};
  /** C14-35: one worker for label exports (it keeps its engine loaded); Cancel ends it. Falls back to this page. */
  let exportWorker:Worker|undefined;
  function exportOffThread(data:unknown):Promise<FloorFile> {
    if(typeof Worker==='undefined')return Promise.resolve(store!.exportFile(data));
    const input=JSON.stringify({op:'export',state:store!.get(),data});
    return new Promise<FloorFile>((resolve,reject)=>{
      try{exportWorker??=new Worker(new URL('./floor-export.worker.ts',import.meta.url),{type:'module'});}catch{resolve(store!.exportFile(data));return;}
      const worker=exportWorker,cancel=document.createElement('button');
      cancel.type='button';cancel.className='small';cancel.textContent='Cancel';
      const done=()=>{cancel.remove();worker.onmessage=null;worker.onerror=null;};
      cancel.onclick=()=>{done();worker.terminate();exportWorker=undefined;reject(new Error('Cancelled. No file was made.'));};
      $('floor-status').append(' ',cancel);
      worker.onmessage=({data:m}:MessageEvent<{type:string;message?:string;name:string;mime:string;needed:string[];bytes:Uint8Array}>)=>{done();if(m.type==='done')resolve({name:m.name,mime:m.mime,needed:m.needed,bytes:m.bytes});else reject(new Error(m.message??'Export failed.'));};
      worker.onerror=event=>{done();exportWorker=undefined;event.preventDefault();try{resolve(store!.exportFile(data));}catch(error){reject(error);}};
      worker.postMessage({moduleUrl:engineUrl('wasm/beta_marker_floor.js',document.baseURI).href,input});
    });
  }
  /** C14-79: "Print lay sheet" prints: the sheet goes into a hidden frame and the print window opens. False when the
   * browser cannot print from a frame (then the sheet is saved as a file). */
  function printHtml(html:string):boolean {
    try {
      const frame=document.createElement('iframe');frame.setAttribute('aria-hidden','true');frame.tabIndex=-1;
      frame.style.cssText='position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden';
      document.body.append(frame);const w=frame.contentWindow,d=frame.contentDocument;if(!w||!d){frame.remove();return false;}
      d.open();d.write(html);d.close();
      const done=()=>setTimeout(()=>frame.remove(),1000);w.addEventListener('afterprint',done,{once:true});setTimeout(done,600000);
      w.focus();w.print();return true;
    } catch { return false; }
  }
  // C14-29: names in other scripts are drawn with this computer's fonts and placed in the PDF by Rust.
  async function exportFile(kind:string,lay?:string):Promise<void> {
    // C14-35: say what is being made and let the page draw it before the (one-piece) Rust export runs.
    if(kind==='stickers'||kind==='tickets'){const l=lay?store!.get().lays.find(x=>x.id===lay):undefined,n=l?(kind==='stickers'?l.bundles.reduce((a,b)=>a+b.stickers.length,0):l.bundles.length):0;say(n?`Making ${n.toLocaleString('en-US')} ${kind==='stickers'?'piece stickers':'bundle tickets'}…`:'Working locally…');await new Promise<void>(r=>requestAnimationFrame(()=>setTimeout(r,0)));}
    // C14-66: tickets name the style as the job database does ("TS-101 Crew neck tee"), not the marker's job name.
    const order=lay?store!.get().lays.find(x=>x.id===lay)?.order:undefined,styleName=order?jobDb.style(jobDb.order(order)?.styleId??'')?.name:undefined;
    // fix16a (C16-04): the lay sheet names the style, the marker and its version, and the fabric (job database).
    const linked=lay?jobDb.lays().find(x=>x.id===(jobDb.floorLinks()[lay]??lay)):undefined,marker=linked?jobDb.markers().find(m=>m.id===linked.markerId):undefined;
    const fabric=marker?jobDb.order(marker.orderId)?.fabricGroups.find(g=>g.id===marker.fabricGroup)?.name:undefined;
    const context=kind==='lay_sheet'?{style:styleName??'',marker:marker?.name??'',...(marker?{marker_version:marker.version}:{}),fabric:fabric??''}:undefined;
    const data={kind,lay,paper:paperSize(),...(styleName?{style_label:styleName}:{}),...(context?{context}:{})};
    let f:FloorFile,missing:string[];
    if(kind==='stickers'||kind==='tickets'){
      // C14-35: labels are made in a worker; the page stays usable and Cancel stops it.
      let file=await exportOffThread({...data,text_images:[]});
      if(file.needed.length)file=await exportOffThread({...data,text_images:textImages(file.needed)});
      f=file;missing=file.needed;
    } else ({value:f,missing}=withTextImages(images=>{const file=store!.exportFile({...data,text_images:images});return {value:file,needed:file.needed};}));
    if(kind==='lay_sheet'&&printHtml(new TextDecoder().decode(f.bytes))){say('Lay sheet sent to the printer. Choose “Save as PDF” in the print window to keep a file.');return;}
    await downloadFile(new Blob([f.bytes as BlobPart],{type:f.mime}),f.name);say('File prepared from the saved floor records.'+missingNote(missing),missing.length>0);}
  function selectOptions(id:string,items:{value:string;label:string}[]):void {const select=$<HTMLSelectElement>(id),old=select.value;select.innerHTML=items.map(o=>`<option value="${esc(o.value)}">${esc(o.label)}</option>`).join('');if(items.some(o=>o.value===old))select.value=old;}
  const savedLay=(select:string):FloorLay|undefined=>store?.get().lays.find(l=>l.id===value(select));
  /** fixui11 (C11-12): no floor lay at all -> the job database's figures; no lay on today's date -> the latest date
   * with lays (until the user picks a date). */
  let dayChosen=false;
  /** fix14a (C14-13): the job database calls a prepared lay "Spreading"; the floor says the same. */
  const statusWord=(s:string):string=>s==='planned'?'spreading':label(s as LabelKey)??s;
  function renderDashboard():void {
    if(!store)return;const all=store.get().lays;
    $('floor-day').closest('label')?.toggleAttribute('hidden',!all.length);
    if(!all.length&&jobDb.lays().length){$('floor-dashboard').innerHTML=jobDashboardHtml();return;}
    if(!dayChosen&&all.length&&!all.some(l=>l.date===value('floor-day'))){const today=localDate(),dates=all.map(l=>l.date).sort();const latest=dates.filter(x=>x<=today).pop()??dates.pop();if(latest)$<HTMLInputElement>('floor-day').value=latest;}
    const d=store.read<Dashboard>('dashboard',{date:value('floor-day')}).data;
    // No lay on this date: show dashes, not a wall of 0.000 m.
    const none=d.lays===0,m=(v:number):string=>none?'—':`${(Math.abs(v)<0.05?0:v).toFixed(1)} m`;
    const metric=(title:string,v:string,detail:string):string=>`<article><span>${esc(title)}</span><strong>${esc(v)}</strong><small>${esc(detail)}</small></article>`;
    $('floor-dashboard').innerHTML=`<div class="floor-metrics">${metric(d.date===localDate()?'Today’s lays':`Lays on ${dateText(d.date)}`,String(d.lays),Object.entries(d.by_status).map(([k,v])=>`${v} ${statusWord(k)}`).join(' · '))}${metric('Planned fabric',m(d.planned_m),'All lays scheduled on this date')}${metric('Measured fabric used',m(d.used_m),none?'No lay measured':`${d.measured_lays} measured lays; plan for the passes spread ${d.measured_plan_m.toFixed(1)} m`)}${metric('Fabric variance',m(d.variance_m),'Measured use − plan for the passes really spread')}${d.short_passes?metric('Passes not spread',String(d.short_passes),`${d.short_lays} lay${d.short_lays===1?'':'s'} spread short; their garments still need a lay (${(d.short_plan_m??0).toFixed(1)} m of plan, not saved fabric)`):''}${metric('Marker efficiency',d.marker_efficiency_pct==null?'—':`${d.marker_efficiency_pct.toFixed(1)}%`,'Area weighted; excludes end and splice loss')}${metric('Cutting yield',d.cutting_efficiency_pct==null?'—':`${d.cutting_efficiency_pct.toFixed(1)}%`,'Geometric cut area / actual roll area; includes damaged parts')}${metric('Returned end bits',m(d.returned_m),`Planned opened-roll remainder ${d.planned_end_bits_m.toFixed(1)} m`)}${metric('Re-cuts pending',String(d.open_recuts),`${d.replaced} replaced; original lays scheduled today`)}${metric('Issued to sewing',`${d.issued_bundles} bundles`,`${d.issued_parts} physical parts issued on this date`)}</div>`;
    const rows=store.get().lays.filter(l=>l.date===d.date).map(l=>[esc(l.id),esc(l.order),esc(l.colour),esc(statusWord(l.status)),String(l.spread.lays[0]?.allocated_plies??0),l.spread.total_used_m.toFixed(3)]);
    $('floor-dashboard').insertAdjacentHTML('beforeend',rows.length?table('Lays for the selected date',['Lay','Order','Colour','Status','Passes','Planned m'],rows):`<div class="floor-empty"><p>${esc(label('no_lays'))}</p><div class="toolgroup"><button type="button" class="small primary" data-floor-page-go="spreading">Prepare a lay</button><button type="button" class="small" data-go="13">Lays in the job database</button></div></div>`);
  }
  function renderLists():void {
    if(!store)return;const s=store.get();
    // Each job-database read is a full round trip: read rolls only for the page that shows them.
    if(!$('floor-page-imports').hidden)void renderStock();
    for(const id of ['floor-sheet-lay','floor-track-lay','floor-recut-lay'])selectOptions(id,s.lays.map(l=>({value:l.id,label:`${l.id} / ${l.order} / ${l.status}`})));
    const database = jobDb.database(), project = database?.peek?.() ?? database?.snapshot();
    const linkedLays = new Set(Object.values(project?.floor_links ?? {}));
    const manualEvents = Object.values(project?.records ?? {}).filter(r => r.kind === 'floor_record').filter(r => {
      const bundle = project?.records[r.data.bundle_id];
      return bundle?.kind === 'bundle' && (r.data.stage === 'sewn' || !linkedLays.has(bundle.data.lay_id));
    });
    const eventSelect = $<HTMLSelectElement>('floor-event-id'), previousEvent = eventSelect.value;
    eventSelect.innerHTML = '<option value="">Choose a saved event</option>' + manualEvents.map(r => `<option value="${esc(r.id)}" data-quantity="${r.data.quantity}" data-date="${esc(r.data.date)}">${esc(r.data.bundle_id)} | ${esc(r.data.stage)} ${r.data.quantity} | ${esc(r.data.date)}</option>`).join('');
    eventSelect.value = previousEvent;
    $('floor-correct-scan').innerHTML = s.issues.filter(i => !i.voided_by).map(i => `<option value="${esc(i.event_id)}">${esc(i.event_id)} | ${esc(i.line)} | ${esc(i.payload.l)} bundle ${i.payload.b}</option>`).join('');
    $('floor-issues').innerHTML=table('Bundle issue history',['Status','Event id','Date','Line','Order','Lay','Bundle','Part','Size','Quantity'],s.issues.map(i=>[i.voided_by?'Voided':'Active',i.event_id,dateText(i.date),i.line,i.payload.o,i.payload.l,String(i.payload.b),i.payload.part,i.payload.z,String(i.payload.q)].map(esc)));
    renderSources();renderSheet();renderTracking();renderRecuts();renderDashboard();applyLabels();
  }
  /** Job-database rolls the chosen source can use: the lay's order, fabric group and colour, wide enough, available. */
  let jobRolls:RollRegister['rolls']=[],rollAsk=0,appliedSource='',rollsSource='';
  async function renderRollChoices():Promise<void> {
    const box=$('floor-roll-choices'),v=value('floor-source'),ask=++rollAsk;
    if(v===''){rollsSource='';box.innerHTML='<p>Choose a lay above to see the rolls it can use.</p>';return;}
    // fix13a (C13-39): the user's ticks survive a redraw; the lay's planned rolls are used only for a newly chosen lay.
    const fresh=v!==rollsSource;
    // C14-52: a newly chosen lay says its rolls are loading, so a tick never lands on the previous lay's list.
    if(fresh)box.innerHTML='<p class="floor-note" role="status">Loading the rolls for this lay…</p>';
    let query:Record<string,unknown>={available_only:true},want:string[]=[],what='';
    try{
      if(v.startsWith('job:')){const s=jobLaySource(v),lay=jobDb.lays().find(l=>l.id===s.lay),m=jobDb.markers().find(x=>x.id===lay?.markerId);query={...query,order_id:lay?.orderId,fabric_group_id:m?.fabricGroup,colour:s.colour,min_width_mm:s.job.fabric.width};want=s.rolls;what=`${s.colour} rolls of ${s.order}, at least ${shortLength(s.job.fabric.width)} wide`;}
      else{const src=source(),order=jobDb.order(currentOrderId()??'');const colour=value('floor-colour').trim();query={...query,...(order?{order_id:order.id}:{}),...(colour?{colour}:{}),min_width_mm:src.job.fabric.width};what=`rolls${colour?` in ${colour}`:''}${order?` of ${order.po}`:''}, at least ${shortLength(src.job.fabric.width)} wide`;
        // No order chosen: the rolls the Rolls screen keeps for this session (a marker without an order).
        if(!order){if(ask===rollAsk)jobRolls=host.getRegister().rolls;query={};}}
      if(Object.keys(query).length){const reply=await readJobDb({op:'roll_register',...query} as never) as {register?:RollRegister};if(ask!==rollAsk)return;
      jobRolls=reply.register?.rolls??[];}
    }catch{jobRolls=[];}
    if(ask!==rollAsk)return;
    const checked=new Set(Array.from(findAll<HTMLInputElement>('[data-floor-roll]:checked'),e=>e.value));
    const reserved=new Set((store?.get().lays??[]).flatMap(l=>l.spread.rolls.filter(r=>r.opened).map(r=>r.roll_id)));
    box.innerHTML=jobRolls.map(r=>`<label class="floor-check"><input type="checkbox" data-floor-roll value="${esc(r.id)}" ${reserved.has(r.id)?'disabled':checked.has(r.id)||(fresh&&want.includes(r.id))?'checked':''}>${bdi(esc(r.id))} · ${bdi(esc(r.lot))} / ${bdi(esc(r.dye_lot))} / ${bdi(esc(r.shade_group))} · ${r.measured_length_m} m × ${esc(shortLength(r.usable_width_mm))} ${reserved.has(r.id)?' (reserved)':''}</label>`).join('')||`<p>No ${esc(what||'rolls')} are available. Receive and inspect them in Rolls; the floor reads the same rolls.</p>`;
    rollsSource=v;
  }
  async function renderStock():Promise<void> {
    try{const {register}=await readRollRegister();$('floor-stock').innerHTML=table('Rolls in the job database',['Roll','Lot','Dye','Shade','Measured m',`Width ${shortUnit()}`],register.rolls.map(r=>[r.id,r.lot,r.dye_lot,r.shade_group,String(r.measured_length_m),shortLength(r.usable_width_mm,appUnit(),false)].map(esc)));}
    catch{$('floor-stock').innerHTML='';}
  }
  /** Rust floor refusals in plain words, with the roll when the message names one. */
  function prepareError(error:unknown):string {
    const text=error instanceof Error?error.message:String(error);
    // fix16a (C16-08): Rust names the real rule (one shade group per lay) and the way out: show its words.
    if(text.includes('Not prepared: '))return text.slice(text.indexOf('Not prepared: '));
    if(/Insufficient compatible stock/i.test(text)){const skipped=/after cutting out the recorded flaws \(([^)]*)\)/.exec(text);return `Not prepared: the chosen rolls are too short, too narrow or not inspected for this lay (${value('floor-colour')})${skipped?`, after cutting out their recorded flaws (${skipped[1]})`:''}. Choose more rolls of this colour, accept small flaws in Rolls, or inspect the rolls there. No floor lay was saved.`;}
    return `Not prepared: ${text}`;
  }
  function renderSources():void {const p=host.planning(),before=value('floor-source');selectOptions('floor-source',[{value:'',label:'Choose a lay to prepare…'},...jobLayOptions(),{value:'editor',label:'Current marker editor marker'},...(p.plan?.lays??[]).flatMap((l,i)=>l.result?[{value:String(i),label:`Cut plan lay ${i+1} (not saved to an order) · ${pliesAndPasses(l.plies,l.passes)}`}]:[])]);
    // fix13a (C13-16): a lay still listed stays chosen (the order's "Prepare lay sheet" chose it); only a gone lay or
    // the editor default moves to the first job lay.
    const select=$<HTMLSelectElement>('floor-source'),listed=Array.from(select.options).some(o=>o.value===before);
    const after=clearSource;clearSource=false;
    const wanted=takeWantedSource()??(after?'':listed&&(sourceChosen||before!=='editor')?before:(jobLayOptions()[0]?.value??before));if(Array.from(select.options).some(o=>o.value===wanted))select.value=wanted;applySource();}
  /** fixui11 (C11-69): a job-database lay fills its lay id, PO, colour, passes and rolls, and they stay locked;
   * the editor or a loose cut-plan lay leaves the identity for the user to type. */
  function applySource():void {
    if(!$('floor-page-spreading').hidden)void renderRollChoices();
    const v=value('floor-source'),ids=['floor-lay-id','floor-order','floor-colour'];
    const lock=(on:boolean)=>ids.forEach(id=>{const e=$<HTMLInputElement>(id);e.readOnly=on;e.classList.toggle('locked',on);if(on)e.title='Taken from the job database';else e.removeAttribute('title');});
    if(v===''){ids.forEach(id=>{$<HTMLInputElement>(id).value='';});lock(false);$('floor-source-note').textContent='Choose the next lay to prepare. A prepared lay is on the Release files and Cut tracking pages.';return;}
    if(!v.startsWith('job:')){if($<HTMLInputElement>('floor-lay-id').readOnly){ids.forEach(id=>{$<HTMLInputElement>(id).value='';});}lock(false);$('floor-source-note').textContent='';return;}
    try{const s=jobLaySource(v);$<HTMLInputElement>('floor-lay-id').value=s.lay;$<HTMLInputElement>('floor-order').value=s.order;$<HTMLInputElement>('floor-colour').value=s.colour;$<HTMLInputElement>('floor-plies').value=String(s.passes);if(s.endMm!=null)$<HTMLInputElement>('floor-end').value=String(s.endMm);lock(true);
      // fix13a (C13-39): the plan's rolls are ticked when this lay is chosen; a later redraw keeps the user's ticks.
      if(appliedSource!==v){const boxes=findAll<HTMLInputElement>('[data-floor-roll]');boxes.forEach(b=>{if(!b.disabled)b.checked=s.rolls.includes(b.value);});appliedSource=v;}
      $('floor-source-note').textContent=`Lay ${s.lay}, ${s.order} ${s.colour}: taken from the job database and locked. The rolls below are this order's ${s.colour} rolls of the lay's fabric that are wide enough.`;}
    catch(e){lock(false);$('floor-source-note').textContent=String(e instanceof Error?e.message:e);}
  }
  window.addEventListener('beta-floor-source',event=>{const v=(event as CustomEvent<string>).detail;const select=$<HTMLSelectElement>('floor-source');sourceChosen=true;renderSources();if(Array.from(select.options).some(o=>o.value===v)){select.value=v;applySource();$('floor-prepare-form').scrollIntoView({block:'start'});}});
  function source():{job:Job;marker:MarkerResult;plies:number;end:number} {
    const index=value('floor-source');if(index==='')throw new Error('Choose a lay to prepare first.');if(index.startsWith('job:')){const s=jobLaySource(index);return {job:s.job,marker:s.marker,plies:s.passes,end:n('floor-end')};}if(index==='editor'){const s=editor.get();return {job:s.job,marker:s.result,plies:n('floor-plies'),end:n('floor-end')};}
    const p=host.planning(),l=p.plan?.lays[Number(index)];if(!l?.result||!p.job)throw new Error('Cut plan source is no longer available.');
    return {job:{...structuredClone(p.job),order:{sizes:l.ratio}},marker:l.result,plies:l.passes??l.plies,end:p.endAllowance};
  }
  let sourceChosen=false;
  $('floor-source').addEventListener('change',event=>{if(event.isTrusted)sourceChosen=true;});
  $('floor-source').onchange=()=>{try{const s=source();$<HTMLInputElement>('floor-plies').value=String(s.plies);$<HTMLInputElement>('floor-end').value=String(s.end);applySource();}catch(e){say(String(e),true);}};
  function renderSheet():void {const l=savedLay('floor-sheet-lay');for(const id of ['floor-sheet','floor-machine-csv','floor-machine-json','floor-sticker-order','floor-tickets','floor-stickers'])$<HTMLButtonElement>(id).disabled=!l;$<HTMLSelectElement>('floor-sheet-lay').disabled=!l;$('floor-sheet-summary').innerHTML=l?`<p><b>${esc(l.id)}</b> · ${l.spread.lays[0]?.allocated_plies} passes · ${l.spread.total_used_m.toFixed(3)} m planned · ${l.bundles.length} floor bundles (one part and size each). Print at 100% scale. Files retain the saved marker and stock identities.</p>`:'<p>Prepare a lay to create its release files.</p>';}
  $('floor-sheet-lay').onchange=renderSheet;
  function renderTracking():void {
    const l=savedLay('floor-track-lay');$('floor-track-lay').closest('label')?.toggleAttribute('hidden',!l);if(!l){$('floor-tracking').innerHTML=jobLaysHtml();return;}
    const next=({planned:'spread',spread:'cut',cut:'bundled',bundled:null} as const)[l.status];
    // fix16a (C16-15): the same lay status word as the order screen (a prepared lay is "Spreading").
    $('floor-tracking').innerHTML=`<p>Current state: <b>${esc(statusWord(l.status).replace(/^./,c=>c.toUpperCase()))}</b></p>${l.status==='planned'?`<div class="floor-fields">${field('floor-actual-plies',`<span title="${esc(label('pass_tip'))}" data-floor-title="pass_tip">${translated('actual_passes')}</span>`,l.spread.lays[0]!.allocated_plies,'number','min="1" max="10000" step="1" required')}</div><p>Enter measured values. Use zero only for a verified zero return. Fewer passes require a measurement note and new bundle/sticker prints. Extra passes require replanning.</p>${l.spread.rolls.filter(r=>r.opened).map((r,i)=>`<fieldset data-actual-roll="${esc(r.roll_id)}"><legend>${esc(r.roll_id)} (planned use ${r.used_m.toFixed(3)} m)</legend><div class="floor-fields">${field(`floor-issued-${i}`,'Measured issued length (m)','','number','min="0" step="any" required')}${field(`floor-returned-${i}`,'Reusable end bits returned (m)','','number','min="0" step="any" required')}</div></fieldset>`).join('')}`:table('Frozen spread measurements',['Roll','Issued m','Returned m'],l.actuals?.rolls.map(r=>[esc(r.roll_id),String(r.issued_m),String(r.returned_m)])??[])}
    ${next?`<form id="floor-transition-form"><div class="floor-fields">${field('floor-track-date',translated('date'),localDate(),'date','required')}${field('floor-track-operator',translated('operator'),'','text','required')}${field('floor-track-note','Note')}</div><button class="primary" type="submit">Record ${esc(label(next))}</button></form>`:'<p>Ready for bundle issue to sewing.</p>'}${table('Status history',['Date','Status','Operator','Note'],l.events.map(e=>[dateText(e.date),e.status,e.operator,e.note].map(esc)))}`;
    $('floor-tracking').insertAdjacentHTML('beforeend',`<details class="floor-joblays"><summary>Other lays in the job database</summary>${jobLaysHtml()}</details>`);
    if(next)$('floor-transition-form').onsubmit=e=>{e.preventDefault();const pressed=(e as SubmitEvent).submitter as HTMLButtonElement|null;void task(async()=>{const actuals=l.status==='planned'?{plies:n('floor-actual-plies'),rolls:Array.from(findAll<HTMLElement>('[data-actual-roll]'),(e,i)=>({roll_id:e.dataset.actualRoll!,issued_m:n(`floor-issued-${i}`),returned_m:n(`floor-returned-${i}`)})),note:value('floor-track-note')}:null;await applyGuarded('advance',{id:l.id,status:next,actuals,date:value('floor-track-date'),operator:value('floor-track-operator'),note:value('floor-track-note')});renderLists();const fewer=!!actuals&&actuals.plies<(l.spread.lays[0]?.allocated_plies??actuals.plies);say(`${l.id}: ${next} recorded.${fewer?' Fewer plies than planned: print the new tickets and stickers before bundling.':''}`);},pressed);};
  }
  $('floor-track-lay').onchange=renderTracking;
  function renderRecuts():void {
    const l=savedLay('floor-recut-lay');if(!l){$('floor-recut-content').innerHTML='<p>No saved lays.</p>';return;}
    // fix14a (C14-10): the bundle, ply, piece and reason chosen before a save stay chosen after the page is redrawn
    // (the next entry went to bundle 1 before).
    const keep=document.getElementById('floor-damage-bundle')&&recutLay===l.id?{bundle:value('floor-damage-bundle'),ply:value('floor-damage-ply'),slot:value('floor-damage-slot'),reason:value('floor-damage-reason')}:null;recutLay=l.id;
    // fix13a (C13-24): pick the bundle, then the ply, then the piece (only when a ply has more than one), with plain
    // part names; never one list of hundreds of near-identical lines.
    const bundleOptions=l.bundles.map((b,i)=>`<option value="${i}">Bundle ${b.number} · ${esc(b.size)} · ${esc(partName(b.piece_id,b.size))}${b.stickers[0]?.piece.mirrored?' (mirrored)':''} · plies ${b.plies[0]}–${b.plies[1]}</option>`).join('');
    $('floor-recut-content').innerHTML=`<form id="floor-damage-form"><fieldset class="floor-damage-pick"><legend>Damaged piece</legend><div class="floor-fields"><label>Bundle<select id="floor-damage-bundle">${bundleOptions}</select></label><label>Ply<select id="floor-damage-ply"></select></label><label id="floor-damage-slot-label">Piece<select id="floor-damage-slot"></select></label></div></fieldset>${field('floor-damage-reason','Damage reason','','text','required')}<button type="submit" id="floor-damage-record">${translated('record_damage')}</button><button type="button" id="floor-damage-lost" title="Every piece of every ply in this bundle, in one entry">Whole bundle lost</button></form><div class="floor-actions">${field('floor-recut-batch','New re-cut batch id',`RC-${l.id}-${l.recuts.length+1}`)}${button('floor-schedule','schedule')}<button id="floor-recut-export">Export replacement jobs + ledger</button></div>
    ${table('Damage and replacement ledger',['Damage','Part / ply','Reason','Status','Job','Next step'],l.damage.map(d=>[esc(d.id),`${esc(partName(d.piece.piece_id,d.size))} / ply ${d.piece.ply}`,esc(d.reason),esc(d.status),esc(d.job_id),(d.status==='scheduled'||d.status==='cut'?`<button type="button" data-damage-next="${esc(d.id)}" data-next-status="${d.status==='scheduled'?'cut':'replaced'}">Mark ${d.status==='scheduled'?'cut':'replaced'}</button>`:'')+(d.status==='open'||d.status==='scheduled'?`<button type="button" class="ghost" data-damage-void="${esc(d.id)}">Take back…</button>`:'')||'—']))}<div class="floor-actions">${l.recuts.map((r,i)=>`<button type="button" data-open-recut="${i}">Open ${esc(r.id)} in Editor</button>`).join('')}</div>`;
    const bundleSel=$<HTMLSelectElement>('floor-damage-bundle'),plySel=$<HTMLSelectElement>('floor-damage-ply'),slotSel=$<HTMLSelectElement>('floor-damage-slot');
    const picked=()=>l.bundles[Number(bundleSel.value)];
    const onPly=()=>{const b=picked();const list=(b?.stickers??[]).filter(s=>String(s.piece.ply)===plySel.value);slotSel.innerHTML=list.map((s,i)=>`<option value="${i}">Garment ${s.number}${list.length>1?` · piece ${i+1} of ${list.length}`:''}${s.piece.mirrored?' (mirrored)':''}</option>`).join('');$('floor-damage-slot-label').hidden=list.length<2;};
    const onBundle=()=>{const b=picked();const plies=[...new Set((b?.stickers??[]).map(s=>s.piece.ply))].sort((a,c)=>a-c);plySel.innerHTML=plies.map(p=>`<option value="${p}">Ply ${p}</option>`).join('');onPly();};
    bundleSel.onchange=onBundle;plySel.onchange=onPly;
    if(keep&&Array.from(bundleSel.options).some(o=>o.value===keep.bundle))bundleSel.value=keep.bundle;onBundle();
    if(keep){if(Array.from(plySel.options).some(o=>o.value===keep.ply)){plySel.value=keep.ply;onPly();}if(Array.from(slotSel.options).some(o=>o.value===keep.slot))slotSel.value=keep.slot;$<HTMLInputElement>('floor-damage-reason').value=keep.reason;}
    $('floor-damage-form').onsubmit=e=>{e.preventDefault();void task(async()=>{const b=picked();const s=(b?.stickers??[]).filter(x=>String(x.piece.ply)===plySel.value)[Number(slotSel.value)||0];if(!b||!s)throw new Error('Choose the bundle, ply and piece.');
      // A short damage number per lay (D-L-004-1), not a long random code.
      let k=l.damage.length+1;while(l.damage.some(d=>d.id===`D-${l.id}-${k}`))k++;
      await store!.apply('damage',{lay:l.id,id:`D-${l.id}-${k}`,bundle:b.number,piece:s.piece,reason:value('floor-damage-reason')});renderLists();say(`Damage D-${l.id}-${k} recorded: bundle ${b.number}, ply ${s.piece.ply}, ${partName(b.piece_id,b.size)}.`);},(e as SubmitEvent).submitter as HTMLButtonElement|null);};
    $('floor-damage-lost').onclick=event=>void task(async()=>{const b=picked();if(!b)throw new Error('Choose the bundle.');const reason=value('floor-damage-reason').trim();if(!reason){$('floor-damage-reason').focus();throw new Error('Write the damage reason (for example: bundle lost), then press Whole bundle lost.');}
      let prefix=`D-${l.id}-B${b.number}`,k=1;while(l.damage.some(d=>d.id.startsWith(`${prefix}-`)))prefix=`D-${l.id}-B${b.number}-${++k}`;
      const r=await store!.apply<{added:number}>('damage_bundle',{lay:l.id,id:prefix,bundle:b.number,reason});renderLists();
      say(`Bundle ${b.number} recorded as lost: ${r.data?.added ?? b.stickers.length} pieces (${partName(b.piece_id,b.size)}, plies ${b.plies[0]}–${b.plies[1]}). Schedule the re-cut below.`);},event.currentTarget as HTMLButtonElement);
    findAll<HTMLButtonElement>('[data-damage-void]').forEach(b=>b.onclick=()=>void (async()=>{const id=b.dataset.damageVoid!;const d=await askDecision({title:`Take back damage record ${id}`,text:'Remove this damage record (typed by mistake, or the piece was found). If it is in a re-cut job that is not cut yet, the job is taken back and its other pieces are open again, to be scheduled again.',yes:'Take back',reasons:['Typed by mistake','The piece was found']});if(!d)return;
      await task(async()=>{const r=await store!.apply<{reopened:string[]}>('void_damage',{lay:l.id,id,reason:`${d.reason} (${d.by})`});renderLists();const back=r.data?.reopened??[];say(`${id} taken back.${back.length?` Re-cut job taken back: ${back.length} other piece${back.length===1?' is':'s are'} open again. Schedule them again.`:''}`);},b);})());
    click('floor-schedule',async()=>{await store!.apply('schedule',{lay:l.id,batch:value('floor-recut-batch')});renderLists();say('Replacement jobs scheduled. Nest and validate each job before cutting.');});
    click('floor-recut-export',()=>exportFile('recuts',l.id));
    findAll<HTMLButtonElement>('[data-damage-next]').forEach(b=>b.onclick=()=>void task(async()=>{await store!.apply('recut_advance',{lay:l.id,id:b.dataset.damageNext,status:b.dataset.nextStatus});renderLists();say('Replacement status recorded.');}));
    findAll<HTMLButtonElement>('[data-open-recut]').forEach(b=>b.onclick=()=>void task(async()=>{const r=l.recuts[Number(b.dataset.openRecut)];if(!r)return;editor.open({job:r.job,result:emptyResult(r.job)});host.screen(0);editor.message(`Replacement ${r.id}: use stock from ${r.shade_group}. Nest and validate before cutting.`);}));
  }
  $('floor-recut-lay').onchange=renderRecuts;
  function mapping():Record<string,string> {return Object.fromEntries(Array.from(findAll<HTMLSelectElement>('[data-floor-map]'),e=>[e.dataset.floorMap!,e.value]));}
  const columns={orders:['schema_version','external_id','purchase_order','buyer','style','colour','size','quantity','due_date'],rolls:['schema_version','id','lot','dye_lot','shade_group','ticket_length_m','measured_length_m','usable_width_mm','length_pct','width_pct']};
  function showPreview():void {
    if(!core||!importBytes)throw new Error('Choose a CSV or XLSX file first.');
    importKind=value('floor-import-kind');preview=core.preview(importBytes,format,importKind,mapping());
    const previous=mapping();$('floor-mapping').innerHTML=columns[importKind as keyof typeof columns].map(k=>`<label>${esc(k)}<select data-floor-map="${esc(k)}">${preview!.headers.map(h=>`<option value="${esc(h)}" ${(previous[k]??k)===h?'selected':''}>${esc(h)}</option>`).join('')}</select></label>`).join('');
    $('floor-preview-result').innerHTML=`<p>${preview.rows.length} data rows. ${preview.errors.length} errors. Showing the first 30 rows.</p>${table('Import preview',preview.headers,preview.rows.slice(0,30).map(r=>r.map(esc)))}${preview.errors.length?table('Fix these row errors',['Row','Column','Error'],preview.errors.map(e=>[String(e.row),esc(e.column),esc(e.message)])):'<p>Rows pass validation. Check identifiers, sizes, colours and units before importing.</p>'}`;
    $<HTMLButtonElement>('floor-import-commit').disabled=preview.errors.length>0;
    findAll<HTMLSelectElement>('[data-floor-map]').forEach(e=>e.onchange=()=>{$<HTMLButtonElement>('floor-import-commit').disabled=true;preview=undefined;say('Column mapping changed. Preview the file again.');});
  }
  $('floor-import-kind').onchange=()=>{preview=undefined;importBytes=undefined;$<HTMLInputElement>('floor-import-file').value='';$('floor-mapping').innerHTML='';$('floor-preview-result').innerHTML='';$<HTMLButtonElement>('floor-import-commit').disabled=true;};
  $('floor-import-file').onchange=()=>void task(async()=>{const file=$<HTMLInputElement>('floor-import-file').files?.[0];if(!file)return;format=importFormat(file.name,file.size);importBytes=new Uint8Array(await file.arrayBuffer());$('floor-mapping').innerHTML='';showPreview();say('Preview ready. No records have been imported.');});
  click('floor-preview',()=>{showPreview();say('Preview updated.');});
  // C12-10: imported orders become job-database orders and imported rolls go into the one roll store; the floor keeps no
  // copy of either.
  click('floor-import-commit',async()=>{if(!preview||preview.errors.length||!importBytes)throw new Error('Preview this file and fix its errors first.');
    if(importKind==='orders'){const r=await jobDb.execute({op:'import_orders',lines:preview.orders}) as {orders?:string[]};const pos=r?.orders??[];renderLists();say(`${pos.length} order${pos.length===1?'':'s'} imported into the job database: ${pos.join(', ')}. Open each order to check its fabric groups, then make the cut plan.`);return;}
    const said=await host.receiveRegister(preview.register);renderLists();say(`Rolls received into the job database: ${said} Inspect them in Rolls before release.`);});
  for(const ext of ['csv','xlsx'])click(`floor-template-${ext}`,async()=>{const r=store!.read('template',{kind:value('floor-import-kind'),format:ext});const d=r.download!;await downloadFile(new Blob([new Uint8Array(d.bytes)],{type:d.mime}),d.name);say('Template ready. Replace the sample row before importing.');});
  click('floor-send-rolls',()=>{host.screen(6);editor.message('Inspect the rolls here (measurements, defects, shade, shrinkage). The Cutting floor reads the same rolls.');});
  // C12-10: the chosen rolls come from the job database (the one roll store); they are given to the floor at the moment
  // of release. A refusal is shown next to the button, with the roll and the reason.
  // fix13a (C13-39): the cutting table used last time is filled in.
  try{const t=localStorage.getItem('beta-floor-table');if(t&&!value('floor-table'))$<HTMLInputElement>('floor-table').value=t;}catch{}
  // fix16c (C16-21): after a lay is prepared the emptied form waits for the next lay; its empty required fields are
  // not marked red until the user works in the form again (the submit had marked every field as touched).
  // fix16c (C16-21): the browser draws the date box in the computer's own format (13-11-2026); the words beside it
  // use the app's format (13 Nov 2026), as every table does.
  {const d=$<HTMLInputElement>('floor-date');const words=document.createElement('small');words.className='date-words';words.id='floor-date-words';words.setAttribute('aria-hidden','true');d.insertAdjacentElement('afterend',words);const show=():void=>{words.textContent=d.value?dateText(d.value):'';};d.addEventListener('input',show);d.addEventListener('change',show);show();}
  function freshForm():void{const f=$('floor-prepare-form');f.classList.add('form-fresh');const done=()=>{f.classList.remove('form-fresh');f.removeEventListener('input',done);};f.addEventListener('input',done);}
  $('floor-prepare-form').onsubmit=e=>{e.preventDefault();$('floor-prepare-form').classList.remove('form-fresh');$('floor-prepare-error').textContent='';
    // fix13a (C13-39): a missing field is named next to the button and focused; the roll ticks stay.
    const missing=Array.from(findAll<HTMLInputElement>('#floor-prepare-form input[required]')).find(i=>!i.checkValidity());
    if(missing){const name=(missing.closest('label')?.textContent??missing.name??'this field').trim();$('floor-prepare-error').textContent=`Not prepared: ${missing.validity.valueMissing?`enter the ${name.toLowerCase()}`:`check the ${name.toLowerCase()}`}${missing.id==='floor-table'?' (for example T1)':''}. Your roll choices are kept.`;missing.focus();return;}
    try{localStorage.setItem('beta-floor-table',value('floor-table'));}catch{}
    void task(async()=>{try{const s=source();const start=value('floor-splice-start'),end=value('floor-splice-end');if(Boolean(start)!==Boolean(end))throw new Error('Enter both ends of the safe splice zone.');
    const ids=Array.from(findAll<HTMLInputElement>('[data-floor-roll]:checked'),e=>e.value);if(!ids.length)throw new Error('Choose the rolls for this lay. If none is listed, receive and inspect this colour in Rolls first.');
    const chosen=jobRolls.filter(r=>ids.includes(r.id));if(chosen.length)await store!.apply('sync_register',{rolls:chosen});
    await applyGuarded('prepare',{id:value('floor-lay-id'),order:value('floor-order'),colour:value('floor-colour'),date:value('floor-date'),table:value('floor-table'),job:s.job,marker:s.marker,plies:n('floor-plies'),end_allowance_mm:n('floor-end'),roll_ids:ids,splice_zones:start?[{start_m:n('floor-splice-start'),end_m:n('floor-splice-end')}]:[],splice_overlap_m:n('floor-overlap'),pieces_per_bundle:n('floor-bundle-size')});const id=value('floor-lay-id');clearSource=true;freshForm();renderLists();for(const s of ['floor-sheet-lay','floor-track-lay','floor-recut-lay'])$<HTMLSelectElement>(s).value=id;renderSheet();renderTracking();renderRecuts();void renderRollChoices();say(`${id} prepared. Review its lay sheet (Release files) before spreading. Choose the next lay above when you are ready.`);}
    catch(error){const text=prepareError(error);$('floor-prepare-error').textContent=text;throw new Error(text);}},$<HTMLButtonElement>('floor-prepare'));};
  for(const [id,kind] of [['floor-sheet','lay_sheet'],['floor-machine-csv','machine_csv'],['floor-machine-json','machine_json'],['floor-sticker-order','sticker_order'],['floor-tickets','tickets'],['floor-stickers','stickers']])click(id!,()=>exportFile(kind!,value('floor-sheet-lay')));
  click('floor-refresh',()=>{renderLists();say('Dashboard refreshed.');});$('floor-day').onchange=()=>void task(async()=>{dayChosen=true;renderDashboard();say('Date filter updated.');});
  click('floor-consumption',()=>exportFile('consumption'));click('floor-wip',()=>exportFile('wip'));click('floor-backup',()=>exportFile('backup'));
  $('floor-release-jump').onclick = () => $('floor-release-files').scrollIntoView({block:'start'});
  $('floor-void-scan').onclick = () => void task(async () => {
    const event_id = value('floor-correct-scan');
    if (!event_id) throw new Error('Choose an active ticket scan first.');
    const decision = await askDecision({title:'Void mistaken scan',text:'Use this only for an entry mistake. The original scan stays in Audit. Any completed kit issue affected by this ticket is reversed; sewn work must be corrected first.',yes:'Void scan'});
    if (!decision) return;
    await jobDb.execute({op:'floor',floor_op:'void_issue',data:{event_id,date:localDate(),...decision}});
    renderLists(); say('Mistaken scan voided. Use a fresh scan id when issuing the correct ticket.');
  });
  $('floor-line-correction').onsubmit = event => {
    event.preventDefault();
    void task(async () => {
      const decision = await askDecision({title:'Correct scan sewing line',text:'Correct the saved line. The ticket quantity stays the same and Audit keeps the original scan.',yes:'Save correction'});
      if (!decision) return;
      await jobDb.execute({op:'floor',floor_op:'correct_issue_line',data:{event_id:value('floor-correct-scan'),line:value('floor-correct-line'),...decision}});
      renderLists(); say('Sewing line corrected. The original scan and reason are in Audit.');
    });
  };
  $('floor-event-id').onchange = () => {
    const selected = $<HTMLSelectElement>('floor-event-id').selectedOptions[0];
    $<HTMLInputElement>('floor-event-quantity').value = selected?.dataset.quantity ?? '0';
    $<HTMLInputElement>('floor-event-date').value = selected?.dataset.date ?? localDate();
  };
  $('floor-event-correction').onsubmit = event => {
    event.preventDefault();
    void task(async () => {
      const decision = await askDecision({title:'Correct floor event', text:'Keep the original event and record this correction with your name and reason.', yes:'Save correction'});
      if (!decision) return;
      await jobDb.execute({op:'floor', floor_op:'correct_event', data:{id:value('floor-event-id'),quantity:n('floor-event-quantity'),date:value('floor-event-date'),...decision}});
      renderLists(); say('Floor event corrected. The original value and reason are in Audit.');
    });
  };
  $('floor-scan-form').onsubmit=e=>{e.preventDefault();$('floor-scan-feedback').textContent='';void task(async()=>{await issueScanFeedback(text=>{$('floor-scan-feedback').textContent=text;},()=>store!.apply<{added:boolean}>('issue',{payload:scannerPayload(value('floor-scan')),event_id:`ISSUE-${crypto.randomUUID()}`,date:value('floor-scan-date'),line:value('floor-line'),operator:value('floor-scan-operator')}));$<HTMLInputElement>('floor-scan').value='';renderLists();$('floor-scan').focus();say('Sewing issue checked and saved.');});};
  $('floor-restore').onchange=()=>{void (async()=>{if(working)return;if(!core)throw new Error('Wait for the floor engine before restoring a backup.');const file=$<HTMLInputElement>('floor-restore').files?.[0];if(!file)return;if(file.size>50_000_000)throw new Error('Backup exceeds 50 MB.');const candidate=makeStore(core);await candidate.restore(JSON.parse(await file.text()));store=candidate;ready=true;renderLists();say('Floor backup restored and checked.');})().catch(e=>say(String(e),true));};
  $('floor-manual-print').onclick=()=>{$<HTMLIFrameElement>('floor-manual-frame').contentWindow?.print();};
  $('floor-manual-save').onclick=()=>void selfContainedManual().then(html=>downloadFile(new Blob([html],{type:'text/html;charset=utf-8'}),'BETA-Cutting-Room-User-Manual.html')).catch(e=>say(String(e),true));
  function makeStore(c:FloorCore):JobFloorStore {return new JobFloorStore(c,jobDb);}
  // QA9-02: tell this window at once when another window changes the floor records.
  window.addEventListener('storage',event=>{if(event.key===FLOOR_STORAGE&&ready)say(STALE_WINDOW,true);});
  // Browser: the floor engine (0.9 MB compressed) loads when the Cutting floor opens (C11-70: not before Home, not in
  // the background). Desktop: at start, so project autosave always has the records.
  let floorLoading:Promise<void>|undefined;
  const loadFloor=():Promise<void>=>floorLoading??=(loadFloorCore().then(async c=>{
    if(!jobDb.source().ready)await new Promise<void>(resolve=>window.addEventListener('beta-jobdb',()=>resolve(),{once:true}));
    core=c;const candidate=makeStore(c);
    // fix14b: old floor records kept in this browser move into this browser's job database, never into a shared one,
    // not after the person chose the History import for them (C14-59), and with 0.8 widths corrected (C14-16).
    const raw=sharedJobDb()||legacyImportChosen()?null:localStorage.getItem(FLOOR_STORAGE);if(!jobDb.floorSnapshot() && pendingRestore!==undefined)await candidate.restore(pendingRestore);else if(!jobDb.floorSnapshot() && raw){const fixed=await repairWidths(JSON.parse(raw) as unknown,'Floor records kept by BETA 0.8');if(fixed!==null)await candidate.restore(fixed);}
    store=candidate;
    ready=true;renderLists();say('Ready. Floor records are saved on this device.');
  }).catch(e=>{ready=false;say(`Floor could not start: ${e instanceof Error?e.message:String(e)}. Saved records were not replaced.`,true);throw e;}));
  if(isDesktop())loadFloor();
  // Job-database lays change from other screens (Order, Bundles): keep the sources, tracking list and dashboard current.
  jobDb.onChange(()=>{if(ready&&!working){renderSources();renderTracking();renderDashboard();}});
  return {
    busy:()=>working,
    activate:async()=>{await loadFloor();renderSources();renderDashboard();},
    snapshot:()=>store?.get(),
    restore:async(state:unknown)=>{if(state==null)return;if(store){await store.restore(state);renderLists();}else pendingRestore=state;},
  };
}

