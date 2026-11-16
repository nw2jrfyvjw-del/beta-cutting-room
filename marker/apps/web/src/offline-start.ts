import { watchForUpdate } from './offline-update';
import { afterForegroundIdle } from './screens';
export type OfflineState = 'ready' | 'saving' | 'later' | 'no';
const listeners=new Set<(state:OfflineState)=>void>();
let state:OfflineState='later',scheduled=false,installing:Promise<void>|undefined;
const set=(next:OfflineState)=>{state=next;for(const fn of listeners)fn(state);};
/** One complete offline copy for either mode, started after the interactive screen gets the link. */
export function prepareOffline(onChange:(state:OfflineState)=>void,delayMs=8000):()=>void {
 listeners.add(onChange);onChange(state);
 if(!import.meta.env.PROD||!isSecureContext||!('serviceWorker'in navigator)){set('no');return()=>listeners.delete(onChange);}
 if(navigator.serviceWorker.controller)set('ready');
 watchForUpdate();
 const start=()=>{
  if(installing)return;
  afterForegroundIdle(()=>{
   if(installing)return;
   if(!navigator.serviceWorker.controller)set('saving');
   installing=navigator.serviceWorker.register('./sw.js',{scope:'./'}).then(()=>navigator.serviceWorker.ready).then(()=>set('ready')).catch(()=>{installing=undefined;set(navigator.serviceWorker.controller?'ready':'later');});
  });
 };
 if(!scheduled){scheduled=true;setTimeout(start,delayMs);window.addEventListener('online',start);}
 return()=>listeners.delete(onChange);
}
