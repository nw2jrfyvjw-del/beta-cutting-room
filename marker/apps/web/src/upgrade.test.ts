// fix14b (C14-16, C14-59): the upgrade questions name what they change.
import { describe, expect, it } from 'vitest';
import { legacySummary, widthQuestion } from './upgrade';

describe('0.8 upgrade wording', () => {
  it('names the rolls and offers the corrected width (C14-16)', () => {
    const q = widthQuestion([{ roll: 'UPR-1', width_mm: 15500, suggested_mm: 1550 }, { roll: 'UPR-2', width_mm: 15500, suggested_mm: 1550 }], 'old.json');
    expect(q.yes).toBe('Use 155 cm');
    expect(q.text).toContain('Rolls UPR-1, UPR-2 have a usable width of 1550 cm (15.5 m)');
    expect(q.text).not.toMatch(/damaged/i);
    const mixed = widthQuestion([{ roll: 'A', width_mm: 15500, suggested_mm: 1550 }, { roll: 'B', width_mm: 18000, suggested_mm: 1800 }], 'x.json');
    expect(mixed.yes).toBe('Use the corrected widths');
    expect(mixed.text).toContain('A 1550 cm, B 1800 cm');
  });
  it('says what 0.8 left in the browser (C14-59)', () => {
    const store = new Map<string, string>([['beta-floor-v1', JSON.stringify({ lays: [{ id: 'UP08-LAY4' }], register: { rolls: [{}, {}, {}] } })], ['beta-cutting-room-v1', '{}']]);
    expect(legacySummary({ getItem: k => store.get(k) ?? null })).toBe('floor lay UP08-LAY4, 3 rolls, a cut plan and roll list');
    expect(legacySummary({ getItem: () => null })).toBe('');
    // 1.0 itself keeps the cut plan screen under the old key: that alone is not 0.8 work.
    expect(legacySummary({ getItem: k => (k === 'beta-cutting-room-v1' ? '{}' : null) })).toBe('');
  });
});
