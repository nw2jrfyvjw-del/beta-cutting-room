/** Files opened in this browser (names only: a browser cannot reopen a file by itself). */
const RECENT_KEY = 'beta-recent-files';
export type Recent = { name: string; kind: string; at: string };
export function readRecent(): Recent[] { try { const v = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]') as Recent[]; return Array.isArray(v) ? v.slice(0, 8) : []; } catch { return []; } }
export function rememberFile(name: string, kind: string): void {
  try { localStorage.setItem(RECENT_KEY, JSON.stringify([{ name, kind, at: new Date().toISOString() }, ...readRecent().filter(r => r.name !== name)].slice(0, 8))); } catch { /* Storage blocked. */ }
}
