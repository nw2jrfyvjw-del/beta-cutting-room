// fix16b (C16-09): the shared database adapter draws other people's changes that come back with this page's own save,
// and checks every change against the server's hash; a copy that does not match, or a server that went back to an
// older revision (a restored backup), is loaded again silently. The browser runs are deploy/critic/r6/srv6-ownreply.mjs
// and srv6-worker.mjs; these tests need no browser. They fail on 0306425.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Command, Engine, Project } from '../jobdb/contract';
import { recordsHash, stateHash } from './check';

class Store { m = new Map<string, string>(); getItem(k: string) { return this.m.get(k) ?? null; } setItem(k: string, v: string) { this.m.set(k, v); } removeItem(k: string) { this.m.delete(k); } }
let typing = false;
const target = () => Object.assign(new EventTarget(), { visibilityState: 'visible', activeElement: null, querySelector: () => null });
beforeEach(() => {
  typing = false;
  vi.stubGlobal('localStorage', new Store());
  vi.stubGlobal('sessionStorage', new Store());
  vi.stubGlobal('window', target());
  vi.stubGlobal('document', target());
});
afterEach(() => { vi.unstubAllGlobals(); });

describe('fix16b: the check hash is the same in Rust and in the app', () => {
  // The same text and numbers as crates/beta-marker-jobdb/src/check.rs (tests::hashes_match_the_app).
  const FIXTURE = '{"order1":{"id":"order1","kind":"order","n":[1,2.5,-0.0,1e21,0.1,12345678901],"t":"Navy – नीला ✓","ok":true,"none":null,"nested":{"b":[],"a":{}}},"gone":null}';
  it('records and versions hash to the values Rust computes', () => {
    const v = JSON.parse(FIXTURE) as Record<string, unknown>;
    expect(recordsHash(Object.entries(v))).toBe('bbe31aa42855e300');
    expect(stateHash('12|1763000000000|Asha|set_order_quantity')).toBe('58ec8a61d2d0e6f5');
    expect(recordsHash(Object.entries(v).reverse())).toBe('bbe31aa42855e300');
    expect(recordsHash(Object.entries(JSON.parse(FIXTURE.replace('2.5', '2.6'))))).not.toBe('bbe31aa42855e300');
  });
});

type Rec = { id: string; kind: string; data: { po_number: string; quantities: Array<{ colour: string; size: string; quantity: number }> } };
const order = (navyS: number, redM: number): Rec => ({ id: 'order1', kind: 'order', data: { po_number: 'PO-24118', quantities: [{ colour: 'Navy', size: 'S', quantity: navyS }, { colour: 'Red', size: 'M', quantity: redM }] } });

