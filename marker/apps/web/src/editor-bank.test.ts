import { describe, expect, it } from 'vitest';
import type { Job, Placement } from '@beta/marker-wasm';
import { bankGroups } from './editor-bank';
import { bySize } from './sizes';

const square = [[0, 0], [10, 0], [10, 10], [0, 10]] as [number, number][];
const job: Job = { format: 'beta-marker.job/v1', name: 't', fabric: { width: 1000 }, order: { sizes: { M: 1, L: 1 } }, pieces: [
  { id: 'front-M', name: 'Front', size: 'M', outline: square }, { id: 'back-M', name: 'Back', size: 'M', outline: square },
  { id: 'front-L', name: 'Front', size: 'L', outline: square }, { id: 'back-L', name: 'Back', size: 'L', outline: square },
] };
const at = (piece_id: string, mirrored = false): Placement => ({ piece_id, copy: 0, mirrored, rotation_deg: 0, translate: [0, 0] });

describe('piece bank', () => {
  const demands = [{ piece_id: 'front-M', count: 2 }, { piece_id: 'back-M', count: 1 }, { piece_id: 'front-L', count: 2 }, { piece_id: 'back-L', count: 1 }];
  const placements = [at('front-M'), at('front-M', true), at('back-M'), at('front-L')];
  const unplaced = [{ piece_id: 'front-L' }, { piece_id: 'back-L' }];
  it('groups by size in size order with placed and required counts', () => {
    const groups = bankGroups(job, placements, demands, unplaced, 'size', '', bySize);
    expect(groups.map(g => [g.label, g.placed, g.required])).toEqual([['M', 3, 3], ['L', 1, 3]]);
    const frontL = groups[1]!.rows.find(r => r.name === 'Front')!;
    expect([frontL.placed, frontL.required, frontL.unplaced]).toEqual([1, 2, [0]]);
    expect(groups[0]!.rows.find(r => r.name === 'Front')!.mirrored).toBe(1);
  });
  it('groups by piece with sizes as rows and filters by name or size', () => {
    const groups = bankGroups(job, placements, demands, unplaced, 'piece', '', bySize);
    expect(groups.map(g => g.label)).toEqual(['Back', 'Front']);
    expect(groups[1]!.rows.map(r => r.label)).toEqual(['M', 'L']);
    expect(bankGroups(job, placements, demands, unplaced, 'size', 'back', bySize).flatMap(g => g.rows.map(r => r.pieceId))).toEqual(['back-M', 'back-L']);
    expect(bankGroups(job, placements, demands, unplaced, 'size', 'l', bySize).flatMap(g => g.rows.map(r => r.pieceId))).toEqual(['front-L', 'back-L']);
  });
  it('without demands counts placed copies only', () => {
    const groups = bankGroups(job, placements, undefined, [], 'size', '', bySize);
    expect(groups.reduce((s, g) => s + g.required, 0)).toBe(4);
  });
});
