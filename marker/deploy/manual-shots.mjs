// Take the pictures of the user manual (marker/docs/USER-MANUAL.html) from a built browser app, with a headless
// Chrome or Edge and the app's invented sample factory. Nothing is sent anywhere.
//
//   node marker/deploy/manual-shots.mjs <built static app> [out folder = marker/docs/manual] [port = 9601]
//
// Build the app first: `npm run build:static -w @beta/marker-web` (folder marker/out/static-app). Desktop pictures are
// 1280 x 750 screen pixels saved at 1024 x 600; phone pictures are 390 x 750 saved at 312 x 600 (WebP). Run it again
// after a screen changes, so the manual shows the current app.
import { mkdirSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { launch, wait } from './checks/cdp2.mjs';
import { serve } from './checks/serve.mjs';

const [app, outArg, portArg = '9601'] = process.argv.slice(2);
if (!app) { console.error('Usage: node manual-shots.mjs <built static app> [out folder] [port]'); process.exit(2); }
const out = outArg ?? fileURLToPath(new URL('../docs/manual/', import.meta.url));
mkdirSync(out, { recursive: true });
const port = Number(portArg);
const server = await serve(app, port, '/beta-cutting-room/app/');
const base = `http://127.0.0.1:${port}/beta-cutting-room/app/`;
const profiles = fileURLToPath(new URL('../out/manual-shots-profiles/', import.meta.url));
const taken = [];

async function picture(b, name, w, h) {
  // No message box over a picture.
  await b.eval(`([...document.querySelectorAll('.toast-region button, .toast button, .toast-close')].forEach(x => x.click()), document.activeElement?.blur?.(), 1)`).catch(() => {});
  await wait(600);
  const r = await b.send('Page.captureScreenshot', { format: 'webp', quality: 72, clip: { x: 0, y: 0, width: w, height: h, scale: 0.8 } });
  writeFileSync(`${out}/${name}.webp`, Buffer.from(r.data, 'base64'));
  taken.push(name);
  console.log(`${name}.webp`);
}
const visible = sel => `(() => { const e = document.querySelector(${JSON.stringify(sel)}); return !!e && e.getBoundingClientRect().height > 0; })()`;

// ---------- Phone: the first-visit choice and the Small shop cloth calculator ----------
{
  const b = await launch({ profile: `${profiles}phone`, realUser: true });
  await b.size(390, 844, true);
  await b.scheme('light');
  await b.goto(base, 500);
  await b.until(`document.querySelector('#mc-shop')`, 'mode choice', 120000);
  await picture(b, 'mode-choice', 390, 750);
  let r = await b.box('#mc-shop'); await b.tap(r.x, r.y);
  await b.until(`document.querySelector('#shop-calc')`, 'Shop home', 60000);
  r = await b.box('#shop-calc'); await b.tap(r.x, r.y); await wait(800);
  await b.until(`document.querySelector('#g-t_shirt')`, 'garments', 60000);
  r = await b.box('#g-t_shirt'); await b.tap(r.x, r.y);
  await b.until(`document.querySelector('#qty-3')`, 'sizes', 60000);
  for (const [id, v] of Object.entries({ 'qty-0': 1, 'qty-1': 2, 'qty-2': 2, 'qty-3': 1 })) { await b.click('#' + id); await b.key('a', { modifiers: 2 }); await b.key('Backspace'); await b.type(String(v)); await wait(120); }
  await b.key('Tab'); await wait(300);
  await b.clickText('Next', 'a,button'); await wait(900);
  await b.clickText('cm', 'a,button,label'); await wait(400);
  await b.clickText('150', 'a,button,label'); await wait(400);
  await b.clickText('Next', 'a,button'); await wait(900);
  await b.clickText('3 metres', 'a,button');
  await b.until(`/Buy main fabric/.test(document.body.innerText)`, 'result', 600000);
  await b.eval('window.scrollTo(0, 0), 1');
  await picture(b, 'shop-result', 390, 750);
  await b.close();
}

// ---------- Desktop: the Factory office with the sample factory ----------
{
  const b = await launch({ profile: `${profiles}desk`, realUser: false });
  await b.size(1280, 750);
  await b.scheme('light');
  await b.goto(`${base}?manual=1#/home`, 2500);
  await b.until(`document.querySelector('[data-act="sample"]')`, 'Home', 120000);
  await b.click('[data-act="sample"]');
  await b.until(`/Garments ordered/.test(document.querySelector('#home-kpis')?.innerText ?? '')`, 'sample factory', 120000);
  await wait(1500);
  await picture(b, 'office-home', 1280, 750);

  const openOrder = async po => {
    await b.eval(`location.hash = '#/home'`); await wait(1200);
    await b.eval(`(() => { const r = [...document.querySelectorAll('#home-orders tbody tr')].find(r => r.innerText.includes(${JSON.stringify(po)})); r?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })); return 1; })()`);
    await b.until(`/${po}/.test(document.querySelector('#screenbar, .screen-head, header')?.innerText ?? document.title) || /${po}/.test(document.body.innerText.slice(0, 600))`, `order ${po}`, 30000);
    await wait(1200);
  };
  await openOrder('PO-24117');
  await picture(b, 'order', 1280, 750);

  // Cut plan: the buyer adds 60 Navy S to PO-24117; plan the garments that are not in a lay yet.
  await openOrder('PO-24117');
  await b.eval(`(() => { const i = document.querySelector('.qty-grid tbody tr input'); i.focus(); i.select(); return 1; })()`);
  await b.type('180'); await b.key('Tab'); await wait(2000);
  await b.clickText('Make cut plan', 'button'); await wait(2500);
  await b.eval(`(() => { const s = document.querySelector('#plan-order-colour'); if (s) { s.value = 'Navy'; s.dispatchEvent(new Event('change', { bubbles: true })); } return 1; })()`); await wait(1500);
  await b.clickText('Use order quantities', 'button', { must: false }); await wait(1000);
  await b.click('#make-plan');
  for (let i = 0; i < 100; i++) {
    await wait(2000);
    if (await b.eval(visible('#confirm-yes'))) { await b.click('#confirm-yes'); continue; }
    if (await b.eval(`/Total fabric/.test(document.querySelector('#plan-result')?.innerText ?? '') && !document.querySelector('#plan-progress')?.offsetParent`)) break;
  }
  await wait(1500);
  await b.eval(`document.querySelector('#plan-result')?.scrollIntoView({ block: 'start' }), 1`);
  await picture(b, 'cut-plan', 1280, 750);

  await openOrder('PO-24117');
  await b.eval(`location.hash = '#/rolls'`); await wait(2500);
  await picture(b, 'rolls', 1280, 750);

  await b.eval(`location.hash = '#/floor'`); await wait(2500);
  await b.until(`document.querySelector('[data-floor-page="spreading"]')`, 'Cutting floor', 120000);
  await b.eval(`document.querySelector('[data-floor-page="spreading"]').click(), 1`); await wait(1500);
  await b.until(`[...document.querySelectorAll('#floor-source option')].some(o => /L-004/.test(o.textContent))`, 'floor lays', 120000);
  await b.eval(`(() => { const s = document.querySelector('#floor-source'); s.value = [...s.options].find(o => /L-004/.test(o.textContent)).value; s.dispatchEvent(new Event('change', { bubbles: true })); return 1; })()`);
  await wait(2500);
  if (!(await b.eval(`document.querySelector('#floor-table').value`))) { await b.click('#floor-table'); await b.type('T1'); await b.key('Tab'); }
  await b.eval(`window.scrollTo(0, 0), document.querySelector('#content')?.scrollTo?.(0, 0), 1`);
  await picture(b, 'spreading', 1280, 750);
  // The next picture shows the prepared-lay handoff described in sections 11-12.
  await b.click('#floor-prepare');
  await b.until(`/prepared/i.test(document.querySelector('#floor-status')?.innerText ?? '')`, 'prepared lay for Bundles', 120000);


  await b.eval(`location.hash = '#/bundles'`); await wait(2500);
  await picture(b, 'bundles', 1280, 750);
  await b.eval(`location.hash = '#/stock'`); await wait(2500);
  await picture(b, 'stock', 1280, 750);

  // The approved marker of PO-24117 in the marker editor.
  await openOrder('PO-24117');
  await b.eval(`(() => { const r = [...document.querySelectorAll('tr')].find(r => /jersey-SXXL-175/.test(r.innerText) && r.closest('section')?.innerText.startsWith('Markers')); r?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })); return 1; })()`);
  try { await b.until(`location.hash.startsWith('#/marker') && document.querySelectorAll('#editor-screen svg path, #editor-screen canvas').length > 0`, 'marker editor', 60000); } catch { /* picture anyway */ }
  await wait(2500);
  await picture(b, 'marker-editor', 1280, 750);

  // Make a style: the 60-second tour's T-shirt marker (real engine), then the tour card is hidden for the picture.
  await b.eval(`location.hash = '#/tour'`);
  for (let i = 0; i < 12; i++) {
    await wait(1500);
    const step = await b.eval(`document.getElementById('tour')?.dataset.step ?? ''`);
    if (step === 'marker' && await b.eval(`!document.querySelector('#tour-live')`)) break;
    if (await b.eval(visible('#tour-next')) && await b.eval(`document.querySelector('#tour-next')?.getAttribute('aria-disabled') !== 'true'`) && step !== 'marker') await b.click('#tour-next', { must: false });
  }
  await b.until(`!document.querySelector('#tour-live') && document.getElementById('tour')?.dataset.step === 'marker'`, 'tour marker', 120000);
  await b.eval(`document.getElementById('tour').style.visibility = 'hidden', 1`); await wait(800);
  await picture(b, 'style-marker', 1280, 750);
  await b.close();
}
server.close();
console.log(`${taken.length} pictures in ${out}`);
process.exit(0);
