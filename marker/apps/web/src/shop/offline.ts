/** Offline copy for Shop mode. The service worker (public/sw.js) keeps the Shop part of the app and its engines on
 * this phone, from this same server only. It starts a few seconds after the first screen is usable, so the first
 * visit gets the network first. The app itself sends no data anywhere. */
export type OfflineState = 'ready' | 'saving' | 'later' | 'no';

import { prepareOffline } from '../offline-start';

export function registerOffline(onChange: (state: OfflineState) => void, delayMs = 6000): void {
  const prod = import.meta.env.PROD;
  if (!('serviceWorker' in navigator) || !window.isSecureContext || !prod) { onChange('no'); return; }
  prepareOffline(onChange,delayMs);
}
