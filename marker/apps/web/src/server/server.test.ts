// fix14b (C14-01): the app side of the shared job database. The browser run is deploy/critic/r4/fix14b-shared-day.mjs;
// these tests cover the rules that need no browser.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { Command, Engine, Project, SessionEngine } from '../jobdb/contract';

const src = fileURLToPath(new URL('../', import.meta.url));
const rust = readFileSync(fileURLToPath(new URL('../../../../crates/beta-marker-jobdb/src/server.rs', import.meta.url)), 'utf8');
const files = (dir: string): string[] => readdirSync(dir).flatMap(n => { const p = join(dir, n); return statSync(p).isDirectory() ? files(p) : /\.ts$/.test(n) && !/\.test\.ts$/.test(n) && !p.includes(`${'server'}${process.platform === 'win32' ? '\\' : '/'}permissions`) ? [p] : []; });
const source = files(src).map(f => readFileSync(f, 'utf8')).join('\n');

// Minimal browser globals for the modules (no DOM library in this repository's tests).
class Store { m = new Map<string, string>(); getItem(k: string) { return this.m.get(k) ?? null; } setItem(k: string, v: string) { this.m.set(k, v); } removeItem(k: string) { this.m.delete(k); } }
const target = () => { const t = new EventTarget(); return Object.assign(t, { visibilityState: 'visible', activeElement: null, querySelector: () => null }); };
beforeEach(() => {
  vi.stubGlobal('localStorage', new Store());
  vi.stubGlobal('sessionStorage', new Store());
  vi.stubGlobal('window', target());
  vi.stubGlobal('document', target());
});
afterEach(() => { vi.unstubAllGlobals(); vi.useRealTimers(); });

describe('permission rules match the screens and the Rust role table', async () => {
  const { RULES, COMMAND_RULES } = await import('./permissions');
  const writeOps = /pub const WRITE_OPS: &\[&str\] = &\[([\s\S]*?)\];/.exec(rust)![1]!.match(/"([a-z_]+)"/g)!.map(s => s.slice(1, -1));
  const putKinds = /pub const PUT_KINDS: &\[&str\] = &\[([\s\S]*?)\];/.exec(rust)![1]!.match(/"([a-z_]+)"/g)!.map(s => s.slice(1, -1));
  it('every rule names a permission the server sends', () => {
    for (const need of [...RULES.map(r => r.need), ...Object.values(COMMAND_RULES)]) {
      expect(writeOps.includes(need) || (need.startsWith('put:') && putKinds.includes(need.slice(4))), need).toBe(true);
    }
  });
  it('every selector still matches something a screen draws (a renamed button would be left unlocked)', () => {
    const missing: string[] = [];
    for (const rule of RULES) for (const part of rule.selector.split(',')) {
      const id = /#([a-z0-9-]+)/.exec(part)?.[1], attr = /\[(data-[a-z-]+)/.exec(part)?.[1];
      if (id) {
        const sa = id.startsWith('sa-') ? id.slice(3) : null;
        if (!source.includes(`id="${id}"`) && !source.includes(`button('${id}'`) && !(sa && source.includes(`id: '${sa}'`))) missing.push(id);
      }
      if (attr && !source.includes(attr)) missing.push(attr);
    }
    expect(missing).toEqual([]);
  });
  it('int15: every command the app treats as a read is a read on the server (any role may send it)', async () => {
    const { READ_OPS } = await import('../jobdb/contract');
    const serverReads = /pub const READ_OPS: &\[&str\] = &\[([\s\S]*?)\];/.exec(rust)![1]!.match(/"([a-z_]+)"/g)!.map(s => s.slice(1, -1));
    expect([...READ_OPS].filter(op => !serverReads.includes(op))).toEqual([]);
    expect(serverReads.filter(op => writeOps.includes(op))).toEqual([]);
  });
  it('every locked menu command exists', () => {
    for (const id of Object.keys(COMMAND_RULES)) expect(source.includes(`id: '${id}'`), id).toBe(true);
  });
  // Integration of fix14a + fix14b: the correction buttons and row-menu entries are greyed out for roles without them.
  it('fix14a correction buttons are locked by the right permission', () => {
    const needOf = (attr: string) => RULES.find(r => r.selector.split(',').some(p => p.trim() === attr))?.need;
    expect(needOf('[data-lay-cancel]')).toBe('cancel_lay');
    expect(needOf('[data-lay-shorten]')).toBe('shorten_lay');
    expect(needOf('[data-order-cancel]')).toBe('cancel_order');
    expect(needOf('[data-oc-withdraw]')).toBe('approve_overcut');
    expect(needOf('[data-damage-void]')).toBe('floor');
    expect(needOf('#floor-damage-lost')).toBe('floor');
  });
  it('row-menu entries that change data name a permission the server sends', () => {
    const needs = [...source.matchAll(/need: '([a-z_:]+)'/g)].map(m => m[1]!);
    for (const need of needs) expect(writeOps.includes(need) || (need.startsWith('put:') && putKinds.includes(need.slice(4))), need).toBe(true);
    for (const [label, need] of [['Withdraw approval…', 'withdraw_approval'], ['Cancel lay…', 'cancel_lay'], ['Shorten lay…', 'shorten_lay'], ['Correct roll details…', 'correct_roll']]) {
      expect(source.includes(`label: '${label}', need: '${need}'`), label).toBe(true);
    }
  });
});

