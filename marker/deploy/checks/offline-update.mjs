// A failed update must keep the old complete build, including deferred assets.
import {mkdirSync,writeFileSync,readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {resolve} from 'node:path';
import assert from 'node:assert/strict';
import {launch} from './cdp2.mjs';
import {serve} from './serve.mjs';
const [out]=process.argv.slice(2);mkdirSync(out,{recursive:true});const site=resolve(out,'site');mkdirSync(site,{recursive:true});
const sw=readFileSync(new URL('../../apps/web/public/sw.js',import.meta.url),'utf8'),hash=b=>createHash('sha256').update(b).digest('hex');
const versions={A:'aaaaaaaaaaaaaaaa',B:'bbbbbbbbbbbbbbbb',C:'cccccccccccccccc'};
function publish(label,broken=false){const version=versions[label],bodies={'index.html':`<!doctype html><head><meta charset="utf-8"></head><body>${label}<script>const pin=()=>navigator.serviceWorker.controller?.postMessage({type:'beta-client-version',version:'${version}'});navigator.serviceWorker.addEventListener('controllerchange',pin);pin();</script>`, 'manual.html':'<h1>Actual manual '+label+'</h1>','configuration.json':JSON.stringify({label}),['assets/deferred-'+version+'.js']:`export const label='${label}';`};mkdirSync(site+'/assets',{recursive:true});for(const [name,body]of Object.entries(bodies))writeFileSync(site+'/'+name,body);writeFileSync(site+'/precache.json',JSON.stringify({version,files:Object.keys(bodies),digests:Object.fromEntries(Object.entries(bodies).map(([n,b])=>[n,hash(b)]))}));writeFileSync(site+'/sw.js',`self.BETA_BUILD='${version}';\n${sw}\n// ${broken?'incomplete':'complete'}\n`);if(broken)writeFileSync(site+'/configuration.json','broken upload');}
publish('A');const server=await serve(site,0,'/app/'),base='http://127.0.0.1:'+server.address().port+'/app/';let b;
try{
 b=await launch({profile:out+'/profile',realUser:false});await b.goto(base,0);await b.eval("navigator.serviceWorker.register('./sw.js',{updateViaCache:'none'})");await b.until('!!navigator.serviceWorker.controller','A complete');
 const version=()=>b.eval("new Promise(async r=>{const c=new MessageChannel();c.port1.onmessage=e=>r(e.data);navigator.serviceWorker.controller.postMessage('beta-version',[c.port2]);})");assert.equal(await version(),versions.A);
 publish('B',true);await b.eval('(async()=>{await (await navigator.serviceWorker.getRegistration()).update();})()');
 await b.until("(async()=>{const r=await navigator.serviceWorker.getRegistration();return !r.installing&&!r.waiting;})()",'broken B rejected');assert.equal(await version(),versions.A);
 await b.offline(true);assert.equal(await b.eval("fetch('configuration.json').then(r=>r.json()).then(x=>x.label)"),'A');assert.match(await b.eval("fetch('manual.html').then(r=>r.text())"),/Actual manual A/);await b.offline(false);
 publish('B');await b.eval('(async()=>{await (await navigator.serviceWorker.getRegistration()).update();})()');await b.until(`new Promise(r=>{const c=new MessageChannel();c.port1.onmessage=e=>r(e.data==='${versions.B}');navigator.serviceWorker.controller.postMessage('beta-version',[c.port2]);})`,'complete B active');
 assert.equal(await b.eval("fetch('configuration.json').then(r=>r.json()).then(x=>x.label)"),'A','old page must retain its own deferred data');
 assert.match(await b.eval(`fetch('assets/deferred-${versions.A}.js').then(r=>r.text())`),/label='A'/);
 publish('C');await b.eval('(async()=>{await (await navigator.serviceWorker.getRegistration()).update();})()');await b.until(`new Promise(r=>{const c=new MessageChannel();c.port1.onmessage=e=>r(e.data==='${versions.C}');navigator.serviceWorker.controller.postMessage('beta-version',[c.port2]);})`,'complete C active');
 await b.send('ServiceWorker.enable');await b.send('ServiceWorker.stopAllWorkers');
 assert.equal(await b.eval("fetch('configuration.json').then(r=>r.json()).then(x=>x.label)"),'A','client pin survives worker restart and two updates');
 assert.match(await b.eval(`fetch('assets/deferred-${versions.A}.js').then(r=>r.text())`),/label='A'/);
 await b.offline(true);await b.goto(base,0);await b.until("document.body.textContent.startsWith('C')",'new C offline');
 await b.eval("new Promise((r,j)=>{const f=document.createElement('iframe');f.src='manual.html';f.onload=()=>{window.manualText=f.contentDocument.body.textContent;r(true);};f.onerror=j;document.body.append(f);})");assert.match(await b.eval('window.manualText'),/Actual manual C/);
 const result={ok:true,checks:['incomplete update rejected','old build still offline','complete update activated','old page deferred assets pinned','new navigation uses complete build','manual iframe keeps its own document offline'],caches:await b.eval('caches.keys()')};writeFileSync(out+'/result.json',JSON.stringify(result,null,2));console.log(result);
}finally{await b?.close();await new Promise(r=>server.close(r));}
