// One short smoke session. Uses actual form handlers and Rust WASM, no API mocks.
import fixture from '../../../packages/marker-wasm/test/fixtures/cutting-room.json';
import {loadFloorCore,emptyFloor} from './floor-state';
import {jobDb} from './library/jobdb';
import {setCurrentOrder} from './library/context';
const $=id=>document.getElementById(id);
const pause=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const state=()=>({... (jobDb.floorSnapshot()??emptyFloor()),orders:jobDb.orders(),register:{rolls:jobDb.rolls()}});
const set=(id,value)=>{$(id).value=String(value);$(id).dispatchEvent(new Event('input',{bubbles:true}));};
async function until(check,label){await pause(0);for(let i=0;i<100;i++){if(check()&&!document.querySelector('#screen-8[aria-busy=true],#roll-status[aria-busy=true]'))return;await pause(50);}throw new Error(`${label}: ${$('floor-status')?.textContent||$('roll-status')?.textContent||$('inspection-result')?.textContent||document.body.innerText.slice(-1500)}`);}
async function upload(id,name,bytes,type='text/csv'){await until(()=>!!$(id),'file input '+id);const file=new File([bytes],name,{type});const transfer=new DataTransfer();transfer.items.add(file);$(id).files=transfer.files;$(id).dispatchEvent(new Event('change',{bubbles:true}));await pause(100);}
async function showScreen(index){document.querySelector('[data-screen="'+index+'"]').click();await until(()=>{const root=index===0?document.querySelector('.workspace'):$('screen-'+index);return root&&!root.hidden&&root.getClientRects().length;},'screen '+index);}
function click(id){$(id).click();}
function tab(key){document.querySelector(`[data-floor-page="${key}"]`).click();}
function submit(id){$(id).requestSubmit();}
function assert(condition,message){if(!condition)throw new Error(message);}

