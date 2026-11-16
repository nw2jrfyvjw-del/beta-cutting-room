/** fix14a (C14-03, C14-04): corrections with a name and a reason.
 *
 * Cancel a lay, shorten a lay, cancel an order, withdraw a marker approval, accept a lay over the order: Rust does the
 * work and keeps the history (`cancel_lay`, `shorten_lay`, `cancel_order`, `withdraw_approval`, `over_order`). This
 * module only asks who decides and why, in one small in-app dialog, and remembers the name on this computer. */
import { jobDb } from './jobdb';

const NAME_KEY = 'beta-overcut-approver';
const savedName = (): string => { try { return localStorage.getItem(NAME_KEY) ?? ''; } catch { return ''; } };
const saveName = (name: string): void => { try { localStorage.setItem(NAME_KEY, name); } catch { /* Storage blocked. */ } };
const esc = (s: string) => s.replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

export interface Decision { by: string; reason: string; plies?: number }
export interface DecisionAsk {
  title: string;
  /** What will happen, in one or two plain sentences. */
  text: string;
  /** Label of the button that goes ahead ("Cancel lay"). */
  yes: string;
  /** Offered reasons; the user may type another. */
  reasons?: string[];
  /** Ask for a number of plies too (Shorten lay): [current, step]. */
  plies?: { now: number; step: number; suggest?: number; actual?: boolean };
  danger?: boolean;
}

/** Ask who decides and why. Resolves null when the user cancels. */
export function askDecision(q: DecisionAsk): Promise<Decision | null> {
  let dialog = document.getElementById('decision-dialog') as HTMLDialogElement | null;
  if (!dialog) {
    dialog = document.createElement('dialog');
    dialog.id = 'decision-dialog';
    dialog.setAttribute('aria-labelledby', 'decision-title');
    document.body.append(dialog);
  }
  const d = dialog;
  const list = q.reasons?.length ? `<datalist id="decision-reasons">${q.reasons.map(r => `<option value="${esc(r)}"></option>`).join('')}</datalist>` : '';
  d.innerHTML = `<form method="dialog" class="dialog-body" novalidate>
    <h2 id="decision-title">${esc(q.title)}</h2><p id="decision-text">${esc(q.text)}</p>
    ${q.plies ? `<label>${q.plies.actual ? 'Actual plies (saved lay' : 'Plies (now'} ${q.plies.now})<input id="decision-plies" type="text" inputmode="numeric" autocomplete="off" value="${q.plies.suggest ?? ''}" required></label>` : ''}
    <label>Reason<input id="decision-reason" maxlength="300" autocomplete="off" ${list ? 'list="decision-reasons"' : ''} required placeholder="For example: order reduced by the buyer"></label>${list}
    <label>Decided by<input id="decision-by" maxlength="80" autocomplete="name" value="${esc(savedName())}" required placeholder="Your name"></label>
    <p class="error-text" id="decision-error" role="alert"></p>
    <div class="dialog-actions"><button type="button" id="decision-no">Back</button><button type="submit" id="decision-yes" class="${q.danger === false ? 'primary' : 'danger'}">${esc(q.yes)}</button></div></form>`;
  return new Promise(resolve => {
    const field = (id: string) => d.querySelector<HTMLInputElement>(`#${id}`)!;
    const error = d.querySelector<HTMLElement>('#decision-error')!;
    let settled = false;
    const done = (value: Decision | null) => { if (settled) return; settled = true; if (d.open) d.close(); resolve(value); };
    d.querySelector<HTMLButtonElement>('#decision-no')!.onclick = () => done(null);
    d.oncancel = () => done(null);
    d.querySelector('form')!.addEventListener('submit', event => {
      event.preventDefault();
      const reason = field('decision-reason').value.trim(), by = field('decision-by').value.trim();
      let plies: number | undefined;
      if (q.plies) {
        plies = q.plies.actual ? Number(field('decision-plies').value.trim()) : Number(field('decision-plies').value.replace(/\D+/g, ''));
        if (!Number.isFinite(plies) || plies <= 0 || (!q.plies.actual && (plies >= q.plies.now || plies % q.plies.step))) { error.textContent = q.plies.actual ? 'Enter the actual ply count. The count must be in whole passes and within the released lay.' : `Type fewer plies than ${q.plies.now}${q.plies.step > 1 ? `, in steps of ${q.plies.step}` : ''}.`; field('decision-plies').focus(); return; }
      }
      if (reason.length < 3) { error.textContent = 'Write the reason (3 characters or more).'; field('decision-reason').focus(); return; }
      if (!by) { error.textContent = 'Write the name of the person who decides.'; field('decision-by').focus(); return; }
      saveName(by);
      done({ by, reason, ...(plies ? { plies } : {}) });
    });
    d.showModal();
    (q.plies ? field('decision-plies') : field('decision-reason')).focus();
  });
}

/** Run one correction in Rust and say what happened; errors are shown, never thrown. */
async function correct(command: Parameters<typeof jobDb.execute>[0], say: (text: string, bad?: boolean) => void, ok: (data: Record<string, unknown>) => string): Promise<boolean> {
  try { const data = await jobDb.execute(command) as Record<string, unknown>; say(ok(data ?? {})); return true; }
  catch (error) { say(`Not done: ${error instanceof Error ? error.message : String(error)}`, true); return false; }
}
const list = (v: unknown): string[] => Array.isArray(v) ? v.map(x => typeof x === 'string' ? x : String((x as { lay?: string }).lay ?? '')) : [];

