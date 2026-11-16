// Compare already-loaded browser nesting engines on the same public synthetic input.
import {mkdirSync,readFileSync,writeFileSync,existsSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {launch} from './cdp2.mjs';
import {serve} from './serve.mjs';
const [before,after,out]=process.argv.slice(2);mkdirSync(out,{recursive:true});
const job=JSON.parse(readFileSync(new URL('../../crates/beta-marker-jobdb/sample/0-shell.json',import.meta.url))).job,servers=[],rows=[];
try{
 for(const app of [before,after])servers.push(await serve(app,0,'/app/'));
 for(let run=0;run<5;run++)for(const side of (run%2?['after','before']:['before','after'])){
  const index=side==='before'?0:1,app=index?after:before,manifest=existsSync(app+'/engine-files.json')?JSON.parse(readFileSync(app+'/engine-files.json')).files:{},name=manifest['beta_marker_wasm.js']??'beta_marker_wasm.js',binary=manifest['beta_marker_wasm_bg.wasm']??'beta_marker_wasm_bg.wasm',base='http://127.0.0.1:'+servers[index].address().port+'/app/';
  const b=await launch({profile:out+'/'+side+'-'+run,realUser:false});try{await b.goto(base+'?chooser=1',0);await b.until("!!document.querySelector('#mc-factory')",'benchmark origin');
   const row=await b.eval(`(async()=>{const m=await import(${JSON.stringify(base+'wasm/'+name)});await m.default({module_or_path:new URL(${JSON.stringify(base+'wasm/'+binary)})});const j=${JSON.stringify(job)},s=new m.NestSession(JSON.stringify(j),JSON.stringify({time_limit_s:30,round_time_s:.5,seed:12345,early_termination:false}));let p;const start=performance.now();try{for(let i=0;i<5;i++){p=JSON.parse(s.step());const v=JSON.parse(m.validate(JSON.stringify(j),JSON.stringify(p.result)));if(v.ok!==true||v.errors?.length)throw Error(JSON.stringify(v));}const ms=performance.now()-start,warning=p.result.warnings.find(w=>w.includes('cumulative evaluations')),evaluations=Number(/(\\d+) cumulative evaluations/.exec(warning??'')?.[1]);if(!evaluations)throw Error('No optimizer work counter');return {ms,evaluations,evalPerSecond:evaluations/(ms/1000),length:p.result.length,round:p.round};}finally{s.free();}})()`);
   rows.push({side,run,...row,wasmSha256:createHash('sha256').update(readFileSync(app+'/wasm/'+binary)).digest('hex')});writeFileSync(out+'/results.json',JSON.stringify({method:'Five alternating before/after runs; already-loaded WASM, same synthetic 0-shell job, seed 12345, five rounds at 0.5 s. Every incumbent is independently validated. Throughput is actual cumulative optimizer evaluations per elapsed second, not a comparison of nominal time limits. No CPU throttle.',rows},null,2));console.log(side,run,row);
  }finally{await b.close();}
 }
}finally{for(const s of servers)await new Promise(r=>s.close(r));}
