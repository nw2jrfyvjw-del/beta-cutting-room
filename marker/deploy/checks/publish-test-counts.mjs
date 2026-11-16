// Regenerate release totals only from the four logs that docs-claims verifies.
import {readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
const [root,logs]=process.argv.slice(2);
const read=name=>{let s=readFileSync(resolve(logs,name),'utf8').replace(/\x1b\[[0-9;]*m/g,'');if(/(?:error:|error\[E\d+\]|test result: .*?; [1-9]\d* failed|Tests[^\n]*[1-9]\d* failed)/.test(s))throw Error('Failed test run: '+name);return s;};
const pre=read('vitest-pre.log'),post=read('vitest.log'),marker=read('rust-marker.log'),pattern=read('rust-pattern.log');
const cargo=s=>[...s.matchAll(/test result: ok\. (\d+) passed; 0 failed; (\d+) ignored/g)].reduce((a,m)=>[a[0]+ +m[1],a[1]+ +m[2]],[0,0]);
const v=s=>{const m=/Tests\s+(\d+) passed/.exec(s),files=/Test Files\s+(\d+) passed/.exec(s);if(!m||!files)throw Error('Missing completed Vitest summary');return [+m[1],+files[1],+(/Tests[^\n]*?(\d+) skipped/.exec(s)?.[1]??0)];};
const a=v(pre),b=v(post),c=cargo(marker),d=cargo(pattern);if(!c[0]||!d[0])throw Error('Missing Rust test summary');
const rows={'Vitest':`${b[0]} passed in ${b[1]} files, ${b[2]} skipped`,'Vitest before the WASM build':`${a[0]} passed, ${a[2]} skipped (they need the built WASM)`,'Rust, marker workspace':`${c[0]} passed, ${c[1]} declared ignores`,'Rust, pattern workspace':`${d[0]} passed`};
const path=resolve(root,'marker/docs/RELEASE-1.0.0.md');let text=readFileSync(path,'utf8');for(const [key,value]of Object.entries(rows))text=text.split('\n').map(line=>line.startsWith('| '+key+' |')?line.slice(0,line.lastIndexOf('|',line.lastIndexOf('|')-1)+1)+' '+value+' |':line).join('\n');writeFileSync(path,text);
