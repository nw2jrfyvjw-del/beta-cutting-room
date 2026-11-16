import { describe, expect, it } from 'vitest';
import type { MarkerResult } from '@beta/marker-wasm';
import { layRange, markerGroups } from './logic';
import { fitScale, MAX_PIXELS } from './photo';
import { t } from './i18n';

const lay = (placements: unknown[], lengthMm = 500) => ({ lengthMm, result: { width: 1120, placements } as unknown as MarkerResult });

describe('Shop result (fixui11)', () => {
  it('prints identical lays once: 17 lays with one shared marker give marker A and B (C11-24)', () => {
    const a = [{ piece_id: 'front', copy: 0 }], b = [{ piece_id: 'front', copy: 1 }];
    const groups = markerGroups([...Array.from({ length: 16 }, () => lay(a)), lay(b, 400)]);
    expect(groups).toEqual([{ letter: 'A', lays: [...Array(16).keys()] }, { letter: 'B', lays: [16] }]);
    expect(layRange(groups[0]!.lays)).toBe('1–16');
    expect(layRange([0, 1, 2, 4])).toBe('1–3, 5');
  });
  it('says layers with the right plural (C11-42)', () => {
    expect(t('layers_n', { n: 1 })).toBe('1 layer');
    expect(t('layers_n', { n: 10 })).toBe('10 layers');
    expect(t('result_lay', { i: 2, g: 6, layers: t('layers_n', { n: 1 }), m: '0.50' })).toBe('Lay 2: 6 garments, 1 layer, marker 0.50 m');
  });
  it('scales a 50 megapixel photo to 12 megapixels and leaves smaller photos alone (C11-76)', () => {
    expect(fitScale(4000, 3000)).toBe(1);
    const k = fitScale(8160, 6120);
    expect(Math.floor(8160 * k) * Math.floor(6120 * k)).toBeLessThanOrEqual(MAX_PIXELS);
    expect(Math.floor(8160 * k) * Math.floor(6120 * k)).toBeGreaterThan(MAX_PIXELS * 0.98);
  });
});
