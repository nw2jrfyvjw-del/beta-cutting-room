import { engineUrl, engineByteSize } from '@beta/marker-wasm/assets';
import { workerSession } from './worker-session';
/// <reference lib="webworker" />
import type { JobDbWasm } from './index';
const context=self as unknown as DedicatedWorkerGlobalScope;
let module:JobDbWasm|undefined;
let run:ReturnType<typeof workerSession>|undefined;
function sessionCall(m:JobDbWasm,d:{session:string;project?:unknown;command?:unknown;delta?:unknown;user?:string;now?:number}):unknown{
  switch(d.session){
    case 'load':return JSON.parse(m.jobdb_session_load(JSON.stringify({project:d.project,user:d.user,now:d.now})));
    case 'request':return JSON.parse(m.jobdb_session_request(JSON.stringify({command:d.command,user:d.user,now:d.now})));
    case 'apply':return JSON.parse(m.jobdb_session_apply(JSON.stringify(d.delta)));
    case 'project':return JSON.parse(m.jobdb_session_project());
    default:throw new Error(`Unknown session call ${d.session}`);
  }
}
let complete = false;
let deferred = new Set<string>();
let loadedSession = false;
let lastUser = 'browser', lastNow = 0;
let chain = Promise.resolve();
async function engine(base: string, full: boolean): Promise<JobDbWasm> {
  if (module && (!full || complete)) return module;
  const previous = module;
  const project = previous && loadedSession ? previous.jobdb_session_project() : undefined;
  const name = full ? 'beta_marker_jobdb' : 'beta_marker_jobdb_startup';
  const script = engineUrl(name + '.js', base);
  const binary = engineUrl(name + '_bg.wasm', base);
  if(script.origin!==context.location.origin||binary.origin!==context.location.origin)throw new Error('Database tools must load from this app.');
  context.postMessage({progress:{phase:'download',loaded:0,total:0}});
  const [next, response] = await Promise.all([import(/* @vite-ignore */ script.href) as Promise<JobDbWasm>,fetch(binary)]);
  if (!response.ok) throw new Error('The database could not download. Check the connection and reload.');
  // Fetch streams decoded bytes; Content-Length describes the compressed representation.
  const total = engineByteSize(name + '_bg.wasm');
  const parts: Uint8Array[] = [];let loaded = 0;
  if (response.body) {
    const reader = response.body.getReader();
    for (;;) {const {done,value}=await reader.read();if(done)break;parts.push(value);loaded+=value.length;context.postMessage({progress:{phase:'download',loaded,total}});}
  } else {const bytes=new Uint8Array(await response.arrayBuffer());parts.push(bytes);loaded=bytes.length;}
  const bytes=new Uint8Array(loaded);let at=0;for(const part of parts){bytes.set(part,at);at+=part.length;}
  context.postMessage({progress:{phase:'check',loaded,total}});
  await next.default({module_or_path:bytes});
  if(project){const restored=JSON.parse(next.jobdb_session_load(JSON.stringify({project:JSON.parse(project),user:lastUser,now:lastNow})));if(restored.delta)throw new Error('The database needs to reload before these tools can open.');}
  module=next;complete=full;deferred=new Set(JSON.parse(next.jobdb_deferred_operations()));
  return next;
}
async function handle(event: MessageEvent): Promise<void> {
  const {id,base,request,bytes,session}=event.data;
  try {
    let m=await engine(base,!session);
    if(session==='request'&&!complete&&deferred.has(event.data.command?.op))m=await engine(base,true);
    if(session){
      if(typeof event.data.user==='string')lastUser=event.data.user;
      if(typeof event.data.now==='number')lastNow=event.data.now;
      const result=sessionCall(m,event.data);
      if(session==='load')loadedSession=true;
      context.postMessage({id,result});return;
    }
    const result=bytes?JSON.parse(m.jobdb_open(bytes)):(run??=workerSession(m))(request);
    context.postMessage({id,result:request && result.project===request.project?{same_project:true,data:result.data}:result});
  }catch(error){context.postMessage({id,error:String(error)});}
}
// Import, initialization and promotion are barriers for every request, including reads.
context.onmessage=event=>{chain=chain.then(()=>handle(event));};
