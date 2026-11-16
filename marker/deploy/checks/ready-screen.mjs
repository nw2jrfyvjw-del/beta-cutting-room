/** Both the single-run and matrix checks use this same visible, functional endpoint. */
export async function readyScreen(b,mode,timeout=180000){
 if(mode==='factory'){
  await b.until("document.querySelector('#fb-welcome[open]') || document.querySelector('#sb-source')?.textContent.includes('0 orders')",'welcome or database',timeout);
  if(await b.eval("!!document.querySelector('#fb-welcome[open]')"))await b.click('[data-fb-welcome=start]');
  await b.until("document.querySelector('#sb-source')?.textContent.includes('0 orders') && document.querySelector('#sb-source')?.title.startsWith('Job database in this browser, revision ')",'persistent database ready (not the unsaved fallback)',timeout);
  await b.until("(()=>{const e=document.querySelector('#home-kpis [data-act=sample]'),r=e?.getBoundingClientRect();return r&&r.width>0&&r.height>0&&r.top>=0&&r.bottom<=innerHeight;})()",'visible interactive Home',timeout);
  await b.key('k',{modifiers:2});await b.until("document.querySelector('#palette')?.open && document.activeElement?.tagName==='INPUT'",'working search',timeout);await b.key('Escape');
 }else{
  await b.until("!document.getElementById('boot') && document.querySelector('#shop-calc, [data-garment], .garment-grid, .garments')",'painted Shop',timeout);
  if(await b.eval("!!document.querySelector('#shop-calc')"))await b.click('#shop-calc');
  await b.until("document.querySelector('[data-garment], .garment-grid, .garments')",'working garment chooser',timeout);
 }
}
