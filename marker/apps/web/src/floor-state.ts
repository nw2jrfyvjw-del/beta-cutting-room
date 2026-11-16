import { engineUrl } from '@beta/marker-wasm/assets';
import type { FloorCore, FloorFile, FloorState, FloorResponse } from './floor-types';
export const FLOOR_STORAGE = 'beta-floor-v1';
export const emptyFloor = ():FloorState => ({version:1,orders:[],register:{rolls:[]},lays:[],issues:[]});
/** Domain rules are in Rust. This controller only owns snapshot and persistence order. */
export const STALE_WINDOW = 'Another window changed the floor records after this one opened them. Reload this window (F5) before you record more, so nothing is overwritten.';
export class FloorStore {
  private current:FloorState = emptyFloor();
  /** What this window last wrote (QA9-02): a change made in another window or tab is never overwritten silently. */
  private saved:string|null|undefined;
  constructor(private core:FloorCore,private persist:(serialized:string)=>void,private stored?:()=>string|null) {this.saved=stored?.();}
  get():FloorState {return structuredClone(this.current);}
  restore(value:unknown):void {
    const checked=this.core.request('validate',value as FloorState).state;
    const text=JSON.stringify(checked);this.persist(text);this.saved=text;this.current=structuredClone(checked);
  }
  apply<T=unknown>(op:string,data?:unknown):FloorResponse<T> {
    if(this.stored&&this.saved!==undefined&&this.stored()!==this.saved)throw new Error(STALE_WINDOW);
    const reply=this.core.request<T>(op,this.current,data);
    // A quota/storage failure cannot appear as a saved issue or physical transition.
    const text=JSON.stringify(reply.state);this.persist(text);this.saved=text;this.current=structuredClone(reply.state);return reply;
  }
  read<T=unknown>(op:string,data?:unknown):FloorResponse<T> {return this.core.request<T>(op,this.current,data);}
  /** C14-35: an exported file, bytes as they are. */
  exportFile(data:unknown):FloorFile {return exportVia(this.core,this.current,data);}
}
/** The fast export when the engine has it; otherwise the JSON request (older engine builds). */
export function exportVia(core:FloorCore,state:FloorState,data:unknown):FloorFile {
  if(core.exportFile)return core.exportFile(state,data);
  const r=core.request<{text_needed?:string[]}>('export',state,data);
  if(!r.download)throw new Error('Export returned no file.');
  return {name:r.download.name,mime:r.download.mime,needed:r.data?.text_needed??[],bytes:new Uint8Array(r.download.bytes)};
}
/** Keep scanner Enter inside its form; scanners type the same payload as a keyboard. */
export function scannerPayload(input:string):string { return input.trim(); }
/** File choice is bounded before copying bytes into WASM. Rust checks it again. */
export function importFormat(name:string,size:number):'csv'|'xlsx' {
  if(size>5_000_000)throw new Error('Import exceeds 5 MB. Split the file into smaller templates.');
  const ext=name.split('.').at(-1)?.toLowerCase();
  if(ext!=='csv'&&ext!=='xlsx')throw new Error('Choose a UTF-8 CSV or XLSX template.');return ext;
}
export async function loadFloorCore():Promise<FloorCore> {
  const url=engineUrl('wasm/beta_marker_floor.js',document.baseURI).href;
  type RawFile={readonly name:string;readonly mime:string;readonly needed:string;readonly bytes:Uint8Array;free():void};
  const raw=await import(/* @vite-ignore */url) as {default(input:{module_or_path:URL}):Promise<unknown>;floor_request(input:string):string;floor_export?(input:string):RawFile;floor_preview(bytes:Uint8Array,format:string,kind:string,mapping:string):string};
  await raw.default({module_or_path:engineUrl('./beta_marker_floor_bg.wasm',url)});
  const exportFile=raw.floor_export?(state:FloorState,data:unknown)=>{const f=raw.floor_export!(JSON.stringify({op:'export',state,data}));try{return {name:f.name,mime:f.mime,needed:JSON.parse(f.needed||'[]') as string[],bytes:f.bytes};}finally{f.free();}}:undefined;
  return {request:<T>(op:string,state:FloorState,data?:unknown)=>JSON.parse(raw.floor_request(JSON.stringify({op,state,data}))) as FloorResponse<T>,exportFile,preview:(bytes,format,kind,mapping)=>JSON.parse(raw.floor_preview(bytes,format,kind,JSON.stringify(mapping))) as ReturnType<FloorCore['preview']>};
}

/** The job database owns new floor writes and journals the full transaction. */
export class JobFloorStore {
  constructor(private core:FloorCore, private db:import('./library/jobdb').JobDb) {}
  get():FloorState { return this.db.floorSnapshot() ?? emptyFloor(); }
  async restore(value:unknown):Promise<void> {
    const checked=this.core.request('validate',value as FloorState).state;
    await this.db.execute({op:'migrate_floor',state:checked});
  }
  async apply<T=unknown>(op:string,data?:unknown):Promise<FloorResponse<T>> {
    if(!this.db.source().live)throw new Error('The job database is not ready. Reload before recording production.');
    return await this.db.execute({op:'floor',floor_op:op,data:data??null}) as FloorResponse<T>;
  }
  read<T=unknown>(op:string,data?:unknown):FloorResponse<T> {return this.core.request<T>(op,this.get(),data);}
  exportFile(data:unknown):FloorFile {return exportVia(this.core,this.get(),data);}
}
