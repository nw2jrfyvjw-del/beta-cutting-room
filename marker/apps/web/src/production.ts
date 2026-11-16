import type { CutPlan, Job, KnownMarker, MarkerResult } from '@beta/marker-wasm';
import { jobDb, readJobDb } from './library/jobdb';
import { currentOrderId } from './library/context';
import { markerLink } from './library/markers';
import { find } from './screens';
import { label } from './floor-i18n';

/** One cut plan covers one colour (Rust rule). On an order with several colours and "All colours" chosen, say so before
 * any computing and point to "Plan all colours" (Stock screen), which plans every colour in one action. */
export function colourChoiceProblem(): string {
  const order = jobDb.order(currentOrderId() ?? '');
  if (!order || order.colours.length < 2 || find<HTMLSelectElement>('#plan-order-colour')?.value) return '';
  return `${order.po}: ${order.colours.length} colours. ${label('plan_one_colour')}`;
}
/** fix14a (C14-28, C14-41): the marker in the editor must belong to the open order, or to another order of the same
 * style with the same fabric group (a repeat order; Rust saves an approved copy). Anything else (another garment, a
 * DXF, the demo) is refused before any computing, so a polo order never shows or prints a T-shirt plan. '' = fine. */
export function planSourceProblem(job: Job): string {
  const order = jobDb.order(currentOrderId() ?? '');
  if (!order) return '';
  const style = jobDb.style(order.styleId), what = `${order.po}${style ? ` (${style.name})` : ''}`;
  const link = markerLink(job), marker = jobDb.markers().find(m => m.id === link?.id);
  if (!marker) return `The marker editor holds ${job.name ? `"${job.name}"` : 'a marker'}, which is not a marker of ${what}. Choose this order's approved marker above (Approved marker, Use this marker), or save and approve a marker of ${order.po} first (Marker menu, Save to job database).`;
  if (marker.orderId === order.id) return '';
  const other = jobDb.order(marker.orderId), otherStyle = other ? jobDb.style(other.styleId) : undefined;
  if (other && other.styleId === order.styleId && order.fabricGroups.some(f => f.id === marker.fabricGroup)) return '';
  return `The marker editor holds ${marker.name} of ${other?.po ?? 'another order'}${otherStyle ? ` (${otherStyle.name})` : ''}, not a marker of ${what}. Choose this order's approved marker above, or open a marker of ${order.po}.`;
}
/** The open order's approved markers for the planner (Rust `plan_markers`, C11-65). Rust always offers them as
 * candidates and never returns a plan that needs more fabric than they need alone. Empty when no order is open. */
export async function approvedPlanMarkers(job: Job): Promise<KnownMarker[]> {
  const order = jobDb.order(currentOrderId() ?? '');
  if (!order || !jobDb.source().live) return [];
  const link = markerLink(job), marker = jobDb.markers().find(m => m.id === link?.id);
  const group = marker && order.fabricGroups.some(f => f.id === marker.fabricGroup) ? marker.fabricGroup : order.fabricGroups[0]?.id;
  if (!group) return [];
  try {
    const reply = await readJobDb({ op: 'plan_markers', order_id: order.id, fabric_group_id: group }) as { markers?: { name: string; ratio: Record<string, number>; result: MarkerResult }[] };
    return (reply.markers ?? []).map(m => ({ ratio: m.ratio, result: m.result, approved: true, name: m.name }));
  } catch { return []; }
}
/** Save before presenting a production plan as ready. Rust approves each checked layout. */
export async function saveProductionPlan(plan:CutPlan,job:Job,keepReason?:string):Promise<string> {
  const order=jobDb.order(currentOrderId()??'');
  if(!order)return '';
  if(!jobDb.source().live)throw new Error('The job database is not ready. Reload before making a production plan.');
  const colourStop=colourChoiceProblem();if(colourStop)throw new Error(colourStop);
  const colour=find<HTMLSelectElement>('#plan-order-colour')?.value || (order.colours.length===1?order.colours[0]:'');
  const link=markerLink(job), marker=jobDb.markers().find(m=>m.id===link?.id);
  if(!marker || planSourceProblem(job))throw new Error(planSourceProblem(job)||'Choose an approved marker for this order first.');
  lastLays=[];
  const saved=await jobDb.execute({op:'save_production_plan',id:`plan-${crypto.randomUUID()}`,order_id:order.id,fabric_group_id:marker.fabricGroup,colour:colour??'',job,plan,...(keepReason?{keep_reason:keepReason}:{})}) as {lays?:string[];draft_markers?:{name:string;version:number}[]}|null;
  lastLays=saved?.lays??[];
  // fix16c (C16-08): Rust's shade check runs on the saved lays at once: a lay no single shade group can fill is said
  // here, before anyone takes it to the floor.
  const shade=jobDb.alerts().filter(a=>a.orderId===order.id&&lastLays.some(l=>a.text.includes(`lay ${l} `))&&/one shade group/.test(a.text)).map(a=>a.text.replace(/^[^:]*: /,''));
  return savedPlanText(order.po,saved,!!keepReason)+(shade.length?` Before spreading: ${shade.join(' ')}`:'');
}
/** fix16a (C16-14): the factory lay numbers (L-012) of the plan saved last, for the plan table and its printout. */
let lastLays:string[]=[];
export const lastSavedLays=():string[]=>lastLays;
/** "Saved to order PO-2401: lays L-012 to L-014. 2 new markers are drafts ..." (fix12, C12-02 and C12-06). */
export function savedPlanText(po:string,saved:{lays?:string[];draft_markers?:{name:string;version:number}[]}|null,withReason=false):string {
  const lays=saved?.lays??[], drafts=saved?.draft_markers??[];
  const layText=!lays.length?'':lays.length===1?` Lay ${lays[0]}.`:lays.length===2?` Lays ${lays[0]} and ${lays[1]}.`:` Lays ${lays[0]} to ${lays[lays.length-1]}.`;
  const draftText=!drafts.length?'':drafts.length===1?` The new marker ${drafts[0]!.name} is a draft: approve it (order screen, Markers) before the lay is spread.`:` ${drafts.length} new markers are drafts: approve each one (order screen, Markers) before its lay is spread.`;
  return `Saved to order ${po}${withReason?' with your reason':''}.${layText}${draftText}`;
}
/** Rust `plan_markers` for the open order: approved markers and the limits to start from (C11-06). */
export async function planLimits(fabricGroup?:string):Promise<{maxGarments:number|null;maxPlies:number|null}|null> {
  const order=jobDb.order(currentOrderId()??'');
  if(!order||!jobDb.source().live)return null;
  const group=fabricGroup??order.fabricGroups[0]?.id; if(!group)return null;
  try{const reply=await readJobDb({op:'plan_markers',order_id:order.id,fabric_group_id:group}) as {max_garments_per_marker?:number|null;max_plies?:number|null};
    return {maxGarments:reply.max_garments_per_marker??null,maxPlies:reply.max_plies??null};}catch{return null;}
}
