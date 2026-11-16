/** Shared job database on a BETA server (C14-01): find out whether this page came from a `beta-marker serve`
 * that has a job file, and keep the sign-in.
 *
 * Browser-only use (GitHub Pages, the desktop app, a plain local server) answers "none" and nothing else changes.
 * The rules (roles, what each role may do, conflicts) live in Rust on the server (beta-marker-jobdb server.rs);
 * this module only carries the answers.
 *
 * fix15b (C15-09, C15-20): the sign-in is an HttpOnly, SameSite=Strict cookie that page scripts cannot read; this
 * page keeps no token in browser storage. Every call sends `X-Beta-Request: 1`, which the server needs for changes
 * made with the cookie. Only a page that `beta-marker serve` delivered (it adds `<meta name="beta-server">`) asks the
 * server at all, so static hosts see no request and log no error. */

export interface ServerUser { name: string; role: string; role_label: string }
export interface Permission { allowed: boolean; reason: string }
export interface RoleInfo { role: string; label: string; summary: string }
export interface SessionInfo {
  shared: boolean;
  /** Per-user sign-in (a users file). False: one shared access token, no roles. */
  users?: boolean;
  /** Setup is open: the users file has no users yet, or (recovery) no admin who can sign in. */
  setup?: boolean;
  recovery?: boolean;
  revision?: number;
  version?: string;
  user?: ServerUser;
  permissions?: Record<string, Permission>;
  read_ops?: string[];
  roles?: RoleInfo[];
  token?: string;
  /** fix16b (C16-11), admins only: the server repaired its change journal at a start (what is missing). */
  problem?: string;
}
export type Probe =
  | { kind: 'none' }
  | { kind: 'shared'; info: SessionInfo }
  /** The server wants its shared access token before it says more (BETA_TOKEN without a users file). */
  | { kind: 'token' }
  /** This page has a BETA server marker, or this origin was shared before, but it does not answer now. */
  | { kind: 'unreachable'; error: string };

/** Where earlier 1.0 test builds kept the sign-in token (moved to the cookie at the next start, then removed). */
const TOKEN_KEY = 'beta-session';
const SERVER_KEY = 'beta-shared-server';
const read = (store: () => Storage, key: string): string => { try { return store().getItem(key) ?? ''; } catch { return ''; } };
const drop = (store: () => Storage, key: string): void => { try { store().removeItem(key); } catch { /* storage blocked */ } };

/** A sign-in token left in browser storage by an older version (empty when there is none). */
export function sessionToken(): string { return read(() => sessionStorage, TOKEN_KEY) || read(() => localStorage, TOKEN_KEY); }
/** Forget any token in browser storage: the server keeps the sign-in in its cookie. */
export function setSessionToken(_token = '', _remember = false): void { drop(() => localStorage, TOKEN_KEY); drop(() => sessionStorage, TOKEN_KEY); drop(() => sessionStorage, 'beta-server-token'); }
/** This origin answered as a shared server before: if it does not answer now, say so instead of quietly showing an
 * empty browser-only database (which would look like lost data). */
export function knownShared(): boolean { return read(() => localStorage, SERVER_KEY) === '1'; }
function rememberShared(on: boolean): void { try { if (on) localStorage.setItem(SERVER_KEY, '1'); else localStorage.removeItem(SERVER_KEY); } catch { /* storage blocked */ } }
/** An explicit marker means a native BETA server delivered this document. */
function markedByBeta(): boolean {
  try { return !!document.querySelector('meta[name="beta-server"]'); } catch { return false; }
}
/** A native page, or a dev page that may probe an optional backend. */
export function servedByBeta(): boolean {
  if (markedByBeta()) return true;
  try { const env = (import.meta as { env?: { DEV?: boolean; MODE?: string } }).env; return !!env?.DEV && env.MODE !== 'test'; } catch { return false; }
}

