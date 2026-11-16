import type {BrowserBatch, BatchCommand, ProductionTools} from './production';
import type {MarkerNester, NestProgress} from './nest';
/** Live checked best marker. Transient: not saved as a finished/approved result. */
export type BatchProgressListener = (id:string, progress:NestProgress)=>void;
/** Sequential worker host. save must commit a complete snapshot before it resolves.
 * Recover persisted state with batchStep(state,{kind:'recover'}) before mounting.
 * One controller owns a batch; callers must prevent concurrent tabs from writing it.
 */
export function createProductionBatch(tools:ProductionTools, initial:BrowserBatch,
  createNester:()=>MarkerNester, save:(state:BrowserBatch)=>Promise<void>,
  onProgress?:BatchProgressListener) {
  let state=structuredClone(initial), active:MarkerNester|undefined, running=false;
  let serial:Promise<void>=Promise.resolve();
  const change=(command:BatchCommand):Promise<void>=>{
    const input=structuredClone(command);
    const task=serial.then(async()=>{const next=tools.batchStep(state,input);await save(structuredClone(next));state=next;});
    serial=task.catch(()=>{});return task;
  };
  return {
    get state(){return structuredClone(state);},
    change,
    async stop(){await change({kind:'pause'});active?.stop();},
    async run(){
      if(running)throw new Error('Batch is already running.');
      running=true;
      try {
        await change({kind:'resume'});
        while(!state.paused){
          // Finish pending removals before selecting the next queued item.
          await serial;
          if(state.paused)break;
          const item=state.items.find(i=>i.status==='queued');if(!item)break;
          await change({kind:'begin',id:item.id});
          try {if(!active || active.closed){active?.dispose();active=createNester();}await active.ready;const result=await active.nest(item.job,item.options,progress=>onProgress?.(item.id,structuredClone(progress)));await change({kind:'finish',id:item.id,result});}
          catch(error){await change({kind:'fail',id:item.id,error:String(error)});}
        }
      } finally {active?.dispose();active=undefined;running=false;}
    },
  };
}
