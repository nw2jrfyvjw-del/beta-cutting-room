// Publish the binding, raw measurement and table together, never a hand-edited hash.
import {readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {sourceFingerprint,evidenceDigest,readinessMarkdown,verifyReadiness} from './readiness-evidence.mjs';
export function publishReadiness(root, summary, before){
 const read=p=>JSON.parse(readFileSync(resolve(root,p),'utf8'));
 const source=sourceFingerprint(root).sha256, built=read('marker/out/static-app/build-source.json');
 if(summary.sourceFingerprint!==source||built.sourceFingerprint!==source)throw Error('Readiness source mismatch: rebuild this source and record a fresh load-profiles run before publishing.');
 const manifest=read('marker/out/static-app/precache.json');if(JSON.stringify(summary.artifactDigests)!==JSON.stringify(manifest.digests))throw Error('Readiness artifact mismatch: record the built app again.');
 if(summary.groups?.length!==6)throw Error('Readiness needs exactly six mode/profile groups');
 const path=resolve(root,'marker/docs/readiness-1.0.0.json'), record=JSON.parse(readFileSync(path,'utf8'));
 const result={...record,sourceFingerprint:source,before:before??record.before,after:summary};
 result.evidenceDigests={before:evidenceDigest(result.before),after:evidenceDigest(summary)};
 const notes=resolve(root,'marker/docs/RELEASE-1.0.0.md'),text=readFileSync(notes,'utf8').replace(/(<!-- measured-readiness:start -->)[\s\S]*?(<!-- measured-readiness:end -->)/,(_,a,b)=>a+'\n'+readinessMarkdown(result)+'\n'+b);
 const old=readFileSync(path,'utf8'),oldNotes=readFileSync(notes,'utf8');
 let published=text;
 if(summary.host){const busy=summary.groups.flatMap(g=>g.runs.map(r=>r.hostBusyPct));published=published.replace(/Host:[\s\S]*?%\./,`Host: ${summary.host.cpu}, ${summary.host.logicalCpus} logical CPUs, ${summary.host.memoryGiB} GiB RAM, ${summary.host.platform} ${summary.host.release}; ${summary.groups[0].runs[0].browser}. Own builds and other test runs had finished before recording. Other host activity is uncontrolled; per-probe host CPU busy readings ranged from ${Math.min(...busy).toFixed(1)}% to ${Math.max(...busy).toFixed(1)}%.`);}
 writeFileSync(path,JSON.stringify(result,null,2)+'\n');writeFileSync(notes,published);
 const errors=verifyReadiness(root);if(errors.length){writeFileSync(path,old);writeFileSync(notes,oldNotes);throw Error(errors.join('\n'));}
}
if(process.argv[1]?.endsWith('publish-readiness.mjs')){const [root,beforeOrAfter,after]=process.argv.slice(2);const read=p=>JSON.parse(readFileSync(p,'utf8'));publishReadiness(resolve(root),read(after??beforeOrAfter),after?read(beforeOrAfter):undefined);}
