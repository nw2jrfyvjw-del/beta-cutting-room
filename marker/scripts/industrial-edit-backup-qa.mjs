// Verify real accepted quantity edits and non-destructive backup rejection through the app UI.
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const [origin,out]=process.argv.slice(2);mkdirSync(out,{recursive:true});
const {chromium}=await import(pathToFileURL(process.env.BETA_QA_PLAYWRIGHT).href);
const browser=await chromium.launch({executablePath:process.env.BETA_QA_BROWSER,headless:true});
const results=[];
async function page(){const p=await browser.newPage();await p.goto(origin);await p.waitForFunction(()=>document.querySelector('#sb-source')&&!/starting/i.test(document.querySelector('#sb-source').textContent));return p;}
try{
 const p=await page();
 await p.evaluate(()=>window.__betaCommand('sample.open'));await p.waitForFunction(()=>/Sample factory/.test(document.querySelector('#sb-source')?.textContent??''));
 await p.goto(origin+'/?case=rapid#/order/order0');await p.waitForSelector('[data-qty-colour]');
 const fields=await p.evaluate(()=>{const es=[...document.querySelectorAll('[data-qty-colour]')].slice(0,2);const fields=es.map(e=>({colour:e.dataset.qtyColour,size:e.dataset.qtySize,expected:Number(e.value)+1}));es.forEach((e,i)=>{e.value=String(fields[i].expected);e.dispatchEvent(new Event('change',{bubbles:true}));});return fields;});
 await p.waitForTimeout(1200);
 const saved=await p.evaluate(()=>new Promise(resolve=>{const q=indexedDB.open('beta-jobdb');q.onsuccess=()=>{const d=q.result,s=d.transaction('project').objectStore('project'),r=s.get('journal');r.onsuccess=()=>{if(r.result){d.close();resolve(r.result);}else{const b=s.get('snapshot');b.onsuccess=()=>{d.close();resolve(b.result);};}};};}));
 const cells=fields.map(f=>({...f,actual:saved.records.order0.data.quantities.find(q=>q.colour===f.colour&&q.size===f.size).quantity}));results.push({name:'rapid-quantity-edits',revision:saved.revision,cells,passed:cells.every(c=>c.actual===c.expected)});await p.close();
 const q=await page();
 await q.evaluate(()=>localStorage.setItem('beta-floor-v1',JSON.stringify({version:1,orders:[{external_id:'KEEP',purchase_order:'KEEP-PO',buyer:'QA',style:'Tee',colour:'Navy',size:'M',quantity:7,due_date:'2026-11-30'}],register:{rolls:[]},lays:[],issues:[]})));
 await q.reload();await q.waitForSelector('#backup-restore',{state:'attached'});
 const backup={format:'beta-cutting-room.backup/v1',saved_at:new Date().toISOString(),local:{'beta-floor-v1':JSON.stringify({version:1,orders:[],register:{rolls:[]},lays:[],issues:[]})},records:{},job_database:{schema_version:999,revision:0,name:'Invalid',records:{}}};
 q.once('dialog',d=>d.accept());await q.setInputFiles('#backup-restore',{name:'invalid.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(backup))});await q.waitForTimeout(1000);
 const rejected=await q.evaluate(()=>({floor:JSON.parse(localStorage.getItem('beta-floor-v1')),message:document.querySelector('#message')?.textContent}));results.push({name:'invalid-project-before-legacy-write',...rejected,passed:rejected.floor.orders.length===1&&rejected.floor.orders[0].quantity===7&&/Unsupported project schema/.test(rejected.message)});
 if(process.env.BETA_QA_LEGACY_BACKUP){
  const bytes=readFileSync(process.env.BETA_QA_LEGACY_BACKUP),old=JSON.parse(bytes.toString('utf8')),expected=JSON.parse(old.local['beta-floor-v1']);
  q.once('dialog',d=>d.accept());await q.setInputFiles('#backup-restore',{name:'legacy-0.8.json',mimeType:'application/json',buffer:bytes});await q.waitForTimeout(1500);await q.evaluate(()=>{location.hash='#/floor';});await q.waitForFunction(()=>/Ready|ready/.test(document.querySelector('#floor-status')?.textContent??''));
  const actual=await q.evaluate(()=>JSON.parse(localStorage.getItem('beta-floor-v1')));results.push({name:'legacy-0.8-whole-app-backup',expectedLays:expected.lays.length,lays:actual.lays.length,expectedRolls:expected.register.rolls.length,rolls:actual.register.rolls.length,passed:actual.lays.length===expected.lays.length&&actual.register.rolls.length===expected.register.rolls.length});
 }
 await q.close();
}catch(e){results.push({error:String(e),passed:false});}finally{writeFileSync(join(out,'edit-backup.json'),JSON.stringify(results,null,2));console.log(JSON.stringify(results));await browser.close();if(results.some(r=>!r.passed))process.exitCode=1;}