describe('int15 (C15-11): server messages name a menu the app has', () => {
  const ui = readFileSync(fileURLToPath(new URL('./ui.ts', import.meta.url)), 'utf8');
  it('the users-file messages say status bar › your name › Users, and that path exists', () => {
    expect(rust).not.toMatch(/Server ›|Server >/);
    expect(/pub const USERS_MENU: &str = "([^"]+)";/.exec(rust)?.[1]).toBe('status bar › your name › Users');
    expect([...rust.matchAll(/\{USERS_MENU\}/g)].length).toBeGreaterThanOrEqual(3);
    // The status bar item shows the signed-in name and opens the account panel; admins get Users there.
    expect(ui).toMatch(/id="sb-server"[\s\S]{0,200}b\.addEventListener\('click', openAccount\)/);
    expect(ui).toContain('data-acct="users">${icon(\'key\')}Users</button>');
  });
});

describe('audit log wording', async () => {
  const { auditRows, describeAction } = await import('./audit-view');
  const records = { order0: { kind: 'order', data: { po_number: 'PO-24117' } }, 'L-004': { kind: 'lay', data: {} } } as never;
  it('names records the way people know them', () => {
    expect(describeAction('put:order0', records)).toBe('Changed order PO-24117');
    expect(describeAction('put:L-004', records)).toBe('Changed lay L-004');
    expect(describeAction('users:added user Kiran as Cutting', records)).toBe('Users: added user Kiran as Cutting');
    expect(describeAction('correct_roll:RF-1: typed from the wrong ticket', records)).toBe('Corrected roll RF-1 (typed from the wrong ticket)');
    expect(describeAction('open_sample', records)).toBe('Opened the sample factory');
  });
  it('lists newest first with the changed fields', () => {
    const rows = auditRows([{ at: 1, user: 'local', action: 'put:order0' }, { at: 2, user: 'Asha', action: 'put:order0', changes: [{ record: 'order0', field: 'quantity Navy S', old: '120', new: '150' }] }], records);
    expect(rows[0]).toEqual({ at: 2, user: 'Asha', what: 'Changed order PO-24117', changes: [{ record: 'order PO-24117', field: 'quantity Navy S', old: '120', new: '150' }] });
    expect(rows[1]!.user).toBe('This computer');
  });
});

/** A fake BETA server for the shared database adapter: the same routes and answers as the real one (deltas, request
 * ids, request status). */
