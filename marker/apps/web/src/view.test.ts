import { describe, expect, it } from 'vitest';
import { fitBox, fitLength, rulerLabel, rulerStep } from './view';

describe('marker workspace view', () => {
  it('fits the whole length of a long marker with the start at the left', () => {
    const v = fitLength(8000, 1500, 1000, 500, 20);
    // 960 px for 8000 mm: 0.12 px/mm; the marker starts 20 px from the left edge.
    expect(v.width).toBeCloseTo(1000 / 0.12, 3);
    expect(v.x).toBeCloseTo(-20 / 0.12, 3);
    // The width (1500 mm = 180 px) is centred across the 500 px canvas.
    expect(v.y + v.height / 2).toBeCloseTo(750, 3);
  });
  it('fits a short, wide marker by its width', () => {
    const v = fitLength(500, 1500, 1000, 500, 20);
    expect(v.height).toBeCloseTo(500 / ((500 - 40) / 1500), 3);
  });
  it('zooms to a box and keeps the screen aspect', () => {
    const v = fitBox([100, 200, 300, 300], 800, 400, 0);
    expect(v.width / v.height).toBeCloseTo(2, 6);
    expect(v.x + v.width / 2).toBeCloseTo(200, 6);
    expect(v.y + v.height / 2).toBeCloseTo(250, 6);
  });
  it('chooses ruler steps in the user unit', () => {
    expect(rulerStep(0.5, 10)).toEqual({ major: 200, minor: 50 });
    expect(rulerStep(0.1, 10).major).toBe(1000);
    expect(rulerStep(0.5, 25.4).major).toBeCloseTo(6 * 25.4, 6);
    expect(rulerLabel(1500, 200, 10)).toBe('150');
    expect(rulerLabel(2000, 1000, 10)).toBe('2 m');
    expect(rulerLabel(914.4, 914.4, 25.4)).toBe('1 yd');
    expect(rulerLabel(25.4 * 12, 25.4 * 6, 25.4)).toBe('12');
  });
});
