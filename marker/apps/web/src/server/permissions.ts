/** Controls a signed-in role may not use, on a shared server (C14-01). The server refuses such a change anyway (Rust
 * `server::authorize`); this greys the control out first and says why, so nobody types a change that is then
 * thrown away.
 *
 * A locked control stays focusable (screen readers read the reason): buttons get aria-disabled, text and number
 * fields become read-only, selects are disabled. Activating a locked control shows the reason instead.
 * The rule keys are the server's permission keys: a command (`floor`) or a record kind (`put:order`). */
import { command, onCommands } from '../shell/commands';
import type { Permission } from './session';

export interface Rule { selector: string; need: string }

/** Screen controls that change the job database. Selectors are checked against the source in permissions.test.ts. */
export const RULES: Rule[] = [
  // Orders
  { selector: '[data-qty-colour]', need: 'set_order_quantity' },
  { selector: '#order-status', need: 'put:order' },
  { selector: '[data-lib-new], #od-save, [data-act="new-order-home"], #sa-lib-new, #sa-home-new-order', need: 'put:order' },
  { selector: '#floor-import-commit', need: 'import_orders' },
  { selector: '[data-order-cancel]', need: 'cancel_order' },
  // Markers
  { selector: '[data-order-approve-drafts], #ms-save, #save-jobdb', need: 'put:marker' },
  // Cut plans and lays
  { selector: '[data-order-plan], #sa-order-plan, #sa-plan-make, #make-plan', need: 'save_production_plan' },
  { selector: '[data-order-colours], #skp-save', need: 'plan_colours' },
  // fix14a (C14-03, C14-04): lays over the order are cancelled or shortened from the order screen.
  { selector: '[data-lay-cancel]', need: 'cancel_lay' },
  { selector: '[data-lay-shorten]', need: 'shorten_lay' },
  // Cutting floor
  { selector: '#floor-prepare-form button[type="submit"], #floor-prepare, #floor-transition-form button, #floor-damage-form button, #floor-damage-lost, [data-damage-void], [data-damage-next], #floor-schedule, #floor-scan-form button, #floor-issue, [data-lay-act], #make-bundles, #sa-bundle-make', need: 'floor' },
  { selector: '#floor-restore', need: 'migrate_floor' },
  // Rolls
  { selector: '#roll-form button[type="submit"], #roll-file, #sa-roll-add, #sa-roll-import', need: 'receive_rolls' },
  { selector: '#defect-form button[type="submit"], #skr-add-flaw', need: 'roll_add_defect' },
  { selector: '#decision-form button[type="submit"]', need: 'roll_defect_decision' },
  // Stock
  { selector: '#sk-issue, #ski-save', need: 'stock_issue' },
  { selector: '#sk-return, #skr-save', need: 'stock_return' },
  { selector: '#skv-save', need: 'stock_verify' },
  { selector: '#sk-allocate, #ska-save', need: 'stock_allocate' },
  { selector: '#sko-approve, [data-oc-withdraw]', need: 'approve_overcut' },
  // Pattern revisions and history
  { selector: '#rv-approve-btn', need: 'approve_pattern_revision' },
  { selector: '#rv-note-btn', need: 'add_sample_note' },
  { selector: '#hi-import', need: 'migration_commit' },
  // The whole job database
  { selector: '[data-act="sample"], #sa-home-sample', need: 'open_sample' },
];

/** Menu, palette and keyboard commands that change the job database. */
export const COMMAND_RULES: Record<string, string> = {
  'order.new': 'put:order',
  'sample.open': 'open_sample',
  'project.open': 'open_project',
  'jobdb.open': 'open_project',
  'floor.restore': 'migrate_floor',
  'import.orders': 'import_orders',
  'import.rolls': 'receive_rolls',
  'import.history': 'migration_commit',
  'marker.save-job': 'put:marker',
  'marker.approve-job': 'put:marker',
};

export interface Locks { refresh(): void; stop(): void }
type Perms = () => Record<string, Permission>;

const LOCK = 'permLock';
/** The reason a control is locked, or ''. */
export function lockedReason(el: Element | null): string {
  return (el?.closest('[data-perm-lock]') as HTMLElement | null)?.dataset[LOCK] ?? '';
}

