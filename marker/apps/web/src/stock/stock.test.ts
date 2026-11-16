/** stock10: two browser tabs on one IndexedDB project, with the real Rust job database (WASM).
 * Skipped when the generated module is missing (build it with apps/web/scripts/build-jobdb-wasm.mjs). */
import { describe, expect, it } from 'vitest';
import 'fake-indexeddb/auto';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createDatabase, indexedStore } from '../jobdb/storage';
import { wasmEngine } from '../jobdb/index';
import type { Command, Project } from '../jobdb/contract';
import type { PlanColoursResult, ReturnResult, StockList } from './contract';

const pkg = fileURLToPath(new URL('../../../../packages/marker-wasm/pkg/', import.meta.url));
const built = existsSync(`${pkg}beta_marker_jobdb.js`) && existsSync(`${pkg}beta_marker_jobdb_bg.wasm`);
async function rust() {
  const module = await import(/* @vite-ignore */ pathToFileURL(`${pkg}beta_marker_jobdb.js`).href) as { default: (o: unknown) => Promise<unknown>; jobdb_request: (json: string) => string };
  await module.default({ module_or_path: readFileSync(`${pkg}beta_marker_jobdb_bg.wasm`) });
  return wasmEngine(module);
}
const sampleHasStock = (p: Project) => !!p.stock?.remnants;

describe.skipIf(!built)('stock in two tabs (real Rust job database)', () => {
  // fix16c: real Rust (WASM) work; the 5 s default failed while other builds ran on the computer (as C16-22).
  it('issues and returns one roll once, refuses the stale tab, and replays safely', async () => {
    const engine = await rust();
    const name = `stock-${crypto.randomUUID()}`;
    const a = await createDatabase(engine, await indexedStore(name), { debounceMs: 60000 });
    await a.execute({ op: 'open_sample' });
    if (!sampleHasStock(a.snapshot())) return; // An older module without stock10.
    const b = await createDatabase(engine, await indexedStore(name), { debounceMs: 60000 });
    const issue: Command = { op: 'stock_issue', id: 'A-issue', roll_id: 'RF-26-009', lay_ids: ['L-003'] };
    await a.execute(issue);
    await expect(b.execute({ ...issue, id: 'B-issue' })).rejects.toThrow('another tab');
    const reopened = await createDatabase(engine, await indexedStore(name), { debounceMs: 60000 });
    await expect(reopened.execute({ ...issue, id: 'B-issue' })).rejects.toThrow('already on the cutting table');
    const back: Command = { op: 'stock_return', id: 'A-return', roll_id: 'RF-26-009', length_m: 100, shade_verified: true, inspected: true };
    const result = await reopened.execute(back) as ReturnResult;
    expect(result.remnant_id).toBe('RF-26-009-R1');
    const revision = reopened.snapshot().revision;
    // A retry after a lost reply: the saved result, no new revision.
    expect((await reopened.execute(back) as ReturnResult).replay).toBe(true);
    expect(reopened.snapshot().revision).toBe(revision);
    await expect(reopened.execute({ ...back, id: 'B-return' })).rejects.toThrow('already returned');
    const list = await reopened.execute({ op: 'stock_list' }) as StockList;
    expect(list.rows.filter(r => r.parent === 'RF-26-009')).toHaveLength(1);
    await a.close(); await b.close(); await reopened.close();
  }, 60000);

  it('plans three colours once; a repeated plan adds nothing', async () => {
    const engine = await rust();
    const db = await createDatabase(engine, await indexedStore(`plan-${crypto.randomUUID()}`), { debounceMs: 60000 });
    await db.execute({ op: 'open_sample' });
    if (!sampleHasStock(db.snapshot())) return;
    const order0 = db.snapshot().records.order0;
    if (order0?.kind !== 'order') throw new Error('sample order missing');
    const quantities = ['Navy', 'Red', 'Grey'].flatMap((colour, c) => ['S', 'M', 'L', 'XL', 'XXL'].map(size => ({ colour, size, quantity: [12, 6, 4][c]! })));
    await db.execute({ op: 'put', id: 'order9', status: 'confirmed', entity: { kind: 'order', data: { ...order0.data, po_number: 'PO-9', quantities } } });
    const plan: Command = { op: 'plan_colours', id: 'MC-1', order_id: 'order9', fabric_group_id: 'jersey', marker_ids: ['marker0'], max_plies: 60 };
    const first = await db.execute(plan) as PlanColoursResult;
    expect(first.saved).toBe(true);
    expect(first.colours.map(c => [c.colour, c.planned_now, c.lays[0]?.rolls[0]?.roll_id])).toEqual([['Navy', 60, 'RF-26-004-R1'], ['Red', 30, 'RF-26-009'], ['Grey', 20, 'RF-26-014']]);
    const revision = db.snapshot().revision;
    expect((await db.execute(plan) as PlanColoursResult).replay).toBe(true);
    const second = await db.execute({ ...plan, id: 'MC-2' }) as PlanColoursResult;
    expect(second.saved).toBe(false);
    expect(second.totals.planned_now).toBe(0);
    expect(db.snapshot().revision).toBe(revision);
    await db.close();
  }, 60000);
});
