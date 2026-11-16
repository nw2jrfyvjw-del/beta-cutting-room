/** fix13a: four-point entries are never lost (C13-09); flaw decisions read plainly (C13-04). */
import { describe, expect, it } from 'vitest';
import { decisionText, nextDefectId, SaveQueue, type Flaw } from './rolls-defects';

describe('four-point entries', () => {
  it('saves 18 quick entries in order, even while a slow write is running', async () => {
    const written: string[] = [];
    let slow = true;
    const q = new SaveQueue<string>(async id => {
      // The first write is slow (a busy laptop); the user keeps typing.
      await new Promise(r => setTimeout(r, slow ? 60 : 1)); slow = false;
      written.push(id); return `${id} saved`;
    }, () => {});
    for (let n = 1; n <= 18; n++) q.push(`H${n}`);
    expect(q.waiting).toBe(18);
    await q.idle();
    expect(written).toEqual(Array.from({ length: 18 }, (_, i) => `H${i + 1}`));
    expect(q.saved).toBe(18);
  });
  it('reports a refused entry and goes on with the next', async () => {
    const said: string[] = [];
    const q = new SaveQueue<number>(async n => { if (n === 2) throw new Error('Observation D2 is already on roll NW-003.'); return `ok ${n}`; },
      s => { if (s.error) said.push(s.error); });
    [1, 2, 3].forEach(n => q.push(n));
    await q.idle();
    expect(q.saved).toBe(2);
    expect(said).toEqual(['Observation D2 is already on roll NW-003.']);
  });
  it('gives the next free ID like Rust', () => {
    expect(nextDefectId([])).toBe('D1');
    expect(nextDefectId([{ id: 'D1' }, { id: 'D3' }])).toBe('D4');
    expect(nextDefectId([{ id: 'D2' }])).toBe('D3');
  });
});

describe('flaw decisions', () => {
  const base: Flaw = { id: 'D1', along_m: 12.5, across_mm: 300, length_mm: 40, width_mm: 10, points: 1, defect_type: 'slub', action: 'cut_around' };
  it('says what the floor will do and who decided', () => {
    expect(decisionText(base)).toBe('Cut out at spreading (not decided yet)');
    expect(decisionText({ ...base, action: 'ignore', decision: { by: 'R. Shah', date: '2026-11-11', note: 'buyer allows 1-point slubs' } }))
      .toBe('Accepted in the cloth · R. Shah, 2026-11-11: buyer allows 1-point slubs');
    expect(decisionText({ ...base, action: 'cut_out', decision: { by: 'Asha', date: '2026-11-11' } })).toBe('Cut out at spreading · Asha, 2026-11-11');
  });
});
