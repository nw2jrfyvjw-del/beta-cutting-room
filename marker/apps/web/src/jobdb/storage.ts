import { emptyProject, type Command, type Delta, type Engine, type JobDatabase, type JobRecord, type Project, type SessionEngine } from './contract';
import { applyDelta, diffProjects, DELTA_PARTS } from './delta';

/** fix15a (C15-04, C15-05): the browser store keeps one entry per record, so a change writes only the records it
 * changed (and its audit lines) in one IndexedDB transaction, never the whole job database. The stored revision is
 * checked in the same transaction: a tab with an older copy cannot overwrite a newer one. */
export interface Store {
    /** The stored project (`legacy`: found in the one-object store of 1.0 and older; rewrite it with `replace`). */
    load(): Promise<{ project: Project; legacy?: boolean } | null>;
    /** Store one change, only if the stored revision is still `delta.from`. Resolves when the browser committed it. */
    write(delta: Delta): Promise<void>;
    /** Store a whole project (a new store, or the first start after an upgrade). */
    replace(project: Project): Promise<void>;
    close(): void;
}
export function storageError(e: unknown): Error { return new Error(e instanceof DOMException && e.name === 'QuotaExceededError' ? 'Device storage is full. Save a project file and free space before you continue.' : e instanceof Error ? e.message : String(e)); }
const ELSEWHERE = 'Project changed in another tab. Reopen it before editing.';

interface Head { revision: number; audit_length: number; fields: Record<string, unknown> }
/** Everything of a project except records, audit and revision. */
function fieldsOf(p: Project): Record<string, unknown> {
    const { records: _r, audit: _a, revision: _v, ...fields } = p as Project & Record<string, unknown>;
    void _r; void _a; void _v;
    return fields;
}

export async function indexedStore(name = 'beta-jobdb'): Promise<Store> {
    const db = await new Promise<IDBDatabase>((resolve, reject) => {
        const q = indexedDB.open(name, 2);
        q.onupgradeneeded = () => { for (const s of ['project', 'records', 'meta', 'audit']) if (!q.result.objectStoreNames.contains(s)) q.result.createObjectStore(s); };
        q.onsuccess = () => resolve(q.result); q.onerror = () => reject(storageError(q.error));
        q.onblocked = () => reject(new Error('Close other BETA tabs to upgrade storage.'));
    });
    // An older tab asks to upgrade the store: let it, this tab reloads into the new store.
    db.onversionchange = () => db.close();
    function tx<T>(stores: string[], mode: IDBTransactionMode, work: (t: IDBTransaction, done: (v: T) => void) => void): Promise<T> {
        return new Promise((resolve, reject) => {
            // Strict: the change is on disk before "Saved" (factories have power cuts).
            const t = mode === 'readwrite' ? db.transaction(stores, mode, { durability: 'strict' }) : db.transaction(stores, mode);
            let out: T;
            t.oncomplete = () => resolve(out);
            t.onabort = () => reject(storageError(t.error ?? new Error(ELSEWHERE)));
            t.onerror = () => { };
            try { work(t, v => { out = v; }); } catch (e) { t.abort(); reject(storageError(e)); }
        });
    }
    return {
        load: () => tx<{ project: Project; legacy?: boolean } | null>(['meta', 'records', 'audit', 'project'], 'readonly', (t, done) => {
            const head = t.objectStore('meta').get('head');
            head.onsuccess = () => {
                const h = head.result as Head | undefined;
                if (h) {
                    const recs = t.objectStore('records').getAll(), audit = t.objectStore('audit').getAll();
                    audit.onsuccess = () => {
                        const records: Record<string, JobRecord> = {};
                        for (const r of recs.result as JobRecord[]) records[r.id] = r;
                        const project = { ...h.fields, revision: h.revision, records } as unknown as Project;
                        if ((audit.result as unknown[]).length) project.audit = audit.result as NonNullable<Project['audit']>;
                        done({ project });
                    };
                    return;
                }
                // 1.0 and older: the whole project as one object ('journal' newer than 'snapshot').
                const old = t.objectStore('project'), j = old.get('journal');
                j.onsuccess = () => {
                    if (j.result) { done({ project: j.result as Project, legacy: true }); return; }
                    const s = old.get('snapshot');
                    s.onsuccess = () => done(s.result ? { project: s.result as Project, legacy: true } : null);
                };
            };
        }),
        write: delta => tx<void>(['meta', 'records', 'audit'], 'readwrite', (t, done) => {
            const meta = t.objectStore('meta'), head = meta.get('head');
            head.onsuccess = () => {
                const h = head.result as Head | undefined;
                if (!h || h.revision !== delta.from) { t.abort(); return; }
                const records = t.objectStore('records'), audit = t.objectStore('audit');
                for (const [id, r] of Object.entries(delta.records)) { if (r) records.put(r, id); else records.delete(id); }
                if (delta.audit_from < h.audit_length) audit.delete(IDBKeyRange.lowerBound(delta.audit_from));
                delta.audit.forEach((entry, i) => audit.put(entry, delta.audit_from + i));
                const fields = { ...h.fields };
                for (const [k, v] of Object.entries(delta.parts)) { if (v === null || v === undefined) delete fields[k]; else fields[k] = v; }
                meta.put({ revision: delta.to, audit_length: delta.audit_from + delta.audit.length, fields } satisfies Head, 'head');
                done();
            };
        }),
        replace: project => tx<void>(['meta', 'records', 'audit', 'project'], 'readwrite', (t, done) => {
            const records = t.objectStore('records'), audit = t.objectStore('audit');
            records.clear(); audit.clear();
            for (const [id, r] of Object.entries(project.records)) records.put(r, id);
            (project.audit ?? []).forEach((entry, i) => audit.put(entry, i));
            t.objectStore('meta').put({ revision: project.revision, audit_length: project.audit?.length ?? 0, fields: fieldsOf(project) } satisfies Head, 'head');
            // The one-object copy of 1.0 is not needed any more.
            t.objectStore('project').clear();
            done();
        }),
        close: () => db.close(),
    };
}

