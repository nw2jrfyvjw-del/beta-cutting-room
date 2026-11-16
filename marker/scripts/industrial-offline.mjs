// Isolate service-worker acceptance from repeated document navigations in the other driver.
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const [origin,out]=process.argv.slice(2);
const {chromium}=await import(pathToFileURL(process.env.BETA_QA_PLAYWRIGHT).href);
const browser=await chromium.launch({executablePath:process.env.BETA_QA_BROWSER,headless:true});
const c=await browser.newContext(),p=await c.newPage(),results={errors:[],requests:[]};
p.on('pageerror',e=>results.errors.push(e.message));
p.on('requestfailed',r=>results.requests.push({url:r.url(),failure:r.failure()}));
try{
 await p.goto(origin);await p.waitForTimeout(1500);
 // Explicit preparation is recorded: this does not assert automatic registration timing.
 results.registration=await p.evaluate(async()=>{const r=await navigator.serviceWorker.register('/sw.js');return r.scope;});
 await p.waitForFunction(()=>!!navigator.serviceWorker.controller,null,{timeout:60000});
 results.cached=await p.evaluate(()=>caches.keys());
 await c.setOffline(true);await p.reload();await p.waitForSelector('body');
 results.title=await p.title();results.offline=await p.evaluate(async()=>{
  const m=await import('/wasm/beta_marker_wasm.js');await m.default();
  const j={format:'beta-marker.job/v1',name:'Offline',fabric:{width:1500},pieces:[{id:'p',name:'Panel',quantity:1,outline:[[0,0],[100,0],[100,100],[0,100]]}]};
  return {body:document.body.innerText.slice(0,1500),checks:JSON.parse(m.check_job(JSON.stringify(j)))};
 });
 await p.screenshot({path:join(out,'offline.png')});
}catch(e){results.failure=String(e);}finally{writeFileSync(join(out,'offline.json'),JSON.stringify(results,null,2));await c.close();await browser.close();if(results.failure||results.errors.length)process.exitCode=1;}