function fakeServer() {
  let project: Project = { schema_version: 1, revision: 5, name: 'Shared', records: {} };
  const log: Array<{ path: string; body?: unknown }> = [];
  const answered = new Map<string, unknown>();
  let offline = false, conflictNext = false, dropNextReply = false, applied = 0;
  const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
  const delta = (from: number) => ({ from, to: project.revision, records: {}, parts: { name: project.name }, audit: [], audit_from: null });
  const fetch = vi.fn(async (url: string, init?: RequestInit) => {
    if (offline) throw new TypeError('Failed to fetch');
    const path = String(url);
    const body = init?.body ? JSON.parse(String(init.body)) : undefined;
    log.push({ path, body });
    if (path === '/api/jobdb/revision') return json(200, { revision: project.revision });
    if (path.startsWith('/api/jobdb/project')) return json(200, project);
    if (path.startsWith('/api/jobdb/changes')) { const since = Number(/since=(\d+)/.exec(path)?.[1] ?? -1); return json(200, since === project.revision ? { unchanged: true, revision: since } : { revision: project.revision, delta: delta(since) }); }
    if (path.startsWith('/api/jobdb/request-status')) { const id = decodeURIComponent(/id=([^&]+)/.exec(path)?.[1] ?? ''); return json(200, answered.has(id) ? { known: true, data: answered.get(id), revision: project.revision } : { known: false, running: false, revision: project.revision }); }
    if (path === '/api/jobdb/command') {
      if (answered.has(body.request_id)) return json(200, { data: answered.get(body.request_id), revision: project.revision, delta: delta(body.base_revision), repeat: true });
      if (conflictNext) { conflictNext = false; project = { ...project, revision: project.revision + 1, name: 'Changed by Asha' }; return json(409, { error: 'Asha changed order PO-1 just now, after your screen was loaded. Your change was not saved.', conflict: true }); }
      if (body.command.op === 'set_order_quantity' && body.command.quantity < 0) return json(403, { error: 'Your role is Viewer: you can look at everything but not change it.' });
      applied++;
      project = { ...project, revision: project.revision + 1, name: `after ${body.command.op} ${body.command.quantity ?? ''}`.trim() };
      answered.set(body.request_id, { ok: true });
      // The server saved it, but the answer is lost on the way (flaky Wi-Fi).
      if (dropNextReply) { dropNextReply = false; throw new TypeError('Failed to fetch'); }
      return json(200, { data: { ok: true }, revision: project.revision, delta: delta(body.base_revision) });
    }
    return json(404, { error: 'no' });
  });
  return {
    fetch, log, set offline(v: boolean) { offline = v; }, conflict() { conflictNext = true; }, dropReply() { dropNextReply = true; },
    remote(name: string) { project = { ...project, revision: project.revision + 1, name }; }, get project() { return project; }, get applied() { return applied; },
  };
}
const session = { shared: true, user: { name: 'Kiran', role: 'cutting', role_label: 'Cutting' }, read_ops: ['overview', 'search'] };
const quantity = (q: number): Command => ({ op: 'set_order_quantity', order_id: 'order0', colour: 'Navy', size: 'S', quantity: q });
const fast = { pollMs: 60_000, retryMs: [5, 5, 5] };

