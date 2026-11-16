import {randomUUID} from 'node:crypto';
import {resolve} from 'node:path';
import {sourceFingerprint,profileSettings} from './readiness-evidence.mjs';
import {readyScreen} from './ready-screen.mjs';
// Cold slow-link, unthrottled localhost, and a new browser process with an offline-warmed profile.
import {mkdirSync,writeFileSync,readFileSync,existsSync} from 'node:fs';
import {cpus,totalmem,platform,release} from 'node:os';
import {launch} from './cdp2.mjs';
import {serve} from './serve.mjs';
const [app,out,onlyMode,onlyCondition]=process.argv.slice(2);mkdirSync(out,{recursive:true});
const runId=randomUUID(),buildFile=app+'/build-source.json',source=existsSync(buildFile)?JSON.parse(readFileSync(buildFile)).sourceFingerprint:sourceFingerprint(resolve(app,'../../..')).sha256;
const counters=()=>cpus().reduce((r,c)=>({idle:r.idle+c.times.idle,total:r.total+Object.values(c.times).reduce((a,b)=>a+b,0)}),{idle:0,total:0});
const slow={bps:200000,latency:150},mount='/beta-cutting-room/app/';
const budgetFile=app+'/startup-budget.json',budget=existsSync(budgetFile)?JSON.parse(readFileSync(budgetFile)):null;
const manifestFile=app+'/precache.json',artifactDigests=existsSync(manifestFile)?JSON.parse(readFileSync(manifestFile)).digests??null:null;
async function ready(b,url,mode){
 await b.send('Page.navigate',{url});
 await b.until("document.querySelector('#mc-shop, #sb-source, #shop-calc, [data-garment]')",'chooser or selected mode',180000);
 if(await b.eval("!!document.querySelector('#mc-shop')")){const p=await b.box(mode==='shop'?'#mc-shop':'#mc-factory');if(mode==='shop')await b.tap(p.x,p.y);else await b.mouse(p.x,p.y);}
 await readyScreen(b,mode,Number(process.env.BETA_LOAD_READY_TIMEOUT_MS??180000));
}
const groups=[];
for(const mode of (onlyMode?[onlyMode]:['factory','shop']))for(const condition of (onlyCondition?[onlyCondition]:['throttled','broadband','second'])){
 const runs=[];
 for(let i=0;i<5;i++){
  const settings=profileSettings(condition);const dir=out+'/'+mode+'-'+condition+'/'+i;mkdirSync(dir,{recursive:true});const profile=dir+'/profile';let server,b;
  try{
   server=await serve(app,Number(process.env.BETA_LOAD_PORT??0),mount,condition==='throttled'?slow:null);const port=server.address().port,url='http://127.0.0.1:'+port+mount;
   if(condition==='second'){
    b=await launch({profile,realUser:true});await b.size(mode==='factory'?1366:390,mode==='factory'?768:844,mode==='shop');await ready(b,url,mode);
    await b.until("!!navigator.serviceWorker?.controller",'completed offline installation',180000);await b.close();b=null;
    await new Promise(r=>server.close(r));server=await serve(app,port,mount,slow);
   }
   b=await launch({profile,realUser:true,keepProfile:condition==='second'});await b.size(mode==='factory'?1366:390,mode==='factory'?768:844,mode==='shop');
   await b.send('Emulation.setCPUThrottlingRate',{rate:settings.cpuRate});
   const responses=[];b.on('Network.responseReceived',e=>responses.push({url:new URL(e.response.url).pathname,status:e.response.status,encoding:e.response.headers['content-encoding']??e.response.headers['Content-Encoding']??null,fromServiceWorker:e.response.fromServiceWorker??false,fromDiskCache:e.response.fromDiskCache??false}));
   server.reset();const before=counters(),start=Date.now();await ready(b,url,mode);const total=Date.now()-start,after=counters();
   const trace=server.log.map(e=>({...e})),bytes=trace.reduce((n,e)=>n+e.sentBytes,0);
   if(mode==='factory'&&budget&&bytes>budget.limitBytes)throw Error('Runtime startup byte budget exceeded: '+bytes+' > '+budget.limitBytes);
   const row={runId,settings,mode,condition,run:i,totalMs:total,bytes,hostBusyPct:100*(1-(after.idle-before.idle)/(after.total-before.total)),browser:(await b.send('Browser.getVersion')).product,trace,responses,pageErrors:[...b.log.errors],failed:[...b.log.failed],external:[...b.log.external]};
   if(row.pageErrors.length||row.failed.length||row.external.length)throw Error('Readiness page had browser/network errors: '+JSON.stringify({errors:row.pageErrors,failed:row.failed,external:row.external}));
   runs.push(row);
   writeFileSync(dir+'/result.json',JSON.stringify(row,null,2));await b.shot(dir+'/ready.png');console.log(mode,condition,i,total,bytes);
  }catch(error){writeFileSync(dir+'/failure.json',JSON.stringify({error:String(error.stack??error),state:await b?.eval("({hash:location.hash,body:document.body.innerText,dialogs:[...document.querySelectorAll('dialog[open]')].map(d=>d.id)})").catch(()=>null)},null,2));await b?.shot(dir+'/failure.png').catch(()=>{});throw error;
  }finally{await b?.close();if(server?.listening)await new Promise(r=>server.close(r));}
 }
 const times=runs.map(r=>r.totalMs).sort((a,b)=>a-b),sizes=runs.map(r=>r.bytes).sort((a,b)=>a-b);
 groups.push({mode,condition,medianMs:times[2],rangeMs:[times[0],times.at(-1)],byteRange:[sizes[0],sizes.at(-1)],runs});
 writeFileSync(out+'/summary.json',JSON.stringify({runId,sourceFingerprint:source,artifactDigests,host:{platform:platform(),release:release(),cpu:cpus()[0]?.model,logicalCpus:cpus().length,memoryGiB:Math.round(totalmem()/1024**3)},method:'Five profiles per condition. Throttled: shared1.6Mbit/s,response latency150ms,Chrome CPU4x. Broadband: unthrottled localhost,CPU1x (not a WAN test). Second: profile warmed at localhost until offline installation completes, browser process restarted, then shared1.6Mbit/s/150ms/CPU4x. Factory requires persistent database and input-focused search; Shop opens calculator garment chooser. Bytes are server response bodies sent by that endpoint, excluding headers/TLS. Host work is uncontrolled.',groups},null,2));
}