/** A store in memory (the UI-only fixture when the browser has no IndexedDB, tests). */
export function memoryStore(): Store & { saved(): Project | null } {
    let saved: Project | null = null;
    return {
        load: async () => saved ? { project: structuredClone(saved) } : null,
        write: async delta => { if (!saved || saved.revision !== delta.from) throw new Error(ELSEWHERE); saved = applyDelta(saved, structuredClone(delta)); },
        replace: async project => { saved = structuredClone(project); },
        close: () => { },
        saved: () => saved,
    };
}
/** A stateless engine (the UI-only fixture, tests) behind the session interface. Its changes are found by comparing
 * record JSON, which suits the small projects it handles; the Rust worker session makes real deltas. */
export function statelessSession(engine: Engine): SessionEngine {
    let project = emptyProject();
    return {
        async load(p, user, now) {
            const r = await engine({ project: structuredClone(p), command: { op: 'validate' }, user, now });
            if (r.project.revision === p.revision) { project = structuredClone(p); return { delta: null }; }
            project = r.project;
            return { delta: diffProjects(p, r.project) };
        },
        async request(command, user, now) {
            const r = await engine({ project: structuredClone(project), command, user, now });
            if (r.project.revision === project.revision) return { data: r.data, delta: null };
            const delta = diffProjects(project, r.project);
            project = r.project;
            return { data: r.data, delta };
        },
        async apply(d) { project = applyDelta(project, d); },
    };
}

/** The browser's job database: the Rust worker session decides, the store keeps each change.
 * - A change is acknowledged only after the browser committed it to IndexedDB (C15-05); until then `saving()` is true
 *   and the page asks before it closes.
 * - A change writes only the records it changed (C15-04): with 200 orders and 50,000 bundles a quantity change is one
 *   record and one audit line, not 31.6 MB.
 * - When the store refuses a change (another tab saved first, storage full), the worker reopens the stored project, so
 *   the screen, the worker and the store agree again. */
export async function createDatabase(engine: SessionEngine | Engine, store: Store, options: {
    user?: string;
    onError?: (e: Error) => void;
    /** Kept for callers of 1.0; changes are written at once now. */
    debounceMs?: number;
    copyOnSend?: boolean;
    open?: (bytes: Uint8Array) => Promise<Project>;
} = {}): Promise<JobDatabase> {
    const session = typeof engine === 'function' ? statelessSession(engine) : engine;
    const user = options.user ?? 'local';
    const loaded = await store.load();
    let project = loaded?.project ?? emptyProject();
    if (!loaded || loaded.legacy) { try { await store.replace(project); } catch (e) { throw storageError(e); } }
    const started = await session.load(project, user, Date.now());
    if (started.delta) { try { await store.write(started.delta); } catch (e) { throw storageError(e); } project = applyDelta(project, started.delta); }
    let pending: Promise<unknown> = Promise.resolve();
    let closed = false, writes = 0;
    function queue<T>(work: () => Promise<T>): Promise<T> { const result = pending.then(work); pending = result.catch(() => { }); return result; }
    /** Store one change, then show it. If the store refuses, put the worker back to the stored project. */
    async function keep(delta: Delta | null): Promise<void> {
        if (!delta) return;
        writes++;
        try { await store.write(delta); }
        catch (e) {
            // The page keeps its copy; the worker goes back to it. The status bar says "Not saved" (and offers Reopen
            // when another tab saved first).
            try { await session.load(project, user, Date.now()); } catch { /* A reload starts clean. */ }
            throw storageError(e);
        } finally { writes--; }
        project = applyDelta(project, delta);
    }
    const run = (command: Command) => queue(async () => {
        if (closed) throw new Error('Database is closed.');
        const { data, delta } = await session.request(command, user, Date.now());
        await keep(delta);
        return data;
    });
    return {
        snapshot: () => structuredClone(project),
        peek: () => project,
        execute: run,
        flush: async () => { await pending; },
        saving: () => writes > 0,
        saveProject: async () => { await pending; return new Blob([JSON.stringify(project)], { type: 'application/json' }); },
        openProject: async file => {
            if (file.size > 50_000_000) throw new Error('Project exceeds 50 MB.');
            const json = await file.text();
            await run({ op: 'open_project', json });
        },
        close: async () => { try { await pending; } finally { closed = true; store.close(); } },
    };
}
export { DELTA_PARTS };
