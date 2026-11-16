import {afterEach,describe,it,expect,vi} from 'vitest';
import {engineUrl,engineByteSize} from '../src/assets';
afterEach(()=>vi.unstubAllGlobals());
describe('content-addressed engine URLs',()=>{
 it('leaves package/custom assets unchanged without an app manifest',()=>{expect(engineUrl('./beta_marker_wasm_bg.wasm','https://local/pkg/custom.js').href).toBe('https://local/pkg/beta_marker_wasm_bg.wasm');expect(engineByteSize('missing')).toBe(0);});
 it('uses one build for the module and its companion binary',()=>{
  vi.stubGlobal('__BETA_WASM_FILES__',{'beta_marker_wasm.js':'beta_marker_wasm-1234567890123456.js','beta_marker_wasm_bg.wasm':'beta_marker_wasm_bg-fedcba9876543210.wasm'});
  const script=engineUrl('wasm/beta_marker_wasm.js','https://local/app/');expect(script.pathname).toBe('/app/wasm/beta_marker_wasm-1234567890123456.js');expect(engineUrl('./beta_marker_wasm_bg.wasm',script).pathname).toBe('/app/wasm/beta_marker_wasm_bg-fedcba9876543210.wasm');
  expect(engineUrl('./beta_marker_wasm_bg.wasm','https://local/app/wasm/custom.js').pathname).toBe('/app/wasm/beta_marker_wasm_bg.wasm');
 });
 it('reports decoded size rather than a compressed Content-Length',()=>{vi.stubGlobal('__BETA_WASM_BYTES__',{'core.wasm':2000000});expect(engineByteSize('core.wasm')).toBe(2000000);});
});