describe('shared job database adapter', async () => {
  const { createSharedDatabase, applyDelta, NOT_KNOWN } = await import('./shared-db');
  it('sends changes with the revision on screen and a request id, runs reads in this browser, and applies the delta the server returns', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const reads: string[] = [];
    const engine: Engine = async r => { reads.push(r.command.op); return { project: r.project, data: { local: r.project.revision } }; };
    const db = await createSharedDatabase({ session, engine, ...fast });
    expect(db.revision()).toBe(5);
    expect(await db.execute({ op: 'overview' } as Command)).toEqual({ local: 5 });
    expect(reads).toEqual(['overview']);
    await db.execute(quantity(150));
    const sent = s.log.find(l => l.path === '/api/jobdb/command')!.body as { base_revision: number; command: Command; request_id: string; client_id: string };
    expect(sent.base_revision).toBe(5);
    expect(sent.command).toEqual(quantity(150));
    expect(sent.request_id).toMatch(/^[0-9a-z-]{8,}$/i);
    expect(sent.client_id).toMatch(/^[0-9a-z-]{8,}$/i);
    expect(db.revision()).toBe(6);
    expect(db.peek!().name).toBe('after set_order_quantity 150');
    await db.close();
  });
  it('C15-03: a lost answer is sent again with the same request id; the server saves it once and the screen shows it', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const states: string[] = [];
    const db = await createSharedDatabase({ session, engine: async r => ({ project: r.project, data: null }), ...fast, onConnection: st => states.push(st) });
    s.dropReply();
    expect(await db.execute(quantity(133))).toEqual({ ok: true });
    const sends = s.log.filter(l => l.path === '/api/jobdb/command').map(l => (l.body as { request_id: string }).request_id);
    expect(sends).toHaveLength(2);
    expect(sends[0]).toBe(sends[1]);
    expect(s.applied).toBe(1);
    expect(db.revision()).toBe(s.project.revision);
    expect(db.peek!().name).toBe('after set_order_quantity 133');
    expect(states).toEqual(['checking', 'online']);
    await db.close();
  });
  it('C15-03: without a connection it says it does not know yet, refuses new changes, and tells the result when the connection is back', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const states: string[] = [], notices: string[] = [];
    const db = await createSharedDatabase({ session, engine: async r => ({ project: r.project, data: null }), pollMs: 20, retryMs: [5, 5], onConnection: st => states.push(st), onNotice: t => notices.push(t) });
    s.offline = true;
    await expect(db.execute(quantity(152))).rejects.toThrow(NOT_KNOWN);
    expect(states).toContain('offline');
    await expect(db.execute(quantity(153))).rejects.toThrow('does not know yet');
    expect(s.log.filter(l => l.path === '/api/jobdb/command')).toHaveLength(0);
    s.offline = false;
    await vi.waitFor(() => expect(notices.join(' ')).toContain('did not reach the server'), { timeout: 2000 });
    await vi.waitFor(() => expect(db.connection()).toBe('online'), { timeout: 2000 });
    await db.close();
  });
  it('after a conflict it says who changed what and loads the latest data', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const remote: string[] = [];
    const db = await createSharedDatabase({ session, engine: async r => ({ project: r.project, data: null }), ...fast, onRemote: p => { remote.push(p.name); } });
    s.conflict();
    await expect(db.execute(quantity(151))).rejects.toThrow('Asha changed order PO-1');
    expect(db.revision()).toBe(6);
    expect(db.peek!().name).toBe('Changed by Asha');
    await new Promise(r => setTimeout(r, 5));
    expect(remote).toEqual(['Changed by Asha']);
    await db.close();
  });
  it('a role refusal from the server reaches the screen as the server said it', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const db = await createSharedDatabase({ session, engine: async r => ({ project: r.project, data: null }), ...fast });
    await expect(db.execute(quantity(-1))).rejects.toThrow('Your role is Viewer');
    expect(db.revision()).toBe(5);
    expect(s.log.filter(l => l.path === '/api/jobdb/command')).toHaveLength(1);
    await db.close();
  });
  it('other people\'s changes arrive by polling, as changes since this page\'s revision', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const remote: string[] = [];
    const db = await createSharedDatabase({ session, engine: async r => ({ project: r.project, data: null }), pollMs: 20, onRemote: p => { remote.push(p.name); } });
    s.remote('Asha changed a quantity');
    await vi.waitFor(() => expect(remote).toContain('Asha changed a quantity'), { timeout: 2000 });
    expect(db.revision()).toBe(6);
    expect(s.log.filter(l => l.path.startsWith('/api/jobdb/project'))).toHaveLength(1);
    expect(s.log.some(l => l.path === '/api/jobdb/changes?since=5')).toBe(true);
    await db.close();
  });
  it('C15-04: a delta changes only what it names; one that does not fit asks for the whole project', () => {
    const base = { schema_version: 1, revision: 7, name: 'F', records: { a: { id: 'a' }, b: { id: 'b' } }, floor: { lays: {} }, audit: [{ at: 1 }] } as unknown as Project;
    const next = applyDelta(base, { from: 7, to: 9, records: { a: { id: 'a', v: 2 }, b: null, c: { id: 'c' } }, parts: { floor: null, name: 'G' }, audit: [{ at: 2 }], audit_from: 1 })!;
    expect(next.revision).toBe(9);
    expect(Object.keys(next.records).sort()).toEqual(['a', 'c']);
    expect((next as unknown as { floor?: unknown }).floor).toBeUndefined();
    expect(next.name).toBe('G');
    expect(next.audit).toHaveLength(2);
    expect(base.records.b).toBeDefined();
    expect(applyDelta(base, { from: 6, to: 9, records: {}, parts: {}, audit: [], audit_from: null })).toBeNull();
    expect(applyDelta(base, { from: 7, to: 9, records: {}, parts: {}, audit: [{ at: 3 }], audit_from: 4 })).toBeNull();
  });
});

