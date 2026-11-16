/** fix13a (C13-07): Plan all colours offers the markers Make cut plan made and approved, once each. */
import { describe, expect, it } from 'vitest';
import type { Marker } from '../library/jobdb';
import { defaultPlanMarkers, MAX_PLAN_MARKERS, planMarkers } from './plan-markers';

const mk = (id: string, ratio: Record<string, number>, status = 'approved', extra: Partial<Marker> = {}): Marker => ({
  id, name: id, orderId: 'o1', styleId: 's1', fabricGroup: 'shell', ratio, widthMm: 1473.2, lengthMm: 7503, efficiency: 0.78,
  status, version: 1, updated: '2026-11-11T10:00:00Z', ...extra,
});

describe('Plan all colours markers', () => {
  it('lists approved planner markers, drops drafts and other styles, and lists a plan copy once', () => {
    const list = [
      mk('m-source', { S: 1, M: 2 }),
      mk('plan-1:marker:0', { S: 1, M: 2 }), // a plan's checked copy of m-source
      mk('plan-1:marker:1', { L: 2, XL: 1 }, 'approved', { lengthMm: 6100 }),
      mk('plan-1:marker:2', { XXL: 1 }, 'draft', { lengthMm: 1200 }),
      mk('other-style', { S: 1 }, 'approved', { styleId: 's2' }),
    ];
    const offered = planMarkers(list, 's1').map(m => m.id);
    expect(offered).toEqual(['m-source', 'plan-1:marker:1']);
  });
  it('checks every marker of the chosen fabric at first, up to the limit', () => {
    const many = Array.from({ length: 10 }, (_, i) => mk(`plan-2:marker:${i}`, { S: i + 1 }, 'approved', { lengthMm: 1000 + i }));
    const rib = mk('rib-1', { S: 1 }, 'approved', { fabricGroup: 'rib' });
    const offered = planMarkers([...many, rib], 's1');
    const checked = defaultPlanMarkers(offered, 'shell');
    expect(checked.size).toBe(MAX_PLAN_MARKERS);
    expect(checked.has('rib-1')).toBe(false);
  });
});