export async function cancelLay(layId: string, status: string, say: (text: string, bad?: boolean) => void): Promise<boolean> {
  const text = status === 'spread'
    ? `${layId} is spread. Cancel it: the cloth it used stays counted as used, its garments leave the order, and the floor will not cut it.`
    : status === 'spreading'
      ? `${layId} is prepared on the floor. Cancel it: its rolls are free again and the floor lay sheet is removed. The lay keeps its number and history.`
      : `Cancel ${layId}: its garments leave the plan and its rolls are free again. The lay keeps its number and history.`;
  const d = await askDecision({ title: `Cancel lay ${layId}`, text, yes: 'Cancel lay', reasons: ['Order reduced by the buyer', 'Wrong quantity typed', 'Shade does not match', 'Planned twice'] });
  if (!d) return false;
  return correct({ op: 'cancel_lay', lay_id: layId, ...d }, say, data => {
    const back = list(data.rolls_to_return);
    return `${layId} cancelled.${back.length ? ` Return roll${back.length === 1 ? '' : 's'} ${back.join(', ')} to stock (Stock, Return an end).` : ''}`;
  });
}

export async function shortenLay(layId: string, plies: number, step: number, suggest: number | undefined, say: (text: string, bad?: boolean) => void): Promise<boolean> {
  const actual = ['cut', 'bundled'].includes(jobDb.record(layId)?.status ?? '');
  const title = actual ? 'Correct actual plies' : 'Shorten lay';
  const d = await askDecision({ title: `${title} ${layId}`, text: actual ? `Enter the actual plies cut in ${layId}. Recorded cloth use stays. Check and reprint corrected tickets before issue.` : `Spread fewer plies in ${layId}. Choose rolls again for the shorter lay.`, yes: title, danger: false,
    plies: { now: plies, step, actual, ...(suggest ? { suggest } : {}) }, reasons: actual ? ['Wrong actual count recorded', 'The first count was correct'] : ['Order reduced by the buyer', 'Wrong quantity typed'] });
  if (!d?.plies) return false;
  return correct({ op: 'shorten_lay', lay_id: layId, plies: d.plies, reason: d.reason, by: d.by }, say, () => `${layId}: ${d.plies} ${actual ? 'actual' : 'planned'} plies saved.`);
}

export async function cancelOrder(orderId: string, po: string, say: (text: string, bad?: boolean) => void): Promise<boolean> {
  const d = await askDecision({ title: `Cancel order ${po}`, text: `Cancel ${po}: every lay that is not cut is cancelled (prepared lays free their rolls; spread lays keep the cloth they used). Cut lays and their garments stay in the order's history. A cancelled order cannot be opened again.`,
    yes: 'Cancel order', reasons: ['Buyer cancelled the order', 'Order moved to another factory', 'Duplicate order'] });
  if (!d) return false;
  return correct({ op: 'cancel_order', order_id: orderId, ...d }, say, data => {
    const n = list(data.lays_cancelled).length, kept = list(data.lays_kept).length;
    return `${po} cancelled. ${n} lay${n === 1 ? '' : 's'} cancelled${kept ? `; ${kept} cut lay${kept === 1 ? '' : 's'} kept in its history` : ''}.`;
  });
}

export async function withdrawApproval(markerId: string, name: string, say: (text: string, bad?: boolean) => void): Promise<boolean> {
  const d = await askDecision({ title: `Withdraw approval of ${name}`, text: `${name} becomes a draft again. Lays that are not spread yet cannot use it until it is approved again; lays already spread or cut keep it.`,
    yes: 'Withdraw approval', reasons: ['Pattern error found', 'Wrong fabric width', 'Approved by mistake'] });
  if (!d) return false;
  return correct({ op: 'withdraw_approval', marker_id: markerId, ...d }, say, data => {
    const n = list(data.lays_blocked).length;
    return `Approval of ${name} withdrawn.${n ? ` ${n} lay${n === 1 ? '' : 's'} cannot start until it is approved again.` : ''}`;
  });
}

/** The floor refused a lay that cuts more than its order needs: ask whether a person accepts it. */
export async function acceptOverOrder(message: string): Promise<Decision | null> {
  return askDecision({ title: 'This lay cuts more than the order needs', text: message, yes: 'Cut it anyway', reasons: ['Buyer asked for spare pieces', 'Approved overcut on the way'] });
}
/** True when a floor refusal is the over-the-order guard (Rust `corrections::lay_excess`). */
export const isOverOrder = (message: string): boolean => /over the order\. Cancel or shorten this lay/.test(message);

/** Correct a cut recorded by mistake; Rust checks that no bundle was issued. */
export async function reverseCut(layId: string, plies: number, say: (text: string, bad?: boolean) => void): Promise<boolean> {
  const d = await askDecision({ title: `Correct cut lay ${layId}`, text: 'Return this lay to spread. Recorded cloth use and actual passes stay. Unissued tickets are withdrawn. For a wrong count, use Correct actual plies instead.', yes: 'Return to spread', reasons: ['Record cut pressed by mistake', 'The lay is not cut yet'] });
  if (!d) return false;
  return correct({ op: 'shorten_lay', reverse_cut: true, lay_id: layId, plies, ...d }, say, () => `${layId} is spread. Check actual passes before recording cut.`);
}
