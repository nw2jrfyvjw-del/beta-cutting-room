// Original synthetic acceptance fixtures. No vendor or factory data.
// BETA_QA_PLAYWRIGHT: path to playwright-core/index.mjs; BETA_QA_BROWSER: browser exe.
// node industrial-qa.mjs <origin> <evidence-folder>
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
const [origin, outArg] = process.argv.slice(2), out = resolve(outArg);
mkdirSync(out, {recursive:true});
const { chromium } = await import(pathToFileURL(process.env.BETA_QA_PLAYWRIGHT).href);
const browser = await chromium.launch({executablePath:process.env.BETA_QA_BROWSER,headless:true});
const context = await browser.newContext({viewport:{width:1600,height:900}});
const page = await context.newPage(); page.setDefaultTimeout(60000);
const results = {errors:[],steps:[],screens:[],resources:[]};
page.on('pageerror',e=>results.errors.push(e.message));
const save = () => writeFileSync(join(out,'industrial.json'),JSON.stringify(results,null,2));
const fixtureJob = {format:'beta-marker.job/v1',name:'QA original rectangles',fabric:{width:1500},spacing:{piece_gap:2,edge_gap:5},pieces:[{id:'panel',name:'Panel',size:'M',quantity:500,mirror_quantity:0,outline:[[0,0],[100,0],[100,100],[0,100]],rotation:'fixed'}]};
const rolls = n => ({rolls:Array.from({length:n},(_,i)=>({id:`R${i+1}`,lot:'SYNTHETIC',dye_lot:'navy',shade_group:'A',ticket_length_m:100,measured_length_m:100,usable_width_mm:1500,shrinkage:{length_pct:0,width_pct:0},defects:[]}))});
const sizes=['S','M','L','XL','XXL'], colours=['navy','red','white'];
const rows=[];
for(let style=1;style<=3;style++)for(let c=0;c<3;c++)for(let s=0;s<5;s++)rows.push(`1,S${style}-C${c}-${sizes[s]},PO-QA,synthetic,Style-${style},${colours[c]},${sizes[s]},${[40,60,100,80,c===2?54:53][s]},2026-11-30`);
const header='schema_version,external_id,purchase_order,buyer,style,colour,size,quantity,due_date\n';
writeFileSync(join(out,'orders-3000.csv'),header+rows.join('\n'));
writeFileSync(join(out,'rolls-30.json'),JSON.stringify(rolls(30)));
writeFileSync(join(out,'marker-500.job.json'),JSON.stringify(fixtureJob));
const lay={id:'L5000',style:'Style-1',order:'PO-QA',colour:'navy',plies:[{first:1,last:100,shade_group:'A'}],parts:Array.from({length:50},(_,i)=>({piece_id:`part-${i}`,size:'M',garment:0,slot:0,mirrored:false}))};
writeFileSync(join(out,'lay-5000.json'),JSON.stringify(lay));
async function step(name,fn){const start=Date.now();try{results.steps.push({name,...await fn(),ms:Date.now()-start});}catch(e){results.steps.push({name,error:String(e),ms:Date.now()-start});} save();console.log(name,JSON.stringify(results.steps.at(-1)));}
try{
 await page.goto(origin,{waitUntil:'load',timeout:120000});
 for(const route of ['home','marker','cut-plan','rolls','floor','bundles','reports','style','quick']){
  await page.goto(`${origin}/?qa=${route}#/${route}`,{waitUntil:'load'});
  await page.waitForTimeout(1200);
  results.screens.push({route,text:(await page.locator('body').innerText()).slice(0,18000),fields:await page.locator('input,select').evaluateAll(es=>es.map(e=>({id:e.id,value:e.value,type:e.type})))});
  await page.screenshot({path:join(out,`${route}.png`),fullPage:true}); save();
 }
 await page.goto(`${origin}/?qa=stress#/marker`,{waitUntil:'load'});
 await step('browser-engine-stress',()=>page.evaluate(async ({job,register,lay,csv})=>{
  const t=performance.now(), m=await import('/wasm/beta_marker_wasm.js'); const raw=await m.default();
  const cut=await import('/wasm/beta_marker_cutroom_wasm.js'); const cr=await cut.default();
  const floor=await import('/wasm/beta_marker_floor.js'); const fr=await floor.default();
  const enc=new TextEncoder(),dec=new TextDecoder();const times={};
  const measured=(name,fn)=>{const start=performance.now();const value=fn();times[name]=performance.now()-start;return value;};
  const request=(url,data)=>{const r=cut.api_request(url,enc.encode(JSON.stringify(data)));try{return {status:r.status,data:JSON.parse(dec.decode(r.body))};}finally{r.free();}};
  const inspection=measured('rolls200_ms',()=>request('/api/roll/inspect',{register}));
  const bundles=measured('bundles5000_ms',()=>request('/api/cutroom/bundles',{lay,rules:{pieces_per_bundle:1,first_bundle:1,sticker_offset:0}}));
  const imported=measured('order3000_ms',()=>JSON.parse(floor.floor_request(JSON.stringify({op:'import',data:{kind:'orders',format:'csv',bytes:[...enc.encode(csv)]}}))));
  localStorage.setItem('beta-floor-v1',JSON.stringify(imported.state));
  // Ten MB with valid geometry and comment padding tests bytes/parsing, not complex geometry.
  const dxf='0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n1\n90\n4\n70\n1\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n10\n0\n20\n100\n0\nENDSEC\n'+('999\n'+'x'.repeat(94)+'\n').repeat(105920)+'0\nEOF\n';
  let dxfResult;try{dxfResult=measured('dxf10MB_ms',()=>JSON.parse(m.import_dxf(enc.encode(dxf),'{}')));}catch(e){dxfResult={error:String(e)};}
  if(inspection.status!==200||bundles.status!==200||bundles.data.length!==5000||imported.state.orders.length!==45||dxfResult.pieces?.length!==1)throw new Error('Synthetic stress count failed');
  return {times,orderLines:imported.state.orders.length,garments:imported.state.orders.reduce((s,r)=>s+r.quantity,0),rollsStatus:inspection.status,rollsCount:inspection.data.inspection.rolls.length,bundlesStatus:bundles.status,bundles:bundles.data.length,dxfBytes:enc.encode(dxf).length,dxfPieces:dxfResult.pieces?.length,dxfError:dxfResult.error,wasmMemory:{marker:raw.memory.buffer.byteLength,cutroom:cr.memory.buffer.byteLength,floor:fr.memory.buffer.byteLength},elapsed_ms:performance.now()-t};
 },{job:fixtureJob,register:rolls(200),lay,csv:header+rows.join('\n')}));
 await step('floor-import-reload',async()=>{
  await page.goto(`${origin}/?qa=reload#/floor`,{waitUntil:'load'});await page.waitForTimeout(1500);
  await page.screenshot({path:join(out,'floor-order-import.png'),fullPage:true});
  return await page.evaluate(()=>({savedLines:JSON.parse(localStorage.getItem('beta-floor-v1')).orders.length,text:document.body.innerText.slice(0,18000)}));
 });
 await step('marker500-ui',async()=>{
  await page.goto(`${origin}/?qa=500#/marker`,{waitUntil:'load'});
  await page.locator('#open-file').setInputFiles(join(out,'marker-500.job.json'));
  await page.locator('#time').fill('2');
  await page.evaluate(()=>{window.qaFrames=0;window.qaStart=performance.now();window.qaFrame=()=>{window.qaFrames++;window.qaRaf=requestAnimationFrame(window.qaFrame);};window.qaFrame();});
  await page.locator('#nest').click();
  await page.waitForFunction(()=>!document.querySelector('#nest').disabled,{timeout:240000});
  const info=await page.evaluate(()=>{cancelAnimationFrame(window.qaRaf);return {frames:window.qaFrames,elapsed_ms:performance.now()-window.qaStart,text:document.body.innerText.slice(-16000),heap:performance.memory?.usedJSHeapSize};});
  await page.screenshot({path:join(out,'marker500.png'),fullPage:true});return info;
 });
 await step('marker-reload',async()=>{await page.reload();await page.waitForTimeout(800);return {text:(await page.locator('body').innerText()).slice(-12000)};});
}finally{save();await browser.close();if(results.errors.length||results.steps.some(s=>s.error))process.exitCode=1;}
