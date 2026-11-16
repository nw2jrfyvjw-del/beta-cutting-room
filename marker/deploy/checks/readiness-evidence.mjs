import {readFileSync,readdirSync,statSync,existsSync} from 'node:fs';
import {resolve,relative,extname} from 'node:path';
import {createHash} from 'node:crypto';
const digest=value=>createHash('sha256').update(value).digest('hex');
const text=p=>readFileSync(p,'utf8').replace(/\r\n?/g,'\n');
/** Source paths, not local checkout paths or host-specific compiler output. Publication prose is excluded. */
export function sourceFingerprint(root){
 root=resolve(root);const inputs=new Map();
 const add=(path,key=path)=>{const file=resolve(root,path);if(!existsSync(file)||!statSync(file).isFile())return;const binary=/\.(ttf|otf|png|jpg|jpeg|webp|woff2?)$/.test(file);inputs.set(key,binary?readFileSync(file):Buffer.from(text(file)));};
 const walk=(path,allow)=>{const dir=resolve(root,path);if(!existsSync(dir))return;for(const name of readdirSync(dir)){if(['private','node_modules','target','out','dist','pkg','.git','.compression-cache'].includes(name))continue;const rel=path+'/'+name;if(statSync(resolve(root,rel)).isDirectory())walk(rel,allow);else if(allow(rel))add(rel);}};
 const runtime=p=>!/\.test\.[cm]?ts$|(?:^|\/)tests?(?:\/|_)/.test(p)&&/\.(rs|toml|ts|css|json|html|svg|png|jpg|jpeg|webp|ttf|otf|woff2?)$/.test(p);
 for(const path of ['marker/apps/web/src','marker/apps/web/public','marker/crates','pattern/crates','marker/packages/marker-wasm/src'])walk(path,runtime);
 walk('marker/apps/web/scripts',p=>!p.includes('.test.')&&/\.(mjs|json)$/.test(p));
 for(const path of ['marker/apps/web/index.html','marker/apps/web/vite.config.ts','marker/Cargo.toml','marker/Cargo.lock','pattern/Cargo.toml','pattern/Cargo.lock','tsconfig.base.json','marker/packages/marker-wasm/package.json','marker/apps/web/package.json','marker/deploy/wasm-artifacts.json','marker/deploy/checks/load-profiles.mjs','marker/deploy/checks/ready-screen.mjs','marker/deploy/checks/serve.mjs','marker/deploy/checks/cdp2.mjs','marker/deploy/checks/readiness-evidence.mjs','LICENSE','marker/NOTICE','marker/THIRD-PARTY-LICENSES.md','marker/apps/desktop/THIRD_PARTY_NOTICES.txt'])add(path);
 add('marker/docs/USER-MANUAL.html');
 walk('marker/docs/images',p=>/\.(svg|png|jpg|webp)$/.test(p));
 const dev=existsSync(resolve(root,'marker/docs/public-root/package.json'));
 add(dev?'marker/docs/public-root/package.json':'package.json','package.json');
 add(dev?'marker/docs/public-root/dependency-lock.json':'package-lock.json','package-lock.json');
 const h=createHash('sha256');for(const [path,bytes]of [...inputs].sort((a,b)=>a[0]<b[0]?-1:a[0]>b[0]?1:0))h.update(path.replaceAll('\\','/')).update('\0').update(bytes).update('\0');
 return {sha256:h.digest('hex'),files:inputs.size};
}
export const CONDITIONS=['throttled','broadband','second'];
export const profileSettings=condition=>({kbps:condition==='broadband'?0:1600,latencyMs:condition==='broadband'?0:150,cpuRate:condition==='broadband'?1:4,restartedWarmedProfile:condition==='second'});
const names={factory:'Factory office',shop:'Small shop'},conditions={throttled:'Cold, 1.6 Mbit/s / 150 ms / CPU 4x',broadband:'Cold, unthrottled localhost / CPU 1x',second:'Second visit, warmed profile / CPU 4x'};
const secs=ms=>(ms/1000).toFixed(3),bytes=range=>range[0]===range[1]?range[0].toLocaleString('en-US'):range.map(x=>x.toLocaleString('en-US')).join('–');
export function profileRows(report){if(report?.schema!=='beta.readiness/2')return[];return ['factory','shop'].flatMap(mode=>CONDITIONS.map(condition=>{const before=report.before.groups.find(g=>g.mode===mode&&g.condition===condition),after=report.after.groups.find(g=>g.mode===mode&&g.condition===condition);return {mode,condition,label:names[mode],profile:conditions[condition],beforeBytes:bytes(before.byteRange),beforeTime:`${secs(before.medianMs)} s (${before.rangeMs.map(secs).join('–')})`,afterBytes:bytes(after.byteRange),afterTime:`${secs(after.medianMs)} s (${after.rangeMs.map(secs).join('–')})`};}));}
export function readinessMarkdown(report){return ['| Mode | Profile | Before bytes | Before median (range) | After bytes | After median (range) |','|---|---|---:|---|---:|---|',...profileRows(report).map(r=>`| ${r.label} | ${r.profile} | ${r.beforeBytes} | ${r.beforeTime} | ${r.afterBytes} | ${r.afterTime} |`)].join('\n');}
export function readinessHtml(report){const rows=profileRows(report);if(!rows.length)return'<p>See the release notes for the readiness method and measured limits.</p>';return '<div class="table-scroll"><table data-readiness-table><caption>Five fresh profiles per cold condition; second visits restart the browser after the offline copy completes.</caption><thead><tr><th>Mode</th><th>Profile</th><th>Bytes before</th><th>Time before: median (range)</th><th>Bytes after</th><th>Time after: median (range)</th></tr></thead><tbody>'+rows.map(r=>`<tr data-mode="${r.mode}" data-profile="${r.condition}"><th scope="row">${r.label}</th><td>${r.profile}</td><td>${r.beforeBytes}</td><td>${r.beforeTime}</td><td>${r.afterBytes}</td><td>${r.afterTime}</td></tr>`).join('')+'</tbody></table></div>';}
export function evidenceDigest(matrix){return digest(JSON.stringify(matrix));}
export function verifyReadiness(root,{builtAssets=process.env.BETA_VERIFY_MEASURED_ARTIFACTS==='1'}={}){
 const path=resolve(root,'marker/docs/readiness-1.0.0.json'),notesPath=resolve(root,'marker/docs/RELEASE-1.0.0.md'),notes=existsSync(notesPath)?text(notesPath):'';
 if(!existsSync(path))return notes.includes('First-load measurements')?['Readiness evidence is missing']:[];
 const problems=[];let r;try{r=JSON.parse(text(path));}catch{return['Readiness evidence is not valid JSON'];}
 if(r.schema!=='beta.readiness/2')return['Readiness evidence must be regenerated with the current same-run profile recorder'];
 if(r.sourceFingerprint!==sourceFingerprint(root).sha256)problems.push('Readiness evidence belongs to different source inputs');
 for(const side of ['before','after']){
  const matrix=r[side];if(!matrix?.runId||!Array.isArray(matrix.groups)){problems.push('Missing readiness run: '+side);continue;}
  if(side==='after'&&matrix.sourceFingerprint!==r.sourceFingerprint)problems.push('Readiness source and run fingerprint differ');
  if(side==='after'&&(!matrix.artifactDigests||!Object.keys(matrix.artifactDigests).length||Object.values(matrix.artifactDigests).some(v=>typeof v!=='string'||!(/^[a-f0-9]{64}$/).test(v))))problems.push('Measured build asset hashes are missing or malformed');
  if(matrix.groups.length!==6)problems.push('Readiness needs exactly six mode/profile groups: '+side);
  if(r.evidenceDigests?.[side]!==evidenceDigest(matrix))problems.push('Readiness raw evidence digest differs: '+side);
  const keys=new Set();
  for(const g of matrix.groups){
   const key=g.mode+'.'+g.condition;keys.add(key);const runs=g.runs;
   if(!['factory','shop'].includes(g.mode)||!CONDITIONS.includes(g.condition)||runs?.length!==5){problems.push('Readiness needs five runs for '+key);continue;}
   if(JSON.stringify(runs.map(x=>x.run).sort((a,b)=>a-b))!=='[0,1,2,3,4]'||runs.some(x=>x.runId!==matrix.runId||x.mode!==g.mode||x.condition!==g.condition||JSON.stringify(x.settings)!==JSON.stringify(profileSettings(g.condition))))problems.push('Mixed or repeated readiness runs/settings: '+key);
   const times=runs.map(x=>x.totalMs).sort((a,b)=>a-b),sizes=runs.map(x=>x.bytes).sort((a,b)=>a-b);
   if(times.some(x=>!Number.isFinite(x)||x<=0)||times[2]!==g.medianMs||JSON.stringify([times[0],times[4]])!==JSON.stringify(g.rangeMs)||JSON.stringify([sizes[0],sizes[4]])!==JSON.stringify(g.byteRange))problems.push('Readiness median/range/bytes differ from raw runs: '+key);
   for(const run of runs)if(!Number.isInteger(run.bytes)||run.bytes<0||!Number.isFinite(run.hostBusyPct)||run.hostBusyPct<0||run.hostBusyPct>100||run.trace.some(x=>!Number.isInteger(x.sentBytes)||x.sentBytes<0||x.sentBytes>x.bytes)||run.bytes!==run.trace.reduce((n,x)=>n+x.sentBytes,0)||run.pageErrors?.length||run.failed?.length||run.external?.length)problems.push('Readiness run has inconsistent bytes, host readings or browser errors: '+key+'/'+run.run);
  }
  if(keys.size!==6)problems.push('Readiness evidence is missing a mode/profile: '+side);
 }
 const block=/<!-- measured-readiness:start -->\s*([\s\S]*?)\s*<!-- measured-readiness:end -->/.exec(notes)?.[1];
 try{if(block!==readinessMarkdown(r))problems.push('Published readiness table differs from the same-run evidence');}catch{problems.push('Published readiness table has incomplete profile evidence');}
 for(const file of ['marker/docs/FAQ.md','marker/apps/site/src/readiness.ts']){const p=resolve(root,file);if(!existsSync(p)||!text(p).includes('readiness-1.0.0.json'))problems.push('Readiness publication must use the measured data: '+file);}
 // Compiler and Node versions can change byte output without changing these source inputs.
 // Normal CI verifies the recorded run; an exact-artifact rerun opts into the additional comparison.
 const manifest=resolve(root,'marker/out/static-app/precache.json');if(builtAssets&&existsSync(manifest)&&JSON.stringify(JSON.parse(text(manifest)).digests)!==JSON.stringify(r.after?.artifactDigests))problems.push('Measured readiness and built asset hashes differ');
 const built=resolve(root,'marker/out/static-app/build-source.json');if(existsSync(built)&&JSON.parse(text(built)).sourceFingerprint!==r.sourceFingerprint)problems.push('Measured readiness and built app source differ');
 return problems;
}
