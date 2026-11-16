import {readyScreen} from './ready-screen.mjs';
// Readiness on a throttled link and slowed desktop CPU, fresh browser profile (not real phone hardware). node load.mjs <static> <out> <mode shop|factory> [kbps] [cpu]
import { launch, wait } from './cdp2.mjs';
import { serve } from './serve.mjs';
import { mkdirSync, writeFileSync } from 'node:fs';
const [dir, out, mode = 'shop', kbps = '1600', cpu = '4'] = process.argv.slice(2);
const readinessTimeout = Number(process.env.BETA_LOAD_READY_TIMEOUT_MS ?? 300000);
mkdirSync(out, { recursive: true });
const server = await serve(dir, 0, '/beta-cutting-room/app/', { bps: Number(kbps) * 1000 / 8, latency: 150 });
const port = server.address().port;
const b = await launch({ profile: `${out}/profile-load-${mode}-${port}` });
try {
const mobile = mode === 'shop';
await b.size(mobile ? 390 : 1366, mobile ? 844 : 768, mobile);
await b.send('Emulation.setCPUThrottlingRate', { rate: Number(cpu) });
server.reset();
const t0 = Date.now();
await b.send('Page.navigate', { url: `http://127.0.0.1:${port}/beta-cutting-room/app/` });
const marks = {};
await b.until(`document.querySelector('#mc-shop')`, 'chooser', 180000); marks.chooser = Date.now() - t0;
const sel = mode === 'shop' ? '#mc-shop' : '#mc-factory';
const r = await b.box(sel); if (mobile) await b.tap(r.x, r.y); else await b.mouse(r.x, r.y);
const t1 = Date.now();
await readyScreen(b,mode,readinessTimeout);
marks.afterChoice = Date.now() - t1; marks.total = Date.now() - t0;
const trace = server.log.map(e => ({ ...e }));
if (mode === 'factory' && !trace.some(e => /\/beta_marker_jobdb(?:_startup)?_bg(?:-[a-f0-9]+)?\.wasm$/.test(e.path) && e.doneMs !== null && e.sentBytes === e.bytes)) throw new Error('Database WASM did not finish transferring before readiness');
const bytes = trace.reduce((s, e) => s + e.sentBytes, 0);
await b.shot(`${out}/load-${mode}.png`);
const browser = (await b.send('Browser.getVersion')).product;
const res = { browser, usable: "Factory: welcome dismissed, visible Home and persistent database ready, command search opens with input focus. Shop: calculator screen ready.", latencyMs: 150, bytes, mode, kbps: Number(kbps), cpu: Number(cpu), marks, requests: trace.length, trace, kB: Math.round(bytes / 1024), biggest: [...trace].sort((a, z) => z.bytes - a.bytes).slice(0, 5).map(e => `${e.path} ${Math.round(e.bytes / 1024)} kB`) };
console.log(JSON.stringify(res));
writeFileSync(`${out}/load-${mode}.json`, JSON.stringify(res, null, 1));
} finally { await b.close(); server.close(); }
