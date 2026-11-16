import { describe, expect, it } from 'vitest';
import { bindCutRoomCore, bindMarkerExportCore, missingNote, packInk, withModuleText, withTextImages, type TextImage } from '@beta/marker-wasm';

describe('C14-29 text pictures for PDF names', () => {
  it('packs ink rows most significant bit first', () => {
    // 10 x 2: ink at x = 0 and x = 9 on row 0, none on row 1.
    const bits = packInk((x, y) => (y === 0 && (x === 0 || x === 9) ? 255 : 0), 10, 2);
    expect([...bits]).toEqual([0x80, 0x40, 0, 0]);
  });

  it('exports again with pictures only when Rust reports missing names', () => {
    const calls: TextImage[][] = [];
    const latin = withTextImages(images => { calls.push(images); return { value: 'pdf', needed: [] }; });
    expect(latin).toEqual({ value: 'pdf', missing: [] });
    expect(calls).toHaveLength(1);
    calls.length = 0;
    const named = withTextImages(images => { calls.push(images); return { value: `pdf${calls.length}`, needed: calls.length === 1 ? ['नीला'] : [] }; });
    expect(calls).toHaveLength(2);
    expect(named.value).toBe('pdf2');
  });

  it('opens and closes a WASM export session around the writer', () => {
    const log: string[] = [];
    const mod = { pdf_text_begin: (images: string) => { log.push(`begin ${JSON.parse(images).length}`); }, pdf_text_end: () => { log.push('end'); return log.length < 3 ? '["蓝色"]' : '[]'; } };
    const out = withModuleText(mod, () => 'bytes');
    expect(out.value).toBe('bytes');
    expect(log[0]).toBe('begin 0');
    expect(log[1]).toBe('end');
    expect(log).toHaveLength(4);
    // A writer that fails still closes the session.
    log.length = 0;
    expect(() => withModuleText(mod, () => { throw new Error('boom'); })).toThrow('boom');
    expect(log).toEqual(['begin 0', 'end']);
    // A module without the session functions just runs the writer.
    expect(withModuleText({}, () => 7).value).toBe(7);
  });

  it('marker PDFs and cutting-room API calls use the session; other formats do not', () => {
    const log: string[] = [];
    const session = { pdf_text_begin: () => { log.push('begin'); }, pdf_text_end: () => { log.push('end'); return '[]'; } };
    const exporter = bindMarkerExportCore({ ...session, export_marker: () => new Uint8Array([1]), marker_labels: () => '[]' });
    exporter.exportMarker({} as never, {} as never, 'pdf');
    expect(log).toEqual(['begin', 'end']);
    log.length = 0;
    exporter.exportMarker({} as never, {} as never, 'plt');
    expect(log).toEqual([]);
    const cutroom = bindCutRoomCore({ ...session, api_request: () => ({ status: 200, mime: 'application/pdf', extension: 'pdf', body: new Uint8Array([2]), free() { /* */ } }) });
    expect(cutroom.request('/api/cutroom/tickets', new Uint8Array()).body[0]).toBe(2);
    expect(log).toEqual(['begin', 'end']);
  });

  it('says plainly which names could not be drawn', () => {
    expect(missingNote([])).toBe('');
    expect(missingNote(['蓝色'])).toMatch(/One name could not be drawn.*prints as.*蓝色/);
  });
});
