import en from './locales/en.json';
import { findAll } from './screens';
/** Factory screen labels, in English, by key (`locales/en.json`). */
export type LabelKey = keyof typeof en;
export function label(key:LabelKey):string {return en[key];}
/** Fill the elements that carry a label key: `data-floor-label` (text), `data-floor-title` (tooltip) and the
 * sidebar names of the screens. */
export function applyLabels():void {
  findAll<HTMLElement>('[data-floor-label]').forEach(e=>{const key=e.dataset.floorLabel as LabelKey;if(key in en)e.textContent=label(key);});
  findAll<HTMLElement>('[data-floor-title]').forEach(e=>{const key=e.dataset.floorTitle as LabelKey;if(key in en)e.title=label(key);});
  const tabs:Record<string,LabelKey>={'0':'editor','1':'cut_plan','2':'compare','3':'help','5':'digitize','6':'rolls','7':'bundles','8':'cutting_floor','9':'home','10':'reports','11':'quick','12':'make_style','13':'library','14':'order_screen','15':'batch_markers','16':'stock_screen','18':'revisions_screen'};
  // Sidebar buttons keep their icon: only the label span changes.
  findAll<HTMLButtonElement>('[data-screen]').forEach(e=>{const key=tabs[e.dataset.screen??''];if(key)(e.querySelector('.nav-label')??e).textContent=label(key);});
}
