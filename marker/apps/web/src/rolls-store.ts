import type { RollRegister } from '@beta/marker-wasm';
import { currentOrderId } from './library/context';
import { jobDb, readJobDb } from './library/jobdb';

/** One roll store (C11-13): the job database holds every roll. The Rolls screen reads its register with the Rust
 * `roll_register` query and writes with `receive_rolls`; nothing else keeps a copy of the rolls. */
export type Roll = RollRegister['rolls'][number];
export interface RollRow { id: string; status: string; fabric_group_id: string; colour: string }
export interface Receipt { added: string[]; updated: string[]; unchanged: string[]; conflicts: string[]; dry_run?: boolean }
/** Where new rolls go: one fabric group and colour of an order. */
export interface RollTarget { orderId: string; group: string; colour: string }

/** The current order's rolls that can still go to the cutting table (every order's when no order is chosen). */
export async function readRollRegister(): Promise<{ register: RollRegister; rows: RollRow[] }> {
  if (!jobDb.database() || !jobDb.source().ready) return { register: { rolls: [] }, rows: [] };
  const order = jobDb.order(currentOrderId() ?? '');
  const reply = await readJobDb({ op: 'roll_register', ...(order ? { order_id: order.id } : {}) }) as { register?: RollRegister; rows?: RollRow[] };
  return { register: { rolls: reply.register?.rolls ?? [] }, rows: reply.rows ?? [] };
}

/** The fabric group and colour chosen on the Rolls screen for new rolls, or the reason there is none. */
export function rollTarget(): RollTarget | string {
  const order = jobDb.order(currentOrderId() ?? '');
  if (!order) return 'Choose an order first: each roll belongs to an order’s fabric and colour.';
  const group = (document.querySelector<HTMLSelectElement>('#roll-group')?.value ?? order.fabricGroups[0]?.id) || '';
  const colour = (document.querySelector<HTMLSelectElement>('#roll-colour')?.value ?? order.colours[0]) || '';
  if (!group) return `Order ${order.po} has no fabric group. Add one on the order first.`;
  if (!colour) return `Order ${order.po} has no colour. Add quantities on the order first.`;
  return { orderId: order.id, group, colour };
}

/** An order that has this fabric group and colour: the current order first. */
function orderWith(group: string, colour: string): string | undefined {
  const fits = (id: string) => { const o = jobDb.order(id); return !!o && o.fabricGroups.some(f => f.id === group) && o.colours.includes(colour); };
  const current = currentOrderId();
  if (current && fits(current)) return current;
  return jobDb.orders().find(o => fits(o.id))?.id;
}

/** fix14a: the same roll again (identity, lots and measured figures; key order does not matter). */
const sameRoll = (a: unknown, b: unknown): boolean => { const keys = ['id', 'lot', 'dye_lot', 'shade_group', 'ticket_length_m', 'measured_length_m', 'usable_width_mm']; return JSON.stringify(a, keys) === JSON.stringify(b, keys); };
/** Receive rolls into the job database. A roll already there keeps its own fabric group and colour; a new roll goes
 * to `target`. Rust adds new rolls, updates available rolls that are not in a lay, and lists the rest as conflicts. */
export async function receiveRolls(rolls: Roll[], rows: RollRow[], target: RollTarget | string, dryRun = false): Promise<Receipt> {
  const known = new Map(rows.map(r => [r.id, r]));
  const batches = new Map<string, { orderId: string; group: string; colour: string; rolls: Roll[] }>();
  const out: Receipt = { added: [], updated: [], unchanged: [], conflicts: [], dry_run: dryRun };
  for (const roll of rolls) {
    const row = known.get(roll.id);
    const record = jobDb.record(roll.id);
    const own = row ?? (record?.kind === 'roll' ? { id: roll.id, status: record.status, fabric_group_id: record.data.fabric_group_id, colour: record.data.colour } : undefined);
    let to: RollTarget | undefined;
    // fix14a (C14-44): the same roll received again for another colour or fabric is not moved quietly: say so.
    if (own && typeof target !== 'string' && (own.colour !== target.colour || own.fabric_group_id !== target.group) && record?.kind === 'roll' && sameRoll(record.data.roll, roll)) {
      out.conflicts.push(`${roll.id} is already a ${own.colour} roll in the job database; it stays ${own.colour}.`); continue;
    }
    if (own) { const orderId = orderWith(own.fabric_group_id, own.colour); if (orderId) to = { orderId, group: own.fabric_group_id, colour: own.colour }; }
    else if (typeof target !== 'string') to = target;
    if (!to) { out.conflicts.push(`${roll.id}: ${typeof target === 'string' && !own ? target : 'no order has its fabric and colour.'}`); continue; }
    const key = `${to.orderId}\u0000${to.group}\u0000${to.colour}`;
    const batch = batches.get(key) ?? { ...to, rolls: [] };
    batch.rolls.push(roll); batches.set(key, batch);
  }
  for (const b of batches.values()) {
    const command = { op: 'receive_rolls' as const, order_id: b.orderId, fabric_group_id: b.group, colour: b.colour, register: { rolls: b.rolls }, dry_run: dryRun };
    // A preview changes nothing, so it does not refresh the view.
    const reply = (dryRun ? await readJobDb(command) : await jobDb.execute(command)) as Partial<Receipt> | undefined;
    out.added.push(...reply?.added ?? []); out.updated.push(...reply?.updated ?? []);
    out.unchanged.push(...reply?.unchanged ?? []); out.conflicts.push(...reply?.conflicts ?? []);
  }
  return out;
}

/** "3 added, 1 updated, 2 already there." plus the rolls Rust did not change. */
export function receiptText(r: Receipt, preview = false): string {
  const n = (k: string[]) => k.length;
  const parts = [n(r.added) && `${n(r.added)} ${preview ? 'to add' : 'added'}`, n(r.updated) && `${n(r.updated)} ${preview ? 'to update' : 'updated'}`, n(r.unchanged) && `${n(r.unchanged)} already there`].filter(Boolean);
  // fix14a (C14-44): the same file twice says "No new rolls", not "12 imported".
  const head = !n(r.added) && !n(r.updated) && n(r.unchanged)
    ? `No new rolls: ${n(r.unchanged) === 1 ? 'the roll is' : `all ${n(r.unchanged)} are`} already in the job database.`
    : parts.length ? `${parts.join(', ')}.` : 'No roll changed.';
  return r.conflicts.length ? `${head} Not changed: ${r.conflicts.join(' ')}` : head;
}

/** Hold an available roll back from cutting (status quarantined in the job database; Rust keeps its history). */
export async function holdRoll(id: string): Promise<void> {
  const record = jobDb.record(id);
  if (!record || record.kind !== 'roll') throw new Error(`Roll ${id} is not in the job database.`);
  if (record.status !== 'available') throw new Error(`Roll ${id} is ${record.status}${record.status === 'reserved' ? ' for a lay' : ''}; only an available roll can be held back.`);
  await jobDb.execute({ op: 'put', id, status: 'quarantined', entity: { kind: 'roll', data: record.data } });
}
