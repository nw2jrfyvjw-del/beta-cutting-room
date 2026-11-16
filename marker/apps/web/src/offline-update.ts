/** fix14b (C14-15): when a new version of the offline copy takes over while this page is open, say so and offer a
 * reload. The open page keeps running the version it started with (the service worker keeps that version's files
 * until the next update), so nothing breaks; the reload shows the new version. Work is saved as it is made.
 *
 * fix16c (C16-33): Small shop and Factory office keep different file sets of the same version (`sw.js?set=shop` and
 * `sw.js`), so switching mode also changes the worker. That is not an update: the message shows only when the new
 * worker serves another version than the one this page started with. */
let watching = false;

/** True when a worker change brings another version. Unknown versions (an older worker that cannot say) count as an
 * update, so a real update is never hidden. */
export function isNewVersion(before: string | null, after: string | null): boolean {
  return !before || !after || before !== after;
}

/** The version a worker serves (public/sw.js answers 'beta-version'); null when it does not answer in time. */
export function versionOf(worker: ServiceWorker | null | undefined, timeoutMs = 3000): Promise<string | null> {
  if (!worker) return Promise.resolve(null);
  return new Promise(resolve => {
    const channel = new MessageChannel();
    const timer = setTimeout(() => resolve(null), timeoutMs);
    channel.port1.onmessage = event => { clearTimeout(timer); resolve(typeof event.data === 'string' && event.data ? event.data : null); };
    try { worker.postMessage('beta-version', [channel.port2]); } catch { clearTimeout(timer); resolve(null); }
  });
}

export function watchForUpdate(): void {
  if (watching || typeof navigator === 'undefined' || !('serviceWorker' in navigator)) return;
  watching = true;
  const sw = navigator.serviceWorker;
  // The first install takes control of a page that already runs that version: nothing to say then.
  let updating = !!sw.controller;
  let started = versionOf(sw.controller);
  sw.addEventListener('controllerchange', () => {
    if (!updating) {
      // First installation establishes this open page's baseline. Later updates still need a notice.
      if (sw.controller) { updating = true; started = versionOf(sw.controller); }
      return;
    }
    void Promise.all([started, versionOf(sw.controller)]).then(([before, after]) => { if (isNewVersion(before, after)) show(); });
  });
}

function show(): void {
  if (document.getElementById('update-ready')) return;
  if (!document.getElementById('update-ready-style')) {
    const style = document.createElement('style');
    style.id = 'update-ready-style';
    // fix16c (C16-33): on a phone the text takes the full width and the buttons sit under it (it wrapped one word per line).
    style.textContent = `#update-ready{position:fixed;left:50%;bottom:36px;transform:translateX(-50%);z-index:1000;display:flex;flex-wrap:wrap;gap:8px 12px;align-items:center;width:max-content;max-width:calc(100vw - 32px);box-sizing:border-box;padding:10px 14px;border-radius:6px;background:var(--tooltip-bg,#13201b);color:var(--tooltip-text,#f3f7f5);box-shadow:0 8px 24px rgb(0 0 0/25%);font:13px/1.4 var(--font,system-ui)}#update-ready span{flex:1 1 220px;min-width:0}#update-ready button{font:inherit}`;
    document.head.append(style);
  }
  const box = document.createElement('div');
  box.id = 'update-ready';
  box.setAttribute('role', 'status');
  box.innerHTML = '<span>BETA was updated. Reload to use the new version; your saved work stays.</span><button type="button" class="small primary" data-update-reload>Reload now</button><button type="button" class="small ghost" data-update-later>Later</button>';
  box.querySelector('[data-update-reload]')!.addEventListener('click', () => location.reload());
  box.querySelector('[data-update-later]')!.addEventListener('click', () => box.remove());
  document.body.append(box);
}
