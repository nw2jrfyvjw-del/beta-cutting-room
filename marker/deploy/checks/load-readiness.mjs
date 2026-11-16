// Exercise the real page with a missing engine, then a healthy build. Never publish these test timings.
import {cpSync,existsSync,mkdirSync,readFileSync,readdirSync,renameSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {spawnSync} from 'node:child_process';
const [app,out]=process.argv.slice(2);if(!app||!out)throw Error('Usage: node load-readiness.mjs <static app> <new output folder>');
mkdirSync(out,{recursive:true});const broken=resolve(out,'missing-engine');if(existsSync(broken))throw Error('Use a new output folder for fresh browser profiles');
cpSync(app,broken,{recursive:true});for(const file of readdirSync(broken+'/wasm').filter(n=>/^beta_marker_jobdb(?:_startup)?_bg(?:-[a-f0-9]+)?\.wasm$/.test(n)))renameSync(broken+'/wasm/'+file,broken+'/wasm/'+file+'.blocked');
const rows=[];
for(const [name,folder]of [['missing-engine',broken],['healthy',app]]){
 const dir=resolve(out,name+'-probe');const p=spawnSync(process.execPath,[resolve(import.meta.dirname,'load.mjs'),folder,dir,'factory'],{encoding:'utf8',windowsHide:true,env:{...process.env,...(name==='missing-engine'?{BETA_LOAD_READY_TIMEOUT_MS:'2500'}:{})}});
 writeFileSync(resolve(out,name+'.log'),p.stdout+'\n'+p.stderr);
 const report=resolve(dir,'load-factory.json');const ok=name==='missing-engine'?p.status!==0&&!existsSync(report)&&p.stderr.includes('persistent database ready'):p.status===0&&existsSync(report)&&JSON.parse(readFileSync(report)).trace.some(e=>/\/beta_marker_jobdb(?:_startup)?_bg(?:-[a-f0-9]+)?\.wasm$/.test(e.path)&&e.doneMs!==null);
 rows.push({name,exit:p.status,ok});
}
writeFileSync(resolve(out,'results.json'),JSON.stringify(rows,null,2));console.log(rows);process.exitCode=rows.every(r=>r.ok)?0:1;
