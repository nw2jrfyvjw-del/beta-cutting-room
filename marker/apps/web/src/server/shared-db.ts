/** The server's shared job database as a JobDatabase (C14-01).
 *
 * - Every change goes to the server, which checks the role, records the signed-in user and the time, and applies it
 *   to the latest project. If another person changed the same record first, the server refuses it (HTTP 409) and
 *   this page loads the latest data, so no update is lost.
 * - Read-only questions (totals, progress, alerts …) run in this browser's Rust worker on the latest copy, so the
 *   screens stay fast and still show the data while the connection is down. The worker keeps the project open in its
 *   own Rust session (int15, fix15a's session): a read sends only the question, and every change the server reports is
 *   applied there as the same delta, so a 31.6 MB job database is never sent to the worker again after the start.
 * - Only changes travel (C15-04): a write's answer and a poll carry the records and parts that changed since this
 *   page's revision (`delta`), not the whole project. The whole project comes only at the start, or when the server
 *   cannot tell what changed (for example after it restarted with an older change log).
 * - Other people's changes arrive by polling the revision every few seconds. A change that arrives while someone is
 *   typing waits until they leave the field.
 * - A lost answer (C15-03): every change carries a request id. When the answer does not arrive, this page sends the
 *   same request again; the server answers a request it already saved without saving it twice. If the server cannot
 *   be reached, the page says it does not know yet, and asks the server as soon as the connection is back.
 * - Without a connection, new changes are refused with a plain message (never queued and replayed later, which could
 *   apply them to data the person never saw).
 * - fix16b (C16-09): a save answer can carry other people's changes too; they are drawn like a poll's. Every change from
 *   the server carries a check (revision, the hash of that version, the hash of the changed records): after applying
 *   it, this page's copy must match. A mismatch, a server at an older revision (a restored backup) or the same revision
 *   with another history loads the whole job database again, silently, and is logged. */
import type { Command, Delta as SessionDelta, Engine, JobDatabase, Project, SessionEngine } from '../jobdb/contract';
import { recordsHash } from './check';
import { call, ServerError, type SessionInfo } from './session';

export type Connection = 'online' | 'checking' | 'offline' | 'signed-out';
export interface SharedOptions {
  session: SessionInfo;
  /** Rust worker for read-only commands (same engine as browser-only use). Each call sends the whole project: used
   * only when `worker` is missing or cannot open the server's copy. */
  engine: Engine;
  /** The Rust worker's session (int15): the project stays open in the worker; reads send only the command and the
   * server's deltas are applied there too. */
  worker?: SessionEngine;
  /** Called when the connection state changes. */
  onConnection?: (state: Connection, detail: string) => void;
  /** Called after other people's changes were loaded (the view refreshes). */
  onRemote?: (project: Project, before: Project) => void | Promise<void>;
  /** A short message for the person (the result of a change whose answer was lost). */
  onNotice?: (text: string, error: boolean) => void;
  /** Poll interval; tests use a short one. */
  pollMs?: number;
  /** Waits before each resend of a change whose answer was lost; tests use short ones. */
  retryMs?: number[];
  /** True while the person is typing or a dialog is open: remote changes wait. */
  busy?: () => boolean;
  /** fix16b (C16-09): this page's copy did not match the server's and was loaded again (the reason, for the log). */
  onMismatch?: (reason: string) => void;
}
export interface SharedDatabase extends JobDatabase {
  /** Load the latest project now (after a conflict, or when the person asks). */
  reload(): Promise<boolean>;
  connection(): Connection;
  /** The project revision this page shows. */
  revision(): number;
  /** fix16b (C16-09): changes checked against the server's hash, mismatches found (each one reloaded), the last reason. */
  consistency(): { checked: number; mismatches: number; last: string };
}

/** What changed between two revisions (see `delta` in beta-marker-jobdb server.rs). */
export interface Delta {
  from: number;
  to: number;
  /** Changed or new records; null = deleted. */
  records: Record<string, unknown>;
  /** Whole top-level parts of the project that changed (floor, stock, name …); null = removed. */
  parts: Record<string, unknown>;
  /** Audit entries added (admins only), starting at index `audit_from`. */
  audit: unknown[];
  audit_from: number | null;
  /** fix16b (C16-09): what this page's copy must look like after applying the delta (see check.ts). */
  check?: { revision: number; state: string; records: string };
}
interface Changes { revision: number; unchanged?: boolean; delta?: Delta; project?: Project; state?: string }
/** A newer project and the delta that made it from the page's copy (null: a whole project came). `force`: it replaces
 * the page's copy even when its revision is not higher (the server went back), unless the page changed since `at`. */