/** A fake server with real deltas and real checks: one order, two cells; every revision kept, as the change log does. */
function server() {
  let project = { schema_version: 1, revision: 10, name: 'Shared', records: { order1: order(120, 120) }, audit: [{ at: 1, user: 'Asha', action: 'open_sample' }] } as unknown as Project;
  const history = new Map<number, Project>([[10, project]]);
  let lie = false;
  const tail = (p: Project) => { const a = (p.audit ?? []) as Array<{ at: number; user: string; action: string }>; const h = a[a.length - 1]!; return `${p.revision}|${h.at}|${h.user}|${h.action}`; };
  const check = (p: Project, records: Record<string, unknown>) => ({ revision: p.revision, state: stateHash(tail(p)), records: lie ? '0000000000000000' : recordsHash(Object.entries(records)) });
  const delta = (from: number) => {
    const old = history.get(from);
    const records: Record<string, unknown> = {};
    for (const [id, r] of Object.entries(project.records)) if (JSON.stringify(old?.records[id]) !== JSON.stringify(r)) records[id] = r;
    return { from, to: project.revision, records, parts: {}, audit: [], audit_from: null, check: check(project, records) };
  };
  const write = (who: string, colour: string, size: string, quantity: number) => {
    const r = structuredClone(project.records.order1) as unknown as Rec;
    r.data.quantities.find(q => q.colour === colour && q.size === size)!.quantity = quantity;
    project = { ...project, revision: project.revision + 1, records: { ...project.records, order1: r }, audit: [...(project.audit ?? []), { at: project.revision, user: who, action: 'set_order_quantity' }] } as unknown as Project;
    history.set(project.revision, project);
  };
  const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status });
  const fetch = vi.fn(async (url: string, init?: RequestInit) => {
    const path = String(url), body = init?.body ? JSON.parse(String(init.body)) : undefined;
    if (path === '/api/jobdb/revision') return json(200, { revision: project.revision, state: stateHash(tail(project)) });
    if (path.startsWith('/api/jobdb/project')) return json(200, project);
    if (path.startsWith('/api/jobdb/changes')) { const since = Number(/since=(\d+)/.exec(path)![1]); return json(200, since === project.revision ? { unchanged: true, revision: since } : history.has(since) && since < project.revision ? { revision: project.revision, delta: delta(since) } : { revision: project.revision, project }); }
    if (path === '/api/jobdb/command') { const c = body.command; write('Asha', c.colour, c.size, c.quantity); return json(200, { data: { ok: true }, revision: project.revision, delta: delta(body.base_revision) }); }
    return json(404, { error: 'no' });
  });
  return {
    fetch, write, get project() { return project; }, lie() { lie = true; },
    /** A backup of an older revision is put back while the page is open. */
    restore(revision: number) { project = history.get(revision)!; for (const k of [...history.keys()]) if (k > revision) history.delete(k); },
  };
}
const session = { shared: true, user: { name: 'Asha', role: 'admin', role_label: 'Admin' }, read_ops: ['overview'] };
const engine: Engine = async r => ({ project: r.project, data: null });
const qty = (colour: string, size: string, quantity: number): Command => ({ op: 'set_order_quantity', order_id: 'order1', colour, size, quantity });
const cell = (p: Project, colour: string, size: string) => (p.records.order1 as unknown as Rec).data.quantities.find(q => q.colour === colour && q.size === size)!.quantity;

describe('fix16b (C16-09): other people\'s changes that come back with this page\'s save are drawn', async () => {
  const { createSharedDatabase } = await import('./shared-db');
  it('Ravi saves Red M inside the poll window, Asha saves Navy S: Asha\'s screen is redrawn with 302', async () => {
    const s = server(); vi.stubGlobal('fetch', s.fetch);
    const drawn: Array<{ redM: number; before: number }> = [];
    const db = await createSharedDatabase({ session, engine, pollMs: 60_000, onRemote: (p, before) => { drawn.push({ redM: cell(p, 'Red', 'M'), before: cell(before, 'Red', 'M') }); } });
    s.write('Ravi', 'Red', 'M', 302);
    await db.execute(qty('Navy', 'S', 201));
    expect(cell(db.peek!(), 'Red', 'M')).toBe(302);
    await vi.waitFor(() => expect(drawn).toEqual([{ redM: 302, before: 120 }]), { timeout: 1000 });
    expect(db.consistency()).toMatchObject({ checked: 1, mismatches: 0 });
    await db.close();
  });
  it('a save with only this page\'s own change does not redraw (the screen drew it already)', async () => {
    const s = server(); vi.stubGlobal('fetch', s.fetch);
    const drawn: number[] = [];
    const db = await createSharedDatabase({ session, engine, pollMs: 60_000, onRemote: p => { drawn.push(p.revision); } });
    await db.execute(qty('Navy', 'S', 201));
    await new Promise(r => setTimeout(r, 20));
    expect(drawn).toEqual([]);
    await db.close();
  });
  it('while the person types, the redraw waits until they leave the field, and then compares with what the screen showed', async () => {
    const s = server(); vi.stubGlobal('fetch', s.fetch);
    const drawn: Array<{ redM: number; before: number }> = [];
    const db = await createSharedDatabase({ session, engine, pollMs: 60_000, busy: () => typing, onRemote: (p, before) => { drawn.push({ redM: cell(p, 'Red', 'M'), before: cell(before, 'Red', 'M') }); } });
    typing = true;
    s.write('Ravi', 'Red', 'M', 302);
    await db.execute(qty('Navy', 'S', 201));
    s.write('Ravi', 'Red', 'M', 303);
    await db.execute(qty('Navy', 'S', 202));
    await new Promise(r => setTimeout(r, 20));
    expect(drawn).toEqual([]);
    typing = false;
    document.dispatchEvent(new Event('focusout'));
    await vi.waitFor(() => expect(drawn).toEqual([{ redM: 303, before: 120 }]), { timeout: 1000 });
    await db.close();
  });
});

