/** Home, the live ledger and lookup first; production tools keep their existing implementation. */
import { isDesktop } from './transport';
import { installHome } from './home';
import { installExplorer } from './shell/explorer';
import { installPalette } from './shell/palette';
import { addCommands, removeCommands, runCommand, MENUS } from './shell/commands';
import { installKeys } from './shell/keys';
import { SCREENS } from './screen-catalog';
import { connectJobDb, jobDb, sharedJobDb } from './library/jobdb';
import { setCurrentOrder } from './library/context';
import type { DocumentState } from './state';
import { localStore } from './browser-store';
import { icon } from './icons';
import { VERSION, logo, PRODUCT } from './brand';
import { bootDone } from './boot';
import { firstScreenShown, holdBackground } from './screens';
import { installFocusVisibility } from './focus-visibility';
import { welcomeHtml, feedbackBubbleIcon } from './feedback/welcome';
import { rememberWelcome, shouldShowWelcome } from './feedback/memory';
import './style.css';
import './launch.css';
import './shell/shell.css';
import './feedback/feedback.css';
import './startup.css';
const esc=(v:string)=>v.replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]!));
const app=document.querySelector<HTMLElement>('#app')!;
const homeAddress=()=>!location.hash||['#','#/','#/home','#content'].includes(location.hash);
if(isDesktop()||!homeAddress())void import('./factory-full').then(m=>m.startFactory());else startHome();
function startHome():void {
 const lifetime=new AbortController(),signal=lifetime.signal;
 type FullShell=ReturnType<typeof import('./shell')['installShell']>;
 let failedCss:string|undefined;
 let disposed=false,promoting:Promise<FullShell>|undefined,preview:DocumentState|undefined;
 const startupIds:string[]=[];
 app.className='app-shell shell9 startup-shell';app.dataset.activeScreen='9';
 app.innerHTML=`<a class="skip-link" href="#content">Skip to main content</a>
 <header class="topbar" id="app-header"><button type="button" class="menu-toggle icon-btn ghost" id="menu-toggle" aria-controls="sidebar" aria-expanded="false" aria-label="Show explorer and screens">${icon('menu')}</button>
 <button type="button" class="brand" data-start-screen="9" aria-label="${PRODUCT} home">${logo(22)}<span class="brand-text"><strong>BETA</strong><small>Cutting Room</small></span></button><nav id="menubar" class="menubar" aria-label="Main menu">${MENUS.map(m=>`<button type="button" class="mb-top" id="mb-${m.name}" data-start-menu="${m.name}" aria-haspopup="menu">${m.label}</button>`).join('')}</nav>
 <button type="button" class="global-search" id="global-search" aria-label="Search orders, styles, rolls and commands">${icon('search')}<span class="gs-text">Search orders, styles, rolls…</span><kbd>Ctrl+K</kbd></button><button type="button" class="icon-btn ghost" id="feedback-button" aria-label="Send feedback or report a problem">${feedbackBubbleIcon()}</button><span id="server-status" class="connection">Opening…</span></header>
 <aside class="sidebar explorer" id="sidebar" aria-label="Explorer"><div class="ex-head"><span class="ex-title">Job database</span><button type="button" class="icon-btn ghost" id="ex-new" aria-label="New order">${icon('plus')}</button><button type="button" class="icon-btn ghost rail-toggle" id="nav-rail-toggle" aria-label="Collapse explorer">${icon('chevrons-left')}</button></div><div class="ex-tree-box" id="explorer-tree"></div><div class="ex-screens"><button type="button" class="ex-section" id="ex-screens-toggle" aria-expanded="true" aria-controls="ex-screens">${icon('chevron-down')}Screens</button><div id="ex-screens"><nav class="screen-tabs" aria-label="Screens">${SCREENS.filter(s=>s.listed!==false).map(s=>`<button type="button" data-start-screen="${s.index}" data-screen="${s.index}"${s.index===9?' aria-current="page"':''}>${icon(s.icon)}<span class="nav-label">${esc(s.title)}</span></button>`).join('')}</nav></div></div></aside>
 <div class="app-main"><div class="screenbar"><div class="crumbs"><h1 id="screen-title">Home</h1></div></div><main id="content" tabindex="-1"></main></div>
 <footer id="statusbar" class="statusbar" aria-label="Status"><span class="sb-item" id="sb-save">Opening database…</span><span class="sb-item sb-source" id="sb-source">Job database · starting…</span><span class="sb-item" id="startup-progress" role="status" aria-live="polite"><progress aria-label="Opening database"></progress></span><span class="sb-item startup-version">v${VERSION}</span></footer><div class="toast-region" hidden><p id="message" role="status"></p></div>`;
 installFocusVisibility(app);
 const $=<T extends HTMLElement=HTMLElement>(s:string)=>app.querySelector<T>(s)!;
 const say=(text:string,error=false)=>{const p=$('#message');p.textContent=text;p.classList.toggle('error',error);p.parentElement!.hidden=!text;p.setAttribute('role',error?'alert':'status');};
 let commandPending=false;
 const command=(id:string)=>{if(commandPending)return;commandPending=true;for(const b of Array.from(app.querySelectorAll<HTMLButtonElement>('#ex-new,[data-act=sample],[data-act=new-order-home]')))b.disabled=true;void promote().then(()=>{runCommand(id);}).finally(()=>{commandPending=false;if(!disposed)for(const b of Array.from(app.querySelectorAll<HTMLButtonElement>('#ex-new,[data-act=sample],[data-act=new-order-home]')))b.disabled=false;}).catch(()=>{});};
 (window as Window & { __betaPrepareImport?: () => Promise<unknown> }).__betaPrepareImport = promote;
 const go=(index:number,page?:string)=>{if(index!==9)void promote().then(shell=>shell.go(index,page)).catch(()=>{});};
 const openOrder=(id:string)=>{setCurrentOrder(id);void promote().then(shell=>shell.openOrder(id)).catch(()=>{});};
 const home=installHome($('#content'),{go,openOrder,sample:()=>command('sample.open'),state:()=>preview,message:say});
 $('#screen-9').hidden=false;
 const tree=installExplorer($('#explorer-tree'),{openOrder,openStyle:id=>{void promote().then(s=>s.openStyle(id)).catch(()=>{});},openMarker:id=>{void promote().then(s=>s.openMarker(id)).catch(()=>{});},openLay:id=>{void promote().then(s=>s.openLay(id)).catch(()=>{});},openRolls:()=>go(6),openLibrary:tab=>{void promote().then(s=>s.openLibrary(tab)).catch(()=>{});},cutPlanFor:id=>{void promote().then(s=>s.cutPlanFor(id)).catch(()=>{});},sample:()=>command('sample.open'),newOrder:()=>command('order.new'),copy:(text,what)=>{void navigator.clipboard.writeText(text).then(()=>say(what+' copied.'));}});
 let searchQuery='',restoreSearch=false,searchTransferred=false;let searchSelection:[number,number]=[0,0];
 const palette=installPalette({prepareSearch:q=>{searchQuery=q;if(!q)return false;void promote().then(restorePalette).catch(()=>{});return true;},openOrder,openStyle:id=>{void promote().then(s=>s.openStyle(id)).catch(()=>{});},openMarker:id=>{void promote().then(s=>s.openMarker(id)).catch(()=>{});},openLay:id=>{void promote().then(s=>s.openLay(id)).catch(()=>{});},openRoll:id=>{void promote().then(s=>s.openRoll(id)).catch(()=>{});}});
 const openSearch=()=>palette.open();
 const entries=[{id:'startup.sample',label:'Open sample factory',icon:'demo',run:()=>command('sample.open')},{id:'startup.order',label:'New order…',icon:'plus',keys:'Alt+N',run:()=>command('order.new')},...SCREENS.filter(s=>s.listed!==false).map(s=>({id:'startup.screen.'+s.key,label:s.title,icon:s.icon,keys:({9:'G then H',13:'G then L',12:'G then S',0:'G then M',15:'G then Q',1:'G then P',6:'G then R',7:'G then B'} as Record<number,string>)[s.index],run:()=>go(s.index)}))];startupIds.push(...entries.map(e=>e.id));addCommands(entries);
 addCommands([{id:'startup.all',label:'All commands…',icon:'search',words:'export import print PDF Excel PLT DXF',run:()=>{const query=(document.getElementById('palette-input') as HTMLInputElement)?.value??'';void promote().then(s=>{document.getElementById('global-search')?.focus();s.search(query);}).catch(()=>{});}}]);startupIds.push('startup.all');
 (document.getElementById('palette-input') as HTMLInputElement).placeholder='Search records and screens, or choose All commands…';
 const phone=matchMedia('(max-width: 900px)'),sidebar=$('#sidebar'),main=$('.app-main');
 function drawer(open:boolean):void {app.classList.toggle('nav-open',open);$('#menu-toggle').setAttribute('aria-expanded',String(open));const closed=phone.matches&&!open;sidebar.inert=closed;sidebar.setAttribute('aria-hidden',String(closed));main.inert=phone.matches&&open;if(open)sidebar.querySelector<HTMLElement>('[role=treeitem][tabindex="0"],button')?.focus();else if(sidebar.contains(document.activeElement))$('#menu-toggle').focus();}
 drawer(false);phone.addEventListener('change',()=>drawer(false),{signal});
 app.addEventListener('click',event=>{
  const target=event.target as Element;
  if(target.closest('#menu-toggle')){drawer(!app.classList.contains('nav-open'));return;}
  if(target.closest('#global-search')){openSearch();return;}
  if(target.closest('#ex-screens-toggle')){const box=$('#ex-screens');box.hidden=!box.hidden;$('#ex-screens-toggle').setAttribute('aria-expanded',String(!box.hidden));return;}
  const menu=target.closest<HTMLElement>('[data-start-menu]');if(menu){void promote().then(()=>document.getElementById('mb-'+menu.dataset.startMenu)?.click()).catch(()=>{});return;}
  const screen=target.closest<HTMLElement>('[data-start-screen],[data-go]');if(screen){go(Number(screen.dataset.startScreen??screen.dataset.go),screen.dataset.page);return;}
  if(target.closest('#feedback-button')){void promote().then(()=>document.getElementById('feedback-button')?.click()).catch(()=>{});return;}
  if(target.closest('#ex-new')){command('order.new');return;}
  if(target.closest('#nav-rail-toggle')){void promote().then(()=>document.getElementById('nav-rail-toggle')?.click()).catch(()=>{});return;}
  const action=target.closest<HTMLElement>('[data-act]')?.dataset.act;
  if(action==='sample')command('sample.open');else if(action==='tour')command('help.tour');else if(action==='demo')go(0);else if(action==='open-project')command('project.open');
 },{signal});
 const shortcuts=[
  ['marker.open','Open DXF pieces or marker file…','Ctrl+O'],['project.save','Save project file (all work)','Ctrl+S'],
  ['print','Print this screen','Ctrl+P'],['edit.find','Find in this table','Ctrl+F'],
  ['help.keys','Keyboard shortcuts','?'],['menubar','Go to the menu bar','F10'],
  ['go.track','Cut tracking','G then T'],
 ].map(([id,label,keys])=>({id:'startup.key.'+id,label:label!,keys:keys!,run:()=>{void promote().then(()=>runCommand(id!)).catch(()=>{});}}));
 shortcuts.push({id:'startup.key.search',label:'Search records and commands',keys:'Ctrl+K or /',run:()=>{openSearch();}});
 shortcuts.push({id:'startup.key.explorer',label:'Explorer',keys:'Ctrl+B',run:()=>{$('#nav-rail-toggle').click();}});
 startupIds.push(...shortcuts.map(c=>c.id));addCommands(shortcuts);installKeys(signal);
 document.addEventListener('keydown',event=>{if(event.key==='Escape'&&app.classList.contains('nav-open')){event.preventDefault();drawer(false);}},{signal});
 const welcomeStore=(()=>{try{return localStorage;}catch{return null;}})();let welcome:HTMLDialogElement|undefined;
 if(shouldShowWelcome(welcomeStore,navigator.webdriver===true&&!/[?&]welcome\b/.test(location.search))){document.body.insertAdjacentHTML('beforeend',welcomeHtml());welcome=document.getElementById('fb-welcome') as HTMLDialogElement;welcome.addEventListener('close',()=>rememberWelcome(welcomeStore),{signal});welcome.addEventListener('click',event=>{const choice=(event.target as Element).closest<HTMLElement>('[data-fb-welcome]')?.dataset.fbWelcome;if(choice){welcome!.close();if(choice==='feedback')void promote().then(()=>document.getElementById('feedback-button')?.click()).catch(()=>{});}},{signal});requestAnimationFrame(()=>{if(!disposed){welcome!.showModal();welcome!.querySelector<HTMLElement>('[data-fb-welcome=start]')?.focus();}});}
 let offlineStarted=false,disposeOffline:(()=>void)|undefined;
 const render=()=>{
  if(disposed)return;
  const s=jobDb.source(),n=jobDb.orders().length,source=$('#sb-source');home.render();
  if(s.ready&&s.live){
   source.textContent=(s.sample?'Sample factory':sharedJobDb()?'Shared job database':'Job database')+' · '+n+' order'+(n===1?'':'s');
   source.title=sharedJobDb()?'Shared job database on this server, revision '+s.revision+'.':'Job database in this browser, revision '+s.revision+'. Save a project file from the File menu to keep a copy.';
   $('#sb-save').textContent='Autosave on';$('#server-status').textContent='Runs in this browser';$('#startup-progress').hidden=true;firstScreenShown();
   if(!offlineStarted){offlineStarted=true;const timer=setTimeout(()=>{void import('./offline-start').then(m=>{if(disposed)return;disposeOffline=m.prepareOffline(state=>{if(!disposed)$('#sb-save').textContent=state==='ready'?'Ready offline':state==='saving'?'Preparing offline copy…':'Autosave on';},0);}).catch(()=>{offlineStarted=false;});},8000);signal.addEventListener('abort',()=>clearTimeout(timer),{once:true});}
  }
 };
 const off=jobDb.onChange(render);
 window.addEventListener('online',()=>{void connectJobDb().then(render);},{signal});
 window.addEventListener('beta-jobdb-error',event=>{if(disposed)return;$('#sb-source').textContent='Job database not available';$('#sb-source').title=String((event as CustomEvent).detail);$('#sb-save').textContent='Nothing is saved';say('The job database could not start. Check the connection and reload.',true);},{signal});
 window.addEventListener('beta-db-progress',event=>{if(disposed)return;const d=(event as CustomEvent<{phase:string;loaded:number;total:number}>).detail,p=$<HTMLProgressElement>('#startup-progress progress');if(d.total){p.max=d.total;p.value=d.loaded;}else p.removeAttribute('value');p.setAttribute('aria-label',d.phase==='check'?'Checking database':'Opening database');},{signal});
 window.addEventListener('hashchange',()=>{if(!homeAddress())void promote().catch(()=>{});},{signal});
 void localStore().get<DocumentState>('marker-workspace').then(saved=>{if(saved?.job?.name&&saved?.job?.pieces&&saved.result&&!disposed){preview=saved;home.render();}}).catch(()=>{});
 void connectJobDb().then(render);render();requestAnimationFrame(()=>bootDone());
 function restorePalette(shell:FullShell):void {if(restoreSearch&&!searchTransferred){searchTransferred=true;shell.search(searchQuery);document.querySelector<HTMLInputElement>('#palette-input')?.setSelectionRange(...searchSelection);}}
 function cleanup():void {const input=document.querySelector<HTMLInputElement>('#palette-input');restoreSearch=!!document.querySelector('#palette[open]');if(input&&restoreSearch){searchQuery=input.value;searchSelection=[input.selectionStart??input.value.length,input.selectionEnd??input.value.length];}disposed=true;app.classList.remove('startup-shell');disposeOffline?.();lifetime.abort();off();home.dispose();tree.dispose();palette.dispose();welcome?.remove();removeCommands(startupIds);}
 async function loadFull():Promise<typeof import('./factory-full')>{
  // Vite remembers a preloaded CSS URL even when its first request fails. Reload it
  // explicitly before retrying the module, so reconnect never leaves unstyled tools.
  if(failedCss){const href=failedCss;await new Promise<void>((resolve,reject)=>{const link=document.createElement('link');link.rel='stylesheet';link.href=href;link.onload=()=>{failedCss=undefined;resolve();};link.onerror=()=>{link.remove();reject(new Error('Unable to preload CSS for '+href));};document.head.append(link);});}
  return import('./factory-full');
 }
 function promote():Promise<FullShell>{if(promoting)return promoting;const active=document.activeElement as HTMLElement|null,selector=active?.id?'#'+CSS.escape(active.id):active?.dataset.act?'[data-act="'+CSS.escape(active.dataset.act)+'"]':null;const release=holdBackground();say('Opening the selected tools…');app.setAttribute('aria-busy','true');promoting=loadFull().then(async m=>{cleanup();const shell=await m.startFactory(restorePalette);app.removeAttribute('aria-busy');const opener=selector?document.querySelector<HTMLElement>(selector):null;if(opener?.getClientRects().length&&!opener.closest('[inert],[hidden],dialog:not([open])'))opener.focus({preventScroll:true});return shell;}).catch(error=>{const css=/Unable to preload CSS for (.+)/.exec(String(error))?.[1];if(css){failedCss=css;document.querySelectorAll<HTMLLinkElement>('link[rel=stylesheet]').forEach(link=>{if(link.href===css)link.remove();});}promoting=undefined;app.removeAttribute('aria-busy');say('These tools could not load. Check the connection and try again.',true);throw error;}).finally(release);void promoting.catch(()=>{});return promoting;}
}
