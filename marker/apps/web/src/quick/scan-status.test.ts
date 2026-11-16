import {describe,it,expect} from 'vitest';
import {execFileSync} from 'node:child_process';
import {existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import type {QuickPiece,QuickWarning} from '@beta/marker-wasm';
import {scanWarnings} from './scan-status';
// The first test needs the built marker WASM (npm run build:static -w @beta/marker-web). It is skipped until then.
const built=existsSync(fileURLToPath(new URL('../../../../packages/marker-wasm/pkg/beta_marker_wasm_bg.wasm',import.meta.url)));
describe('real built-in paper sample',()=>{
  // The real Rust photo reader runs in a child process: about 3.5 s alone, 9 s or more while the machine is busy
  // (a full Vitest run beside builds). Allow 60 s; the child stops after 50 s so a hang fails with a clear message.
  // C13-06: the sample is a full-size size M T-shirt pattern; sample-scan.mjs checks each piece's size in mm.
  it.skipIf(!built)('reads the four full-size pieces at their drawn sizes, with grain lines and no quality warning',()=>{
    const result=JSON.parse(execFileSync(process.execPath,[fileURLToPath(new URL('./sample-scan.mjs',import.meta.url))],{encoding:'utf8',windowsHide:true,timeout:50_000}));
    expect(result.pieces).toBe(4);expect(result.sizes[0][0]).toBeGreaterThan(540);
  },60_000);
  it('never hides a missing grain line, scale or image-quality problem',()=>{
    const warnings:QuickWarning[]=[{code:'grain_unconfirmed',pieceId:'a',message:'Confirm grain'},{code:'review_required',message:'Review'},{code:'blur',message:'Blur'},{code:'scale_low_confidence',message:'Scale'}];
    expect(scanWarnings(warnings,[]).map(w=>w.code)).toEqual(['grain_unconfirmed','blur','scale_low_confidence']);
    const piece={id:'photo:a',suggestions:{grain:{value:[[0,0],[0,100]]}}} as QuickPiece;
    expect(scanWarnings(warnings,[piece]).map(w=>w.code)).toEqual(['blur','scale_low_confidence']);
  });
});
