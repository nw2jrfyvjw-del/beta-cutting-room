import { describe, expect, it } from 'vitest';
import en from './locales/en.json';
import { isShopHash, startMode } from './mode';
import { decimal, metresText, pieceName, t, whole } from './i18n';
import { createStore, initialData, needsLayers, restore, SHOP_KEY, SMALL_ORDER, totalOf } from './store';
import { WIDTHS, clampCount, fromMm, ordered, parsePositive, planRequest, presetOf, resultFrom, tapeLines, toMm, widthProblem, layGarments, axisLines, chordThrough } from './logic';
import type { Job, MarkerResult } from '@beta/marker-wasm';

const memory = () => { const m = new Map<string, string>(); return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, removeItem: (k: string) => { m.delete(k); }, map: m }; };

describe('mode choice', () => {
  const env = { hash: '', search: '', stored: null, automated: false, desktop: false };
  it('asks once on a first visit, then keeps the choice', () => {
    expect(startMode(env)).toBe('choose');
    expect(startMode({ ...env, stored: 'shop' })).toBe('shop');
    expect(startMode({ ...env, stored: 'factory' })).toBe('factory');
  });
  it('keeps factory deep links, tests and the desktop app on the factory screens', () => {
    expect(startMode({ ...env, hash: '#/tour' })).toBe('factory');
    expect(startMode({ ...env, hash: '#/quick', stored: 'shop' })).toBe('factory');
    expect(startMode({ ...env, automated: true })).toBe('factory');
    expect(startMode({ ...env, desktop: true })).toBe('factory');
    expect(startMode({ ...env, automated: true, search: '?chooser' })).toBe('choose');
  });
  it('opens Shop mode from a shop address or ?mode=shop', () => {
    expect(isShopHash('#/shop')).toBe(true);
    expect(isShopHash('#/shop/calc/sizes')).toBe(true);
    expect(isShopHash('#/shopping')).toBe(false);
    expect(startMode({ ...env, hash: '#/shop/result', stored: 'factory' })).toBe('shop');
    expect(startMode({ ...env, search: '?mode=shop', automated: true })).toBe('shop');
    expect(startMode({ ...env, search: '?mode=factory', hash: '#/shop' })).toBe('factory');
  });
});

describe('Shop strings', () => {
  it('fills placeholders, chooses plurals and keeps unknown keys', () => {
    expect(t('total_garments', { n: 1 })).toBe('Total: 1 garment');
    expect(t('total_garments', { n: 100000 })).toBe('Total: 100,000 garments');
    expect(t('no_such_key')).toBe('no_such_key');
    expect(pieceName('Scanned piece 3')).toBe('Piece 3');
    expect(pieceName('sleeve')).toBe((en as Record<string, string>).piece_sleeve);
    expect(pieceName('gusset')).toBe('Gusset');
  });
  it('writes numbers with standard grouping and 0-9 digits', () => {
    expect(whole(100000)).toBe('100,000');
    expect(whole(12345678)).toBe('12,345,678');
    expect(metresText(1234567)).toBe('1,234.57');
    expect(decimal(2.5)).toBe('2.5');
    expect(decimal(2)).toBe('2');
  });
  it('has no empty string', () => {
    for (const [k, v] of Object.entries(en)) expect(v.trim(), k).not.toBe('');
  });
});

describe('store and undo', () => {
  it('saves every change and undoes it step by step', () => {
    const s = memory(), store = createStore(s);
    store.change('a', d => ({ ...d, calc: { ...d.calc, qty: { M: 1 } } }));
    store.change('b', d => ({ ...d, calc: { ...d.calc, qty: { M: 2 } } }));
    expect(JSON.parse(s.getItem(SHOP_KEY)!).calc.qty.M).toBe(2);
    expect(store.undo()).toBe('b'); expect(store.data.calc.qty.M).toBe(1);
    expect(store.undo()).toBe('a'); expect(store.data.calc.qty.M).toBeUndefined();
    expect(store.undo()).toBeNull(); expect(store.canUndo()).toBe(false);
  });
  it('restarts with the saved work after a power cut, without photos', () => {
    const s = memory(), store = createStore(s);
    store.change('photo', d => ({ ...d, photo: { ...d.photo, photos: [{ id: 'p', name: 'x', size: 'FREE', status: 'done', scan: { big: 1 } as never }] } }));
    const again = createStore(s);
    expect(again.data.photo.photos[0]!.id).toBe('p');
    expect(again.data.photo.photos[0]!.scan).toBeUndefined();
    expect(restore('not json')).toEqual(initialData());
  });
  it('keeps working when the phone cannot save', () => {
    const store = createStore({ getItem: () => null, setItem: () => { throw new Error('full'); }, removeItem: () => {} });
    store.change('a', d => ({ ...d, guideSeen: true }));
    expect(store.data.guideSeen).toBe(true); expect(store.saved()).toBe(false);
  });
  it('asks for layers only above a small order', () => {
    expect(needsLayers({ M: SMALL_ORDER })).toBe(false);
    expect(needsLayers({ M: SMALL_ORDER, L: 1 })).toBe(true);
    expect(totalOf({ M: 2.4, L: -3, S: Number.NaN })).toBe(2);
  });
});

