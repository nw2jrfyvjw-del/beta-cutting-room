// Same environment as industrial-qa.mjs. All browser actions are headless.
import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
import {join,resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
const [origin,outArg]=process.argv.slice(2),out=resolve(outArg);mkdirSync(out,{recursive:true});
const {chromium}=await import(pathToFileURL(process.env.BETA_QA_PLAYWRIGHT).href);
const browser=await chromium.launch({executablePath:process.env.BETA_QA_BROWSER,headless:true});
const c=await browser.newContext({viewport:{width:1600,height:900}}),a=await c.newPage(),b=await c.newPage();
const results=[];const save=()=>writeFileSync(join(out,'recovery.json'),JSON.stringify(results,null,2));
const csv=readFileSync(join(out,'orders-3000.csv'),'utf8');
const starter=JSON.parse(readFileSync(new URL('../packages/marker-wasm/test/fixtures/pattern.doc.json',import.meta.url),'utf8'));
async function open(p,id){await p.bringToFront();console.log('open',id);await p.goto(origin);await p.waitForTimeout(1800);await p.goto(`${origin}/?recovery=${id}#/floor`);await p.waitForTimeout(1200);console.log('floor',id,p.url());await p.locator('[data-floor-page="imports"]').click();await p.waitForFunction(()=>document.querySelector('#floor-status').textContent.includes('ready'));}
async function intake(p,data){await p.bringToFront();await p.locator('#floor-import-file').setInputFiles({name:'orders.csv',mimeType:'text/csv',buffer:Buffer.from(data)});await p.waitForFunction(()=>!document.querySelector('#floor-import-commit').disabled);await p.locator('#floor-import-commit').click();await p.waitForTimeout(250);}
const state=p=>p.evaluate(()=>JSON.parse(localStorage.getItem('beta-floor-v1')??'null'));
try{
 await open(a,'A');await open(b,'B');
 await intake(a,csv);const afterA=await state(a);
 await intake(b,csv.split('\n')[0]+'\n1,OTHER,PO-OTHER,synthetic,Other,blue,M,1,2026-11-30');
 const afterB=await state(b);results.push({test:'two-tabs',afterA:afterA?.orders.length,afterB:afterB?.orders.length,retainedOriginal:afterB?.orders.some(x=>x.purchase_order==='PO-QA'),status:await b.locator('#floor-status').innerText()});save();
 // A real mutation with a simulated browser quota error. No physical storage is filled.
 await a.evaluate(()=>{window.qaSet=Storage.prototype.setItem;Storage.prototype.setItem=function(k,v){if(k==='beta-floor-v1')throw new DOMException('QA quota','QuotaExceededError');return window.qaSet.call(this,k,v);};});
 await intake(a,csv.split('\n')[0]+'\n1,QUOTA,PO-QUOTA,synthetic,Other,blue,M,1,2026-11-30');
 results.push({test:'storage-full',persistedQuota:(await state(a))?.orders.some(x=>x.purchase_order==='PO-QUOTA'),status:await a.locator('#floor-status').innerText()});save();
 await a.evaluate(()=>{Storage.prototype.setItem=window.qaSet;});
 // Fifty orders through actual review and import controls.
 const fifty=csv.split('\n')[0]+'\n'+Array.from({length:50},(_,i)=>`1,O${i},PO-${i},synthetic,Style-${i%3},navy,M,60,2026-11-30`).join('\n');
 await a.reload();await a.locator('[data-floor-page="imports"]').click();await a.waitForTimeout(1500);
 const t=Date.now();await intake(a,fifty);results.push({test:'50-orders-ui',ms:Date.now()-t,rows:(await state(a)).orders.length,domRows:await a.locator('#floor-orders tbody tr').count()});save();
 await a.screenshot({path:join(out,'50-orders.png'),fullPage:true});
 // Reload while only an import preview exists. Preview is not an accepted save.
 await a.locator('#floor-import-file').setInputFiles({name:'preview.csv',mimeType:'text/csv',buffer:Buffer.from(csv)});
 await a.waitForFunction(()=>!document.querySelector('#floor-import-commit').disabled);await a.reload();
 results.push({test:'reload-during-review',acceptedRows:(await state(a)).orders.length,previewLost:await a.locator('#floor-preview-result').innerText()===''});save();
 await a.goto(`${origin}/?recovery=rolls#/rolls`);await a.waitForTimeout(1200);
 const reg=JSON.parse(readFileSync(join(out,'rolls-30.json'),'utf8'));reg.rolls=Array.from({length:200},(_,i)=>({...reg.rolls[0],id:`R${i}`}));
 let start=Date.now();await a.locator('#roll-file').setInputFiles({name:'rolls.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(reg))});
 await a.waitForFunction(()=>document.querySelector('#roll-status').textContent.includes('200 rolls imported'));
 await a.locator('#inspect-rolls').click();await a.waitForSelector('#inspection-result table');
 results.push({test:'200-rolls-ui',ms:Date.now()-start,registerRows:await a.locator('#roll-table tbody tr').count(),inspectionRows:await a.locator('#inspection-result tbody tr').count()});save();
 const bundleState=await a.evaluate(async ({lay,starter,reg})=>{const m=await import('/wasm/beta_marker_cutroom_wasm.js');await m.default();const r=m.api_request('/api/cutroom/bundles',new TextEncoder().encode(JSON.stringify({lay,rules:{pieces_per_bundle:1,first_bundle:1,sticker_offset:0}})));try{const bundles=JSON.parse(new TextDecoder().decode(r.body));if(r.status!==200||bundles.length!==5000)throw Error('Bundle fixture failed');localStorage.setItem('beta-cutting-room-v1',JSON.stringify({document:starter,register:reg,bundles,ledger:[]}));return bundles.length;}finally{r.free();}},{lay:JSON.parse(readFileSync(join(out,'lay-5000.json'),'utf8')),starter,reg});
 start=Date.now();await a.goto(`${origin}/?recovery=bundles#/bundles`);await a.waitForSelector('#bundle-table tbody tr');
 results.push({test:'5000-bundles-ui',ms:Date.now()-start,engineBundles:bundleState,renderedRows:await a.locator('#bundle-table tbody tr').count(),heap:await a.evaluate(()=>performance.memory?.usedJSHeapSize)});save();
 await a.screenshot({path:join(out,'5000-bundles.png')});
 // Offline preparation/reload runs in industrial-offline.mjs, in a stable document.
}catch(e){results.push({error:String(e),url:a.url(),text:(await a.locator('body').innerText({timeout:1000}).catch(()=>'(unavailable)')).slice(0,5000)});save();await a.screenshot({path:join(out,'recovery-error.png'),timeout:1000}).catch(()=>{});}finally{await c.close();await browser.close();}
