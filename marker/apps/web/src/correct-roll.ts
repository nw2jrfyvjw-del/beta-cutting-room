/** fix15a (C15-08): and its measured length and usable width (the cut and the free cloth are counted from them).
 * fix14b (C14-63): a roll already in a lay on the cutting table keeps its lot, dye lot and shade: they record what was
 * cut, so an ordinary edit is refused by Rust. When they were typed wrongly, this dialog corrects them with a reason
 * (Rust command `correct_roll`; admins only on a shared server). The old and new values go into the audit log. */
import { jobDb } from './library/jobdb';

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

export function correctRoll(roll: { id: string; lot: string; dyeLot: string; shade: string; lengthM?: number; widthMm?: number }, say: (text: string, error?: boolean) => void): void {
  let d = document.getElementById('correct-roll-dialog') as HTMLDialogElement | null;
  if (!d) {
    document.body.insertAdjacentHTML('beforeend', `<dialog id="correct-roll-dialog" aria-labelledby="cr-title"><form class="dialog-body" id="cr-form" novalidate>
      <h2 id="cr-title">Correct roll</h2><p id="cr-text"></p>
      <div class="fields"><label>Lot<input id="cr-lot" autocomplete="off"></label><label>Dye lot<input id="cr-dye" autocomplete="off"></label><label>Shade<input id="cr-shade" autocomplete="off"></label></div>
      <div class="fields"><label>Measured length (m)<input id="cr-length" inputmode="decimal" autocomplete="off"></label><label>Usable width (mm)<input id="cr-width" inputmode="decimal" autocomplete="off"></label></div>
      <label>Why (kept in the audit log)<input id="cr-reason" autocomplete="off" required placeholder="Typed from the wrong ticket"></label>
      <p class="error-text" id="cr-error" role="alert"></p>
      <div class="dialog-actions"><button type="button" data-close>Cancel</button><button type="submit" class="primary" id="cr-save">Correct</button></div></form></dialog>`);
    d = document.getElementById('correct-roll-dialog') as HTMLDialogElement;
    d.querySelector('[data-close]')!.addEventListener('click', () => d!.close());
  }
  const $ = (id: string) => d!.querySelector<HTMLInputElement>(`#${id}`)!;
  d.querySelector('#cr-text')!.innerHTML = `Roll <strong>${esc(roll.id)}</strong>. Use this when the lot, dye lot, shade, measured length or width was entered wrongly. If the roll is already in a lay on the cutting table, these values are locked for normal edits; this correction is recorded with your name, the old and new values and the reason.`;
  $('cr-lot').value = roll.lot; $('cr-dye').value = roll.dyeLot; $('cr-shade').value = roll.shade; $('cr-reason').value = '';
  $('cr-length').value = roll.lengthM != null ? String(roll.lengthM) : ''; $('cr-width').value = roll.widthMm != null ? String(roll.widthMm) : '';
  d.querySelector('#cr-error')!.textContent = '';
  const form = d.querySelector<HTMLFormElement>('#cr-form')!;
  form.onsubmit = event => {
    event.preventDefault();
    const reason = $('cr-reason').value.trim();
    if (!reason) { d!.querySelector('#cr-error')!.textContent = 'Say why the roll is corrected.'; $('cr-reason').focus(); return; }
    const changed = (now: string, was: string) => (now.trim() && now.trim() !== was ? now.trim() : undefined);
    // fix15a (C15-08): a number only when it differs from the saved one; Rust checks the range.
    const number = (text: string, was: number | undefined) => { const v = Number(text.replace(',', '.').trim()); return text.trim() && Number.isFinite(v) && v !== was ? v : undefined; };
    const command = { op: 'correct_roll' as const, roll_id: roll.id, lot: changed($('cr-lot').value, roll.lot), dye_lot: changed($('cr-dye').value, roll.dyeLot), shade_group: changed($('cr-shade').value, roll.shade),
      measured_length_m: number($('cr-length').value, roll.lengthM), usable_width_mm: number($('cr-width').value, roll.widthMm), reason };
    if (!command.lot && !command.dye_lot && !command.shade_group && command.measured_length_m === undefined && command.usable_width_mm === undefined) { d!.querySelector('#cr-error')!.textContent = 'Nothing was changed.'; return; }
    void jobDb.execute(command).then(() => { d!.close(); say(`Roll ${roll.id} corrected. The old and new values are in the audit log.`); },
      error => { d!.querySelector('#cr-error')!.textContent = error instanceof Error ? error.message : String(error); });
  };
  d.showModal();
  $('cr-lot').focus();
}
