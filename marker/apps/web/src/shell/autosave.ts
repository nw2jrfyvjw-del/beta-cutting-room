/** Autosave state for the status bar. Every screen already saves its work in this browser as it changes
 * (localStorage keys beginning with "beta-"). This watches those writes, so the status bar can say "Saved 10:42",
 * or warn at once when the browser refuses to save (storage full or blocked). Settings such as the theme or the
 * explorer width are not "work" and are ignored. */
const SETTINGS = /^beta-(theme|density|nav-|explorer-|process-bar|last-screen|recent-files|current-order|units?|fb-|tour-seen|welcome)/;

export function isWorkKey(key: string): boolean { return key.startsWith('beta-') && !SETTINGS.test(key); }

export function watchSaves(storage: Storage = window.localStorage): void {
  const proto = Object.getPrototypeOf(storage) as Storage;
  const original = proto.setItem;
  if ((original as { __betaWatched?: boolean }).__betaWatched) return;
  let pending = 0;
  const wrapped = function (this: Storage, key: string, value: string): void {
    try { original.call(this, key, value); }
    catch (error) { if (isWorkKey(String(key))) window.dispatchEvent(new Event('beta-save-failed')); throw error; }
    if (this === storage && isWorkKey(String(key)) && !pending) {
      pending = requestAnimationFrame(() => { pending = 0; window.dispatchEvent(new CustomEvent('beta-saved', { detail: { at: new Date().toISOString(), what: key } })); });
    }
  };
  (wrapped as { __betaWatched?: boolean }).__betaWatched = true;
  proto.setItem = wrapped;
}