describe('Shop logic', () => {
  it('converts and checks cloth widths', () => {
    expect(toMm(58, 'inch')).toBeCloseTo(1473.2);
    expect(fromMm(1500, 'cm')).toBe(150);
    expect(presetOf(toMm(44, 'inch'), 'inch')).toBe(44);
    expect(presetOf(1500, 'inch')).toBeNull();
    expect(WIDTHS.cm).toContain(150);
    expect(widthProblem(null)).toBe('width_missing');
    expect(widthProblem(150)).toBe('width_too_small');
    expect(widthProblem(5000)).toBe('width_too_large');
    expect(widthProblem(1120)).toBeNull();
    expect(parsePositive('44,5')).toBe(44.5);
    expect(parsePositive('abc')).toBeNull();
    expect(clampCount(-2)).toBe(0); expect(clampCount(3.6)).toBe(4); expect(clampCount(1e9)).toBe(9999);
    expect(ordered({ L: 2, S: 0, M: 1, X: 5 }, ['S', 'M', 'L'])).toEqual({ M: 1, L: 2 });
  });
  const job = { format: 'beta-marker.job/v1', name: 'Shirt', fabric: { width: 1473 }, pieces: [] } as unknown as Job;
  const result = { format: 'x', job_name: 'Shirt', width: 1473, length: 3270, piece_area: 1, efficiency: 0.8, engine: 'test', placements: [] } as unknown as MarkerResult;
  const meta = { flow: 'calc' as const, what: 'shirt', qty: { M: 2, L: 1 }, widthMm: 1473, unit: 'inch' as const, practice: false, at: '2026-11-06T00:00:00Z' };
  it('one marker: cloth = marker length + an end allowance at each end', () => {
    const r = resultFrom({ kind: 'marker', job, result, stopped: false, buyMm: 3310 }, meta);
    expect(r.buyMm).toBe(3310); expect(r.garments).toBe(3); expect(r.lays).toHaveLength(1); expect(r.lays[0]!.plies).toBe(1);
  });
  it('keeps the Rust buying minimum rounded up for the two-decimal metre display', () => {
    const r = resultFrom({ kind: 'marker', job, result: { ...result, length: 701.448884 }, stopped: false, buyMm: 750 }, meta);
    expect(r.buyMm).toBe(750);
    expect(metresText(r.buyMm)).toBe('0.75');
  });
  it('a plan: cloth is the Rust total; each lay prints with its own ratio', () => {
    const plan = { format: 'p', order_name: 'Shirt', options: {}, lays: [{ ratio: { M: 2, L: 1 }, plies: 10, marker_length_mm: 3200, efficiency: 0.8, fabric_m: 32.4, result }, { ratio: { M: 1 }, plies: 2, marker_length_mm: 1100, efficiency: 0.7, fabric_m: 2.28, result }],
      total_fabric_m: 34.68, objective_m: 34.68, ordered: {}, planned: {}, shortfall: { M: 0, L: 2 }, overcut: {}, complete: false, optimal_for_evaluated_markers: true, markers_evaluated: 4, runtime_s: 3, warnings: [] };
    const r = resultFrom({ kind: 'plan', job, plan: plan as never, stopped: true }, { ...meta, qty: { M: 22, L: 12 } });
    expect(r.buyMm).toBeCloseTo(34680); expect(r.lays.map(layGarments)).toEqual([30, 2]);
    expect(r.lays[1]!.job.order).toEqual({ sizes: { M: 1 } }); expect(r.shortfall).toEqual({ L: 2 }); expect(r.stopped).toBe(true);
  });
  it('plans a small-shop order: layers as plies, a table-sized marker, end allowance', () => {
    const req = planRequest(job, { M: 20 }, 10, 'Shirt');
    expect(req.order.max_plies).toBe(10); expect(req.order.max_garments_per_marker).toBe(6); expect(req.options.end_allowance_mm).toBe(20);
    expect(req.order.format).toBe('beta-marker.cutorder/v2');
  });
  it('offers tape lines along and across the grain for the two-axis check (int10)', () => {
    const rect: [number, number][] = [[0, 0], [300, 0], [300, 100], [0, 100]];
    const grain: [[number, number], [number, number]] = [[20, 50], [280, 50]];
    const along = axisLines(rect, grain, 'length'), across = axisLines(rect, grain, 'width');
    expect(along.length).toBeGreaterThanOrEqual(2);
    for (const [a, b] of along) expect(Math.abs(b[1] - a[1])).toBeLessThan(1);
    for (const [a, b] of across) expect(Math.abs(b[0] - a[0])).toBeLessThan(1);
    expect(across.length).toBeGreaterThanOrEqual(2);
    // A piece with no straight edge across the grain still gets a line through its middle.
    const chord = chordThrough(rect, [0, 1]);
    expect(chord && Math.hypot(chord[1][0] - chord[0][0], chord[1][1] - chord[0][1])).toBeCloseTo(100, 6);
    expect(axisLines([[0, 0], [300, 0], [300, 40], [0, 40]], grain, 'width')).toEqual([]);
  });
  it('offers the longest straight edges for the tape check', () => {
    const lines = tapeLines([[0, 0], [300, 0], [300, 100], [0, 100]], 2);
    expect(lines).toHaveLength(2);
    expect(Math.hypot(lines[0]![1][0] - lines[0]![0][0], lines[0]![1][1] - lines[0]![0][1])).toBe(300);
  });
});
