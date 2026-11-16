import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,mkdirSync,writeFileSync,rmSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {gzipSync,brotliCompressSync} from 'node:zlib';
import {serve} from './serve.mjs';
test('static delivery negotiates representations and validates cache entries',async()=>{
 const root=mkdtempSync(join(tmpdir(),'beta-static-')),name='wasm/beta_marker_test_bg-0123456789abcdef.wasm',body='synthetic representation body';mkdirSync(join(root,'wasm'));let server;
 try{writeFileSync(join(root,name),body);writeFileSync(join(root,name+'.br'),brotliCompressSync(Buffer.from(body)));writeFileSync(join(root,name+'.gz'),gzipSync(body));server=await serve(root,0,'/app/');const url='http://127.0.0.1:'+server.address().port+'/app/'+name;
  for(const [accept,encoding]of [['br, gzip','br'],['br;q=0, gzip','gzip'],['identity',null]]){const r=await fetch(url,{headers:{'Accept-Encoding':accept}});assert.equal(r.headers.get('content-encoding'),encoding);assert.equal(await r.text(),body);assert.match(r.headers.get('cache-control'),/immutable/);assert.match(r.headers.get('vary'),/Accept-Encoding/i);const cached=await fetch(url,{headers:{'Accept-Encoding':accept,'If-None-Match':r.headers.get('etag')}});assert.equal(cached.status,304);assert.equal(await cached.text(),'');}
  assert.equal((await fetch(url.replace(name,'%2e%2e%2foutside'))).status,404);
 }finally{if(server)await new Promise(r=>server.close(r));rmSync(root,{recursive:true,force:true});}
});
