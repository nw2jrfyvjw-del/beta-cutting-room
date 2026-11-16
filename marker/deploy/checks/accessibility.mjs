import {mkdirSync,writeFileSync,readFileSync} from 'node:fs';
import {launch,wait} from './cdp2.mjs';
import {serve} from './serve.mjs';
const [app,out,onlyWidth,onlyMode,onlyRoutes,port='0']=process.argv.slice(2);mkdirSync(out,{recursive:true});const server=await serve(app,+port,'/beta-cutting-room/app/');const serverPort=server.address().port;const rows=[];let failures=0;const shopSeed=JSON.parse(readFileSync(new URL('./fixtures/shop-complete.json',import.meta.url),'utf8'));writeFileSync(out+'/invalid-photo.png','not a photo');
const axeSource=readFileSync(process.env.AXE_CORE_PATH??new URL('../../../node_modules/axe-core/axe.min.js',import.meta.url),'utf8'),axeRows=[];
for(const width of (onlyWidth&&onlyWidth!=='all'?[+onlyWidth]:[360,1280])) for(const mode of (onlyMode?[onlyMode]:['factory','shop'])) {
 const b=await launch({profile:out+'/'+mode+'-'+width,realUser:false});
 if(mode==='shop')await b.send('Page.addScriptToEvaluateOnNewDocument',{source:`const seed=${JSON.stringify(shopSeed)};if(location.hash.endsWith('/photo/tape')){seed.photo.gate=null;for(const p of seed.photo.pieces)p.piece.provenance.checks=[];}localStorage.setItem('beta-shop-v1',JSON.stringify(seed));`});
 try{
 await b.size(width,900,width===360);await b.goto('http://127.0.0.1:'+serverPort+'/beta-cutting-room/app/#/'+(mode==='shop'?'shop':'home'),1000);
 await b.until("document.querySelector('#menu-toggle, .shop')",'screen',120000);
 if(mode==='factory'){await b.until("document.querySelector('[data-act=sample]')",'home',120000);await b.until("document.querySelector('#sb-source')?.title.startsWith('Job database in this browser, revision ')",'database ready',120000);if(!process.env.BETA_KEYBOARD_EMPTY){await b.click('#home-kpis [data-act=sample]');await b.until("/Sample factory/.test(document.querySelector('#sb-source')?.innerText||'')",'sample',120000);}}
 const routes=mode==='shop'?['shop','shop/calc/garment','shop/calc/sizes','shop/calc/width','shop/calc/layers','shop/calc/table','shop/calc/run','shop/result','shop/photo/start','shop/photo/reading','shop/photo/pieces','shop/photo/sizes','shop/photo/tape','shop/photo/width','shop/photo/layers','shop/photo/table','shop/photo/run','shop/guide','shop/sheet']:['home','library','order/order0','style','marker','batch','revisions','reports','stock','floor','quick','help','pattern','digitize','compare','cut-plan','rolls','bundles'];
 for(const route of (onlyRoutes?onlyRoutes.split(','):routes)){
 if(mode==='shop'){
   await b.eval('history.replaceState(null,\'\','+JSON.stringify('#/'+(route==='shop/photo/reading'?'shop/photo/start':route))+')');await b.send('Page.reload',{ignoreCache:false});await b.until("document.querySelector('#shop-main')?.children.length",'Shop mounted');
   if(route==='shop/photo/reading'){await b.until("document.querySelector('#photo-file')",'photo file');await b.setFiles('#photo-file',[out+'/invalid-photo.png']);await b.until("document.querySelector('#shop-main .error') && document.querySelector('#photo-pick')",'failed-photo controls',120000);}
   await b.until('location.hash==='+JSON.stringify('#/'+route),'actual Shop route '+route,120000);
   if(route==='shop/calc/sizes')await b.until("document.querySelector('.steppers input')",'size controls',120000);
   if(route.endsWith('/run'))await b.until("document.querySelector('#run-h')",'run controls',120000);
   if(route==='shop/photo/tape')await b.until("document.querySelector('#tape-value')",'tape controls',120000);
 }else{await b.eval('location.hash='+JSON.stringify('#/'+route));await wait(700);if(route==='batch')await b.until("document.querySelector('.bt')?.getAttribute('aria-busy')==='false'",'batch ready',120000);}

 if(mode==='factory')await b.until("(()=>{const index=Number(document.querySelector('#app')?.dataset.activeScreen),node=document.querySelector(index===0?'.workspace':'#screen-'+index),r=node?.getBoundingClientRect();return r&&r.width>0&&r.height>0&&!node.closest('[inert],[hidden]')&&node.textContent.trim().length>20;})()",'visible screen content for '+route,120000);
 await b.until("!document.querySelector('#boot')",'startup overlay dismissed',120000);
 if(width===360||width===1280){await b.eval(axeSource);const result=await b.eval("axe.run(document,{runOnly:{type:'tag',values:['wcag2a','wcag2aa','wcag21aa']}}).then(r=>({violations:r.violations,incomplete:r.incomplete}))");axeRows.push({width,mode,route,result});writeFileSync(out+'/axe.json',JSON.stringify(axeRows,null,2));}

 const ax=await b.send('Accessibility.getFullAXTree');
 const unnamed=ax.nodes.filter(n=>!n.ignored&&['button','link','textbox','searchbox','combobox','checkbox','radio','spinbutton','slider','switch'].includes(n.role?.value)&&!n.name?.value?.trim());
 const violations=axeRows.at(-1).result.violations;
 failures+=unnamed.length+violations.length;
 rows.push({width,mode,route,unnamed,violations});
 if(mode==='shop'){
  await b.click('#shop-menu-btn');await b.until("document.querySelector('#shop-menu')?.open",'Shop menu');
  const result=await b.eval("axe.run(document,{runOnly:{type:'tag',values:['wcag2a','wcag2aa','wcag21aa']}}).then(r=>({violations:r.violations}))");
  const ax=await b.send('Accessibility.getFullAXTree');const unnamed=ax.nodes.filter(n=>!n.ignored&&['button','link','textbox','combobox','checkbox','radio','spinbutton'].includes(n.role?.value)&&!n.name?.value?.trim());
  failures+=unnamed.length+result.violations.length;rows.push({width,mode,route:route+' menu',unnamed,violations:result.violations});await b.key('Escape');
 }

 }
 }catch(error){failures++;rows.push({width,mode,error:String(error.stack??error)});}finally{await b.close();}
}
await new Promise(r=>server.close(r));writeFileSync(out+'/results.json',JSON.stringify({failures,rows},null,2));console.log({failures,views:rows.length});process.exit(failures?1:0);
