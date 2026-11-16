// Offline glue only: pattern generation, nesting and checks all run in Rust WASM.
// Run after building marker, pattern and jobdb WASM. No network or factory files.
import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
const pkg=new URL('../../../packages/marker-wasm/pkg/',import.meta.url);
const load=async name=>{const m=await import(new URL(`${name}.js`,pkg));m.initSync({module:readFileSync(new URL(`${name}_bg.wasm`,pkg))});return m;};
const db=await load('beta_marker_jobdb'), pattern=await load('beta_pattern_wasm'), marker=await load('beta_marker_wasm');
const project=JSON.parse(db.jobdb_request(JSON.stringify({project:{schema_version:1,revision:0,name:'New factory',records:{}},command:{op:'open_sample'},user:'local',now:1793404800000}))).project;
const out=new URL('../sample/',import.meta.url);mkdirSync(out,{recursive:true});
for(const [index,style] of ['tee','polo'].entries()) {
 const document=structuredClone(project.records[style].data.style_file);
 for(const p of document.pieces) if(p.id==='neck_rib'||(index===1&&p.id==='collar'))p.material='rib';
 for(const material of ['shell','rib']) {
  if(process.argv.includes('--rib-only')&&material!=='rib')continue;
  const job=JSON.parse(pattern.style_command(JSON.stringify({action:'to_job',document,settings:{fabric:{width:material==='shell'?1750:(index===0?720:850)},spacing:{piece_gap:5,edge_gap:5},ratio:material==='shell'?{S:1,M:1,L:1,XL:1,XXL:1}:{S:2,M:2,L:2,XL:2,XXL:2},material}})));
  const result=JSON.parse(marker.nest(JSON.stringify(job),JSON.stringify({time_limit_s:120,seed:24117}),()=>true));
  const report=JSON.parse(marker.validate(JSON.stringify(job),JSON.stringify(result)));
  if(!report.ok)throw new Error(JSON.stringify(report.errors));
  result.warnings.push('Synthetic sample. Review fit and fabric settings before production.');
  writeFileSync(new URL(`${index}-${material}.json`,out),JSON.stringify({job,result}));
  console.log(JSON.stringify({index,material,efficiency:result.efficiency,length:result.length,runtime_s:result.runtime_s}));
 }
}