/** A fake Rust worker session (fix15a's jobdb_session_*): keeps a revision and checks that deltas fit, like Rust. */
function fakeWorker(options: { upgrades?: boolean } = {}) {
  let at = -1, name = '';
  const calls: string[] = [], applied: Array<{ from: number; to: number; audit_from: number; audit: unknown[] }> = [];
  const worker: SessionEngine = {
    load: async project => { calls.push(`load ${project.revision}`); at = project.revision; name = project.name; return { delta: options.upgrades ? { from: at, to: at + 1, records: {}, parts: {}, audit: [], audit_from: 0 } : null }; },
    request: async command => { calls.push(`request ${command.op}`); if (at < 0) throw new Error('The job database is not open in this worker.'); return { data: { worker: at, name }, delta: null }; },
    apply: async d => {
      calls.push(`apply ${d.from}-${d.to}`);
      if (d.from !== at) throw new Error(`These changes were made from revision ${d.from}, but this copy is at revision ${at}.`);
      if (typeof d.audit_from !== 'number') throw new Error('invalid type: null, expected usize');
      applied.push({ from: d.from, to: d.to, audit_from: d.audit_from, audit: d.audit });
      at = d.to; if (typeof d.parts.name === 'string') name = d.parts.name;
    },
  };
  return { worker, calls, applied, get at() { return at; } };
}

describe('int15: reads on a shared server use the worker session (the project is not sent for every read)', async () => {
  const { createSharedDatabase, workerDelta } = await import('./shared-db');
  const noEngine: Engine = async () => { throw new Error('the whole project was sent to the worker'); };
  it('opens the project in the worker once; a read sends only the command', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const w = fakeWorker();
    const db = await createSharedDatabase({ session, engine: noEngine, worker: w.worker, ...fast });
    expect(await db.execute({ op: 'overview' } as Command)).toEqual({ worker: 5, name: 'Shared' });
    expect(await db.execute({ op: 'search' } as Command)).toEqual({ worker: 5, name: 'Shared' });
    expect(w.calls).toEqual(['load 5', 'request overview', 'request search']);
    await db.close();
  });
  it('a change saved on the server reaches the worker as the same delta (no audit for a non-admin), not as a new load', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const w = fakeWorker();
    const db = await createSharedDatabase({ session, engine: noEngine, worker: w.worker, ...fast });
    await db.execute({ op: 'overview' } as Command);
    await db.execute(quantity(150));
    expect(await db.execute({ op: 'overview' } as Command)).toEqual({ worker: 6, name: 'after set_order_quantity 150' });
    expect(w.calls.filter(c => c.startsWith('load'))).toEqual(['load 5']);
    expect(w.applied).toEqual([{ from: 5, to: 6, audit_from: 0, audit: [] }]);
    await db.close();
  });
  it('other people\'s changes from polling reach the worker before the next read', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const w = fakeWorker();
    const remote: string[] = [];
    const db = await createSharedDatabase({ session, engine: noEngine, worker: w.worker, pollMs: 20, onRemote: p => { remote.push(p.name); } });
    await db.execute({ op: 'overview' } as Command);
    s.remote('Asha changed a quantity');
    await vi.waitFor(() => expect(remote).toContain('Asha changed a quantity'), { timeout: 2000 });
    s.remote('Ravi changed a roll');
    await vi.waitFor(() => expect(db.revision()).toBe(7), { timeout: 2000 });
    expect(await db.execute({ op: 'overview' } as Command)).toEqual({ worker: 7, name: 'Ravi changed a roll' });
    expect(w.calls.filter(c => c.startsWith('load'))).toEqual(['load 5']);
    expect(w.calls.filter(c => c.startsWith('apply'))).toEqual(['apply 5-6', 'apply 6-7']);
    await db.close();
  });
  it('a worker that would change the server\'s copy when it opens it is not used: reads send the project as before', async () => {
    const s = fakeServer(); vi.stubGlobal('fetch', s.fetch);
    const w = fakeWorker({ upgrades: true });
    const sent: number[] = [];
    const engine: Engine = async r => { sent.push(r.project.revision); return { project: r.project, data: 'stateless' }; };
    const db = await createSharedDatabase({ session, engine, worker: w.worker, ...fast });
    expect(await db.execute({ op: 'overview' } as Command)).toBe('stateless');
    expect(sent).toEqual([5]);
    expect(w.calls).toEqual(['load 5']);
    await db.close();
  });
  it('an admin\'s delta keeps its audit lines; a non-admin\'s keeps the audit the copy has', () => {
    const before = { schema_version: 1, revision: 3, name: 'F', records: {}, audit: [{ at: 1 }, { at: 2 }] } as unknown as Project;
    expect(workerDelta({ from: 3, to: 4, records: {}, parts: {}, audit: [{ at: 3 }], audit_from: 2 }, before)).toMatchObject({ audit_from: 2, audit: [{ at: 3 }] });
    expect(workerDelta({ from: 3, to: 4, records: {}, parts: {}, audit: [], audit_from: null }, before)).toMatchObject({ audit_from: 2, audit: [] });
  });
});

