// critic11 headless driver (QA only). Based on the int9 cdp.mjs.
// Differences: optional "real user" mode (navigator.webdriver false, so first-visit dialogs appear), real mouse and
// keyboard input, long-task recording (hangs), console warnings, failed requests, dialogs, file chooser.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';

const CHROME = [process.env.CHROME_PATH, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'].find(p => p && existsSync(p));
export const wait = ms => new Promise(r => setTimeout(r, ms));

export async function launch({ profile, realUser = true, keepProfile = false, extraArgs = [] }) {
  if (!keepProfile) rmSync(profile, { recursive: true, force: true });
  mkdirSync(profile, { recursive: true });
  try { rmSync(`${profile}/DevToolsActivePort`, { force: true }); } catch { /* none */ }
  const args = ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check',
    '--disable-extensions', '--disable-gpu', '--hide-scrollbars', '--mute-audio'];
  if (realUser) args.push('--disable-blink-features=AutomationControlled'); else args.push('--enable-automation');
  const proc = spawn(CHROME, [...args, ...extraArgs, 'about:blank'], { stdio: 'ignore', windowsHide: true });
  let port;
  // int15: Chrome may still hold the file while it writes it (EBUSY on Windows when several start at once): try again.
  for (let i = 0; i < 200; i++) { const f = `${profile}/DevToolsActivePort`; if (existsSync(f)) { try { port = readFileSync(f, 'utf8').split('\n')[0]; } catch (e) { if (e?.code !== 'EBUSY' && e?.code !== 'EPERM') throw e; } if (port) break; } await wait(100); }
  if (!port) throw new Error('Headless browser did not start.');
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const page = targets.find(t => t.type === 'page');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = reject; });
  let id = 0; const pending = new Map(); const listeners = new Map();
  const log = { errors: [], warnings: [], failed: [], external: [], dialogs: [], http404: [] };
  ws.onmessage = event => {
    const msg = JSON.parse(event.data);
    if (msg.method && listeners.has(msg.method)) for (const fn of listeners.get(msg.method)) fn(msg.params);
    if (msg.id && pending.has(msg.id)) { const { resolve, reject } = pending.get(msg.id); pending.delete(msg.id); msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result); return; }
    const p = msg.params;
    if (msg.method === 'Runtime.exceptionThrown') log.errors.push({ t: Date.now(), kind: 'exception', text: p.exceptionDetails.exception?.description ?? p.exceptionDetails.text, url: p.exceptionDetails.url });
    else if (msg.method === 'Runtime.consoleAPICalled' && (p.type === 'error' || p.type === 'warning' || p.type === 'assert')) {
      const text = p.args.map(a => a.value ?? a.description ?? '').join(' ');
      (p.type === 'warning' ? log.warnings : log.errors).push({ t: Date.now(), kind: 'console.' + p.type, text });
    } else if (msg.method === 'Log.entryAdded' && (p.entry.level === 'error' || p.entry.level === 'warning')) {
      (p.entry.level === 'error' ? log.errors : log.warnings).push({ t: Date.now(), kind: 'log.' + p.entry.source, text: p.entry.text, url: p.entry.url });
    } else if (msg.method === 'Network.loadingFailed' && !p.canceled) log.failed.push({ t: Date.now(), text: p.errorText, id: p.requestId });
    else if (msg.method === 'Network.responseReceived' && p.response.status >= 400) log.http404.push({ status: p.response.status, url: p.response.url });
    else if (msg.method === 'Network.requestWillBeSent') { const u = p.request.url; if (!/^(data|blob|about|chrome-extension|http:\/\/127\.0\.0\.1|ws:\/\/127\.0\.0\.1|http:\/\/localhost)/.test(u)) log.external.push(u); }
    else if (msg.method === 'Page.javascriptDialogOpening') { log.dialogs.push({ type: p.type, message: p.message }); send('Page.handleJavaScriptDialog', { accept: api.dialogAccept, promptText: api.promptText ?? '' }).catch(() => {}); }
  };
  const send = (method, params = {}) => new Promise((resolve, reject) => { const n = ++id; pending.set(n, { resolve, reject }); ws.send(JSON.stringify({ id: n, method, params })); });
  await send('Page.enable'); await send('Runtime.enable'); await send('Network.enable'); await send('Log.enable'); await send('DOM.enable');
  await send('Emulation.setFocusEmulationEnabled', { enabled: true });
  // Long tasks (main-thread blocks) are recorded from the first script on every document.
  await send('Page.addScriptToEvaluateOnNewDocument', { source: `
    window.__lt = []; try { new PerformanceObserver(l => { for (const e of l.getEntries()) window.__lt.push({ start: Math.round(e.startTime), ms: Math.round(e.duration), href: location.hash }); }).observe({ type: 'longtask', buffered: true }); } catch (e) {}
  ` });
  const api = {
    log, send, proc, dialogAccept: true, promptText: '',
    get errors() { return log.errors; },
    on(method, fn) { if (!listeners.has(method)) listeners.set(method, []); listeners.get(method).push(fn); },
    async size(width, height, mobile = false) {
      await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile, screenWidth: width, screenHeight: height });
      await send('Emulation.setTouchEmulationEnabled', mobile ? { enabled: true, maxTouchPoints: 5 } : { enabled: false });
      if (mobile) await send('Emulation.setUserAgentOverride', { userAgent: 'Mozilla/5.0 (Linux; Android 13; Pixel 6) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/129.0 Mobile Safari/537.36' });
    },
    async scheme(value, reduced = false) { await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value }, { name: 'prefers-reduced-motion', value: reduced ? 'reduce' : 'no-preference' }] }); },
    async goto(url, settle = 1500) { await send('Page.navigate', { url }); await wait(settle); },
    async reload() { await send('Page.reload', { ignoreCache: false }); await wait(1500); },
    async eval(expression) { const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text); return r.result.value; },
    async until(expression, label, ms = 60000) { const end = Date.now() + ms; let last; while (Date.now() < end) { try { last = await api.eval(expression); if (last) return last; } catch { /* busy */ } await wait(150); } throw new Error(`Timed out (${ms} ms): ${label}`); },
    /** Center of the first visible element matching a selector (scrolled into view), or null. */
    async box(selector) {
      return api.eval(`(() => { const all = [...document.querySelectorAll(${JSON.stringify(selector)})]; const el = all.find(e => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden'; }); if (!el) return null; el.scrollIntoView({ block: 'center', inline: 'center' }); const r = el.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, w: r.width, h: r.height, text: (el.innerText || el.value || el.getAttribute('aria-label') || '').slice(0, 80) }; })()`);
    },
    /** Click by visible text inside elements matching `selector` (default: buttons and links). */
    async boxText(text, selector = 'button, a, [role=button], [role=menuitem], [role=tab], summary, label') {
      return api.eval(`(() => { const want = ${JSON.stringify(text)}; const all = [...document.querySelectorAll(${JSON.stringify(selector)})]; const vis = e => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden'; }; const el = all.find(e => vis(e) && (e.innerText || e.getAttribute('aria-label') || '').trim() === want) || all.find(e => vis(e) && (e.innerText || e.getAttribute('aria-label') || '').trim().startsWith(want)); if (!el) return null; el.scrollIntoView({ block: 'center', inline: 'center' }); const r = el.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, w: r.width, h: r.height, text: (el.innerText || '').slice(0, 80) }; })()`);
    },
    async mouse(x, y, { button = 'left', clickCount = 1 } = {}) {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button, clickCount });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button, clickCount });
    },
    async tap(x, y) {
      await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
      await send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    },
    async drag(x1, y1, x2, y2, steps = 8) {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: x1, y: y1 });
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: x1, y: y1, button: 'left', clickCount: 1 });
      for (let i = 1; i <= steps; i++) await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: x1 + (x2 - x1) * i / steps, y: y1 + (y2 - y1) * i / steps, button: 'left', buttons: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: x2, y: y2, button: 'left', clickCount: 1 });
    },
    async click(selector, { must = true, settle = 250 } = {}) {
      const b = await api.box(selector); if (!b) { if (must) throw new Error(`No visible element: ${selector}`); return null; }
      await api.mouse(b.x, b.y); await wait(settle); return b;
    },
    async clickText(text, selector, { must = true, settle = 250 } = {}) {
      const b = await api.boxText(text, selector); if (!b) { if (must) throw new Error(`No visible element with text: ${text}`); return null; }
      await api.mouse(b.x, b.y); await wait(settle); return b;
    },
    async type(text) { await send('Input.insertText', { text }); },
    async key(key, { code, modifiers = 0, text } = {}) {
      const map = { Enter: [13, '\r'], Tab: [9, ''], Escape: [27, ''], Backspace: [8, ''], Delete: [46, ''], ArrowLeft: [37, ''], ArrowRight: [39, ''], ArrowUp: [38, ''], ArrowDown: [40, ''], Home: [36, ''], End: [35, ''], ' ': [32, ' '] };
      const [vk, t] = map[key] ?? [key.length === 1 ? key.toUpperCase().charCodeAt(0) : 0, key.length === 1 ? key : ''];
      const txt = text ?? (modifiers & 2 || modifiers & 4 ? '' : t);
      await send('Input.dispatchKeyEvent', { type: txt ? 'keyDown' : 'rawKeyDown', key, code: code ?? (key.length === 1 ? 'Key' + key.toUpperCase() : key), windowsVirtualKeyCode: vk, modifiers, text: txt || undefined });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code: code ?? (key.length === 1 ? 'Key' + key.toUpperCase() : key), windowsVirtualKeyCode: vk, modifiers });
    },
    /** Select all in the focused field and type a new value. */
    async fill(selector, value) {
      const b = await api.click(selector); await api.key('a', { modifiers: 2 }); await api.key('Backspace'); await api.type(String(value)); await api.key('Tab'); return b;
    },
    async setFiles(selector, files) {
      const { root } = await send('DOM.getDocument', { depth: -1, pierce: true });
      const { nodeId } = await send('DOM.querySelector', { nodeId: root.nodeId, selector });
      if (!nodeId) throw new Error(`No file input: ${selector}`);
      await send('DOM.setFileInputFiles', { nodeId, files });
    },
    async longTasks(min = 0) { try { return (await api.eval('window.__lt || []')).filter(t => t.ms >= min); } catch { return []; } },
    async shot(path, full = false) {
      let params = { format: 'png' };
      if (full) { const m = await send('Page.getLayoutMetrics'); const h = Math.min(9000, Math.ceil(m.cssContentSize.height)); params = { ...params, captureBeyondViewport: true, clip: { x: 0, y: 0, width: m.cssLayoutViewport.clientWidth, height: h, scale: 1 } }; }
      const r = await send('Page.captureScreenshot', params); writeFileSync(path, Buffer.from(r.data, 'base64'));
    },
    async offline(on) { await send('Network.emulateNetworkConditions', { offline: on, latency: 0, downloadThroughput: -1, uploadThroughput: -1 }); },
    async close() { await Promise.race([send('Browser.close').catch(() => {}), wait(3000)]); try { proc.kill(); } catch { /* gone */ } },
  };
  return api;
}

/** Summary of what the page logged; `since` filters by time. */
export function digest(b, since = 0) {
  const pick = a => a.filter(e => !e.t || e.t >= since).map(e => `${e.kind ?? ''}: ${String(e.text).slice(0, 300)}${e.url ? ' @' + e.url : ''}`);
  return { errors: pick(b.log.errors), warnings: pick(b.log.warnings), failed: b.log.failed.length, http4xx: b.log.http404.map(h => `${h.status} ${h.url}`), external: [...new Set(b.log.external)], dialogs: b.log.dialogs };
}
