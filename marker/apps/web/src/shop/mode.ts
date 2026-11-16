/** Which part of BETA opens: "Small shop" (phone-first Shop mode) or "Factory office" (the production shell).
 * The choice is asked once, on the first visit, and kept on this device. Both can switch later. */
export type Mode = 'shop' | 'factory';
export const MODE_KEY = 'beta-mode';

export interface ModeEnv {
  hash: string; search: string; stored: string | null;
  /** Test browsers (navigator.webdriver) keep the factory screens unless the address asks for the chooser. */
  automated: boolean;
  /** The desktop app is for a factory PC. */
  desktop: boolean;
}

/** Shop routes start with #/shop. Any other route (#/tour, #/quick, #/home…) is a factory screen. */
export const isShopHash = (hash: string): boolean => /^#\/shop(\/|$)/.test(hash);

export function startMode(env: ModeEnv): Mode | 'choose' {
  const asked = /[?&]mode=(shop|factory)\b/.exec(env.search)?.[1] as Mode | undefined;
  if (asked) return asked;
  if (isShopHash(env.hash)) return 'shop';
  if (env.hash && env.hash !== '#' && env.hash !== '#/') return 'factory';
  if (env.stored === 'shop' || env.stored === 'factory') return env.stored;
  if (/[?&]chooser\b/.test(env.search)) return 'choose';
  if (env.desktop || env.automated) return 'factory';
  return 'choose';
}

type Store = Pick<Storage, 'getItem' | 'setItem'>;
export function readMode(storage: Store | null): string | null {
  try { return storage?.getItem(MODE_KEY) ?? null; } catch { return null; }
}
export function saveMode(mode: Mode, storage: Store | null): void {
  try { storage?.setItem(MODE_KEY, mode); } catch { /* this session only */ }
}

/** Switch and start again: the other mode's code loads fresh, and nothing of this mode stays in memory. */
export function switchMode(mode: Mode): void {
  saveMode(mode, globalThis.localStorage ?? null);
  const url = new URL(location.href);
  url.searchParams.delete('mode'); url.searchParams.delete('chooser');
  url.hash = mode === 'shop' ? '#/shop' : '';
  history.replaceState(null, '', url.href);
  location.reload();
}
