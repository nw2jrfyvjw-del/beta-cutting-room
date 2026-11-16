// Local static host and shared-link emulator. Prefer prebuilt Brotli; preserve every negotiated representation.
import {createServer} from 'node:http';
import {existsSync,readFileSync,statSync} from 'node:fs';
import {extname,join,resolve,relative,isAbsolute} from 'node:path';
import {gzipSync} from 'node:zlib';
import {createHash} from 'node:crypto';
const TYPES={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.mjs':'text/javascript; charset=utf-8','.css':'text/css; charset=utf-8','.json':'application/json','.svg':'image/svg+xml','.png':'image/png','.jpg':'image/jpeg','.webp':'image/webp','.woff2':'font/woff2','.wasm':'application/wasm','.txt':'text/plain; charset=utf-8','.vtt':'text/vtt','.webmanifest':'application/manifest+json','.ico':'image/x-icon'};
const ZIP=new Set(['.html','.js','.mjs','.css','.json','.svg','.wasm','.txt','.vtt','.webmanifest']);
const quality=(header,name)=>{const entries=String(header??'').toLowerCase().split(',').map(x=>x.trim().split(';'));const entry=entries.find(x=>x[0]===name)??entries.find(x=>x[0]==='*');if(!entry)return 0;const q=entry.slice(1).find(x=>x.trim().startsWith('q='));return q?Number(q.trim().slice(2)):1;};
export function serve(folder,port,mount='/',throttle=null){
 folder=resolve(folder);const log=[],active=[],cache=new Map();let t0=Date.now();
 const tick=throttle?setInterval(()=>{let budget=Math.round(throttle.bps*.05);while(budget>0&&active.length){const share=Math.max(1024,Math.floor(budget/active.length));for(const job of [...active]){const n=Math.min(share,job.body.length-job.at,budget);if(n<=0)continue;job.res.write(job.body.subarray(job.at,job.at+n));job.at+=n;job.entry.sentBytes=job.at;budget-=n;if(job.at===job.body.length){job.res.end();active.splice(active.indexOf(job),1);job.entry.doneMs=Date.now()-t0;}if(budget<=0)break;}}},50).unref():null;
 function send(res,status,headers,body,path,rawBytes=body.length,encoding='identity'){
  const entry={path,status,encoding,rawBytes,bytes:body.length,startMs:Date.now()-t0,doneMs:null,sentBytes:0};log.push(entry);
  if(!throttle||!body.length){res.writeHead(status,headers);res.end(body);entry.sentBytes=body.length;entry.doneMs=Date.now()-t0;return;}
  let closed=false;res.on('close',()=>{closed=true;const i=active.findIndex(j=>j.res===res);if(i>=0)active.splice(i,1);});
  setTimeout(()=>{if(closed)return;res.writeHead(status,headers);active.push({res,body,at:0,entry});},throttle.latency);
 }
 const server=createServer((req,res)=>{
  let path;try{path=decodeURIComponent((req.url??'/').split('?')[0]);}catch{send(res,400,{},Buffer.alloc(0),'<invalid>');return;}
  if(!path.startsWith(mount)){send(res,404,{},Buffer.alloc(0),path);return;}
  path=path.slice(mount.length);if(!path||path.endsWith('/'))path+='index.html';
  let file=resolve(folder,path),rel=relative(folder,file);
  if(isAbsolute(rel)||rel==='..'||rel.startsWith('..\\')||rel.startsWith('../')){send(res,404,{},Buffer.alloc(0),'/'+path);return;}
  if(!existsSync(file)||statSync(file).isDirectory()){send(res,404,{},Buffer.from('not found'),'/'+path);return;}
  const ext=extname(file),raw=readFileSync(file),br=quality(req.headers['accept-encoding'],'br'),gz=quality(req.headers['accept-encoding'],'gzip');let body=raw,encoding='identity';
  if(ZIP.has(ext)){
   if(br>0&&br>=gz&&existsSync(file+'.br')){body=readFileSync(file+'.br');encoding='br';}
   else if(gz>0){encoding='gzip';if(existsSync(file+'.gz'))body=readFileSync(file+'.gz');else{const key=file+':'+createHash('sha256').update(raw).digest('hex');if(!cache.has(key))cache.set(key,gzipSync(raw,{level:6}));body=cache.get(key);}}
  }
  const immutable=path.startsWith('assets/')||/^wasm\/.+-[a-f0-9]{16}\.(js|wasm)$/.test(path);
  const etag='"'+createHash('sha256').update(body).digest('hex').slice(0,24)+'-'+encoding+'"';
  const headers={'Content-Type':TYPES[ext]??'application/octet-stream','Cache-Control':immutable?'public, max-age=31536000, immutable':/^(sw\.js|precache\.json)$/.test(path)?'no-store':'no-cache','ETag':etag,'Vary':'Accept-Encoding'};
  if(encoding!=='identity')headers['Content-Encoding']=encoding;
  if(req.headers['if-none-match']===etag){send(res,304,headers,Buffer.alloc(0),'/'+path,raw.length,encoding);return;}
  headers['Content-Length']=body.length;send(res,200,headers,body,'/'+path,raw.length,encoding);
 });
 server.on('close',()=>{if(tick)clearInterval(tick);});server.log=log;server.reset=()=>{log.length=0;t0=Date.now();};
 return new Promise((yes,no)=>{server.once('error',no);server.listen(port,'127.0.0.1',()=>yes(server));});
}
if(process.argv[1]?.endsWith('serve.mjs')){const[folder,port='8771',mount='/']=process.argv.slice(2);await serve(folder,+port,mount);console.log('Serving local static files on',port);}