describe('fix16b (C16-09): the page checks its copy and loads it again when it does not match', async () => {
  const { createSharedDatabase } = await import('./shared-db');
  it('a change whose records do not hash as the server says loads the whole job database and is logged', async () => {
    const s = server(); vi.stubGlobal('fetch', s.fetch);
    const reasons: string[] = [];
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    const db = await createSharedDatabase({ session, engine, pollMs: 60_000, onMismatch: r => reasons.push(r) });
    s.lie();
    await db.execute(qty('Navy', 'S', 201));
    expect(reasons).toHaveLength(1);
    expect(reasons[0]).toContain('differ');
    expect(db.consistency()).toMatchObject({ mismatches: 1 });
    expect(warn).toHaveBeenCalled();
    expect(db.revision()).toBe(s.project.revision);
    expect(cell(db.peek!(), 'Navy', 'S')).toBe(201);
    warn.mockRestore();
    await db.close();
  });
  it('a server that went back to an older revision (a restored backup) is followed, not ignored', async () => {
    const s = server(); vi.stubGlobal('fetch', s.fetch);
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    const db = await createSharedDatabase({ session, engine, pollMs: 20 });
    await db.execute(qty('Navy', 'S', 201));
    await db.execute(qty('Navy', 'S', 202));
    expect(db.revision()).toBe(12);
    s.restore(10);
    await vi.waitFor(() => expect(db.revision()).toBe(10), { timeout: 2000 });
    expect(cell(db.peek!(), 'Navy', 'S')).toBe(120);
    // The restored server goes on to revision 12 with other changes: the page follows those too.
    s.write('Ravi', 'Red', 'M', 500); s.write('Ravi', 'Red', 'M', 501);
    await vi.waitFor(() => expect(cell(db.peek!(), 'Red', 'M')).toBe(501), { timeout: 2000 });
    expect(cell(db.peek!(), 'Navy', 'S')).toBe(120);
    warn.mockRestore();
    await db.close();
  });
  it('the same revision with another history (restored, then changed again before the page asked) loads again', async () => {
    const s = server(); vi.stubGlobal('fetch', s.fetch);
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    const reasons: string[] = [];
    const db = await createSharedDatabase({ session, engine, pollMs: 20, onMismatch: r => reasons.push(r) });
    await db.execute(qty('Navy', 'S', 201));
    await vi.waitFor(() => expect(s.fetch.mock.calls.some(c => c[0] === '/api/jobdb/revision')).toBe(true), { timeout: 2000 });
    await db.close();
    // A second page, then the server is restored to 10 and Ravi makes revision 11 again with other numbers.
    const db2 = await createSharedDatabase({ session, engine, pollMs: 20, onMismatch: r => reasons.push(r) });
    await vi.waitFor(() => expect(s.fetch.mock.calls.filter(c => c[0] === '/api/jobdb/revision').length).toBeGreaterThan(2), { timeout: 2000 });
    s.restore(10); s.write('Ravi', 'Red', 'M', 777);
    await vi.waitFor(() => expect(cell(db2.peek!(), 'Red', 'M')).toBe(777), { timeout: 2000 });
    expect(cell(db2.peek!(), 'Navy', 'S')).toBe(120);
    expect(reasons.some(r => r.includes('another history'))).toBe(true);
    warn.mockRestore();
    await db2.close();
  });
});


it('C17-03: a server below the page revision warns that saved changes may be missing', async () => {
  const { createSharedDatabase } = await import('./shared-db');
  const s = server(); vi.stubGlobal('fetch', s.fetch);
  const notices: string[] = [];
  const db = await createSharedDatabase({ session, engine, pollMs: 20, onNotice: message => notices.push(message) });
  try {
    await db.execute(qty('Navy', 'S', 777));
    s.restore(10);
    await vi.waitFor(() => expect(notices.some(message => /saved.*missing/.test(message))).toBe(true));
  } finally { await db.close(); }
});
