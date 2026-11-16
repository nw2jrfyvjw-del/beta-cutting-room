import { releaseEnvironment } from '../../../deploy/release-build.mjs';
import {spawnSync} from 'node:child_process';
import {mkdirSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {resolve} from 'node:path';
const marker=fileURLToPath(new URL('../../../',import.meta.url));
if(!process.env.CARGO_TARGET_DIR)throw new Error('Set CARGO_TARGET_DIR outside the checkout.');
const env={...releaseEnvironment(),CARGO_BUILD_JOBS:process.env.CARGO_BUILD_JOBS||'3'};
function run(cmd,args){const p=spawnSync(cmd,args,{cwd:marker,env,stdio:'inherit'});if(p.error)throw p.error;if(p.status!==0)process.exit(p.status??1);}
const pkg=resolve(marker,'packages/marker-wasm/pkg');mkdirSync(pkg,{recursive:true});
// Same rules/session, with bulky tools left for their on-demand complete module.
run('cargo',['build','--locked','-p','beta-marker-jobdb','--features','startup','--target','wasm32-unknown-unknown','--profile','wasm-startup']);
run(process.env.WASM_BINDGEN||'wasm-bindgen',[resolve(env.CARGO_TARGET_DIR,'wasm32-unknown-unknown/wasm-startup/beta_marker_jobdb.wasm'),'--target','web','--out-dir',pkg,'--out-name','beta_marker_jobdb_startup','--remove-name-section','--remove-producers-section']);
// The complete database keeps its existing profile. Nesting is built separately at release opt-level 3.
run('cargo',['build','--locked','-p','beta-marker-jobdb','--target','wasm32-unknown-unknown','--profile','wasm-small']);
run(process.env.WASM_BINDGEN||'wasm-bindgen',[resolve(env.CARGO_TARGET_DIR,'wasm32-unknown-unknown/wasm-small/beta_marker_jobdb.wasm'),'--target','web','--out-dir',pkg,'--remove-name-section','--remove-producers-section']);