interface Next { project: Project; delta: Delta | null; force?: boolean; at?: number }
interface CommandReply { data: unknown; revision: number; delta?: Delta; project?: Project; repeat?: boolean; state?: string }

/** Apply a delta to a project. Null when it does not fit (another revision, a gap in the audit log): then load the
 * whole project. Records not in the delta are shared with the old project, not copied. */
export function applyDelta(project: Project, delta: Delta): Project | null {
  if (delta.from !== project.revision) return null;
  const next = { ...project, records: { ...project.records } } as Project & Record<string, unknown>;
  for (const [id, record] of Object.entries(delta.records)) {
    if (record === null) delete next.records[id];
    else (next.records as Record<string, unknown>)[id] = record;
  }
  for (const [name, value] of Object.entries(delta.parts)) {
    if (value === null) delete next[name];
    else next[name] = value;
  }
  if (delta.audit_from !== null && delta.audit_from !== undefined) {
    const audit = (project.audit ?? []) as unknown[];
    if (delta.audit_from !== audit.length) return null;
    (next as { audit?: unknown[] }).audit = audit.concat(delta.audit);
  }
  next.revision = delta.to;
  return next;
}

/** The server's delta for the worker's Rust session. A non-admin gets no audit (`audit_from` null): the worker's copy
 * keeps the audit it has, as the page's copy does. */
export function workerDelta(delta: Delta, before: Project): SessionDelta {
  const audit = (before.audit ?? []) as unknown[];
  const kept = delta.audit_from === null || delta.audit_from === undefined;
  return { ...delta, audit_from: kept ? audit.length : delta.audit_from!, audit: (kept ? [] : delta.audit) as SessionDelta['audit'] } as SessionDelta;
}
/** At most this many deltas wait for the worker (a page that only polls); more: the worker reopens the project. */
const WORKER_BACKLOG = 200;

const READ_FALLBACK = ['search', 'progress', 'totals', 'alerts', 'statuses', 'next_version', 'overview', 'stock_suggest', 'stock_list', 'stock_ticket', 'reconcile', 'revision_history', 'compare_revisions', 'migration_preview', 'plan_markers', 'roll_register', 'validate'];
export const NO_CONNECTION = 'No connection to the server, so this change was not saved. Check the network; the status bar says "Connected" again when it is back.';
export const NOT_KNOWN = 'The server did not answer, so BETA does not know yet whether this change was saved. It asks the server as soon as the connection is back and then shows the result and the latest data. Do not type the change again before that.';

