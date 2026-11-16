import {wasmEngine, wasmOpen, httpEngine} from './index';
import { describe, it, expect } from 'vitest';
import 'fake-indexeddb/auto';
import { createDatabase, indexedStore, memoryStore, type Store } from './storage';
import { applyDelta, diffProjects } from './delta';
import { emptyProject, type Project } from './contract';
import { fakeEngine } from './fake';

const put = { op: 'put' as const, id: 'style', status: 'draft', entity: { kind: 'style' as const, data: { name: 'Tee', style_file: {}, piece_ids: ['front'], size_chart: {} } } };
const putN = (id: string) => ({ ...put, id });

describe('job database storage', () => {
    it('stores a change before it is acknowledged and restores it after a crash', async () => { const s = memoryStore(); const a = await createDatabase(fakeEngine(), s); await a.execute(put); const b = await createDatabase(fakeEngine(), s); expect(b.snapshot().records.style?.kind).toBe('style'); await a.close(); await b.close(); });
    it('does not mutate a snapshot', async () => { const db = await createDatabase(fakeEngine(), memoryStore()); const p = db.snapshot(); p.name = 'wrong'; expect(db.snapshot().name).toBe('New factory'); await db.close(); });
    it('serializes concurrent edits', async () => { const db = await createDatabase(fakeEngine(), memoryStore()); await Promise.all([db.execute(put), db.execute(putN('other'))]); expect(db.snapshot().revision).toBe(2); await db.close(); });
    it('rejects stale tabs without losing the first write', async () => { const s = memoryStore(); const a = await createDatabase(fakeEngine(), s); const b = await createDatabase(fakeEngine(), s); await a.execute(put); await expect(b.execute(putN('other'))).rejects.toThrow('another tab'); expect(b.snapshot().revision).toBe(0); expect(s.saved()?.records.style).toBeTruthy(); await a.close(); await b.close(); });
    it('reports quota and preserves the last good state', async () => { const s: Store = { ...memoryStore(), write: async () => { throw new DOMException('full', 'QuotaExceededError'); } }; const db = await createDatabase(fakeEngine(), s); await expect(db.execute(put)).rejects.toThrow('Device storage is full'); expect(db.snapshot().revision).toBe(0); await db.close(); });
    it('exports and opens a whole project', async () => { const db = await createDatabase(fakeEngine(), memoryStore()); await db.execute(put); const blob = await db.saveProject(); const other = await createDatabase(fakeEngine(), memoryStore()); await other.openProject(blob); expect(other.snapshot().records.style?.kind).toBe('style'); await db.close(); await other.close(); });
    it('rejects corrupt files', async () => { const db = await createDatabase(fakeEngine(), memoryStore()); await expect(db.openProject(new Blob(['{bad']))).rejects.toThrow(); expect(db.snapshot()).toEqual(emptyProject()); await db.close(); });
    it('C15-05: says it is saving until the store has the change', async () => {
        let release!: () => void; const gate = new Promise<void>(r => { release = r; });
        const m = memoryStore(); const s: Store = { ...m, write: async d => { await gate; await m.write(d); } };
        const db = await createDatabase(fakeEngine(), s);
        expect(db.saving?.()).toBe(false);
        const pending = db.execute(put);
        await new Promise(r => setTimeout(r, 0));
        expect(db.saving?.()).toBe(true);
        expect(m.saved()?.records.style).toBeUndefined();
        release(); await pending;
        expect(db.saving?.()).toBe(false);
        expect(m.saved()?.records.style?.kind).toBe('style');
        await db.close();
    });
});

describe('C15-04 deltas', () => {
    it('carry only the changed records and rebuild the same project', () => {
        const a: Project = { ...emptyProject(), records: {} };
        for (let i = 0; i < 50; i++) a.records[`r${i}`] = { kind: 'style', id: `r${i}`, status: 'draft', created_at: 1, updated_at: 1, user: 'local', history: [{ at: 1, user: 'local', action: 'put' }], data: { name: `S${i}`, style_file: {}, piece_ids: ['p'], size_chart: {} } } as Project['records'][string];
        const b = structuredClone(a); b.revision = 1; b.records.r7 = { ...b.records.r7!, status: 'active' }; delete b.records.r9; b.audit = [{ at: 2, user: 'local', action: 'put:r7' }];
        const d = diffProjects(a, b);
        expect(Object.keys(d.records).sort()).toEqual(['r7', 'r9']);
        expect(d.records.r9).toBeNull();
        expect(d.audit_from).toBe(0); expect(d.audit.length).toBe(1);
        expect(applyDelta(a, d)).toEqual(b);
        expect(a.records.r9).toBeTruthy();
        expect(() => applyDelta(b, d)).toThrow('revision');
    });
});