function lock(el: HTMLElement, reason: string): void {
  if (el.dataset[LOCK] === reason) return;
  if (el.dataset[LOCK] === undefined) {
    el.dataset.permWas = JSON.stringify({ title: el.getAttribute('title'), ro: (el as HTMLInputElement).readOnly ?? false, dis: (el as HTMLSelectElement).disabled ?? false });
  }
  el.dataset[LOCK] = reason;
  el.setAttribute('title', reason);
  el.setAttribute('aria-disabled', 'true');
  el.classList.add('perm-locked');
  if (el instanceof HTMLInputElement && !['button', 'submit', 'file', 'checkbox', 'radio'].includes(el.type)) { el.readOnly = true; el.setAttribute('aria-readonly', 'true'); }
  else if (el instanceof HTMLSelectElement || (el instanceof HTMLInputElement && ['file', 'checkbox', 'radio'].includes(el.type))) el.disabled = true;
}
function unlock(el: HTMLElement): void {
  if (el.dataset[LOCK] === undefined) return;
  let was: { title: string | null; ro: boolean; dis: boolean } = { title: null, ro: false, dis: false };
  try { was = JSON.parse(el.dataset.permWas ?? '{}'); } catch { /* defaults */ }
  delete el.dataset[LOCK]; delete el.dataset.permWas;
  if (was.title == null) el.removeAttribute('title'); else el.setAttribute('title', was.title);
  el.removeAttribute('aria-disabled'); el.removeAttribute('aria-readonly');
  el.classList.remove('perm-locked');
  if (el instanceof HTMLInputElement) el.readOnly = was.ro;
  if (el instanceof HTMLSelectElement || el instanceof HTMLInputElement) el.disabled = was.dis;
}

/** Keep every matching control locked or unlocked as the role and connection say, also for controls drawn later. */
export function applyRules(root: Document, perms: Perms, explain: (reason: string) => void): Locks {
  let frame = 0;
  const reasonFor = (need: string): string => { const p = perms()[need]; return p && !p.allowed ? p.reason || 'Your role cannot do this.' : ''; };
  function apply(): void {
    frame = 0;
    const want = new Map<HTMLElement, string>();
    for (const rule of RULES) {
      const reason = reasonFor(rule.need);
      if (!reason) continue;
      root.querySelectorAll<HTMLElement>(rule.selector).forEach(el => { if (!want.has(el)) want.set(el, reason); });
    }
    root.querySelectorAll<HTMLElement>('[data-perm-lock]').forEach(el => { if (!want.has(el)) unlock(el); });
    for (const [el, reason] of want) lock(el, reason);
  }
  const schedule = () => { if (!frame) frame = requestAnimationFrame(apply); };
  const observer = new MutationObserver(schedule);
  observer.observe(root.body, { childList: true, subtree: true });
  // Activating a locked control explains instead of acting.
  const block = (event: Event) => {
    const target = event.target as Element | null;
    const submitter = (event as SubmitEvent).submitter ?? null;
    const reason = lockedReason(submitter) || (event.type === 'submit' ? '' : lockedReason(target));
    if (!reason) return;
    if (event.type === 'keydown') { const k = (event as KeyboardEvent).key; if (k !== 'Enter' && k !== ' ') return; if (target instanceof HTMLInputElement && target.readOnly && k === ' ') return; }
    event.preventDefault(); event.stopImmediatePropagation();
    explain(reason);
  };
  for (const type of ['click', 'submit', 'keydown']) root.addEventListener(type, block, true);
  // Commands: greyed out in menus and refused from the palette and keys.
  const wrapped = new WeakSet<object>();
  const wrapCommands = () => {
    for (const [id, need] of Object.entries(COMMAND_RULES)) {
      const c = command(id);
      if (!c || wrapped.has(c)) continue;
      wrapped.add(c);
      const own = c.disabled;
      c.disabled = () => !!reasonFor(need) || (own?.() ?? false);
    }
  };
  wrapCommands();
  onCommands(wrapCommands);
  apply();
  return { refresh: () => { wrapCommands(); apply(); }, stop: () => { observer.disconnect(); for (const type of ['click', 'submit', 'keydown']) root.removeEventListener(type, block, true); } };
}
