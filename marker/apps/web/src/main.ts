/** Entry: decide which part of BETA to load, then load only that part.
 * - Small shop (`shop/`): phone-first, a few big steps; its engines load when a step needs them.
 * - Factory office (`factory.ts`): the production shell with every screen.
 * The first visit asks once (`shop/chooser.ts`); the choice stays on this device and can be changed later. */
import { readMode, saveMode, startMode, type Mode } from './shop/mode';
import { renderChooser } from './shop/chooser';
import { bootDone } from './boot';

const storage = (() => { try { return globalThis.localStorage; } catch { return null; } })();
// Earlier versions kept a language choice here. BETA is English only now: drop the old keys.
try { storage?.removeItem('beta-shop-language'); storage?.removeItem('beta-floor-language'); } catch { /* blocked */ }
const app = document.querySelector<HTMLElement>('#app')!;
const desktop = !!(globalThis as { __TAURI__?: unknown }).__TAURI__;
const decided = startMode({ hash: location.hash, search: location.search, stored: readMode(storage), automated: navigator.webdriver === true, desktop });

function load(mode: Mode): void {
  document.documentElement.dataset.mode = mode;
  if (mode === 'shop') {
    void import('./shop/shop').then(m => m.startShop(app)).catch(failed);
  } else {
    (globalThis as { __betaPreloadFactory?: () => void }).__betaPreloadFactory?.();
    void import('./factory').catch(failed);
  }
}
function failed(error: unknown): void {
  console.error(error);
  const step = document.getElementById('boot-step');
  if (step) { step.textContent = 'The app could not start. Check the connection and reload the page.'; return; }
  app.innerHTML = '<p style="padding:16px;font-size:18px">The app could not start. Check the connection and reload the page.</p>';
}

if (decided === 'choose') {
  renderChooser(app, mode => { saveMode(mode, storage); if (mode === 'shop') history.replaceState(null, '', '#/shop'); load(mode); });
  bootDone();
} else {
  // ?mode=shop or ?mode=factory in a link (for example on the website) also remembers the choice.
  if (/[?&]mode=(shop|factory)\b/.test(location.search) && readMode(storage) !== decided) saveMode(decided, storage);
  load(decided);
}
