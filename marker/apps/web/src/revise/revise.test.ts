import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { beforeAll, describe, expect, it } from 'vitest';
import type { ImportReport, RoundTrip } from '@beta/marker-wasm';
import { importReportHtml, roundTripHtml } from './import-report';
import { createDatabase, memoryStore, type Store } from '../jobdb/storage';
import { wasmEngine } from '../jobdb/index';
import type { MigrationPreview, RevisionDiff, RevisionHistory } from '../jobdb/contract';

const report: ImportReport = {
  pieces: [{ id: 'A', name: 'Front', outline: [[0, 0], [10, 0], [10, 10]], quantity: 1, marks: [{ kind: 'notch', points: [[0, 0]] }, { kind: 'line', points: [[0, 0], [1, 1]], text: 'sew line' }] } as never],
  sizes: ['M'], dialect: 'aama', units: 'inch', warnings: ['Header units override <b>'],
  unsupported: [{ item: 'ELLIPSE entity', layer: '8', count: 2, result: 'Not imported. Convert ellipses.' }],
};
describe('import report', () => {
  it('lists unsupported content with counts, units and mark totals, escaped', () => {
    const html = importReportHtml(report, 'old <file>.dxf');
    expect(html).toContain('Not imported (2)');
    expect(html).toContain('ELLIPSE entity');
    expect(html).toContain('inches');
    expect(html).toContain('old &lt;file&gt;.dxf');
    expect(html).toContain('&lt;b&gt;');
    expect(html).not.toContain('<b>');
    expect(html).toMatch(/Sew lines<\/small><strong>1</);
    expect(html).toContain('1 piece has no grain line');
  });
  it('says plainly when nothing was left out', () => {
    expect(importReportHtml({ ...report, unsupported: [] }, 'a.dxf')).toContain('Nothing was left out');
  });
  it('shows the round-trip verdict and per-piece problems', () => {
    const rt: RoundTrip = { tolerance_mm: 0.01, units: 'mm', dialect: 'aama', max_outline_mm: 0.5, max_marks_mm: 0, ok: false, problems: [], report,
      pieces: [{ id: 'A', name: 'Front', size: 'M', outline_mm: 0.5, marks_mm: 0, grain_deg: 0, marks: { notch: [2, 1] }, allowance_mm: [[10, 10], [10, 10]], ok: false, problems: ['cut line moved 0.500 mm'] }] };
    const html = roundTripHtml(rt);
    expect(html).toContain('found 1 problem');
    expect(html).toContain('2 → 1');
    expect(html).toContain('10.0–10.0 mm');
    expect(roundTripHtml({ ...rt, ok: true, pieces: [{ ...rt.pieces[0]!, ok: true, problems: [] }] })).toContain('Round trip passed');
  });
});

/** The real Rust job database and DXF reader (skipped when the WASM has not been built). */
const pkg = fileURLToPath(new URL('../../../../packages/marker-wasm/pkg/', import.meta.url));
const testdata = fileURLToPath(new URL('../../../../testdata/dxf/roundtrip/', import.meta.url));
const built = existsSync(`${pkg}beta_marker_jobdb_bg.wasm`) && existsSync(`${pkg}beta_marker_wasm_bg.wasm`);
type Raw = Record<string, (...a: unknown[]) => string> & { initSync(o: { module: Buffer }): void };
let jobdb: Raw, marker: Raw, current = false;
beforeAll(async () => {
  if (!built) return;
  jobdb = await import(/* @vite-ignore */ `${pkg}beta_marker_jobdb.js`) as Raw;
  jobdb.initSync({ module: readFileSync(`${pkg}beta_marker_jobdb_bg.wasm`) });
  marker = await import(/* @vite-ignore */ `${pkg}beta_marker_wasm.js`) as Raw;
  marker.initSync({ module: readFileSync(`${pkg}beta_marker_wasm_bg.wasm`) });
  current = typeof marker.dxf_roundtrip === 'function';
});
function memory(fail = () => false): Store {
  // fix15a (C15-05): the store writes each change as a delta.
  const m = memoryStore();
  return { ...m, write: async d => { if (fail()) throw new Error('disk full'); await m.write(d); } };
}

