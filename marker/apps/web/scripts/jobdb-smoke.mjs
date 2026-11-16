import {readFile} from 'node:fs/promises';
import assert from 'node:assert/strict';
const pkg=new URL('../../../packages/marker-wasm/pkg/',import.meta.url);
const rust=await import(new URL('beta_marker_jobdb.js',pkg));
await rust.default({module_or_path:await readFile(new URL('beta_marker_jobdb_bg.wasm',pkg))});
const empty={schema_version:1,revision:0,name:'Test',records:{}};
const now=Date.now();
const request=(project,command)=>JSON.parse(rust.jobdb_request(JSON.stringify({project,command,user:'local',now})));
const sample=request(empty,{op:'open_sample'}).project;
assert.equal(Object.values(sample.records).filter(r=>r.kind==='roll' && !sample.stock?.remnants?.[r.id]).length,30);
assert.equal(Object.keys(sample.stock.remnants).length,4);
assert.equal(Object.values(sample.records).filter(r=>r.kind==='lay').length,8);
assert.equal(Object.values(sample.records).filter(r=>r.kind==='roll' && r.data.fabric_group_id.startsWith('rib')).length,6);
for(const id of ['order0','order1']){const rows=request(sample,{op:'progress',order_id:id}).data;assert.equal(rows.reduce((sum,r)=>sum+r.ordered,0),1800);assert.equal(rows.reduce((sum,r)=>sum+r.cut,0),600);assert.equal(rows.reduce((sum,r)=>sum+r.issued,0),300);}
const encoded=new TextEncoder().encode(JSON.stringify(sample));
assert(encoded.length<1_000_000);
const reopened=JSON.parse(rust.jobdb_open(encoded));
assert.equal(reopened.records.tee.kind,'style');
for(const format of ['csv','xlsx']){const bytes=rust.jobdb_template(format);const preview=JSON.parse(rust.jobdb_preview(bytes,format,'{}'));assert.deepEqual(preview.errors,[]);}
const imported=JSON.parse(rust.jobdb_import(JSON.stringify(sample),'style',new TextEncoder().encode(JSON.stringify(sample.records.tee.data.style_file)),JSON.stringify({id:'copy',now,user:'local'})));
assert.equal(imported.records.copy.created_at,now);
assert.equal(imported.records.copy.user,'local');
let rejected=false;try{request(sample,{op:'put',id:'L-002',status:'planned',entity:{kind:'lay',data:sample.records['L-002'].data}});}catch{rejected=true;}assert(rejected);
let modeRejected=false;try{request(sample,{op:'put',id:'wrong-mode',status:'draft',entity:{kind:'marker_order',data:{order_id:'order0',fabric_group_id:'rib0',size_ratio:{S:1},width_mm:900,lay_type:'folded',rules:{},quality_preset:'balanced'}}});}catch{modeRejected=true;}assert(modeRejected);
const consumed=request(sample,{op:'put',id:'RF-26-001',status:'consumed',entity:{kind:'roll',data:sample.records['RF-26-001'].data}}).project;
let unavailable=false;try{request(consumed,{op:'put',id:'future-lay',status:'planned',entity:{kind:'lay',data:{cut_plan_id:'plan0',marker_id:'marker0',plies:1,colour:'Navy',assigned_rolls:[{roll_id:'RF-26-001',length_m:sample.records.marker0.data.length_m}]}}});}catch(error){unavailable=String(error).includes('unavailable');}assert(unavailable);
assert.deepEqual(request(sample,{op:'totals'}).data,{ordered:3600,planned:3600,spread:1200,cut:1200,issued:600});
assert.deepEqual(request(sample,{op:'statuses',kind:'order'}).data,['draft','confirmed','in_production','complete','archived']);
assert.equal(request(sample,{op:'next_version',order_id:'order0',fabric_group_id:'jersey',name:sample.records.marker0.data.name}).data,2);
assert.equal(request(sample,{op:'totals',open_only:true}).data.ordered,3600);
assert(request(sample,{op:'alerts',date:'2026-10-30'}).data.some(r=>r.text.includes('short roll')));
for(const id of ['marker0','marker1','marker2','marker3']) {
 const m=sample.records[id];assert(m.data.result.result.runtime_s>0);assert(m.data.result.result.placements.length>0);
}
console.log(JSON.stringify({checks:22,records:Object.keys(sample.records).length,bytes:encoded.length,orders:2,garments:3600,result:'passed'}));
