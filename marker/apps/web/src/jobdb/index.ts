import { engineUrl } from '@beta/marker-wasm/assets';
import { holdBackground } from '../screens';
export * from './contract';
export { createDatabase, indexedStore, memoryStore } from './storage';
export { applyDelta } from './delta';
import type { Engine, Project, SessionEngine } from './contract';
function engineError(error: unknown): Error {
    return error instanceof Error ? error : new Error(String(error));
}
/** Inject the generated module after its default WASM initializer has resolved. */
export function wasmEngine(module: {jobdb_request: (json: string) => string}): Engine {
    return async request => {
        try { return JSON.parse(module.jobdb_request(JSON.stringify(request))); }
        catch (error) { throw engineError(error); }
    };
}
export function wasmOpen(module: {jobdb_open: (bytes: Uint8Array) => string}): (bytes: Uint8Array) => Promise<Project> {
    return async bytes => {
        try { return JSON.parse(module.jobdb_open(bytes)); }
        catch (error) { throw engineError(error); }
    };
}
/** fix15a (C15-04, C15-05): the job database open in a WASM module on this thread (tests, tools). */
export function wasmSession(module: Pick<JobDbWasm, 'jobdb_session_load' | 'jobdb_session_request' | 'jobdb_session_apply'>): SessionEngine {
    const call = (f: () => string) => { try { return JSON.parse(f()); } catch (error) { throw engineError(error); } };
    return {
        load: async (project, user, now) => ({ delta: call(() => module.jobdb_session_load(JSON.stringify({ project, user, now }))).delta ?? null }),
        request: async (command, user, now) => { const r = call(() => module.jobdb_session_request(JSON.stringify({ command, user, now }))); return { data: r.data, delta: r.delta ?? null }; },
        apply: async delta => { call(() => module.jobdb_session_apply(JSON.stringify(delta))); },
    };
}
/** Stateless endpoint uses the exact Rust request. Shared endpoints enforce revisions. */
export function httpEngine(base = '', token?: string): Engine {
    return async request => {
        const res = await fetch(`${base.replace(/\/+$/, '')}/api/jobdb/request`, {
            method: 'POST',
            headers: {'Content-Type': 'application/json', ...(token ? {Authorization: `Bearer ${token}`} : {})},
            body: JSON.stringify(request),
        });
        if (!res.ok) {
            let message = await res.text();
            try {
                const body = JSON.parse(message) as {error?: unknown} | null;
                if (typeof body?.error === 'string') message = body.error;
            } catch { /* A proxy may return plain text. */ }
            throw new Error(message || `Server request failed (${res.status}).`);
        }
        return res.json();
    };
}
export interface JobDbWasm {
    default: (input?: unknown) => Promise<unknown>;
    jobdb_request: (json: string) => string;
    jobdb_needs_tools: (json: string) => boolean;
    jobdb_deferred_operations: () => string;
    jobdb_open: (bytes: Uint8Array) => string;
    /** fix14b (C14-16): 0.8 roll widths kept ten times too large, and the file corrected. */
    jobdb_legacy_widths: (json: string) => string;
    jobdb_preview: (bytes: Uint8Array, format: string, mapping: string) => string;
    jobdb_template: (format: string) => Uint8Array;
    jobdb_import: (project: string, kind: string, bytes: Uint8Array, context: string) => string;
    /** fix15a (C15-04, C15-05): the job database open in this worker; a command sends only the command. */
    jobdb_session_load: (json: string) => string;
    jobdb_session_request: (json: string) => string;
    jobdb_session_apply: (json: string) => string;
    jobdb_session_project: () => string;
}
/** Loads local same-origin files emitted by the normal Vite WASM asset plugin. */
export async function loadJobDbWasm(base = new URL('wasm/', document.baseURI).href): Promise<JobDbWasm> { const url = engineUrl('beta_marker_jobdb.js', base); if (url.origin !== location.origin)
    throw new Error('Job database WASM must load from this app.'); const module = await import(/* @vite-ignore */ url.href) as JobDbWasm; await module.default(); return module; }

/** Run ledger parsing, validation and totals off the display thread.
 * `engine` sends a whole project with each request (stateless); `session` keeps the project open in the worker and
 * sends only commands and deltas (fix15a, C15-04/C15-05). */
export function workerEngine(base=new URL('wasm/',document.baseURI).href): {engine:Engine;open:(bytes:Uint8Array)=>Promise<Project>;session:SessionEngine} {
    const worker=new Worker(new URL('./worker.ts',import.meta.url),{type:'module'});
    let sequence=0;
    const pending=new Map<number,{resolve:(value:any)=>void;reject:(error:Error)=>void}>();
    let releaseDownload:(()=>void)|undefined;
    worker.onmessage=event=>{if(event.data.progress){releaseDownload??=holdBackground();window.dispatchEvent(new CustomEvent('beta-db-progress',{detail:event.data.progress}));return;}const {id,result,error}=event.data;const reply=pending.get(id);pending.delete(id);releaseDownload?.();releaseDownload=undefined;if(error)reply?.reject(new Error(error));else reply?.resolve(result);};
    worker.onerror=event=>{for(const reply of pending.values())reply.reject(new Error(event.message));pending.clear();};
    const send=(data:unknown):Promise<any>=>new Promise((resolve,reject)=>{const id=++sequence;pending.set(id,{resolve,reject});worker.postMessage({id,base,...data as object});});
    const session:SessionEngine={
        load:async(project,user,now)=>{const r=await send({session:'load',project,user,now});return {delta:r.delta??null};},
        request:async(command,user,now)=>{const r=await send({session:'request',command,user,now});return {data:r.data,delta:r.delta??null};},
        apply:async delta=>{await send({session:'apply',delta});},
    };
    return {engine:async request=>{const result=await send({request});return result.same_project?{project:request.project,data:result.data}:result;},open:bytes=>send({bytes}),session};
}
