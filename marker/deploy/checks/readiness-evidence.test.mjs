import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,mkdirSync,writeFileSync,readFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve,relative} from 'node:path';
import {sourceFingerprint,evidenceDigest,profileSettings,readinessMarkdown,verifyReadiness} from './readiness-evidence.mjs';
function fixture(run){const root=mkdtempSync(join(tmpdir(),'beta-readiness-'));const put=(name,value)=>{const p=join(root,name);mkdirSync(resolve(p,'..'),{recursive:true});writeFileSync(p,typeof value==='string'?value:JSON.stringify(value));};
 put('package.json','{}');put('package-lock.json','{}');put('marker/apps/web/src/main.ts','export const loaded=true;');put('marker/docs/FAQ.md','Measured data: readiness-1.0.0.json');put('marker/apps/site/src/readiness.ts','// readiness-1.0.0.json');
 const fingerprint=sourceFingerprint(root).sha256;
 const matrix=side=>({runId:side,sourceFingerprint:fingerprint,artifactDigests:{'engine.wasm':'a'.repeat(64)},groups:['factory','shop'].flatMap(mode=>['throttled','broadband','second'].map(condition=>({mode,condition,medianMs:1002,rangeMs:[1000,1004],byteRange:[100,100],runs:Array.from({length:5},(_,i)=>({runId:side,run:i,mode,condition,settings:profileSettings(condition),hostBusyPct:10,totalMs:1000+i,bytes:100,pageErrors:[],failed:[],external:[],trace:[{path:'/one.js',bytes:100,sentBytes:100}]}))})))});
 const r={schema:'beta.readiness/2',sourceFingerprint:fingerprint,before:matrix('before'),after:matrix('after')};
 const save=()=>{r.evidenceDigests={before:evidenceDigest(r.before),after:evidenceDigest(r.after)};put('marker/docs/readiness-1.0.0.json',r);put('marker/docs/RELEASE-1.0.0.md','<!-- measured-readiness:start -->\n'+readinessMarkdown(r)+'\n<!-- measured-readiness:end -->');};save();
 try{run({root,put,r,save});}finally{assert(!relative(resolve(tmpdir()),resolve(root)).startsWith('..'));rmSync(root,{recursive:true,force:true});}}
test('all published rows must come from the matching complete raw run',()=>fixture(({root,put})=>{assert.deepEqual(verifyReadiness(root),[]);const p=join(root,'marker/docs/RELEASE-1.0.0.md');put('marker/docs/RELEASE-1.0.0.md',readFileSync(p,'utf8').replace('1.002 s','9.999 s'));assert(verifyReadiness(root).some(x=>x.includes('table differs')));}));
test('altered medians, mixed run IDs and inconsistent bytes cannot pass even with a new digest',()=>fixture(({root,r,save})=>{r.after.groups[0].medianMs=999;save();assert(verifyReadiness(root).some(x=>x.includes('raw runs')));r.after.groups[0].medianMs=1002;r.after.groups[0].runs[0].runId='another run';save();assert(verifyReadiness(root).some(x=>x.includes('Mixed')));r.after.groups[0].runs[0].runId='after';r.after.groups[0].runs[0].bytes=1000;save();assert(verifyReadiness(root).some(x=>x.includes('inconsistent bytes')));}));
test('code changes require new evidence, while publication prose does not',()=>fixture(({root,put})=>{put('marker/docs/FAQ.md','New prose, readiness-1.0.0.json');assert.deepEqual(verifyReadiness(root),[]);put('marker/apps/web/src/main.ts','export const loaded=false;');assert(verifyReadiness(root).some(x=>x.includes('different source')));}));
test('a different built asset cannot borrow an otherwise matching measured source',()=>fixture(({root,put,r,save})=>{r.after.artifactDigests={'engine.wasm':'a'.repeat(64)};put('marker/out/static-app/precache.json',{digests:r.after.artifactDigests});save();assert.deepEqual(verifyReadiness(root),[]);put('marker/out/static-app/precache.json',{digests:{'engine.wasm':'b'.repeat(64)}});assert(verifyReadiness(root,{builtAssets:true}).some(x=>x.includes('asset hashes differ')));assert.deepEqual(verifyReadiness(root,{builtAssets:false}),[]);}));

// Regression: publication must reject a stale build instead of rebinding old measurements.
test('publication binds only a newly measured matching build',async()=>{
 const {publishReadiness}=await import('./publish-readiness.mjs');
 fixture(({root,put,r})=>{put('marker/out/static-app/build-source.json',{sourceFingerprint:'stale'});assert.throws(()=>publishReadiness(root,r.after),/source mismatch/);put('marker/out/static-app/build-source.json',{sourceFingerprint:r.sourceFingerprint});put('marker/out/static-app/precache.json',{digests:r.after.artifactDigests});publishReadiness(root,r.after);assert.deepEqual(verifyReadiness(root),[]);});
});

test('export rejects stale readiness before doing the leak scan',async()=>{const {check}=await import('../export-check.mjs');fixture(({root,put})=>{put('marker/apps/web/src/main.ts','changed');assert.match(check(root)[0],/Readiness source mismatch/);});});

test('publisher refuses another artifact and rolls back incomplete evidence',async()=>{
 const {publishReadiness}=await import('./publish-readiness.mjs');
 fixture(({root,put,r})=>{put('marker/out/static-app/build-source.json',{sourceFingerprint:r.sourceFingerprint});put('marker/out/static-app/precache.json',{digests:{'other.wasm':'b'.repeat(64)}});const before=readFileSync(join(root,'marker/docs/readiness-1.0.0.json'),'utf8');assert.throws(()=>publishReadiness(root,r.after),/artifact mismatch/);assert.equal(readFileSync(join(root,'marker/docs/readiness-1.0.0.json'),'utf8'),before);put('marker/out/static-app/precache.json',{digests:r.after.artifactDigests});const incomplete={...r.after,groups:r.after.groups.map((g,i)=>i?g:{...g,runs:g.runs.slice(1)})};assert.throws(()=>publishReadiness(root,incomplete),/five runs/);assert.equal(readFileSync(join(root,'marker/docs/readiness-1.0.0.json'),'utf8'),before);});
});
