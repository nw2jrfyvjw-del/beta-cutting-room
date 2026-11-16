// One complete first-visit request trace per mode, through the verified offline controller.
// This is a request budget, not a five-run speed claim.
import {mkdirSync,readFileSync,writeFileSync,existsSync,statSync} from 'node:fs';
import {join} from 'node:path';
import {gzipSync,brotliCompressSync,constants} from 'node:zlib';
import assert from 'node:assert/strict';
import {launch} from './cdp2.mjs';
import {serve} from './serve.mjs';
import {readyScreen} from './ready-screen.mjs';
const [app,out]=process.argv.slice(2);mkdirSync(out,{recursive:true});const rows=[];
for(const mode of ['factory','shop']){const server=await serve(app,0,'/app/');let b;
 try{b=await launch({profile:out+'/'+mode,realUser:true});await b.size(mode==='factory'?1366:390,mode==='factory'?768:844,mode==='shop');server.reset();const start=Date.now();await b.goto('http://127.0.0.1:'+server.address().port+'/app/',0);await b.until("document.querySelector('#mc-factory')",'mode chooser');await b.click(mode==='factory'?'#mc-factory':'#mc-shop',{settle:0});await readyScreen(b,mode);const interactiveMs=Date.now()-start,preReadyTrace=server.log.map(r=>({...r}));await b.until('!!navigator.serviceWorker.controller','complete offline build',180000);rows.push({mode,interactiveMs,offlineMs:Date.now()-start,preReadyTrace,trace:server.log.map(r=>({...r})),errors:[...b.log.errors],failed:[...b.log.failed],external:[...b.log.external]});assert(!b.log.errors.length&&!b.log.failed.length&&!b.log.external.length,'clean complete first visit');
 }finally{await b?.close();await new Promise(r=>server.close(r));}}
// Alternate encodings are calculated after the browser runs, so compression cannot affect those traces.
const sizes=new Map();
for(const row of rows)for(const r of row.trace){r.phase=r.startMs<=row.interactiveMs?'started before usability':'background offline copy';if(!sizes.has(r.path)){const file=join(app,r.path.replace(/^\//,''));if(existsSync(file)&&statSync(file).isFile()){const body=readFileSync(file);sizes.set(r.path,{raw:body.length,gzip:existsSync(file+'.gz')?statSync(file+'.gz').size:gzipSync(body,{level:9}).length,brotli:existsSync(file+'.br')?statSync(file+'.br').size:brotliCompressSync(body,{params:{[constants.BROTLI_PARAM_QUALITY]:11}}).length});}else sizes.set(r.path,null);}r.sizes=sizes.get(r.path);}
writeFileSync(out+'/budget.json',JSON.stringify({method:'One fresh, unthrottled localhost profile per mode. Usability uses the same visible screen, persistent database and first-interaction check as load-profiles. End is the complete offline service-worker controller. Every response is retained; alternate sizes use existing variants or gzip 9/Brotli 11. These single traces are not median timing claims.',rows},null,2));console.log(rows.map(r=>({mode:r.mode,requests:r.trace.length,bytes:r.trace.reduce((n,t)=>n+t.sentBytes,0)})));
