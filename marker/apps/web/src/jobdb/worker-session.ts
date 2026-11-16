import type { Request, Response } from './contract';
import { localDay } from '../dates';
/** Cache only the exact validated project. A changed byte invalidates the read cache. */
export function workerSession(module:{jobdb_request:(json:string)=>string}) {
  let overview:{project:string;date:string;data:unknown}|undefined;
  return (request:Request):Response=>{
    const command=request.command;
    const date=localDay(request.now);
    if(command.op==='overview' && overview && (command.date??date)===overview.date && JSON.stringify(request.project)===overview.project)
      return {project:request.project,data:overview.data};
    overview=undefined;
    // Startup needs a checked project and then its overview. Rust can provide both in one call.
    const response=JSON.parse(module.jobdb_request(JSON.stringify(command.op==='validate'?{...request,command:{op:'overview',date}}:request))) as Response;
    if(command.op==='validate') {
      overview={project:JSON.stringify(response.project),date,data:response.data};
      return {...response,data:{valid:true}};
    }
    return response;
  };
}
