import { describe, expect, it, vi } from 'vitest';

// A tiny job database: one order, lays in every status, one lay the floor tracks.
const lays = [
  { id: 'L-1', orderId: 'o', markerId: 'm', colour: 'Navy', plies: 60, status: 'planned' },
  { id: 'L-2', orderId: 'o', markerId: 'm', colour: 'Navy', plies: 60, status: 'spreading' },
  { id: 'L-3', orderId: 'o', markerId: 'm', colour: 'Red', plies: 60, status: 'spread' },
  { id: 'L-4', orderId: 'o', markerId: 'm', colour: 'Red', plies: 60, status: 'cut' },
  { id: 'L-5', orderId: 'o', markerId: 'm', colour: 'Grey', plies: 60, status: 'bundled' },
  { id: 'L-6', orderId: 'o', markerId: 'm', colour: 'Grey', plies: 120, status: 'spreading' },
];
vi.mock('./library/jobdb', () => ({
  jobDb: {
    lays: () => lays, floorLinks: () => ({ 'F-6': 'L-6' }), order: () => ({ id: 'o', po: 'PO-1' }),
    record: (id: string) => id === 'm' ? { kind: 'marker', data: { marker_order_id: 'mo', result: null } } : id === 'mo' ? { kind: 'marker_order', data: { lay_type: 'folded', size_ratio: { M: 1 } } } : undefined,
  },
  markerFabric: () => 'Jersey',
}));
vi.mock('./library/context', () => ({ currentOrderId: () => 'o' }));
vi.mock('./screens', () => ({ find: () => null }));
vi.mock('./icons', () => ({ icon: () => '' }));
vi.mock('./shell/explorer', () => ({ statusTag: (s: string) => s }));
const { layNext, jobLayOptions, jobLaySource } = await import('./order-floor');
const of = (id: string) => lays.find(l => l.id === id)! as Parameters<typeof layNext>[0];

describe('next step of a job-database lay (fixui11, C11-67)', () => {
  it('offers the floor lay sheet and a quick start for a planned lay', () => {
    expect(layNext(of('L-1')).map(s => [s.act, s.to ?? '', s.label])).toEqual([['prepare', '', 'Prepare lay sheet'], ['status', 'spreading', 'Start spreading']]);
  });
  it('records the next status for lays the floor does not track, and nothing for a finished lay', () => {
    expect(layNext(of('L-2'))).toEqual([{ act: 'status', to: 'spread', label: 'Record spread', primary: true }]);
    expect(layNext(of('L-3'))[0]?.to).toBe('cut');
    expect(layNext(of('L-4'))[0]?.to).toBe('bundled');
    expect(layNext(of('L-5'))).toEqual([]);
  });
  it('sends a lay the floor tracks to Cut tracking instead of changing it here', () => {
    expect(layNext(of('L-6'))).toEqual([{ act: 'floor', label: 'Open on the floor', primary: true }]);
  });
  it('lists only planned lays the floor does not track as Spreading sources', () => {
    expect(jobLayOptions().map(o => o.value)).toEqual(['job:L-1']);
  });
  it('says in plain words when a lay has no saved marker layout', () => {
    expect(() => jobLaySource('job:L-1')).toThrow(/has no saved layout/);
  });
});
