import {spawn} from 'node:child_process';
import {get} from 'node:http';
import {gunzipSync,brotliDecompressSync} from 'node:zlib';
import {createServer} from 'node:net';
import {readFileSync,mkdirSync,writeFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';
import {launch,wait} from './cdp2.mjs';
const [exe,app,out]=process.argv.slice(2);mkdirSync(out,{recursive:true});const listener=createServer();await new Promise(r=>listener.listen(0,'127.0.0.1',r));const port=listener.address().port;await new Promise(r=>listener.close(r));
const proc=spawn(exe,['serve','--port',String(port),'--web-dir',app],{env:{...process.env,BETA_JOB_FILE:out+'/factory.betajob',BETA_JOB_USERS:out+'/users.json'},windowsHide:true,stdio:['ignore','pipe','pipe']});let logs='',b;proc.stdout.on('data',d=>logs+=d);proc.stderr.on('data',d=>logs+=d);const base='http://127.0.0.1:'+port+'/',manifest=JSON.parse(readFileSync(app+'/precache.json')),hash=b=>createHash('sha256').update(b).digest('hex');
writeFileSync(out+'/process.json',JSON.stringify({pid:proc.pid,port}));
const request=(path,headers={})=>new Promise((resolve,reject)=>{get(new URL(path,base),{headers,agent:false},res=>{const chunks=[];res.on('data',b=>chunks.push(b));res.on('error',reject);res.on('end',()=>{try{const raw=Buffer.concat(chunks),encoding=res.headers['content-encoding'],body=res.statusCode===304?raw:encoding==='br'?brotliDecompressSync(raw):encoding==='gzip'?gunzipSync(raw):raw;resolve({status:res.statusCode,headers:res.headers,body,wireBytes:raw.length});}catch(e){reject(e);}});}).on('error',reject);});
try{
 let up=false;for(let i=0;i<300&&!up;i++){try{up=(await request('')).status===200;}catch{await wait(100);}}assert(up,'server starts');
 const wasm=manifest.files.find(f=>/jobdb_startup.*\.wasm$/.test(f));assert(wasm);
 for(const [encoding,want]of [['br','br'],['gzip','gzip'],['identity',null]]){const r=await request(wasm,{'Accept-Encoding':encoding});assert.equal(r.status,200);assert.equal(r.headers['content-encoding']??null,want);assert.equal(hash(r.body),manifest.digests[wasm]);assert.match(r.headers['cache-control'],/immutable/);assert.match(r.headers.vary,/accept-encoding/i);const cached=await request(wasm,{'Accept-Encoding':encoding,'If-None-Match':r.headers.etag});assert.equal(cached.status,304);}
 const index=await request('',{'Accept-Encoding':'br'});assert.equal(index.headers['content-encoding'],'br');const html=index.body.toString();assert(html.includes('name="beta-server"'));assert.equal(hash(html),manifest.serverDigests['index.html']);
 b=await launch({profile:out+'/profile',realUser:false});await b.goto(base,0);await b.until('!!document.head','HTML');await b.eval("navigator.serviceWorker.register('./sw.js',{updateViaCache:'none'})");await b.until('!!navigator.serviceWorker.controller','verified server-marked offline HTML',180000);
 writeFileSync(out+'/result.json',JSON.stringify({ok:true,checks:['Brotli/gzip/identity decoded body hashes','immutable representations','ETag 304','Vary','server marker preserved in Brotli HTML','alternate HTML digest matches','complete offline installation from native HTTP']},null,2));console.log('PASS native static delivery and offline install');
}finally{await b?.close();proc.kill();await new Promise(r=>proc.exitCode!==null?r():proc.once('exit',r));writeFileSync(out+'/server.log',logs);}
