// Regression against the actual Rust WASM scanner, not the practice mock (C13-06: the sample is full size).
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const pkg=new URL('../../../../packages/marker-wasm/pkg/',import.meta.url);
const raw=await import(new URL('beta_marker_wasm.js',pkg));
raw.initSync({module:readFileSync(new URL('beta_marker_wasm_bg.wasm',pkg))});
const scan=JSON.parse(raw.quick_scan(new Uint8Array(readFileSync(new URL('./sample-tshirt.png',import.meta.url))),JSON.stringify({reference:'a4-sheet',photoId:'sample'})));
// The Shop names the pieces in this order (shop/flows.ts SAMPLE_PIECES): top row first, left to right.
const truth=[['Front',550,697],['Back',550,696.9],['Sleeve',395.3,250],['Neck binding',321.9,60]];
assert.equal(scan.pieces.length,truth.length);
const box=o=>{const xs=o.map(p=>p[0]),ys=o.map(p=>p[1]);return[Math.max(...xs)-Math.min(...xs),Math.max(...ys)-Math.min(...ys)];};
const mid=o=>o.reduce((s,p)=>s+p[0],0)/o.length;
scan.pieces.forEach((p,k)=>{const [w,h]=box(p.outline),[name,tw,th]=truth[k];
  assert.ok(Math.abs(w-tw)<3&&Math.abs(h-th)<3,`${name}: read ${w.toFixed(1)} x ${h.toFixed(1)} mm, drawn ${tw} x ${th} mm`);});
assert.ok(mid(scan.pieces[0].outline)<mid(scan.pieces[1].outline),'the front (left) is read before the back');
assert.ok(scan.pieces.every(p=>p.suggestions.grain));
// One A4 sheet on a full-size pattern: the scanner says the scale far from the sheet is uncertain, and the app's two
// tape checks settle it (as for any real photo). No other quality warning.
const routine=new Set(['grain_unconfirmed','review_required','scale_low_confidence']);
assert.deepEqual(scan.warnings.filter(w=>!routine.has(w.code)),[]);
console.log(JSON.stringify({pieces:scan.pieces.length,sizes:scan.pieces.map(p=>box(p.outline).map(v=>+v.toFixed(1))),confidence:scan.scale.confidence,estimatedErrorMm:+scan.scale.expectedErrorMm.toFixed(1)}));