/** These run the whole sample factory through the job-database WASM several times: about 3 s alone, more on a busy
 * machine (a fresh-clone check beside other builds took 5.9 s and hit the 5 s default). */
const WASM_MS = 30_000;
describe.skipIf(!built)('revisions and history import on the local Rust WASM', () => {
  it('approves a revision, marks markers stale after a pattern change and measures the change in mm', async ({ skip }) => {
    if (!current) skip();
    const db = await createDatabase(wasmEngine(jobdb as never), memory());
    await db.execute({ op: 'open_sample' });
    await db.execute({ op: 'approve_pattern_revision', style_id: 'tee', change_note: 'Bulk approval' });
    const style = db.snapshot().records.tee!;
    if (style.kind !== 'style') throw new Error('style');
    const file = structuredClone(style.data.style_file) as { base_size: string; measurements: Record<string, Record<string, number>> };
    const name = Object.keys(file.measurements[file.base_size]!).find(k => k.includes('length')) ?? Object.keys(file.measurements[file.base_size]!)[0]!;
    for (const size of Object.values(file.measurements)) size[name] = size[name]! + 10;
    await db.execute({ op: 'put', id: 'tee', status: style.status, entity: { kind: 'style', data: { ...style.data, style_file: file } } });
    const p = db.snapshot();
    expect(Object.keys(p.stale ?? {}).length).toBeGreaterThan(0);
    const h = await db.execute({ op: 'revision_history', style_id: 'tee' }) as RevisionHistory;
    expect(h.working.changed_since_latest).toBe(true);
    expect(h.dependents.some(d => d.stale)).toBe(true);
    const d = await db.execute({ op: 'compare_revisions', style_id: 'tee' }) as RevisionDiff;
    expect(d.measurements.every(m => Math.abs((m.delta_mm ?? 0) - 10) < 1e-9)).toBe(true);
    expect(d.summary.join(' ')).toContain('+10.0 mm');
    await db.close();
  }, WASM_MS);
  it('imports a backup once, and keeps the previous state when the final write fails', async ({ skip }) => {
    if (!current) skip();
    const source = await createDatabase(wasmEngine(jobdb as never), memory());
    await source.execute({ op: 'open_sample' });
    const backup = JSON.parse(await (await source.saveProject()).text());
    let failing = true;
    const db = await createDatabase(wasmEngine(jobdb as never), memory(() => failing));
    const v = await db.execute({ op: 'migration_preview', source: backup, file_name: 'factory.betajob' }) as MigrationPreview;
    expect(v.can_commit).toBe(true);
    const before = db.snapshot();
    await expect(db.execute({ op: 'migration_commit', source: backup, file_name: 'factory.betajob', preview_key: v.key })).rejects.toThrow('disk full');
    expect(db.snapshot()).toEqual(before);
    failing = false;
    await db.execute({ op: 'migration_commit', source: backup, file_name: 'factory.betajob', preview_key: v.key });
    const after = db.snapshot();
    expect(after.imports).toHaveLength(1);
    const again = await db.execute({ op: 'migration_preview', source: backup, file_name: 'factory.betajob' }) as MigrationPreview;
    expect(again.already_imported).not.toBeNull();
    await db.execute({ op: 'migration_commit', source: backup, file_name: 'factory.betajob', preview_key: again.key });
    expect(db.snapshot().revision).toBe(after.revision);
    await db.close(); await source.close();
  }, WASM_MS);
  it('checks a DXF round trip and reports unsupported content', ({ skip }) => {
    if (!current) skip();
    const bytes = readFileSync(`${testdata}rt-unsupported-mm.dxf`);
    const rt = JSON.parse(marker.dxf_roundtrip!(new Uint8Array(bytes), '{}', undefined, 0.01)) as RoundTrip;
    expect(rt.ok).toBe(true);
    expect(rt.report.unsupported?.map(u => u.item).sort()).toEqual(['DIMENSION entity', 'ELLIPSE entity', 'HATCH entity', 'LINE in a piece', 'LWPOLYLINE outside any piece']);
    const inch = JSON.parse(marker.dxf_roundtrip!(new Uint8Array(readFileSync(`${testdata}rt-inch.dxf`)), '{}', undefined, 0.01)) as RoundTrip;
    expect(inch.units).toBe('inch');
    expect(inch.ok).toBe(true);
  });
});
