import { describe, expect, it, vi } from 'vitest';
import type { JobRecord, Project } from '../jobdb/contract';

const meta = (id: string, status: string) => ({ id, status, created_at: 0, updated_at: Date.UTC(2026, 10, 11), user: 'local', history: [] });
const layout = { job: { pieces: [], fabric: { width: 1500 }, order: { sizes: { L: 1 } } }, result: { length: 1200, width: 1500, placements: [{ piece_index: 0 }] } };
const records: JobRecord[] = [
  { ...meta('order0', 'draft'), kind: 'order', data: { po_number: 'PO-1', buyer_ref: null, delivery_date: '2026-11-30', style_id: 'tee',
    quantities: [{ colour: 'Navy', size: 'L', quantity: 10 }], fabric_groups: [{ id: 'main', name: 'jersey', width_mm: 1500, gsm: 180, lay_type: 'open', price: 0, price_unit: 'per_m' }] } },
  ...Array.from({ length: 14 }, (_, i): JobRecord[] => [
    { ...meta(`mo${i}`, 'complete'), kind: 'marker_order', data: { order_id: 'order0', fabric_group_id: 'main', size_ratio: { L: i + 1 }, width_mm: 1500, lay_type: 'open', rules: null, quality_preset: 'production' } },
    { ...meta(`mk${i}`, 'approved'), kind: 'marker', data: { name: `jersey-L${i + 1}`, marker_order_id: `mo${i}`, result: structuredClone(layout), length_m: 1.2, efficiency: 0.8, version: 1 } },
  ]).flat(),
] as JobRecord[];

describe('int13 (C13-30): Cut plan opens fast with many markers', () => {
  it('lists the approved markers of an order without copying the whole project, and hands out copies of one layout', async () => {
    vi.stubGlobal('window', new EventTarget());
    try {
      const { jobDb } = await import('./jobdb');
      const { approvedMarkers, markerPayload, hasMarkerPayload } = await import('./markers');
      const p: Project = { schema_version: 1, revision: 1, name: 'Test', records: Object.fromEntries(records.map(r => [r.id, r])) } as Project;
      const snapshot = vi.fn(() => structuredClone(p));
      const execute = vi.fn(async (command: { op: string }) => command.op === 'overview' ? { orders: {}, totals: { ordered: 0, planned: 0, spread: 0, cut: 0, issued: 0 } } : []);
      await jobDb.attach({ snapshot, peek: () => p, execute, flush: async () => {}, saveProject: async () => new Blob(), openProject: async () => {}, close: async () => {} }, false);
      snapshot.mockClear();
      // The Cut plan strip asks for the approved markers on every render: one copy per marker blocked the page 2-4 s.
      for (let k = 0; k < 5; k++) expect(approvedMarkers('order0')).toHaveLength(14);
      expect(hasMarkerPayload('mk3')).toBe(true);
      expect(snapshot).not.toHaveBeenCalled();
      // A layout handed to the marker workspace is a copy: changing it never changes the job database.
      const copy = markerPayload('mk0')!;
      copy.job.fabric.width = 999; copy.result.placements.length = 0;
      const stored = (p.records.mk0 as Extract<JobRecord, { kind: 'marker' }>).data.result as typeof layout;
      expect(stored.job.fabric.width).toBe(1500);
      expect(stored.result.placements).toHaveLength(1);
      expect(snapshot).not.toHaveBeenCalled();
    } finally { vi.unstubAllGlobals(); }
  });
});