describe('IndexedDB: one entry per record, revision protection, upgrade', () => {
    it('stores each change, and a new tab opens the latest', async () => { const name = `job-${crypto.randomUUID()}`; const db = await createDatabase(fakeEngine(), await indexedStore(name)); await db.execute(put); const next = await createDatabase(fakeEngine(), await indexedStore(name)); expect(next.snapshot().revision).toBe(1); expect(next.snapshot().records.style?.kind).toBe('style'); await db.close(); await next.close(); });
    it('rejects a stale tab', async () => { const name = `job-${crypto.randomUUID()}`; const a = await createDatabase(fakeEngine(), await indexedStore(name)); const b = await createDatabase(fakeEngine(), await indexedStore(name)); await a.execute(put); await expect(b.execute(putN('other'))).rejects.toThrow('another tab'); await a.close(); await b.close(); });
    it('C15-04: a change writes only the records it changed', async () => {
        const name = `job-${crypto.randomUUID()}`;
        const db = await createDatabase(fakeEngine(), await indexedStore(name));
        for (let i = 0; i < 40; i++) await db.execute(putN(`s${i}`));
        const puts: unknown[] = []; const real = IDBObjectStore.prototype.put;
        IDBObjectStore.prototype.put = function (this: IDBObjectStore, value: unknown, key?: IDBValidKey) { puts.push([this.name, key]); return real.call(this, value, key); };
        try { await db.execute(putN('s3')); } finally { IDBObjectStore.prototype.put = real; }
        // One record, one audit line (the fixture keeps none), the head: never the 40 others.
        expect(puts.filter(p => (p as string[])[0] === 'records')).toEqual([['records', 's3']]);
        expect(puts.length).toBeLessThanOrEqual(3);
        const again = await createDatabase(fakeEngine(), await indexedStore(name));
        expect(Object.keys(again.snapshot().records).length).toBe(40);
        expect(again.snapshot().revision).toBe(41);
        await db.close(); await again.close();
    });
    it('C15-04: moves a 1.0 one-object store into records on the first start', async () => {
        const name = `job-${crypto.randomUUID()}`;
        const old: Project = { ...emptyProject(), revision: 7, records: { tee: { kind: 'style', id: 'tee', status: 'draft', created_at: 1, updated_at: 1, user: 'local', history: [{ at: 1, user: 'local', action: 'put' }], data: { name: 'Tee', style_file: {}, piece_ids: ['p'], size_chart: {} } } as Project['records'][string] } };
        await new Promise<void>((resolve, reject) => { const q = indexedDB.open(name, 1); q.onupgradeneeded = () => q.result.createObjectStore('project'); q.onsuccess = () => { const t = q.result.transaction('project', 'readwrite'); t.objectStore('project').put(old, 'journal'); t.oncomplete = () => { q.result.close(); resolve(); }; t.onerror = () => reject(t.error); }; q.onerror = () => reject(q.error); });
        const db = await createDatabase(fakeEngine(), await indexedStore(name));
        expect(db.snapshot().revision).toBe(7);
        expect(db.snapshot().records.tee?.kind).toBe('style');
        await db.execute(putN('other'));
        await db.close();
        const again = await createDatabase(fakeEngine(), await indexedStore(name));
        expect(again.snapshot().revision).toBe(8);
        expect(Object.keys(again.snapshot().records).sort()).toEqual(['other', 'tee']);
        await again.close();
    });
});
it('synchronizes the first shared-server revision before editing', async () => { const remote = { ...emptyProject(), revision: 12 }; const fake = fakeEngine(); const engine: import('./contract').Engine = async (request) => request.command.op === 'validate' ? { project: structuredClone(remote), data: null } : fake(request); const db = await createDatabase(engine, memoryStore()); expect(db.snapshot().revision).toBe(12); await db.execute(put); expect(db.snapshot().revision).toBe(13); await db.close(); });

it('normalizes Rust WASM validation errors across both entry points', async () => {
    const module = {jobdb_request: () => {throw 'Select an order.';}, jobdb_open: () => {throw 'Unsupported schema.';}};
    await expect(wasmEngine(module)({project:emptyProject(),command:{op:'validate'},user:'local',now:0})).rejects.toThrow('Select an order.');
    await expect(wasmOpen(module)(new Uint8Array())).rejects.toThrow('Unsupported schema.');
});
it('keeps HTTP errors readable and accepts a trailing slash in the server address', async () => {
    const originalFetch = globalThis.fetch; let called = '';
    globalThis.fetch = async input => {called = String(input); return new Response(JSON.stringify({error:'Your role cannot change this record'}), {status:403});};
    try {
        await expect(httpEngine('http://factory.test/')({project:emptyProject(),command:{op:'validate'},user:'local',now:0})).rejects.toThrow('Your role cannot change this record');
        expect(called).toBe('http://factory.test/api/jobdb/request');
    } finally {globalThis.fetch = originalFetch;}
});
