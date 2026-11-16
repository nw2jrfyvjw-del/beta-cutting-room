/** fix16a (C16-07, C16-16): edit one fabric group of an order: name, width, lay, GSM and price per metre or per kg.
 * The Costing sheet of the Excel report and the order cost use the price; a GSM or price left at 0 shows as "not set".
 * The order is saved as one record write; Rust checks the values and refuses a width or lay its markers cannot use.
 * The change, with old and new values, goes into the order's history and the audit log. */
import { jobDb, type FabricGroup, type Order } from './jobdb';

const LAYS: Array<[FabricGroup['layType'], string]> = [['open', 'Open'], ['folded', 'Folded'], ['tube', 'Tube']];

/** The order with one fabric group replaced, or the reason it cannot be (plain words). Exported for tests. */
export function withFabric(order: Order, groupId: string, next: { name: string; widthMm: number; layType: string; gsm: number; price: number; priceUnit: string }, markersOfGroup: number): Order | string {
  const old = order.fabricGroups.find(g => g.id === groupId);
  if (!old) return 'This fabric group is not on the order.';
  if (!next.name.trim()) return 'Enter the fabric name.';
  if (!(next.widthMm > 0)) return 'Enter the width of the fabric.';
  if (!(next.gsm >= 0) || next.gsm > 5000) return 'Enter the GSM (grams per square metre), or leave it empty if you do not know it.';
  if (!(next.price >= 0)) return 'Enter the price, or leave it empty if you do not know it.';
  if (next.priceUnit !== 'per_m' && next.priceUnit !== 'per_kg') return 'Choose price per metre or per kg.';
  if (next.priceUnit === 'per_kg' && next.price > 0 && !(next.gsm > 0)) return 'A price per kg needs the GSM: enter the GSM, or give the price per metre.';
  if (markersOfGroup > 0 && next.layType !== old.layType) return `${markersOfGroup} marker${markersOfGroup === 1 ? ' was' : 's were'} made for a ${old.layType} lay of this fabric. Keep the lay, or add the other lay as a new order.`;
  return { ...order, fabricGroups: order.fabricGroups.map(g => g.id === groupId ? { ...g, name: next.name.trim(), widthMm: next.widthMm, layType: next.layType, gsm: next.gsm, price: next.price, priceUnit: next.priceUnit as FabricGroup['priceUnit'] } : g) };
}

const num = (text: string): number => { const t = text.replace(',', '.').trim(); return t ? Number(t) : 0; };

export function editFabric(orderId: string, groupId: string, say: (text: string, error?: boolean) => void): void {
  const order = jobDb.order(orderId), group = order?.fabricGroups.find(g => g.id === groupId);
  if (!order || !group) return;
  let d = document.getElementById('fabric-edit-dialog') as HTMLDialogElement | null;
  if (!d) {
    document.body.insertAdjacentHTML('beforeend', `<dialog id="fabric-edit-dialog" aria-labelledby="fe-title"><form class="dialog-body" id="fe-form" novalidate>
      <h2 id="fe-title">Edit fabric</h2><p id="fe-text" class="hint"></p>
      <div class="fields"><label>Fabric name<input id="fe-name" autocomplete="off" required></label><label>Width (mm)<input id="fe-width" inputmode="decimal" autocomplete="off" required></label>
        <label>Lay<select id="fe-lay">${LAYS.map(([v, l]) => `<option value="${v}">${l}</option>`).join('')}</select></label></div>
      <div class="fields"><label>GSM (grams per square metre)<input id="fe-gsm" inputmode="decimal" autocomplete="off" placeholder="not set" aria-describedby="fe-gsm-help"></label>
        <label>Fabric price (₹)<input id="fe-price" inputmode="decimal" autocomplete="off" placeholder="not set"></label>
        <label>Price per<select id="fe-unit"><option value="per_m">metre</option><option value="per_kg">kg</option></select></label></div>
      <p id="fe-gsm-help" class="hint">Leave GSM or price empty when you do not know them: the Costing sheet then says "not set" instead of a wrong number. A price per kg needs the GSM.</p>
      <p class="error-text" id="fe-error" role="alert"></p>
      <div class="dialog-actions"><button type="button" data-close>Cancel</button><button type="submit" class="primary" id="fe-save">Save fabric</button></div></form></dialog>`);
    d = document.getElementById('fabric-edit-dialog') as HTMLDialogElement;
    d.querySelector('[data-close]')!.addEventListener('click', () => d!.close());
  }
  const $ = <T extends HTMLInputElement | HTMLSelectElement = HTMLInputElement>(id: string) => d!.querySelector<T>(`#${id}`)!;
  const markers = jobDb.markers().filter(m => m.orderId === order.id && m.fabricGroup === group.id).length;
  d.querySelector('#fe-text')!.textContent = `Order ${order.po} · ${group.name}${order.fabricGroups[0]?.id === group.id ? ' (main fabric)' : ''}.${markers ? ` ${markers} marker${markers === 1 ? ' uses' : 's use'} this fabric: its lay stays, and it cannot be made narrower than they are.` : ''}`;
  $('fe-name').value = group.name; $('fe-width').value = String(group.widthMm);
  $<HTMLSelectElement>('fe-lay').value = group.layType; $<HTMLSelectElement>('fe-lay').disabled = markers > 0;
  $('fe-gsm').value = group.gsm > 0 ? String(group.gsm) : ''; $('fe-price').value = group.price > 0 ? String(group.price) : '';
  $<HTMLSelectElement>('fe-unit').value = group.priceUnit;
  d.querySelector('#fe-error')!.textContent = '';
  d.querySelector<HTMLFormElement>('#fe-form')!.onsubmit = event => {
    event.preventDefault();
    const fresh = jobDb.order(orderId);
    if (!fresh) { d!.close(); return; }
    const next = withFabric(fresh, groupId, { name: $('fe-name').value, widthMm: num($('fe-width').value), layType: $<HTMLSelectElement>('fe-lay').value, gsm: num($('fe-gsm').value), price: num($('fe-price').value), priceUnit: $<HTMLSelectElement>('fe-unit').value }, markers);
    if (typeof next === 'string') { d!.querySelector('#fe-error')!.textContent = next; return; }
    void jobDb.saveOrder(next).then(() => { d!.close(); say(`${order.po}: fabric ${next.fabricGroups.find(g => g.id === groupId)?.name ?? ''} saved. The Costing sheet and the order cost use the new price.`); },
      error => { const text = error instanceof Error ? error.message : String(error); d!.querySelector('#fe-error')!.textContent = /width or lay differs/i.test(text) ? 'A marker of this order is wider than this width, or made for another lay. Keep the fabric at least as wide as its markers.' : text; });
  };
  d.showModal();
  $('fe-price').focus();
}