/** A random id (request ids and this page's id). */
function randomId(): string {
  try { return crypto.randomUUID(); } catch { return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`; }
}
const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
/** "Not known yet" (C15-03): screens say this instead of "not saved". */
function notKnown(): Error { return Object.assign(new Error(NOT_KNOWN), { unsure: true }); }

export async function createSharedDatabase(options: SharedOptions): Promise<SharedDatabase> {
  const reads = new Set(options.session.read_ops?.length ? options.session.read_ops : READ_FALLBACK);
  const user = options.session.user?.name ?? 'server';
  const client = randomId();
  const retryMs = options.retryMs ?? [500, 1000, 2000, 4000];
  let project = await call<Project>('/api/jobdb/project', { timeoutMs: 120_000 });
  let state: Connection = 'online';
  let pending: Promise<unknown> = Promise.resolve();
  let closed = false, failures = 0, waiting: Next | null = null;
  /** A change whose answer was lost and could not be checked yet. */
  let unsure: { id: string; command: Command } | null = null;
  /** fix16b (C16-09): the hash of the server's version that this page shows (null until a poll or change says it). */
  let serverState: string | null = null;
  const stats = { checked: 0, mismatches: 0, last: '' };
  /** Other people's changes that are in the page's copy but not drawn yet (the person was typing). */
  let redraw: { project: Project; before: Project } | null = null;
  /** int15: the revision open in the worker's session (-1: not open), the deltas it still needs, and whether the
   * session is off (no worker, or it could not open the server's copy as it is). */
  let workerAt = -1, workerOff = !options.worker;
  let workerDeltas: SessionDelta[] = [];
  /** The page's copy becomes `next`. The worker gets the same delta at its next read, or reopens the project. */
  const setProject = (next: Project, delta: Delta | null) => {
    const before = project;
    project = next;
    if (workerOff) return;
    if (delta && delta.from === before.revision && delta.to === next.revision && workerDeltas.length < WORKER_BACKLOG) workerDeltas.push(workerDelta(delta, before));
    else { workerDeltas = []; workerAt = -1; }
  };
  /** Bring the worker's session to the page's revision: apply the waiting deltas, or open the project again. False
   * when reads must send the whole project (the old way). Runs in the queue, like every read. */
  async function workerReady(): Promise<boolean> {
    const worker = options.worker;
    if (!worker || workerOff) return false;
    if (workerAt >= 0 && workerAt !== project.revision) {
      try { for (const d of workerDeltas) if (d.from === workerAt) { await worker.apply(d); workerAt = d.to; } }
      catch { workerAt = -1; }
    }
    workerDeltas = [];
    if (workerAt === project.revision) return true;
    try {
      const opened = await worker.load(project, user, Date.now());
      // The worker checks the project as the server did. If it would still change it (upgrades the server has not
      // saved), its copy would not match the server's revisions: read the old way.
      if (opened.delta) { workerOff = true; return false; }
      workerAt = project.revision;
      return true;
    } catch { workerOff = true; return false; }
  }
  const setState = (next: Connection, detail = '') => { if (next !== state) { state = next; options.onConnection?.(next, detail); } };
  const queue = <T>(work: () => Promise<T>): Promise<T> => { const result = pending.then(work); pending = result.catch(() => undefined); return result; };

  /** Draw other people's changes (C16-09: also those that came with this page's own save). The view refresh runs
   * after the queued step that called this: it asks read questions through the same queue, so awaiting it would wait
   * for itself. While the person types, the redraw waits until they leave the field; `before` stays the copy the
   * screen last showed. */
  function shown(next: Project, before: Project): void {
    redraw = { project: next, before: redraw?.before ?? before };
    if (options.busy?.()) return;
    const r = redraw; redraw = null;
    setTimeout(() => { void options.onRemote?.(r.project, r.before); }, 0);
  }
  /** Show a newer project. */
  async function apply(next: Next): Promise<void> {
    // A copy fetched before this page's own write finished is older than what the write returned: keep the newer.
    // A forced copy (the server went back) is kept only if this page did not change while it was fetched.
    const stale = next.force ? next.at !== undefined && next.at !== project.revision : next.project.revision <= project.revision;
    if (stale) { waiting = null; return; }
    const before = project;
    setProject(next.project, next.delta); waiting = null;
    shown(next.project, before);
  }
  /** fix16b (C16-09): this page's copy did not match the server's: say why in the log and count it. */
  function noteMismatch(reason: string): void {
    stats.mismatches++; stats.last = reason;
    console.warn(`BETA: this page's copy of the job database did not match the server (${reason}); the whole job database was loaded again.`);
    options.onMismatch?.(reason);
  }
  /** Load the whole job database again and explain a server history change. */
  async function reloadWhole(reason: string): Promise<Next> {
    const at = project.revision;
    const whole = await call<Project>('/api/jobdb/project', { timeoutMs: 120_000 });
    noteMismatch(reason);
    if (whole.revision < at || reason.includes('another history')) {
      options.onNotice?.('The server data was restored or repaired. Some changes shown as saved on this page may be missing. Check the latest work with your admin before continuing.', true);
    }
    // The next poll says which version it is.
    serverState = null;
    return { project: whole, delta: null, force: true, at };
  }
  /** Does the page's copy after a delta match the server's? A reason when it does not. */
  function verify(delta: Delta, next: Project): string | null {
    const c = delta.check;
    if (!c) return null;
    stats.checked++;
    if (next.revision !== c.revision) return `revision ${next.revision} here, ${c.revision} on the server`;
    const mine = recordsHash(Object.keys(delta.records).map(id => [id, next.records[id] ?? null] as [string, unknown]));
    if (mine !== c.records) return `the changed records of revision ${c.revision} differ`;
    serverState = c.state;
    return null;
  }
  /** The project after a server answer: the delta applied and checked, or the whole project it sent, or (when the
   * delta does not fit or does not match this page) the whole project fetched again. */
  async function resolve(reply: { delta?: Delta; project?: Project; state?: string }): Promise<Next | null> {
    if (reply.project) { serverState = reply.state ?? null; return { project: reply.project, delta: null, force: true, at: project.revision }; }
    if (!reply.delta) return null;
    if (reply.delta.to === project.revision) return null;
    const next = applyDelta(project, reply.delta);
    if (!next) return { project: await call<Project>('/api/jobdb/project', { timeoutMs: 120_000 }), delta: null };
    const wrong = verify(reply.delta, next);
    if (wrong) return reloadWhole(wrong);
    return { project: next, delta: reply.delta };
  }
  /** Fetch what changed since this page's revision, if the server has a newer one (or went back, C16-09). */
  async function fetchLatest(force = false): Promise<Next | null> {
    const at = project.revision;
    if (!force) {
      const rev = await call<{ revision: number; state?: string }>('/api/jobdb/revision', { timeoutMs: 8000 });
      // This page saved a change meanwhile: the next poll asks again.
      if (project.revision !== at) return null;
      if (rev.revision === at) {
        if (rev.state && serverState && rev.state !== serverState) return reloadWhole(`revision ${at} on the server has another history (a restored backup or a repaired journal)`);
        if (rev.state) serverState = rev.state;
        return null;
      }
      if (rev.revision < at) return reloadWhole(`the server is at revision ${rev.revision}, this page at ${at} (a restored backup or a repaired journal)`);
    }
    const got = await call<Changes>(`/api/jobdb/changes?since=${at}`, { timeoutMs: 120_000 });
    if (project.revision !== at) return null;
    if (got.unchanged) return null;
    return resolve(got);
  }
  /** After a lost answer that could not be checked: ask the server whether the change was saved, tell the person,
   * and show the latest data at once (also while they type: their own change must not wait). */
  async function settleUnsure(): Promise<void> {
    if (!unsure) return;
    const { id } = unsure;
    const answer = await call<{ known: boolean; running?: boolean }>(`/api/jobdb/request-status?id=${encodeURIComponent(id)}`, { timeoutMs: 8000 });
    // Still being saved (a long change): ask again at the next poll.
    if (answer.running) return;
    unsure = null;
    options.onNotice?.(answer.known
      ? 'The change you made while the connection was lost was saved on the server (checked now). The screen shows the latest data.'
      : 'The change you made while the connection was lost did not reach the server, so it was not saved. Make it again if it is still needed.', !answer.known);
    const next = await fetchLatest(true);
    if (next) await queue(() => apply(next));
  }
  async function poll(): Promise<void> {
    if (closed || state === 'signed-out') return;
    try {
      const next = waiting ?? await fetchLatest();
      failures = 0; setState('online');
      // After "Connected again": the result of a change whose answer was lost, then the latest data.
      if (unsure) await settleUnsure();
      // A forced copy (C16-09: the server went back, or has another history at this revision) replaces this one.
      if (next && (next.force || next.project.revision !== project.revision)) {
        if (options.busy?.()) waiting = next;
        else await queue(() => apply(next));
      }
    } catch (error) {
      const e = error as ServerError;
      if (e.status === 401) { setState('signed-out', e.message); return; }
      if (++failures >= 2 || unsure) setState('offline', e.message);
    }
  }
  const timer = setInterval(() => { void poll(); }, options.pollMs ?? 3000);
  const nudge = () => { if (document.visibilityState !== 'hidden') void poll(); };
  window.addEventListener('focus', nudge);
  document.addEventListener('visibilitychange', nudge);
  // A remote change that waited for the person to finish typing is applied (or drawn) when they leave the field.
  const settle = () => setTimeout(() => {
    if (options.busy?.()) return;
    if (waiting) { const next = waiting; void queue(() => apply(next)); }
    else if (redraw) { const r = redraw; redraw = null; void options.onRemote?.(r.project, r.before); }
  }, 50);
  document.addEventListener('focusout', settle);
  document.addEventListener('close', settle, true);

  /** Send one change; resend the same request when the answer is lost (the server never saves it twice). */
  async function send(command: Command, id: string): Promise<CommandReply> {
    const body = { command, base_revision: project.revision, request_id: id, client_id: client };
    let last: ServerError | null = null;
    for (let attempt = 0; attempt <= retryMs.length; attempt++) {
      if (attempt > 0) { setState('checking', 'The answer to a change was lost; BETA is asking the server again.'); await wait(retryMs[attempt - 1]!); }
      try {
        // Big cut plans take a while to check.
        return await call<CommandReply>('/api/jobdb/command', { method: 'POST', body, timeoutMs: 180_000 });
      } catch (error) {
        const e = error as ServerError;
        // Only a lost or cut-off answer is sent again; the server's own refusals are final. A change that took too
        // long may still be running on the server: it is checked by its request id instead.
        if (e.status !== 0 || e.timedOut) throw e;
        last = e;
      }
    }
    throw last ?? new ServerError('No connection to the server.', 0);
  }

  async function write(command: Command): Promise<unknown> {
    if (closed) throw new Error('Database is closed.');
    if (unsure) throw notKnown();
    if (state === 'offline') throw new Error(NO_CONNECTION);
    if (state === 'signed-out') throw new Error('Your sign-in has ended, so this change was not saved. Sign in again, then repeat it.');
    const id = randomId();
    try {
      const reply = await send(command, id);
      failures = 0; setState('online');
      const before = project;
      const next = await resolve(reply);
      if (next) {
        setProject(next.project, next.delta); waiting = null;
        // C16-09: the answer also carried other people's changes (or a whole copy came): draw them as a poll does.
        if (next.force || !next.delta || next.delta.to - next.delta.from > 1) shown(next.project, before);
      }
      return reply.data;
    } catch (error) {
      const e = error as ServerError;
      if (e.status === 0) {
        // The change may or may not have reached the server: check when the connection is back.
        unsure = { id, command };
        setState('offline', e.message);
        throw notKnown();
      }
      if (e.status === 401) { setState('signed-out', e.message); throw new Error('Your sign-in has ended, so this change was not saved. Sign in again, then repeat it.'); }
      if (e.status === 409) {
        // Someone else changed the same thing first: show the latest data so the person can decide again.
        try { const next = await fetchLatest(true); if (next) await apply(next); } catch { /* the next poll tries again */ }
      }
      throw new Error(e.message);
    }
  }
  const execute = (command: Command) => queue(async () => {
    if (reads.has(command.op)) {
      if (await workerReady()) {
        const r = await options.worker!.request(command, user, Date.now());
        // A read never changes the project; if the worker's copy did change, open the page's copy again next time.
        if (r.delta) workerAt = -1;
        return r.data;
      }
      const response = await options.engine({ project, command, user, now: Date.now() });
      return response.data;
    }
    return write(command);
  });
  // Open the project in the worker now, while the screens start.
  void queue(() => workerReady());
  return {
    snapshot: () => structuredClone(project),
    peek: () => project,
    execute,
    flush: async () => { await pending; },
    saveProject: async () => { await pending; return new Blob([JSON.stringify(project)], { type: 'application/json' }); },
    openProject: async file => { if (file.size > 50_000_000) throw new Error('Project exceeds 50 MB.'); await execute({ op: 'open_project', json: await file.text() }); },
    close: async () => { closed = true; clearInterval(timer); window.removeEventListener('focus', nudge); document.removeEventListener('visibilitychange', nudge); document.removeEventListener('focusout', settle); document.removeEventListener('close', settle, true); },
    reload: async () => { const next = await fetchLatest(true); if (next) { await queue(() => apply(next)); return true; } return false; },
    connection: () => state,
    revision: () => project.revision,
    consistency: () => ({ ...stats }),
  };
}

/** True while the person is editing: focus in a text field or select of the page, or a dialog is open. */
export function editing(): boolean {
  const a = document.activeElement as HTMLElement | null;
  if (document.querySelector('dialog[open]:not(.server-dialog)')) return true;
  if (!a || a === document.body) return false;
  if (a.isContentEditable) return true;
  return a.matches('input:not([type=button]):not([type=submit]):not([type=checkbox]):not([type=radio]), textarea, select');
}
export { ServerError };
