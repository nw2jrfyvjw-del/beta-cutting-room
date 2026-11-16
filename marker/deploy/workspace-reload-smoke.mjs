// QA9-P5-06: a reload right after a finished Nest must bring the new marker back (not the demo).
// Serves a static app build, opens the marker workspace in headless Chrome/Edge, optionally opens a marker job file,
// nests it in the browser, reloads at once when Nest is usable again, and compares the marker after the reload.
// Usage: node marker/deploy/workspace-reload-smoke.mjs <static app folder> <output dir> [job.json] [seconds]
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { extname, join, resolve, sep } from 'node:path';

const [rootArg, outArg, jobArg, secondsArg] = process.argv.slice(2);
if (!rootArg || !outArg) throw new Error('Usage: workspace-reload-smoke.mjs <static app folder> <output dir> [job.json] [seconds]');
const root = resolve(rootArg), out = resolve(outArg), seconds = Number(secondsArg ?? 2);
mkdirSync(out, { recursive: true });
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.png': 'image/png', '.webmanifest': 'application/manifest+json' };
const server = createServer((req, res) => {
  try {
    let file = resolve(root, '.' + decodeURIComponent(new URL(req.url, 'http://x').pathname));
    if (file !== root && !file.startsWith(root + sep)) throw new Error('outside');
    if (statSync(file).isDirectory()) file = join(file, 'index.html');
    res.setHeader('Content-Type', TYPES[extname(file)] ?? 'application/octet-stream'); res.end(readFileSync(file));
  } catch { res.statusCode = 404; res.end(); }
});
await new Promise(r => server.listen(0, '127.0.0.1', r));
const origin = `http://127.0.0.1:${server.address().port}`;

const browser = [process.env.CHROME_PATH, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p));
if (!browser) throw new Error('No headless Chrome/Edge found (set CHROME_PATH).');
const profile = mkdtempSync(join(out, 'profile-'));
const proc = spawn(browser, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--enable-automation', '--disable-gpu', 'about:blank'], { stdio: 'ignore', windowsHide: true });
const delay = ms => new Promise(r => setTimeout(r, ms));
let port;
for (let i = 0; i < 150 && !port; i++) { try { port = readFileSync(join(profile, 'DevToolsActivePort'), 'utf8').split('\n')[0]; } catch { await delay(100); } }
if (!port) throw new Error('The headless browser did not start.');
const target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === 'page');
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((ok, bad) => { ws.onopen = ok; ws.onerror = bad; });
let nextId = 0; const pending = new Map(); const report = { origin, job: jobArg ?? 'built-in sample', seconds, errors: [], dialogs: [], checks: [] };
ws.onmessage = event => {
  const msg = JSON.parse(event.data);
  if (msg.id && pending.has(msg.id)) { const p = pending.get(msg.id); pending.delete(msg.id); msg.error ? p.reject(new Error(JSON.stringify(msg.error))) : p.resolve(msg.result); return; }
  if (msg.method === 'Runtime.exceptionThrown') report.errors.push(msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text);
  // A leave guard would show here; record it and let the reload go on.
  if (msg.method === 'Page.javascriptDialogOpening') { report.dialogs.push(msg.params.type); void send('Page.handleJavaScriptDialog', { accept: true }); }
};
const send = (method, params = {}) => new Promise((resolve, reject) => { const id = ++nextId; pending.set(id, { resolve, reject }); ws.send(JSON.stringify({ id, method, params })); });
const evaluate = async expression => { const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text); return r.result.value; };
const until = async (expression, label, ms) => { const end = Date.now() + ms; while (Date.now() < end) { try { if (await evaluate(expression)) return; } catch { /* page busy or reloading */ } await delay(100); } throw new Error(`Timed out: ${label}`); };
const check = (name, ok, detail) => { report.checks.push({ name, ok: !!ok, detail }); console.log(ok ? 'PASS' : 'FAIL', name, detail ?? ''); };
const marker = `(() => ({ title: document.querySelector('#job-title')?.textContent ?? '', placed: document.querySelectorAll('#canvas [data-index]').length,
  stats: document.querySelector('#stats')?.textContent?.replace(/\\s+/g, ' ').trim() ?? '', message: document.querySelector('#message')?.textContent ?? '',
  saved: document.querySelector('#sb-save')?.textContent?.trim() ?? '' }))()`;

