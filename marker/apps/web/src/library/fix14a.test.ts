import { describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { qtyDigits, qtyShown, qtyValue, QTY_INPUT_ATTRS } from './qty-cell';

describe('fix14a (C14-05): dates are local days, not UTC days', () => {
  it('dates an order changed at 01:16 in India (19:46 UTC the day before) on the Indian day', async () => {
    const old = process.env.TZ;
    process.env.TZ = 'Asia/Kolkata';
    try {
      const { viewOf } = await import('./jobdb');
      const at = Date.UTC(2026, 10, 11, 19, 46); // 12 Nov 2026, 01:16 IST
      const meta = { id: 'order0', status: 'draft', created_at: at, updated_at: at, user: 'local', history: [] };
      const p = { schema_version: 1, revision: 1, name: 'T', records: { order0: { ...meta, kind: 'order', data: { po_number: 'PO-1', buyer_ref: null, delivery_date: '2026-11-30', style_id: 's',
        quantities: [{ colour: 'White', size: 'M', quantity: 1 }], fabric_groups: [] } } } } as unknown as import('../jobdb/contract').Project;
      expect(viewOf(p).orders[0]!.updated).toBe('2026-11-12');
      // The job-database session asks Rust for the overview and alerts of the local day.
      const { workerSession } = await import('../jobdb/worker-session');
      let sent = '';
      const run = workerSession({ jobdb_request: json => { sent = json; return JSON.stringify({ project: {}, data: {} }); } });
      run({ project: p, command: { op: 'validate' }, user: 'local', now: at } as unknown as import('../jobdb/contract').Request);
      expect(JSON.parse(sent).command).toEqual({ op: 'overview', date: '2026-11-12' });
    } finally { process.env.TZ = old; }
  });
  it('leaves no UTC-day stamp (toISOString().slice(0, 10)) in the app code', async () => {
    const { readdirSync, statSync } = await import('node:fs');
    const root = new URL('../', import.meta.url);
    const found: string[] = [];
    const walk = (dir: URL) => { for (const name of readdirSync(dir)) { const u = new URL(name, dir); if (statSync(u).isDirectory()) { walk(new URL(`${name}/`, dir)); continue; }
      if (!/\.ts$/.test(name) || /\.test\.ts$/.test(name)) continue; if (/toISOString\(\)\.slice\(0, ?10\)/.test(readFileSync(u, 'utf8'))) found.push(name); } };
    walk(root);
    expect(found).toEqual([]);
  });
});

describe('fix14a (C14-02): order quantity cells keep what was typed', () => {
  it('shows an empty cell for 0, so a click and "10" can never become "100"', () => {
    expect(qtyShown(0)).toBe('');
    expect(qtyShown(120)).toBe('120');
    // A click into a cell that shows nothing, then "1", "0": the cell holds 10.
    expect(qtyValue('' + '1' + '0')).toBe(10);
    expect(qtyValue('')).toBe(0);
  });
  it('keeps digits only', () => {
    expect(qtyDigits('1 200')).toBe('1200');
    expect(qtyDigits('12a')).toBe('12');
    expect(qtyDigits('-5')).toBe('5');
    expect(qtyDigits('007')).toBe('7');
    expect(qtyDigits('0')).toBe('0');
    expect(qtyValue('99999999999')).toBe(9999999);
  });
  it('is a text field (no wheel steps) with the numeric keypad, in the order grid', () => {
    expect(QTY_INPUT_ATTRS).toContain('type="text"');
    expect(QTY_INPUT_ATTRS).toContain('inputmode="numeric"');
    const screens = readFileSync(new URL('./screens.ts', import.meta.url), 'utf8');
    expect(screens).not.toMatch(/<input type="number"[^>]*data-qty-colour/);
    expect(screens).toContain('attachQtyCells(orderRoot');
  });
});

describe('fix14a (C14-12): photo pieces have one name each across photos', () => {
  it('numbers "Scanned piece" names across two photos and keeps named pieces', async () => {
    const { pieceNames } = await import('../shop/i18n');
    const names = pieceNames([
      { id: 'a1', name: 'Scanned piece 1' }, { id: 'a2', name: 'Scanned piece 2' },
      { id: 'b1', name: 'Scanned piece 1' }, { id: 'b2', name: 'sleeve' }, { id: 'b3', name: 'Scanned piece 2' },
    ]);
    expect([...names.values()]).toEqual(['Piece 1', 'Piece 2', 'Piece 3', expect.any(String), 'Piece 4']);
    expect(names.get('b2')).not.toMatch(/^Piece/);
    expect(new Set(names.values()).size).toBe(5);
  });
});

describe('fix14a (C14-44): the same roll list twice says "No new rolls"', () => {
  it('does not say rolls were imported when nothing changed', async () => {
    vi.stubGlobal('window', new EventTarget());
    const { receiptText } = await import('../rolls-store');
    expect(receiptText({ added: [], updated: [], unchanged: Array.from({ length: 12 }, (_, i) => `WP-${i}`), conflicts: [] }))
      .toBe('No new rolls: all 12 are already in the job database.');
    expect(receiptText({ added: ['A'], updated: [], unchanged: ['B'], conflicts: [] })).toBe('1 added, 1 already there.');
  });
});

describe('fix14a (C14-39): Plan all colours does not offer stale markers', () => {
  it('leaves out a marker whose pattern changed', async () => {
    const { planMarkers } = await import('../stock/plan-markers');
    const mk = (id: string, ratio: Record<string, number>, stale?: string) => ({ id, name: id, orderId: 'o', styleId: 's', fabricGroup: 'main', ratio, widthMm: 1473, lengthMm: 4500, efficiency: 0.8, status: 'approved', version: 1, updated: '2026-11-12', ...(stale ? { stale } : {}) });
    const offered = planMarkers([mk('fresh', { M: 1 }), mk('old', { L: 2 }, 'The pattern changed after this marker was made.')], 's');
    expect(offered.map(m => m.id)).toEqual(['fresh']);
  });
});
