/** fix16a: regression tests for the sixth review of the 1.0 candidate (cutting room, costing, orders). */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { withFabric } from './fabric-edit';
import { gsmOf } from './styles';
import { currentStyleId, setCurrentStyle } from './context';
import type { Order } from './jobdb';

const order: Order = {
  id: 'PO-TUBE-202', po: 'PO-TUBE-202', buyer: 'B', styleId: 'tube-tee', colours: ['Grey'], sizes: ['S', 'M'],
  quantities: { Grey: { S: 10, M: 10 } }, due: '2026-12-01', status: 'draft', updated: '2026-11-13',
  fabricGroups: [{ id: 'main', name: 'Single jersey', widthMm: 560, gsm: 160, price: 0, priceUnit: 'per_m', layType: 'tube' }],
};
const fields = { name: 'Single jersey', widthMm: 560, layType: 'tube', gsm: 160, price: 0, priceUnit: 'per_m' };

describe('C16-07 fabric price on the order', () => {
  it('sets the price (per m or per kg) and GSM of a fabric group', () => {
    const next = withFabric(order, 'main', { ...fields, price: 210, priceUnit: 'per_kg' }, 1);
    expect(typeof next).toBe('object');
    const g = (next as Order).fabricGroups[0]!;
    expect([g.price, g.priceUnit, g.gsm]).toEqual([210, 'per_kg', 160]);
  });
  it('refuses what Rust or the costing cannot use, in words', () => {
    expect(withFabric(order, 'main', { ...fields, price: -1 }, 0)).toMatch(/price/);
    expect(withFabric(order, 'main', { ...fields, gsm: 0, price: 300, priceUnit: 'per_kg' }, 0)).toMatch(/per kg needs the GSM/);
    expect(withFabric(order, 'main', { ...fields, layType: 'open' }, 2)).toMatch(/2 markers were made for a tube lay/);
    expect(withFabric(order, 'nope', fields, 0)).toMatch(/not on the order/);
  });
  it('the order screen opens the editor from the fabric table, and shows "not set" for a missing GSM or price', () => {
    const screens = readFileSync(new URL('./screens.ts', import.meta.url), 'utf8');
    expect(screens).toMatch(/data-fabric-edit=/);
    expect(screens).toMatch(/Edit fabric \(name, width, GSM, price\)/);
    expect(screens).toMatch(/f\.price \? .*: '<span class="hint">not set<\/span>'/);
  });
});

describe('C16-16 a GSM nobody typed is not stored as fact', () => {
  it('reads a GSM written in the fabric name, else 0 (not set)', () => {
    expect(gsmOf('Single jersey 180 GSM')).toBe(180);
    expect(gsmOf('Yarn-dyed stripe poplin, 150 cm')).toBe(0);
  });
});

describe('C16-05 New order and Save to an order use the style being edited', () => {
  it('keeps the open style for the New order dialog', () => {
    setCurrentStyle('tube-tee-tt-201');
    expect(currentStyleId()).toBe('tube-tee-tt-201');
    setCurrentStyle(null);
    expect(currentStyleId()).toBeNull();
  });
  it('the dialog starts with the given style or the open one; the save dialog offers a new order and says why no fabric fits', () => {
    const screens = readFileSync(new URL('./screens.ts', import.meta.url), 'utf8');
    expect(screens).toMatch(/fillStyles\(styleId \?\? currentStyleId\(\) \?\? undefined\)/);
    const save = readFileSync(new URL('./marker-save.ts', import.meta.url), 'utf8');
    expect(save).toMatch(/New order for \$\{own\.name\}/);
    expect(save).toMatch(/is for \$\{orderStyle\?\.name \?\? 'another style'\}: its fabric is/);
    // The fabric select is not `required`: Save shows the reason instead of doing nothing.
    expect(save).not.toMatch(/id="ms-fabric" required/);
    const style = readFileSync(new URL('../style/ui.ts', import.meta.url), 'utf8');
    expect(style).toMatch(/styleId: state\.jobStyleId/);
    expect(style).toMatch(/setCurrentStyle\(saved\.id\)/);
  });
});

describe('C16-02 and C16-18 Style flow marker messages', () => {
  it('a successful marker replaces an earlier error message, and folded or tube markers headline their yield', () => {
    const style = readFileSync(new URL('../style/ui.ts', import.meta.url), 'utf8');
    expect(style).toMatch(/host\.message\(doneText\)/);
    expect(style).toMatch(/nest_done_yield/);
    const en = JSON.parse(readFileSync(new URL('../style/locales/en.json', import.meta.url), 'utf8')) as Record<string, string>;
    expect(en.nest_done_yield).toMatch(/yield/);
  });
});
