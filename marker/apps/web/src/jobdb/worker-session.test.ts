import {describe,it,expect,vi} from 'vitest';
import {workerSession} from './worker-session';
import {emptyProject,type Request} from './contract';
describe('validated worker read cache',()=>{
 it('reuses startup overview only for the identical validated project and date',()=>{
   const call=vi.fn((json:string)=>{const r=JSON.parse(json);return JSON.stringify({project:r.project,data:{orders:{},totals:{ordered:0}}});});
   const run=workerSession({jobdb_request:call});
   const r:Request={project:emptyProject(),command:{op:'validate'},user:'local',now:Date.UTC(2026,9,30)};
   expect(run(r).data).toEqual({valid:true});
   expect(run({...r,command:{op:'overview',date:'2026-10-30'}}).data).toMatchObject({orders:{}});
   expect(call).toHaveBeenCalledTimes(1);
   run({...r,project:{...r.project,name:'changed at same revision'},command:{op:'overview',date:'2026-10-30'}});
   expect(call).toHaveBeenCalledTimes(2);
   run(r);run({...r,command:{op:'overview',date:'2026-10-31'}});
   expect(call).toHaveBeenCalledTimes(4);
 });
});