/** One call to the server's job database. Errors carry the server's plain sentence and the HTTP status. */
export class ServerError extends Error { constructor(message: string, readonly status: number, readonly conflict = false, readonly timedOut = false) { super(message); } }
export async function call<T>(path: string, init: { method?: 'GET' | 'POST'; body?: unknown; token?: string; timeoutMs?: number } = {}): Promise<T> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), init.timeoutMs ?? 30000);
  // A token is sent only when given (the access-token form) or left over from an older version.
  const token = init.token ?? sessionToken();
  let res: Response;
  try {
    res = await fetch(path, {
      method: init.method ?? 'GET', cache: 'no-store', credentials: 'same-origin', signal: controller.signal,
      headers: { 'X-Beta-Request': '1', ...(init.body !== undefined ? { 'Content-Type': 'application/json' } : {}), ...(token ? { Authorization: `Bearer ${token}` } : {}) },
      body: init.body !== undefined ? JSON.stringify(init.body) : undefined,
    });
  } catch {
    throw new ServerError(controller.signal.aborted ? 'The server did not answer in time.' : 'No connection to the server.', 0, false, controller.signal.aborted);
  } finally { clearTimeout(timer); }
  let text = '';
  try { text = await res.text(); } catch { throw new ServerError('The answer from the server was cut off.', 0); }
  let body: unknown = null;
  try { body = text ? JSON.parse(text) : null; } catch { body = null; }
  if (!res.ok) {
    const b = body as { error?: unknown; conflict?: unknown } | null;
    throw new ServerError(typeof b?.error === 'string' ? b.error : `The server answered ${res.status}.`, res.status, b?.conflict === true);
  }
  if (body === null && text) throw new ServerError('The server did not answer with data.', res.status);
  return body as T;
}

/** Is this page served by a BETA server with a shared job database? */
export async function probe(): Promise<Probe> {
  // Static hosts (GitHub Pages, a plain web server): no request, no console error (C15-20).
  if (!servedByBeta() && !knownShared()) return { kind: 'none' };
  try {
    let info = await call<SessionInfo>('/api/jobdb/session', { timeoutMs: 8000 });
    if (!info || typeof info !== 'object' || typeof info.shared !== 'boolean') return fallback('The server did not answer as a BETA server.');
    // An older version kept the sign-in token in browser storage: move it into the server's cookie once.
    const old = sessionToken();
    if (info.shared && old) {
      try { await call<SessionInfo>('/api/jobdb/sign-in', { method: 'POST', body: { token: old, remember: true }, token: '' }); } catch { /* sign in again */ }
      setSessionToken();
      info = await call<SessionInfo>('/api/jobdb/session', { timeoutMs: 8000, token: '' });
    }
    rememberShared(info.shared);
    return info.shared ? { kind: 'shared', info } : { kind: 'none' };
  } catch (error) {
    const e = error as ServerError;
    // A BETA server started with BETA_TOKEN and no users file answers 401 until the token is given.
    if (e.status === 401) { rememberShared(true); return { kind: 'token' }; }
    // Older browser-only servers have no session route; a failed shared API is different.
    if (e.status === 404 && !knownShared()) return { kind: 'none' };
    return fallback(e.message);
  }
}
function fallback(error: string): Probe { return knownShared() || markedByBeta() ? { kind: 'unreachable', error } : { kind: 'none' }; }

export const signIn = (name: string, password: string, remember = true) => call<SessionInfo>('/api/jobdb/sign-in', { method: 'POST', body: { name, password, remember }, token: '' });
// A server with one shared access token needs it as the bearer before it answers at all; its answer sets the cookie.
export const signInToken = (token: string, remember = true) => call<SessionInfo>('/api/jobdb/sign-in', { method: 'POST', body: { token, remember }, token });
export const setup = (code: string, name: string, password: string, remember = true) => call<SessionInfo>('/api/jobdb/setup', { method: 'POST', body: { code, name, password, remember }, token: '' });
/** Change the signed-in person's own password; every other sign-in of the person ends (C15-09). */
export const changePassword = (current: string, password: string) => call<{ ok: boolean; done: string }>('/api/jobdb/password', { method: 'POST', body: { current, password } });
export async function signOut(): Promise<void> { try { await call('/api/jobdb/sign-out', { method: 'POST', body: {} }); } catch { /* the cookie ends with the server's answer or its expiry */ } setSessionToken(); }
/** Forget that this origin is a shared server (used when the person chooses to work in this browser only). */
export function forgetServer(): void { rememberShared(false); setSessionToken(); }