try {
  await send('Page.enable'); await send('Runtime.enable'); await send('DOM.enable');
  await send('Emulation.setDeviceMetricsOverride', { width: 1600, height: 900, deviceScaleFactor: 1, mobile: false });
  await send('Page.navigate', { url: `${origin}/?reload-smoke=1#/marker` });
  await until(`!document.getElementById('boot') && /Checks are on/.test(document.querySelector('#wasm-status')?.textContent ?? '')`, 'marker engine', 120000);
  if (jobArg) {
    const { root: doc } = await send('DOM.getDocument', { depth: -1, pierce: true });
    const { nodeId } = await send('DOM.querySelector', { nodeId: doc.nodeId, selector: '#open-file' });
    const before = await evaluate(`document.querySelector('#message')?.textContent ?? ''`);
    await send('DOM.setFileInputFiles', { nodeId, files: [resolve(jobArg)] });
    await until(`(document.querySelector('#message')?.textContent ?? '') !== ${JSON.stringify(before)}`, 'job opened', 60000);
  } else {
    await evaluate(`(document.querySelector('#demo').click(), true)`);
  }
  await evaluate(`(() => { const t = document.querySelector('#time'); t.value = '${seconds}'; t.dispatchEvent(new Event('input', { bubbles: true })); t.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
  // The strictest "reload at once": the page reloads itself in the same moment Nest becomes usable again (a
  // DevTools reload from outside comes later and can hide a delayed save). The marker on screen is noted first.
  await evaluate(`(() => {
    const nest = document.querySelector('#nest'); let started = false;
    new MutationObserver(() => {
      if (nest.disabled) { started = true; return; }
      if (!started) return;
      sessionStorage.setItem('reload-smoke-before', JSON.stringify(${marker}));
      location.reload();
    }).observe(nest, { attributes: true, attributeFilter: ['disabled'] });
    nest.click(); return true; })()`);
  await until(`!!sessionStorage.getItem('reload-smoke-before') || document.querySelector('#nest').disabled`, 'nest started', 20000);
  await until(`!!sessionStorage.getItem('reload-smoke-before')`, 'nest finished and page reloaded', 600000);
  const before = await evaluate(`JSON.parse(sessionStorage.getItem('reload-smoke-before'))`);
  check('Nest finished in the browser', /Nesting finished|Kept the previous/.test(before.message) && before.placed > 0, before.message);
  await until(`!document.getElementById('boot') && document.querySelectorAll('#canvas [data-index]').length > 0 && /Restored the marker|Checks are on/.test((document.querySelector('#message')?.textContent ?? '') + (document.querySelector('#wasm-status')?.textContent ?? ''))`, 'reloaded workspace', 120000);
  await until(`/Restored the marker/.test(document.querySelector('#message')?.textContent ?? '')`, 'restore note', 15000).catch(() => {});
  const after = await evaluate(marker);
  report.before = before; report.after = after;
  check('The reloaded workspace shows the nested marker, not the demo', after.title === before.title && after.placed === before.placed && !/Everyday shirt/.test(after.title) || (!jobArg && after.placed === before.placed && /Restored the marker/.test(after.message)), `${before.title} (${before.placed}) -> ${after.title} (${after.placed})`);
  check('Same length and efficiency after the reload', after.stats === before.stats, `${before.stats} | ${after.stats}`);
  check('The restore note names the marker', /Restored the marker/.test(after.message), after.message);
  check('No leave guard was needed', report.dialogs.length === 0, report.dialogs.join(','));
  check('No page errors', report.errors.length === 0, report.errors.slice(0, 3).join(' | '));
  const shot = await send('Page.captureScreenshot', { format: 'png' }); writeFileSync(join(out, 'after-reload.png'), Buffer.from(shot.data, 'base64'));
} catch (error) { check('Smoke finished', false, String(error)); }
finally {
  writeFileSync(join(out, 'workspace-reload.json'), JSON.stringify(report, null, 2));
  console.log(`${report.checks.filter(c => c.ok).length}/${report.checks.length} passed`);
  try { await Promise.race([send('Browser.close'), delay(3000)]); } catch { /* closed */ }
  proc.kill(); server.close();
  await delay(500); try { rmSync(profile, { recursive: true, force: true }); } catch { /* profile in use */ }
  process.exit(report.checks.every(c => c.ok) ? 0 : 1);
}
