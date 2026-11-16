import {readFileSync,writeFileSync,readdirSync,statSync,existsSync,mkdirSync} from 'node:fs';
import {join,resolve,dirname} from 'node:path';
import {createHash} from 'node:crypto';
import {gzipSync,gunzipSync,brotliCompressSync,brotliDecompressSync,constants} from 'node:zlib';
import {sourceFingerprint} from '../../../deploy/checks/readiness-evidence.mjs';
import {fileURLToPath} from 'node:url';
const hash=bytes=>createHash('sha256').update(bytes).digest('hex');
const files=(dir,prefix='')=>readdirSync(dir).flatMap(n=>statSync(join(dir,n)).isDirectory()?files(join(dir,n),prefix+n+'/'):[prefix+n]);
const zip=/\.(?:html|js|css|json|svg|wasm|txt|webmanifest|vtt)$/;
function compressed(bytes,cache){
 const key=hash(bytes);const result={};
 for(const encoding of ['gzip','br']){
  const path=join(cache,key+'.'+encoding);let body;
  if(existsSync(path)){try{const old=readFileSync(path),raw=encoding==='br'?brotliDecompressSync(old):gunzipSync(old);if(raw.equals(bytes))body=old;}catch{/* Regenerate a damaged build cache. */}}
  if(!body){body=encoding==='br'?brotliCompressSync(bytes,{params:{[constants.BROTLI_PARAM_QUALITY]:11}}):gzipSync(bytes,{level:9});writeFileSync(path,body);}
  result[encoding]=body;
 }
 return result;
}
/** The manifest is written only after all bodies, compression variants and budgets are final. */
export function finalizeAssets(outDir,criticalFiles,enforceBudget=true){
 const cache=resolve(dirname(outDir),'.compression-cache');mkdirSync(cache,{recursive:true});
 const root=fileURLToPath(new URL('../../../../',import.meta.url));
 const source=sourceFingerprint(root);writeFileSync(join(outDir,'build-source.json'),JSON.stringify({sourceFingerprint:source.sha256,sourceFiles:source.files,base:process.env.BETA_WEB_BASE??'./',node:process.version}));
 const canonical=()=>files(outDir).filter(f=>!f.endsWith('.br')&&!f.endsWith('.gz')&&!['sw.js','precache.json','startup-budget.json'].includes(f));
 const indexPath=join(outDir,'index.html');let html=readFileSync(indexPath,'utf8').replace(/<meta name="beta-build"[^>]*>/g,'').replace(/<script data-beta-build>[\s\S]*?<\/script>/g,'');
 const handshake=`<meta name="beta-build" content="__BETA_BUILD__"><script data-beta-build>(function(){var v='__BETA_BUILD__';if(!('serviceWorker'in navigator))return;function tell(){navigator.serviceWorker.controller&&navigator.serviceWorker.controller.postMessage({type:'beta-client-version',version:v})}navigator.serviceWorker.addEventListener('controllerchange',tell);tell()})();</script>`;
 const at=html.indexOf('<script');html=at<0?html.replace('</head>',handshake+'</head>'):html.slice(0,at)+handshake+html.slice(at);
 writeFileSync(indexPath,html);
 const sourceWorker=readFileSync(join(outDir,'sw.js'),'utf8').replace(/\nself\.BETA_BUILD = [^;]+;\s*$/,'');
 const versionHash=createHash('sha256').update(sourceWorker).update(JSON.stringify({critical:[...criticalFiles].sort(),brotliLimit:900000,gzipLimit:900000}));
 for(const file of canonical().sort())versionHash.update(file).update(readFileSync(join(outDir,file)));
 const version=versionHash.digest('hex').slice(0,16);
 html=html.replaceAll('__BETA_BUILD__',version);writeFileSync(indexPath,html);
 writeFileSync(join(outDir,'sw.js'),sourceWorker+'\nself.BETA_BUILD = '+JSON.stringify(version)+';\n');
 const critical=[];
 for(const file of [...new Set(['index.html','manifest.json','favicon.svg',...criticalFiles])].sort()){
  if(!existsSync(join(outDir,file)))throw Error('Critical build asset missing: '+file);
  const bytes=readFileSync(join(outDir,file)),c=zip.test(file)?compressed(bytes,cache):{gzip:bytes,br:bytes};critical.push({path:file,raw:bytes.length,gzip:c.gzip.length,brotli:c.br.length});
 }
 const budget={scope:'Fresh browser-only Home with an empty local ledger and working lookup; shared-server record payloads are not bounded here.',limitBytes:900000,encoding:'br',gzipFallbackLimitBytes:900000,files:critical,totalBytes:critical.reduce((n,f)=>n+f.brotli,0),gzipBytes:critical.reduce((n,f)=>n+f.gzip,0)};
 if(enforceBudget&&(budget.totalBytes>budget.limitBytes||budget.gzipBytes>budget.gzipFallbackLimitBytes))throw Error('Factory startup byte budget exceeded: '+JSON.stringify(budget));
 writeFileSync(join(outDir,'startup-budget.json'),JSON.stringify(budget,null,2));
 const names=[...canonical(),'startup-budget.json'].sort();const digests=Object.fromEntries(names.map(f=>[f,hash(readFileSync(join(outDir,f)))]));
 const serverDigests={};
 for(const file of names.filter(f=>f.endsWith('.html'))){const source=readFileSync(join(outDir,file),'utf8'),marked=Buffer.from(source.replace(/<head>/i,head=>head+'<meta name="beta-server" content="1">'));serverDigests[file]=hash(marked);const c=compressed(marked,cache);writeFileSync(join(outDir,file+'.server.gz'),c.gzip);writeFileSync(join(outDir,file+'.server.br'),c.br);}
 writeFileSync(join(outDir,'precache.json'),JSON.stringify({version,files:names,digests,serverDigests}));
 for(const file of [...names,'precache.json','sw.js'])if(zip.test(file)){
  const body=readFileSync(join(outDir,file)),c=compressed(body,cache);writeFileSync(join(outDir,file+'.gz'),c.gzip);writeFileSync(join(outDir,file+'.br'),c.br);
 }
 console.log('Factory critical budget:',budget.totalBytes,'Brotli bytes;',budget.gzipBytes,'gzip bytes; version',version);
 return {version,budget};
}
