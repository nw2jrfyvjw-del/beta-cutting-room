// Actual production actions from a validated 3-style/3-colour/5-size/2-fabric/30-roll project.
// Args: loopback-origin evidence-directory. Geometry is from original BETA blocks, not vendor files.
import {mkdirSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const [origin,out]=process.argv.slice(2);mkdirSync(out,{recursive:true});
const {chromium}=await import(pathToFileURL(process.env.BETA_QA_PLAYWRIGHT).href);
const browser=await chromium.launch({executablePath:process.env.BETA_QA_BROWSER,headless:true});
const p=await browser.newPage({viewport:{width:1600,height:900}});p.setDefaultTimeout(60000);
const result={steps:[],errors:[]};p.on('pageerror',e=>result.errors.push(e.message));
const save=()=>writeFileSync(join(out,'linked-journey.json'),JSON.stringify(result,null,2));
async function step(name,fn){try{result.steps.push({name,...await fn()});}catch(e){result.steps.push({name,error:String(e)});}save();console.log(JSON.stringify(result.steps.at(-1)));}
const dom=(id,value)=>p.evaluate(([id,value])=>{const e=document.getElementById(id);if(!e)throw Error(id);e.value=String(value);e.dispatchEvent(new Event('input',{bubbles:true}));e.dispatchEvent(new Event('change',{bubbles:true}));},[id,value]);
const click=id=>p.evaluate(id=>{const e=document.getElementById(id);if(!e)throw Error(id);e.click();},id);
async function go(route){await p.evaluate(route=>{location.hash='#/'+route;},route);await p.waitForTimeout(300);}
async function snapshot(){return p.evaluate(()=>new Promise(resolve=>{const q=indexedDB.open('beta-jobdb');q.onsuccess=()=>{const d=q.result,s=d.transaction('project').objectStore('project'),r=s.get('journal');r.onsuccess=()=>{if(r.result){resolve(r.result);d.close();}else{const b=s.get('snapshot');b.onsuccess=()=>{resolve(b.result);d.close();};}};};}));}
const floor=async()=> (await snapshot())?.floor ?? p.evaluate(()=>JSON.parse(localStorage.getItem('beta-floor-v1')??'null'));
let fixture,productionLayIndex=0;
try{
 await p.goto(origin);await p.waitForFunction(()=>document.querySelector('#sb-source')&&!/starting/i.test(document.querySelector('#sb-source').textContent));
 fixture=await p.evaluate(async()=>{
  const m=await import('/wasm/beta_marker_jobdb.js');await m.default();const req=(project,command)=>JSON.parse(m.jobdb_request(JSON.stringify({project,command,user:'qa9',now:Date.now()})));
  const seed=req({schema_version:1,revision:0,name:'QA',records:{}},{op:'open_sample'}).project;
  const project={schema_version:1,revision:0,name:'QA 3000 garment order run',records:{}};
  const sizes=['S','M','L','XL','XXL'],colours=['Navy','Red','White'];let n=0;
  for(let i=0;i<3;i++){
   const style=structuredClone(seed.records[i===1?'polo':'tee']);style.id='qa-style-'+i;style.data.name=['QA T-shirt','QA Polo','QA T-shirt variant'][i];project.records[style.id]=style;
   const order=structuredClone(seed.records.order0);order.id='qa-order-'+i;order.status='confirmed';order.data.po_number='QA-PO-'+i;order.data.style_id=style.id;order.data.buyer_ref='Synthetic acceptance buyer';
   order.data.quantities=colours.flatMap((colour,c)=>sizes.map((size,s)=>({colour,size,quantity:[40,60,100,80,c===2?54:53][s]})));
   for(let f=0;f<2;f++)order.data.fabric_groups[f].id=`qa-fabric-${i}-${f}`;
   project.records[order.id]=order;
   for(let f=0;f<2;f++)for(let z=0;z<5;z++){
    const r=structuredClone(Object.values(seed.records).find(r=>r.kind==='roll'));r.id='qa-roll-'+n++;r.status='available';r.data.fabric_group_id=order.data.fabric_groups[f].id;r.data.colour=colours[z%3];r.data.roll={...r.data.roll,id:r.id,lot:`QA-L${i}-${f}-${z%3}`,dye_lot:colours[z%3],shade_group:'A',ticket_length_m:120,measured_length_m:120,usable_width_mm:order.data.fabric_groups[f].width_mm,shrinkage:{length_pct:0,width_pct:0},defects:[]};project.records[r.id]=r;
   }
  }
  const checked=req(project,{op:'validate'}).project;const job=structuredClone(seed.records.marker0.data.result.job);job.name='QA main T-shirt';
  return {project:checked,job,register:{rolls:Object.values(checked.records).filter(r=>r.kind==='roll').map(r=>r.data.roll)}};
 });
 writeFileSync(join(out,'fixture.json'),JSON.stringify(fixture,null,2));
 await step('open-3000-garment-project',async()=>{
  const backup={format:'beta-cutting-room.backup/v1',saved_at:new Date().toISOString(),local:{},records:{},job_database:fixture.project};p.once('dialog',d=>d.accept());await p.setInputFiles('#backup-restore',{name:'qa-project.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(backup))});await p.waitForTimeout(1000);await p.waitForFunction(()=>/3,000/.test(document.querySelector('#home-kpis')?.textContent??''));const db=await snapshot();return {styles:Object.values(db.records).filter(r=>r.kind==='style').length,orders:Object.values(db.records).filter(r=>r.kind==='order').length,rolls:Object.values(db.records).filter(r=>r.kind==='roll').length,revision:db.revision};
 });
 await step('nest-and-approve',async()=>{await go('marker');await p.setInputFiles('#open-file',{name:'qa.job.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(fixture.job))});await dom('time',2);await click('nest');await p.waitForFunction(()=>!document.querySelector('#nest').disabled,null,{timeout:120000});await p.evaluate(()=>window.__betaCommand('marker.save-job'));await p.waitForSelector('#ms-dialog[open]');await p.selectOption('#ms-order','qa-order-0');await p.selectOption('#ms-fabric','qa-fabric-0-0');await p.fill('#ms-name','QA-MAIN-001');await p.check('#ms-approved');await click('ms-save');await p.waitForFunction(()=>!/saving/i.test(document.querySelector('#message').textContent)&&/approved|saved/.test(document.querySelector('#message').textContent));const db=await snapshot();return {markers:Object.values(db.records).filter(r=>r.kind==='marker').map(r=>({id:r.id,status:r.status,name:r.data.name})),message:await p.locator('#message').innerText()};});
 await step('cut-plan-from-order',async()=>{await go('order/qa-order-0');await p.locator('[data-order-plan]').click();await p.waitForSelector('#plan-order-colour');await p.selectOption('#plan-order-colour','Navy');await click('plan-order-fill');await dom('max-plies',10);await dom('max-garments',5);await dom('plan-time',0.3);await dom('end-allowance',10);await click('make-plan');await p.waitForSelector('#plan-result table',{timeout:180000});const db=await snapshot();productionLayIndex=Object.values(db.records).find(r=>r.kind==='cut_plan')?.data.legacy_v2?.lays.findIndex(l=>Object.values(l.ratio).length===5&&Object.values(l.ratio).every(n=>n===1))??0;if(productionLayIndex<0)productionLayIndex=0;return {plan:(await p.locator('#plan-result').innerText()).slice(0,2400),canonicalPlans:Object.values(db.records).filter(r=>r.kind==='cut_plan').length,canonicalLays:Object.values(db.records).filter(r=>r.kind==='lay').length,revision:db.revision};});
 await step('inspect-rolls-and-spread',async()=>{await go('rolls');await p.setInputFiles('#roll-file',{name:'qa-rolls.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(fixture.register))});await p.waitForFunction(()=>/30 rolls imported/.test(document.querySelector('#roll-status').textContent));await click('inspect-rolls');await p.waitForSelector('#inspection-result table');await dom('spread-source-select','plan');await click('spread-rolls');await p.waitForFunction(()=>/allocated|shortage|must|first|Choose/i.test(document.querySelector('#spread-status').textContent),null,{timeout:90000});return {status:await p.locator('#spread-status').innerText(),spread:(await p.locator('#spread-result').innerText()).slice(0,1000)};});
 await step('release-new-floor-lay',async()=>{await go('floor');await p.waitForFunction(()=>/Ready|ready/.test(document.querySelector('#floor-status').textContent));await p.locator('[data-floor-page="imports"]').click();await click('floor-use-rolls');await p.waitForFunction(()=>/copied/.test(document.querySelector('#floor-status').textContent));await p.locator('[data-floor-page="spreading"]').click();await dom('floor-source',String(productionLayIndex));await dom('floor-lay-id','QA9-P5-LAY');await dom('floor-order','QA-PO-0');await dom('floor-colour','Navy');await p.evaluate(()=>{for(const e of document.querySelectorAll('[data-floor-roll]'))e.checked=['qa-roll-0','qa-roll-3'].includes(e.value);document.querySelector('#floor-prepare-form').requestSubmit();});await p.waitForFunction(()=>!document.querySelector('#screen-8').hasAttribute('aria-busy'));const state=await floor();return {status:await p.locator('#floor-status').innerText(),lays:state?.lays.map(l=>({id:l.id,status:l.status}))};});
 await step('spread-cut-bundle-issue',async()=>{
  await p.locator('[data-floor-page="tracking"]').click();await p.selectOption('#floor-track-lay','QA9-P5-LAY');await p.waitForTimeout(300);
  const state=await floor(),lay=state.lays.find(l=>l.id==='QA9-P5-LAY');let i=0;for(const r of lay.spread.rolls.filter(r=>r.opened)){await dom('floor-issued-'+i,r.used_m);await dom('floor-returned-'+i,0);i++;}
  for(let k=0;k<3;k++){await dom('floor-track-operator','QA operator');await p.evaluate(()=>document.querySelector('#floor-transition-form').requestSubmit());await p.waitForFunction(()=>!document.querySelector('#screen-8').hasAttribute('aria-busy'));}
  await p.locator('[data-floor-page="sewing"]').click();const cut=(await floor()).lays.find(l=>l.id==='QA9-P5-LAY');await dom('floor-line','QA-LINE');await dom('floor-scan-operator','QA operator');
  for(const b of cut.bundles){const payload={v:1,s:b.style,o:b.order,z:b.size,c:b.colour,l:b.lay,h:b.shade_group,part:b.piece_id,m:b.stickers[0].piece.mirrored,b:b.number,p:b.plies,q:b.stickers.length};await dom('floor-scan',JSON.stringify(payload));await p.evaluate(()=>document.querySelector('#floor-scan-form').requestSubmit());await p.waitForFunction(()=>!document.querySelector('#screen-8').hasAttribute('aria-busy'));}
  const db=await snapshot(),done=await floor();return {floorLays:done.lays.length,floorStatus:done.lays[0].status,physicalBundles:cut.bundles.length,issues:done.issues.length,canonicalKinds:Object.values(db.records).reduce((a,r)=>(a[r.kind]=(a[r.kind]??0)+1,a),{}),revision:db.revision};
 });
 await step('order-report-after-cut',async()=>{await go('reports');await p.selectOption('#pack-order','qa-order-0');await p.screenshot({path:join(out,'order-report.png'),fullPage:true});return {report:(await p.locator('#pack-body').innerText()).slice(0,3500)};});
 const canonical=await snapshot(),kinds=Object.values(canonical.records).reduce((a,r)=>(a[r.kind]=(a[r.kind]??0)+1,a),{});
 result.canonicalProductionLinked=Boolean(kinds.cut_plan&&kinds.lay&&kinds.bundle&&kinds.floor_record);
}finally{save();await browser.close();if(result.steps.some(s=>s.error)||result.canonicalProductionLinked===false)process.exitCode=1;}
