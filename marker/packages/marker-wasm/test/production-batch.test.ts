import {describe,it,expect,vi} from 'vitest';
import {createProductionBatch} from '../src/production-batch';
import type {BrowserBatch,ProductionTools} from '../src/production';
import type {MarkerNester,NestProgress} from '../src/nest';
import type {Job,MarkerResult} from '../src/types';
const tools={batchStep:(s:BrowserBatch,c:{kind:string;id?:string;result?:MarkerResult})=>{
  const n=structuredClone(s);if(c.kind==='resume')n.paused=false;if(c.kind==='pause')n.paused=true;
  if(c.kind==='remove'){const i=n.items.find(i=>i.id===c.id);if(!i||i.status!=='queued')throw new Error('Only queued items can be removed.');n.items=n.items.filter(i=>i.id!==c.id);}
  const i=n.items.find(i=>i.id===c.id);if(i){if(c.kind==='begin')i.status='running';if(c.kind==='finish'){i.status='completed';i.result=c.result!;}if(c.kind==='fail')i.status='failed';}return n;
}} as unknown as ProductionTools;
const initial=():BrowserBatch=>({paused:false,items:['a','b'].map(id=>({id,job:{name:id} as Job,options:{},status:'queued',result:null,error:null}))});
describe('production batch worker host',()=>{
  it('saves each start before running and reuses the worker until batch ends',async()=>{
    const events:string[]=[];
    const create=():MarkerNester=>({ready:Promise.resolve(),closed:false,nest:async(j)=>{events.push('nest '+j.name);return {} as MarkerResult;},stop(){},dispose(){events.push('dispose');}});
    const batch=createProductionBatch(tools,initial(),create,async s=>{events.push(s.items.map(i=>i.status).join(','));});
    await batch.run();
    expect(batch.state.items.every(i=>i.status==='completed')).toBe(true);
    expect(events.indexOf('running,queued')).toBeLessThan(events.indexOf('nest a'));
    expect(events.indexOf('dispose')).toBeGreaterThan(events.indexOf('nest b'));
    expect(events.filter(e=>e==='dispose')).toHaveLength(1);
  });
  it('does not launch work when persistence fails',async()=>{
    const create=vi.fn();const batch=createProductionBatch(tools,initial(),create,async()=>{throw new Error('storage full');});
    await expect(batch.run()).rejects.toThrow('storage full');expect(create).not.toHaveBeenCalled();
  });
  it('stops the active search and resumes only queued entries',async()=>{
    let begin!:()=>void, finish!:(value:MarkerResult)=>void;
    const started=new Promise<void>(resolve=>{begin=resolve;});
    const create=():MarkerNester=>({ready:Promise.resolve(),closed:false,
      nest:async job=>job.name==='a'?await new Promise<MarkerResult>(resolve=>{finish=resolve;begin();}):{} as MarkerResult,
      stop(){finish({} as MarkerResult);},dispose(){}});
    const batch=createProductionBatch(tools,initial(),create,async()=>{});
    const running=batch.run();await started;await batch.stop();await running;
    expect(batch.state.paused).toBe(true);expect(batch.state.items[1]!.status).toBe('queued');
    await batch.run();expect(batch.state.items.every(i=>i.status==='completed')).toBe(true);
  });

  it('takes a command snapshot before waiting for storage',async()=>{
    const batch=createProductionBatch(tools,initial(),vi.fn(),async()=>{});
    const command:{kind:'pause'|'resume'}={kind:'pause'};
    const saved=batch.change(command);command.kind='resume';await saved;
    expect(batch.state.paused).toBe(true);
  });

  it('streams the running item best without persisting or exposing mutable progress',async()=>{
    const saves=vi.fn(async()=>{}), observed=vi.fn((_id:string,p:NestProgress)=>{p.result.length=999;});
    const progress={result:{length:120,efficiency:0.8}} as NestProgress;
    const batch=createProductionBatch(tools,initial(),()=>({ready:Promise.resolve(),closed:false,
      nest:async(_job,_options,notify)=>{notify?.(progress);expect(progress.result.length).toBe(120);return progress.result;},
      stop(){},dispose(){}}),saves,observed);
    await batch.run();
    expect(observed.mock.calls.map(c=>c[0])).toEqual(['a','b']);
    expect(saves).toHaveBeenCalledTimes(5);
    expect(batch.state.items[0]!.result?.length).toBe(120);
  });
  it('removes queued work while another item is running',async()=>{
    let begin!:()=>void,finish!:(r:MarkerResult)=>void;
    const started=new Promise<void>(r=>{begin=r;});const nest=vi.fn(async()=>new Promise<MarkerResult>(r=>{finish=r;begin();}));
    const batch=createProductionBatch(tools,initial(),()=>({ready:Promise.resolve(),closed:false,nest,stop(){},dispose(){}}),async()=>{});
    const running=batch.run();await started;
    await expect(batch.change({kind:'remove',id:'a'})).rejects.toThrow('Only queued');
    await batch.change({kind:'remove',id:'b'});finish({} as MarkerResult);await running;
    expect(nest).toHaveBeenCalledTimes(1);expect(batch.state.items.map(i=>i.id)).toEqual(['a']);
  });
  it('settles pending removals before choosing the next order',async()=>{
    const nest=vi.fn(async(_job:Job)=>({} as MarkerResult));
    const batch=createProductionBatch(tools,initial(),()=>({ready:Promise.resolve(),closed:false,nest,stop(){},dispose(){}}),async()=>{});
    const removed=batch.change({kind:'remove',id:'a'});const running=batch.run();
    await removed;await running;
    expect(nest).toHaveBeenCalledTimes(1);expect(nest.mock.calls[0]?.[0].name).toBe('b');
  });
  it('keeps a queued item if saving its removal fails',async()=>{
    const batch=createProductionBatch(tools,initial(),vi.fn(),async()=>{throw new Error('storage full');});
    await expect(batch.change({kind:'remove',id:'b'})).rejects.toThrow('storage full');
    expect(batch.state.items).toHaveLength(2);
  });
});
