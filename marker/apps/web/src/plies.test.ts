import { describe, expect, it } from 'vitest';
import { headCell, PASS_TIP, pliesAndPasses } from './plies';
import en from './locales/en.json';

const esc = (v: unknown): string => String(v).replace(/</g, '&lt;');
describe('plies and passes wording (marker/docs/PLIES.md)', () => {
  it('names both counts when a lay is folded or tube, one when they are the same', () => {
    expect(pliesAndPasses(40, 20)).toBe('40 plies · 20 passes');
    expect(pliesAndPasses(20, 20)).toBe('20 plies');
    expect(pliesAndPasses(20, undefined)).toBe('20 plies');
    expect(pliesAndPasses(2, 1)).toBe('2 plies · 1 pass');
  });
  it('gives the Passes column its tooltip and escapes other headers', () => {
    expect(headCell('Passes', esc)).toBe(`<th scope="col" title="${PASS_TIP}">Passes</th>`);
    expect(headCell('Roll', esc)).toBe('<th scope="col">Roll</th>');
    expect(headCell('<b>', esc)).toBe('<th scope="col">&lt;b></th>');
    expect(PASS_TIP).toBe('1 pass = one length from the roll; folded or tube = 2 plies.');
  });
  it('keeps the Floor label for passes in step with the tooltip', () => {
    for (const key of ['passes', 'actual_passes', 'pass_tip', 'status_browser_tip', 'status_offline_tip'] as const) expect(en[key]).toBeTruthy();
    expect(en.pass_tip).toBe(PASS_TIP);
    expect(en.status_browser_tip).not.toMatch(/Plotter/); expect(en.status_browser_tip).toContain('Only the board-photo digitizer');
  });
});
