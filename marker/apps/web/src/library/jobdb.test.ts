import { describe, expect, it, vi } from 'vitest';
import { createJobView, progressTotal, viewOf } from './jobdb';
import type { JobRecord, Project } from '../jobdb/contract';

const meta = (id: string, status: string) => ({ id, status, created_at: 0, updated_at: Date.UTC(2026, 9, 30), user: 'local', history: [] });
const project = (records: JobRecord[]): Project => ({ schema_version: 1, revision: 3, name: 'Sunrise Knits (sample)', records: Object.fromEntries(records.map(r => [r.id, r])) });

describe('job database view', () => {
  const p = project([
    { ...meta('tee', 'approved'), kind: 'style', data: { name: 'T-shirt', style_file: null, piece_ids: ['front', 'back', 'sleeve'], size_chart: { sizes: ['S', 'M', 'L'] } } },
    { ...meta('order0', 'in_production'), kind: 'order', data: { po_number: 'SAMPLE-1', buyer_ref: null, delivery_date: '2026-11-15', style_id: 'tee',
      quantities: [{ colour: 'Navy', size: 'M', quantity: 120 }, { colour: 'Navy', size: 'S', quantity: 100 }, { colour: 'Red', size: 'XL', quantity: 60 }],
      fabric_groups: [{ id: 'main', name: 'jersey', width_mm: 1800, gsm: 180, lay_type: 'open', price: 220, price_unit: 'per_kg' }] } },
    { ...meta('mo0', 'draft'), kind: 'marker_order', data: { order_id: 'order0', fabric_group_id: 'main', size_ratio: { S: 1, M: 2 }, width_mm: 1750, lay_type: 'open', rules: null, quality_preset: 'production' } },
    { ...meta('mk0', 'approved'), kind: 'marker', data: { name: 'jersey-SM-175', marker_order_id: 'mo0', result: null, length_m: 2.345, efficiency: 0.81, version: 2 } },
    { ...meta('plan0', 'approved'), kind: 'cut_plan', data: { order_id: 'order0', name: 'Plan', legacy_v2: null } },
    { ...meta('lay1', 'spreading'), kind: 'lay', data: { cut_plan_id: 'plan0', marker_id: 'mk0', plies: 60, colour: 'Navy', assigned_rolls: [{ roll_id: 'roll0', length_m: 150 }] } },
    { ...meta('roll0', 'inspected'), kind: 'roll', data: { fabric_group_id: 'main', colour: 'Navy', roll: { id: 'roll0', lot: 'L1', dye_lot: 'D1', shade_group: 'A', ticket_length_m: 90, measured_length_m: 89.5, usable_width_mm: 1780, shrinkage: { length_pct: 0, width_pct: 0 }, defects: [] } } },
  ]);
  const v = viewOf(p);
  it('refreshes fifty orders through one Rust overview plus fixed metadata queries', async () => {
    vi.stubGlobal('window', new EventTarget());
    try {
      const orders = Array.from({ length: 50 }, (_, i) => ({ ...structuredClone(p.records.order0!), id: `order${i}` }));
      const fifty = project([p.records.tee!, ...orders]);
      const totals = { ordered: 280, planned: 0, spread: 0, cut: 0, issued: 0 };
      const execute = vi.fn(async (command: { op: string }) => {
        if (command.op === 'statuses') return [];
        if (command.op === 'alerts') return [];
        if (command.op === 'totals') return { ...totals, ordered: 14000 };
        if (command.op !== 'overview') throw new Error('Unexpected project roundtrip');
        return { orders: Object.fromEntries(orders.map(o => [o.id, { rows: [], totals }])), totals: { ...totals, ordered: 14000 } };
      });
      const view = createJobView();
      await view.attach({ snapshot: () => fifty, execute, flush: async () => {}, saveProject: async () => new Blob(), openProject: async () => {}, close: async () => {} }, true);
      expect(execute).toHaveBeenCalledTimes(1);
      expect(execute).toHaveBeenCalledWith({ op: 'overview',date:expect.any(String) });
      expect(view.progress('order49').ordered).toBe(280);
      expect(view.totals().ordered).toBe(14000);
    } finally { vi.unstubAllGlobals(); }
  });
  it('turns orders into colour x size quantities with sizes in size order', () => {
    const o = v.orders[0]!;
    expect(o.po).toBe('SAMPLE-1');
    expect(o.colours).toEqual(['Navy', 'Red']);
    expect(o.sizes).toEqual(['S', 'M', 'XL']);
    expect(o.quantities).toEqual({ Navy: { M: 120, S: 100 }, Red: { XL: 60 } });
    expect(o.fabricGroups[0]).toMatchObject({ id: 'main', widthMm: 1800, gsm: 180, priceUnit: 'per_kg', layType: 'open' });
  });
  it('links markers, lays and rolls back to their order', () => {
    expect(v.markers[0]).toMatchObject({ orderId: 'order0', fabricGroup: 'main', ratio: { S: 1, M: 2 }, widthMm: 1750, lengthMm: 2345, version: 2 });
    expect(v.lays[0]).toMatchObject({ orderId: 'order0', markerId: 'mk0', plies: 60, rolls: ['roll0'], status: 'spreading', updated: '2026-10-30' });
    expect(v.rolls[0]).toMatchObject({ id: 'roll0', orderId: 'order0', lengthM: 89.5, widthMm: 1780, shade: 'A' });
    expect(v.styles[0]).toMatchObject({ name: 'T-shirt', sizes: ['S', 'M', 'L'], pieces: 3 });
  });
  it('uses the Rust total row when there is one, else adds the rows for display', () => {
    const rows = [{ colour: 'Navy', size: 'M', ordered: 120, planned: 120, spread: 60, cut: 60, issued: 0 }, { colour: 'Navy', size: 'S', ordered: 100, planned: 50, spread: 0, cut: 0, issued: 0 }];
    expect(progressTotal(rows)).toEqual({ ordered: 220, planned: 170, plannedComplete: 170, spread: 60, cut: 60, issued: 0 });
    expect(progressTotal([...rows, { colour: '', size: '', ordered: 999, planned: 1, spread: 2, cut: 3, issued: 4 }])).toEqual({ ordered: 999, planned: 1, plannedComplete: 1, spread: 2, cut: 3, issued: 4 });
  });
  it('counts a garment as planned only when every fabric group is in a lay (C11-07)', () => {
    const rows = [{ colour: 'Navy', size: 'M', ordered: 120, planned: 120, planned_complete: 0, planned_by_group: { main: 120, rib: 0 }, spread: 0, cut: 0, issued: 0 }];
    expect(progressTotal(rows)).toMatchObject({ planned: 120, plannedComplete: 0 });
  });
});