describe('finding the server', async () => {
  const { probe } = await import('./session');
  const answer = (status: number, body: unknown) => vi.fn(async () => new Response(typeof body === 'string' ? body : JSON.stringify(body), { status }));
  // `beta-marker serve` marks its pages with <meta name="beta-server">.
  const served = () => vi.stubGlobal('document', Object.assign(target(), { querySelector: (s: string) => s.includes('beta-server') ? {} : null }));
  it('C15-20: a page from a static host asks nothing (no failed request in the console)', async () => {
    const f = answer(404, '<html>Not found</html>'); vi.stubGlobal('fetch', f);
    expect(await probe()).toEqual({ kind: 'none' });
    expect(f).not.toHaveBeenCalled();
  });
  it('browser-only pages (no BETA server, or a server without a job file) stay browser-only', async () => {
    served();
    vi.stubGlobal('fetch', answer(404, '<html>Not found</html>'));
    expect(await probe()).toEqual({ kind: 'none' });
    vi.stubGlobal('fetch', answer(200, { shared: false }));
    expect(await probe()).toEqual({ kind: 'none' });
  });
  it('int18: a marked first visit waits through network and server errors, then connects', async () => {
    served();
    vi.stubGlobal('fetch', vi.fn(async () => { throw new TypeError('Failed to fetch'); }));
    expect((await probe()).kind).toBe('unreachable');
    vi.stubGlobal('fetch', answer(503, { error: 'Temporarily unavailable' }));
    expect((await probe()).kind).toBe('unreachable');
    vi.stubGlobal('fetch', answer(200, { shared: true, users: true, setup: false, revision: 3 }));
    expect((await probe()).kind).toBe('shared');
  });
  it('a shared server is remembered, so a lost connection is never shown as an empty private database', async () => {
    served();
    vi.stubGlobal('fetch', answer(200, { shared: true, users: true, setup: false, revision: 3 }));
    expect((await probe()).kind).toBe('shared');
    vi.stubGlobal('fetch', vi.fn(async () => { throw new TypeError('Failed to fetch'); }));
    expect((await probe()).kind).toBe('unreachable');
  });
  it('a server with one shared token asks for it', async () => {
    served();
    vi.stubGlobal('fetch', answer(401, { error: 'API access requires Authorization: Bearer <token>' }));
    expect(await probe()).toEqual({ kind: 'token' });
  });
  it('C15-09: every call says it comes from the app, and no sign-in token is kept in browser storage', async () => {
    served();
    localStorage.setItem('beta-session', 'old-token-from-1.0');
    const f = vi.fn(async (_url: string, _init?: RequestInit) => new Response(JSON.stringify({ shared: true, users: true, revision: 1 }), { status: 200 }));
    vi.stubGlobal('fetch', f);
    expect((await probe()).kind).toBe('shared');
    const headers = f.mock.calls.map(c => (c[1]?.headers ?? {}) as Record<string, string>);
    expect(headers.every(h => h['X-Beta-Request'] === '1')).toBe(true);
    // The old token was moved into the server's cookie once, then removed.
    expect(f.mock.calls.some(c => c[0] === '/api/jobdb/sign-in')).toBe(true);
    expect(localStorage.getItem('beta-session')).toBeNull();
    expect(f.mock.calls.every(c => (c[1]?.credentials ?? 'same-origin') === 'same-origin')).toBe(true);
  });
});
