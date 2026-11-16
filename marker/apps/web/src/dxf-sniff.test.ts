import { describe, expect, it } from 'vitest';
import { sniffDxf } from './dxf-sniff';

describe('C14-17 DXF check before import', () => {
  it("accepts BETA's own DXF with 180 KB of grading comments before the first SECTION", async () => {
    const comments = '999\nBETA grading rule for piece front, size M: x +2.5 mm y +4.0 mm\n'.repeat(2900);
    expect(comments.length).toBeGreaterThan(180_000);
    expect(await sniffDxf(new Blob([comments, '  0\nSECTION\n  2\nHEADER\n  0\nENDSEC\n  0\nEOF\n']))).toBe('ok');
  });
  it('finds a SECTION split across the 1 MB read boundary', async () => {
    const pad = '999\n' + 'x'.repeat((1 << 20) - 9) + '\n';
    expect(await sniffDxf(new Blob([pad, '  0\nSECTION\n']))).toBe('ok');
  });
  it('still refuses empty, binary and non-DXF files', async () => {
    expect(await sniffDxf(new Blob([]))).toBe('empty');
    expect(await sniffDxf(new Blob(['AutoCAD Binary DXF\r\n\u001a\u0000']))).toBe('binary');
    expect(await sniffDxf(new Blob(['hello, this is a CSV file\n1,2,3\n']))).toBe('not-dxf');
    expect(await sniffDxf(new Blob([new Uint8Array([0x50, 0x4b, 0x03, 0x04, 0, 0])]))).toBe('not-dxf');
  });
});
