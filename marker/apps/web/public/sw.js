/* BETA Cutting Room offline copy, Apache-2.0. One verified build per cache. */
const ROOT = new URL(self.registration.scope);
// Older workers must not see a partially installed new cache.
const PREFIX = 'beta-cutting-room-v2-' + encodeURIComponent(ROOT.pathname) + '-';
const LEGACY = 'beta-cutting-room-' + encodeURIComponent(ROOT.pathname) + '-';
const COMPLETE = new URL('__beta_complete__', ROOT).href;
const clientsVersions = new Map();
const PINS = 'beta-client-builds-' + encodeURIComponent(ROOT.pathname);
const own = () => PREFIX + self.BETA_BUILD;
const hashed = file => file.startsWith('assets/') || /-[a-f0-9]{16}\.(js|wasm)$/.test(file);
const sha = async bytes => Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))).map(x => x.toString(16).padStart(2, '0')).join('');
async function complete(name) { const r = await (await caches.open(name)).match(COMPLETE); return r?.ok === true; }
const pinUrl = id => new URL('__beta_client__/' + encodeURIComponent(id), ROOT).href;
async function remember(id, version) { clientsVersions.set(id, version); await (await caches.open(PINS)).put(pinUrl(id), new Response(version)); }
async function remembered(id) { if (!id) return undefined; if (clientsVersions.has(id)) return clientsVersions.get(id); const r = await (await caches.open(PINS)).match(pinUrl(id)); const version = await r?.text(); if (version) clientsVersions.set(id, version); return version; }

self.addEventListener('install', event => {
 event.waitUntil((async () => {
  const response = await fetch(new URL('precache.json', ROOT), { cache: 'no-store' });
  if (!response.ok) throw Error('No offline manifest.');
  const list = await response.json();
  if (list.version !== self.BETA_BUILD || !Array.isArray(list.files) || !list.digests) throw Error('The server is between builds.');
  const name = own();
  if (await complete(name)) { await self.skipWaiting(); return; }
  await caches.delete(name);
  const cache = await caches.open(name);
  try {
   let cursor = 0, done = 0;
   const download = async () => {
    while (cursor < list.files.length) {
     const file = list.files[cursor++], url = new URL(file, ROOT);
     if (url.origin !== ROOT.origin || !url.pathname.startsWith(ROOT.pathname) || url.pathname.includes('/api/')) throw Error('Invalid offline asset.');
     // Content-addressed responses may safely reuse the HTTP cache; every body is still verified.
     const r = await fetch(new Request(url, { cache: hashed(file) ? 'force-cache' : 'reload' }));
     const digest = r.ok ? await sha(await r.clone().arrayBuffer()) : null;
     if (!r.ok || (digest !== list.digests[file] && digest !== list.serverDigests?.[file])) throw Error('Incomplete or changed offline asset: ' + file);
     await cache.put(url, r);
     done++;
     for (const client of await self.clients.matchAll({ includeUncontrolled: true })) client.postMessage({ type: 'beta-offline-progress', done, total: list.files.length });
    }
   };
   await Promise.all([download(), download()]);
   const index = await cache.match(new URL('index.html', ROOT));
   if (!index) throw Error('No offline page.');
   await cache.put(ROOT.href, index.clone());
   await cache.put(COMPLETE, new Response(list.version));
   await self.skipWaiting();
  } catch (error) { await caches.delete(name); throw error; }
 })());
});

self.addEventListener('activate', event => {
 event.waitUntil((async () => {
  if (!await complete(own())) throw Error('The new offline copy is not complete.');
  const ours = (await caches.keys()).filter(n => n.startsWith(PREFIX));
  const previous = ours.filter(n => n !== own()).pop();
  const live = await self.clients.matchAll({ includeUncontrolled: true });
  const versions = await Promise.all(live.map(c => remembered(c.id)));
  // A page can remain open across several updates. Never remove the build it still uses.
  // Unknown older clients keep complete caches until they reload and identify their build.
  if (versions.every(Boolean)) for (const name of ours) if (name !== own() && name !== previous && !versions.some(v => PREFIX + v === name)) await caches.delete(name);
  const pins = await caches.open(PINS), keep = new Set(live.map(c => pinUrl(c.id)));
  for (const request of await pins.keys()) if (!keep.has(request.url)) await pins.delete(request);
  await self.clients.claim();
 })());
});

self.addEventListener('message', event => {
 if (event.data === 'beta-version' && event.ports?.[0]) event.ports[0].postMessage(self.BETA_BUILD || null);
 if (event.data?.type === 'beta-client-version' && /^[a-f0-9]{16}$/.test(event.data.version) && event.source?.id) event.waitUntil(remember(event.source.id, event.data.version));
});

self.addEventListener('fetch', event => {
 const request = event.request, url = new URL(request.url);
 if (request.method !== 'GET' || url.origin !== ROOT.origin || !url.pathname.startsWith(ROOT.pathname) || url.pathname.includes('/api/') || /\/(sw\.js|precache\.json)$/.test(url.pathname)) return;
 event.respondWith((async () => {
  const names = await caches.keys();
  const version = await remembered(event.clientId);
  const preferred = version ? PREFIX + version : own();
  const previous = names.filter(n => (n.startsWith(PREFIX) || n.startsWith(LEGACY)) && n !== preferred).reverse();
  const legacy = previous.filter(n => n.startsWith(LEGACY));
  const order = !version && !hashed(url.pathname.slice(ROOT.pathname.length)) ? [...legacy, preferred, ...previous.filter(n => !legacy.includes(n))] : [preferred, ...previous];
  // Navigation starts a complete current build. Existing pages keep their own build for lazy imports.
  if (request.mode === 'navigate' && await complete(own())) {
   if (event.resultingClientId) await remember(event.resultingClientId, self.BETA_BUILD);
   const current = await caches.open(own());
   const page = await current.match(request, { ignoreSearch: true });
   if (page) return page;
   // Hash routes use the root document. Other documents (such as the manual iframe)
   // must keep their own cached body instead of receiving the application shell.
   if (url.pathname === ROOT.pathname || url.pathname === ROOT.pathname + 'index.html') return (await current.match(ROOT.href)).clone();
  }
  for (const name of order) {
   if (!names.includes(name)) continue;
   if (name.startsWith(PREFIX) && !await complete(name)) continue;
   const response = await (await caches.open(name)).match(request);
   if (response) return response;
  }
  return fetch(request);
 })());
});
