// Compare real generated WASM with native production examples.
// Usage: node production-parity.mjs <wasm-directory> <native-example-directory>
import {readFile} from 'node:fs/promises';
import {resolve,join} from 'node:path';
import {pathToFileURL} from 'node:url';
import assert from 'node:assert/strict';
const [wasmDir,examples]=process.argv.slice(2).map(p=>resolve(p));
const load=async name=>{const raw=await import(pathToFileURL(join(wasmDir,`${name}.js`)).href);await raw.default({module_or_path:await readFile(join(wasmDir,`${name}_bg.wasm`))});return raw;};
const raw=await load('beta_marker_wasm');
const job=await readFile(join(examples,'job.json'),'utf8');
const result=await readFile(join(examples,'result.json'),'utf8');
let cases=0;
for(const format of ['svg','plt','pdf','dxf','iso']) {
  assert.deepEqual(Buffer.from(raw.export_marker(job,result,format,'{}')),await readFile(join(examples,`production.${format}`)));cases++;
}
assert.deepEqual(JSON.parse(raw.production_plot_preview(job,result,'{"pdf_tile_mm":210}')),JSON.parse(await readFile(join(examples,'preview.json'),'utf8')));cases++;
const profile=await readFile(join(examples,'profile.json'),'utf8');
assert.equal(raw.production_plotter_hpgl(job,result,'{}',profile),await readFile(join(examples,'profiled.plt'),'utf8'));cases++;
assert.equal(raw.production_calibration_square(100),await readFile(join(examples,'calibration-100mm.plt'),'utf8'));cases++;
assert.ok(Math.abs(raw.production_parse_length('1 1/8 in','mm')-28.575)<1e-10);
assert.equal(raw.production_format_inches(28.575,32),'1 1/8 in');
assert.equal(raw.production_format_length(25.4,'cm',2),'2.54 cm');
assert.equal(raw.production_name('{style}-{width}',JSON.stringify({style:'A/B',width:'1500'})),'A_B-1500');cases++;
let state=JSON.stringify({paused:false,items:[]});
for(const command of [{kind:'add',id:'one',job:JSON.parse(job),options:{}},{kind:'begin',id:'one'},{kind:'finish',id:'one',result:JSON.parse(result)},{kind:'approve',id:'one'}])state=raw.production_batch_step(state,JSON.stringify(command));
assert.equal(JSON.parse(raw.production_batch_rows(state))[0].status,'approved');cases++;
assert.throws(()=>raw.production_batch_step(state,JSON.stringify({kind:'remove',id:'one'})));
state=raw.production_batch_step(state,JSON.stringify({kind:'add',id:'queued',job:JSON.parse(job),options:{}}));
state=raw.production_batch_step(state,JSON.stringify({kind:'remove',id:'queued'}));
assert.deepEqual(JSON.parse(state).items.map(i=>i.id),['one']);cases++;
const cut=JSON.parse(raw.production_hpgl_cutter(job,result));assert.equal(cut.hpgl,await readFile(join(examples,'cutter.plt'),'utf8'));assert.deepEqual(cut.travel,JSON.parse(await readFile(join(examples,'cutter-travel.json'),'utf8')));cases++;
const report=await load('beta_marker_cutroom_wasm');
const input=await readFile(join(examples,'costing-input.json'));
for(const format of ['pdf','xlsx']) {const reply=report.api_request(`/api/production/report/${format}`,input);try{assert.equal(reply.status,200);assert.deepEqual(Buffer.from(reply.body),await readFile(join(examples,`costing.${format}`)));cases++;}finally{reply.free();}}
const csv=report.api_request('/api/production/report/csv',input);try{assert.equal(csv.status,200);for(const [name,text]of Object.entries(JSON.parse(new TextDecoder().decode(csv.body))))assert.equal(text,await readFile(join(examples,name),'utf8'));cases++;}finally{csv.free();}
const summary=report.api_request('/api/production/report',input);try{assert.equal(summary.status,200);assert.equal(JSON.parse(new TextDecoder().decode(summary.body)).marker_efficiency,0.8);cases++;}finally{summary.free();}
console.log(`Production WASM/native parity: ${cases}/${cases} passed`);