export async function runFloorSmoke(resumeIntake=false){
  assert(!state()?.lays?.length && (resumeIntake || !state()?.orders?.length),'Use a clean, dedicated smoke-test origin. Existing floor records were not cleared.');
  await showScreen(8);
  await until(()=>!$('floor-status').textContent.includes('Loading')&&!$('floor-status').classList.contains('floor-error'),'floor engine');
  const core=await loadFloorCore();tab('imports');
  const orders=core.request('template',emptyFloor(),{kind:'orders',format:'csv'}).download;
  await upload('floor-import-file','orders.csv',new Uint8Array(orders.bytes));
  await until(()=>!$('floor-import-commit').disabled,'order preview');click('floor-import-commit');
  await until(()=>state()?.orders.length===1,'order commit');click('floor-import-commit');
  await until(()=>$('floor-status').textContent.includes('already in the job database'),'order replay refusal');
  assert(state().orders.length===1,'Order replay duplicated a row.');
  setCurrentOrder(jobDb.orders()[0].id);
  set('floor-import-kind','rolls');$('floor-import-kind').dispatchEvent(new Event('change'));
  const rolls=core.request('template',emptyFloor(),{kind:'rolls',format:'xlsx'}).download;
  await upload('floor-import-file','rolls.xlsx',new Uint8Array(rolls.bytes),'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');
  await until(()=>!$('floor-import-commit').disabled,'Excel roll preview');click('floor-import-commit');
  await until(()=>state()?.register.rolls.length===1,'roll commit');
  click('floor-send-rolls');assert(!document.getElementById('screen-6').hidden,'Roll hand-off failed.');
  await until(()=>!!$('inspect-rolls')&&!$('inspect-rolls').disabled&&$('roll-table')?.textContent.includes('R1'),'received roll ready to inspect');
  click('inspect-rolls');await until(()=>$('inspection-result').textContent.includes('PASS'),'received roll inspection');
  const intake={orders:jobDb.orders().length,rolls:jobDb.rolls().length};
  const arithmetic=core.request('prepare',{...emptyFloor(),register:fixture.register},{id:'ARITHMETIC',order:'PO1',colour:'Blue',date:'2026-10-19',table:'T1',job:fixture.job,marker:fixture.result,plies:2,end_allowance_mm:10,roll_ids:fixture.register.rolls.map(r=>r.id),splice_zones:[],splice_overlap_m:0,pieces_per_bundle:50});
  assert(Math.abs(arithmetic.state.lays[0].spread.total_used_m-0.082)<1e-9,'End allowances were counted incorrectly.');
  // Production release now requires a saved planned lay. Use the real synthetic sample plan.
  // The empty-origin assertion above protects any existing work from this fixture replacement.
  await jobDb.openSample();
  await showScreen(8);tab('spreading');
  await until(()=>!!$('floor-source').querySelector('option[value="job:L-004"]'),'saved planned lay');
  $('floor-source').value='job:L-004';$('floor-source').dispatchEvent(new Event('change',{bubbles:true}));
  set('floor-table','T1');
  await until(()=>!!document.querySelector('[data-floor-roll]:not(:disabled)'),'planned roll choices');
  document.querySelectorAll('[data-floor-roll]:not(:disabled)').forEach(e=>{if(!e.checked)e.click();});submit('floor-prepare-form');
  const activeLay=()=>state().lays.find(l=>l.id==='L-004');
  await until(()=>!!activeLay(),'prepare planned lay');
  click('floor-sheet');await pause(200);click('floor-machine-csv');await pause(200);click('floor-tickets');await pause(200);
  tab('tracking');$('floor-track-lay').value='L-004';$('floor-track-lay').dispatchEvent(new Event('change',{bubbles:true}));await until(()=>!!document.querySelector('[data-actual-roll]'),'measured roll controls');document.querySelectorAll('[data-actual-roll]').forEach((e,i)=>{const used=/planned use ([0-9.]+)/.exec(e.textContent)[1];set('floor-issued-'+i,used);set('floor-returned-'+i,0);});set('floor-track-operator','Smoke operator');submit('floor-transition-form');
  await until(()=>activeLay().status==='spread','spread status');set('floor-track-operator','Smoke operator');submit('floor-transition-form');
  await until(()=>activeLay().status==='cut','cut status');
  tab('recuts');set('floor-damage-reason','Synthetic knife-damage test');submit('floor-damage-form');
  await until(()=>activeLay().damage.length===1,'damage');click('floor-schedule');
  await until(()=>activeLay().recuts.length===1,'schedule replacement');
  assert(activeLay().recuts[0].job.pieces[0].quantity===1,'Replacement job has the wrong demand.');
  tab('tracking');set('floor-track-operator','Smoke operator');submit('floor-transition-form');
  await until(()=>activeLay().status==='bundled','bundled status');
  tab('sewing');const issuesBefore=state().issues.length,b=activeLay().bundles[0];
  const payload={v:1,s:b.style,o:b.order,z:b.size,c:b.colour,l:b.lay,h:b.shade_group,part:b.piece_id,m:b.stickers[0].piece.mirrored,b:b.number,p:b.plies,q:b.stickers.length};
  set('floor-scan-operator','Smoke operator');set('floor-scan-date','2026-10-19');set('floor-scan',JSON.stringify(payload));submit('floor-scan-form');
  await until(()=>state().issues.length===issuesBefore+1,'sewing scan');set('floor-scan',JSON.stringify(payload));submit('floor-scan-form');
  await until(()=>$('floor-scan-feedback').textContent.includes('Already issued'),'duplicate scan');assert(state().issues.length===issuesBefore+1,'Repeated scan increased WIP.');
  const priorLine=$('floor-line').value;set('floor-line',priorLine==='LINE-1'?'LINE-2':'LINE-1');
  set('floor-scan',JSON.stringify(payload));submit('floor-scan-form');
  await until(()=>!$('screen-8')?.hasAttribute('aria-busy'),'conflicting sewing line');
  assert(!$('floor-scan-feedback').textContent.includes('Already issued'),'Stale duplicate message survived a refused transfer.');
  assert(state().issues.length===issuesBefore+1,'Refused transfer changed WIP.');set('floor-line',priorLine);
  click('floor-wip');await pause(200);tab('dashboard');set('floor-day','2026-10-19');click('floor-refresh');
  const output={intake,arithmetic_used_m:arithmetic.state.lays[0].spread.total_used_m,lays:state().lays.length,orders:state().orders.length,rolls:state().register.rolls.length,used_m:activeLay().spread.total_used_m,issues:state().issues.length,recuts:activeLay().recuts.length,wasmResources:performance.getEntriesByType('resource').filter(r=>r.name.includes('beta_marker_floor')).length,viewport:{width:innerWidth,scrollWidth:document.documentElement.scrollWidth}};
  window.__floorSmoke=output;return output;
}

export async function checkFloorManual(){
  // fix16c: the manual loads when its tab is first shown (one file for the website, Help and this tab).
  tab('manual');for(let i=0;i<200&&!($('floor-manual-frame').contentDocument?.querySelectorAll('h2').length>=13);i++)await pause(50);
  const doc=$('floor-manual-frame').contentDocument;assert(doc?.querySelectorAll('h2').length>=13,'Printable manual is incomplete.');assert(!doc.querySelector('script'),'Manual must remain self-contained and script free.');
  return {manualSections:doc.querySelectorAll('h2').length,manualTitle:doc.title,viewport:{width:innerWidth,scrollWidth:document.documentElement.scrollWidth}};
}
