// One garment-shaped marker through the actual UI, with a bounded wait and Stop.
import {createServer} from 'node:http';
import {readFileSync,statSync,writeFileSync,mkdirSync} from 'node:fs';
import {join,resolve,extname,sep} from 'node:path';
import {pathToFileURL} from 'node:url';
const [rootArg,jobFile,out]=process.argv.slice(2),root=resolve(rootArg);mkdirSync(out,{recursive:true});
const server=createServer((req,res)=>{try{let f=resolve(root,'.'+new URL(req.url,'http://x').pathname);if(f!==root&&!f.startsWith(root+sep))throw Error();if(statSync(f).isDirectory())f=join(f,'index.html');res.setHeader('Content-Type',({'.html':'text/html','.js':'text/javascript','.wasm':'application/wasm','.css':'text/css','.json':'application/json'})[extname(f)]||'application/octet-stream');res.end(readFileSync(f));}catch{res.writeHead(404).end();}});
await new Promise(r=>server.listen(0,'127.0.0.1',r));
const origin=`http://127.0.0.1:${server.address().port}`;
const {chromium}=await import(pathToFileURL(process.env.BETA_QA_PLAYWRIGHT).href);
const browser=await chromium.launch({executablePath:process.env.BETA_QA_BROWSER,headless:true});
const p=await browser.newPage({viewport:{width:1600,height:900}}),result={errors:[]};
p.on('pageerror',e=>result.errors.push(e.message));
await p.addInitScript(()=>{const Native=window.Worker;let next=0;const heaps=new Map();window.qaWorkerHeapPeak=0;window.Worker=class extends Native{constructor(...args){super(...args);this.qaId=next++;this.addEventListener('message',event=>{const n=event.data?.progress?.memory_bytes;if(typeof n==='number'){heaps.set(this.qaId,n);window.qaWorkerHeapPeak=Math.max(window.qaWorkerHeapPeak,[...heaps.values()].reduce((a,b)=>a+b,0));}});}terminate(){heaps.delete(this.qaId);return super.terminate();}};});
try{
 await p.goto(origin);await p.waitForTimeout(1500);await p.goto(origin+'/?stress=garment#/marker');
 await p.locator('#open-file').setInputFiles(resolve(jobFile));await p.locator('#time').fill('2');
 await p.evaluate(()=>{window.qaFrames=0;window.qaStart=performance.now();window.qaLast=window.qaStart;window.qaMaxGap=0;const frame=()=>{const now=performance.now();window.qaMaxGap=Math.max(window.qaMaxGap,now-window.qaLast);window.qaLast=now;window.qaFrames++;window.qaRaf=requestAnimationFrame(frame);};frame();});
 await p.locator('#nest').click();
 await p.waitForTimeout(250);const inputStart=Date.now();await p.keyboard.press('Tab');await p.evaluate(()=>document.activeElement?.tagName);result.keyboard_probe_ms=Date.now()-inputStart;
 try{await p.waitForFunction(()=>!document.querySelector('#nest').disabled,null,{timeout:180000});}
 catch(e){result.limit=String(e);const stop=p.locator('#stop');if(await stop.count())await stop.click({timeout:5000}).catch(()=>{});}
 Object.assign(result,await p.evaluate(()=>{cancelAnimationFrame(window.qaRaf);return {frames:window.qaFrames,max_frame_gap_ms:window.qaMaxGap,elapsed_ms:performance.now()-window.qaStart,heap:performance.memory?.usedJSHeapSize,worker_heap_peak_bytes:window.qaWorkerHeapPeak,cores:document.querySelector('#mw-cores')?.textContent,text:document.body.innerText.slice(-18000)};}));
 // Read the autosaved working document and run the independent Rust validator.
 await p.waitForTimeout(1300); // Workspace debounce is 800 ms; validate the acknowledged idle snapshot.
 const checked=await p.evaluate(async()=>{
  const doc=await new Promise((resolve,reject)=>{const q=indexedDB.open('beta-cutting-room');q.onsuccess=()=>{const d=q.result,r=d.transaction('records').objectStore('records').get('marker-workspace');r.onsuccess=()=>{d.close();resolve(typeof r.result==='string'?JSON.parse(r.result):r.result);};r.onerror=()=>reject(r.error);};});
  if(!doc?.job||!doc.result)return null;
  const m=await import('/wasm/beta_marker_wasm.js');await m.default();return {placements:doc.result.placements.length,length:doc.result.length,efficiency:doc.result.efficiency,search:doc.result.search,validation:JSON.parse(m.validate(JSON.stringify(doc.job),JSON.stringify(doc.result)))};
 });
 result.checked=checked;
 if(checked?.placements!==500||!checked.validation?.ok)result.failure='The saved marker did not independently validate all 500 demanded copies.';
 await p.screenshot({path:join(out,'marker.png')});
}catch(e){result.failure=String(e);}finally{writeFileSync(join(out,'garment.json'),JSON.stringify(result,null,2));await browser.close();await new Promise(r=>server.close(r));if(result.failure||result.limit||result.errors.length)process.exitCode=1;}
