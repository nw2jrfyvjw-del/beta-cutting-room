import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,mkdirSync,writeFileSync,readFileSync,readdirSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve,relative} from 'node:path';
import {gunzipSync,brotliDecompressSync} from 'node:zlib';
import {createHash,randomBytes} from 'node:crypto';
import {finalizeAssets} from './finalize-assets.mjs';
const sha=b=>createHash('sha256').update(b).digest('hex');
function fixture(run){const root=mkdtempSync(join(tmpdir(),'beta-assets-')),dir=join(root,'app');mkdirSync(dir);for(const[name,body]of Object.entries({'index.html':'<html><head><script>window.fixture=1;</script></head><body>Home</body></html>','manifest.json':'{}','favicon.svg':'<svg/>','sw.js':'/* worker */\n','entry.js':'export const ready=true;'}))writeFileSync(join(dir,name),body);try{run(dir,root);}finally{assert(!relative(resolve(tmpdir()),resolve(root)).startsWith('..'));rmSync(root,{recursive:true,force:true});}}
test('both representations and server-marked HTML match the manifest; finalization is repeatable',()=>fixture(dir=>{
 const first=finalizeAssets(dir,['entry.js']);const list=JSON.parse(readFileSync(join(dir,'precache.json')));
 for(const file of ['entry.js','index.html']){const raw=readFileSync(join(dir,file));assert.deepEqual(gunzipSync(readFileSync(join(dir,file+'.gz'))),raw);assert.deepEqual(brotliDecompressSync(readFileSync(join(dir,file+'.br'))),raw);assert.equal(list.digests[file],sha(raw));}
 const marked=brotliDecompressSync(readFileSync(join(dir,'index.html.server.br')));assert(marked.toString().includes('name="beta-server"'));assert.equal(list.serverDigests['index.html'],sha(marked));
 assert(!readFileSync(join(dir,'index.html'),'utf8').includes('__BETA_BUILD__'));assert.equal(finalizeAssets(dir,['entry.js']).version,first.version);
}));
test('a new critical payload over the limit fails the build',()=>fixture(dir=>{writeFileSync(join(dir,'extra.bin'),randomBytes(900001));assert.throws(()=>finalizeAssets(dir,['entry.js','extra.bin']),/startup byte budget exceeded/);}));
test('a damaged compression cache is regenerated rather than published',()=>fixture((dir,root)=>{finalizeAssets(dir,['entry.js']);const cache=join(root,'.compression-cache'),file=readdirSync(cache).find(n=>n.endsWith('.br'));writeFileSync(join(cache,file),'broken');finalizeAssets(dir,['entry.js']);assert.deepEqual(brotliDecompressSync(readFileSync(join(dir,'entry.js.br'))),readFileSync(join(dir,'entry.js')));}));
