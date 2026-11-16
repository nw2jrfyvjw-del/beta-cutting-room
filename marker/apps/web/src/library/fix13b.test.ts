import { describe, expect, it, vi } from 'vitest';
import { createJobView, fabricShort, isNotSaved, isStorageFull, viewOf } from './jobdb';
import type { JobRecord, Project } from '../jobdb/contract';

const meta = (id: string, status: string) => ({ id, status, created_at: 0, updated_at: Date.UTC(2026, 10, 11), user: 'local', history: [] });
const records: JobRecord[] = [
  { ...meta('tee', 'approved'), kind: 'style', data: { name: 'T-shirt', style_file: null, piece_ids: ['front'], size_chart: { sizes: ['L', 'XXL'] } } },
  { ...meta('order0', 'in_production'), kind: 'order', data: { po_number: 'PO-1', buyer_ref: null, delivery_date: '2026-11-30', style_id: 'tee',
    quantities: [{ colour: 'Navy', size: 'L', quantity: 10 }, { colour: 'Navy', size: 'XXL', quantity: 10 }],
    fabric_groups: [{ id: 'main', name: 'jersey', width_mm: 1800, gsm: 180, lay_type: 'open', price: 0, price_unit: 'per_m' }] } },
  { ...meta('mo-l', 'complete'), kind: 'marker_order', data: { order_id: 'order0', fabric_group_id: 'main', size_ratio: { L: 1 }, width_mm: 1800, lay_type: 'open', rules: null, quality_preset: 'production' } },
  { ...meta('mo-x', 'complete'), kind: 'marker_order', data: { order_id: 'order0', fabric_group_id: 'main', size_ratio: { XXL: 1 }, width_mm: 1800, lay_type: 'open', rules: null, quality_preset: 'production' } },
  { ...meta('mk-l', 'approved'), kind: 'marker', data: { name: 'jersey-L1-180cm', marker_order_id: 'mo-l', result: null, length_m: 1.2, efficiency: 0.8, version: 1 } },
  { ...meta('mk-x', 'approved'), kind: 'marker', data: { name: 'jersey-XXL1-180cm', marker_order_id: 'mo-x', result: null, length_m: 1.3, efficiency: 0.8, version: 1 } },
  { ...meta('plan0', 'approved'), kind: 'cut_plan', data: { order_id: 'order0', name: 'Plan', legacy_v2: null } },
  { ...meta('L-001', 'planned'), kind: 'lay', data: { cut_plan_id: 'plan0', marker_id: 'mk-l', plies: 10, colour: 'Navy', assigned_rolls: [] } },
  { ...meta('L-002', 'planned'), kind: 'lay', data: { cut_plan_id: 'plan0', marker_id: 'mk-x', plies: 10, colour: 'Navy', assigned_rolls: [] } },
];
const basis = (id: string) => ({ [id]: { style_id: 'tee', revision_id: null, pattern_hash: 'h', at: 0 } });
const mark = { style_id: 'tee', reason: 'Pattern T-shirt changed after this marker was made.', changes: [], since: 0, user: 'local' };

describe('C13-12: stale marks on lays', () => {
  it('a lay is stale when its own marker is; a lay on a current marker is not, even when the plan is stale', () => {
    const p: Project = { schema_version: 1, revision: 1, name: 'Test', records: Object.fromEntries(records.map(r => [r.id, r])),
      pattern_basis: { ...basis('mk-l'), ...basis('mk-x'), ...basis('plan0') }, stale: { 'mk-l': mark, plan0: { ...mark, reason: 'plan reason' } } } as Project;
    const v = viewOf(p);
    expect(v.lays.find(l => l.id === 'L-001')?.stale).toBe(mark.reason);
    expect(v.lays.find(l => l.id === 'L-002')?.stale).toBeUndefined();
    expect(v.markers.find(m => m.id === 'mk-l')?.stale).toBe(mark.reason);
  });
  it('a marker with no recorded pattern follows its plan', () => {
    const p = { schema_version: 1, revision: 1, name: 'Test', records: Object.fromEntries(records.map(r => [r.id, r])), stale: { plan0: { ...mark, reason: 'plan reason' } } } as Project;
    expect(viewOf(p).lays.find(l => l.id === 'L-002')?.stale).toBe('plan reason');
  });
});

describe('C13-29: storage full', () => {
  it('a write the device refuses tells the status bar; another error does not', async () => {
    const target = new EventTarget();
    vi.stubGlobal('window', target);
    const failed: string[] = [];
    target.addEventListener('beta-save-failed', e => failed.push(String((e as CustomEvent).detail)));
    try {
      const p: Project = { schema_version: 1, revision: 1, name: 'Test', records: Object.fromEntries(records.map(r => [r.id, r])) };
      const execute = vi.fn(async (command: { op: string }) => {
        if (command.op === 'put') throw new Error('Device storage is full. Save a project file and free space before you continue.');
        if (command.op === 'delete') throw new Error('Only drafts can be deleted');
        if (command.op === 'set_order_quantity') throw new Error('Project changed in another tab. Reopen it before editing.');
        if (command.op === 'overview') return { orders: {}, totals: { ordered: 0, planned: 0, spread: 0, cut: 0, issued: 0 } };
        return [];
      });
      const view = createJobView();
      await view.attach({ snapshot: () => p, execute, flush: async () => {}, saveProject: async () => new Blob(), openProject: async () => {}, close: async () => {} }, true);
      await expect(view.execute({ op: 'put', id: 'x' } as never)).rejects.toThrow(/storage is full/);
      expect(failed).toHaveLength(1);
      await expect(view.execute({ op: 'delete', id: 'x' } as never)).rejects.toThrow(/drafts/);
      expect(failed).toHaveLength(1);
      // C14-40: a write refused because another tab changed the work first also says "Not saved".
      await expect(view.execute({ op: 'set_order_quantity' } as never)).rejects.toThrow(/another tab/);
      expect(failed).toHaveLength(2);
      expect(failed[1]).toMatch(/another tab/);
    } finally { vi.unstubAllGlobals(); }
  });
  it('C14-40 on a shared server: a conflict, no connection or an ended sign-in is "Not saved"; a rule refusal is not', () => {
    expect(isNotSaved('Asha changed order PO-24117 just now, after your screen was loaded. Your change was not saved.')).toBe(true);
    expect(isNotSaved('No connection to the server, so this change was not saved. Check the network.')).toBe(true);
    expect(isNotSaved('Your sign-in has ended, so this change was not saved. Sign in again, then repeat it.')).toBe(true);
    expect(isNotSaved('Project changed in another tab. Reopen it before editing.')).toBe(true);
    expect(isNotSaved('Your role (Viewer) cannot change orders. Ask an admin.')).toBe(false);
    expect(isNotSaved('Only drafts can be deleted.')).toBe(false);
  });
  it('knows the browser quota error by name', () => {
    expect(isStorageFull(Object.assign(new Error('The quota has been exceeded.'), { name: 'QuotaExceededError' }))).toBe(true);
    expect(isStorageFull(new Error('Missing style'))).toBe(false);
  });
});

describe('C13-19: fabric names in sentence case', () => {
  it('shortens without title case', () => {
    expect(fabricShort('Main fabric')).toBe('Main fabric');
    expect(fabricShort('main-fabric')).toBe('Main fabric');
    expect(fabricShort('Single jersey 180 GSM, 100% cotton')).toBe('Single jersey');
    expect(fabricShort('1x1 rib 240 GSM')).toBe('1x1 rib');
    expect(fabricShort('Pique 200 GSM, cotton blend')).toBe('Pique');
  });
});
