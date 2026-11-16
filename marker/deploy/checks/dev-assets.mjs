// The README's dev server must serve the same content addresses its module loaders request.
import {createServer} from 'vite';
import {fileURLToPath} from 'node:url';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';
const root=fileURLToPath(new URL('../../apps/web/',import.meta.url)),server=await createServer({root,server:{host:'127.0.0.1',port:0}});
try{await server.listen();const base='http://127.0.0.1:'+server.httpServer.address().port,files=JSON.parse(server.config.define.__BETA_WASM_FILES__);assert(Object.keys(files).length>=12,'build all six WASM files first');for(const [plain,address]of Object.entries(files)){const r=await fetch(base+'/wasm/'+address);assert.equal(r.status,200,address);const body=Buffer.from(await r.arrayBuffer());if(plain.endsWith('.wasm'))assert.equal(createHash('sha256').update(body).digest('hex').slice(0,16),/-([a-f0-9]{16})\.wasm$/.exec(address)[1]);else{const companion=plain.replace('.js','_bg.wasm');assert(body.toString().includes(files[companion]));}assert(body.length>0);}console.log('PASS: all six dev engine pairs use working content addresses');}finally{await server.close();}
