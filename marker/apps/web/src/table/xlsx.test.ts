import { describe, expect, it } from 'vitest';
import { crc32, csv, xlsx, zip } from './xlsx';

const text = (bytes: Uint8Array) => new TextDecoder().decode(bytes);
/** Read the stored entries back from our ZIP (local headers only; stored, no compression). */
function entries(bytes: Uint8Array): Record<string, string> {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength), out: Record<string, string> = {};
  let at = 0;
  while (view.getUint32(at, true) === 0x04034b50) {
    const size = view.getUint32(at + 18, true), nameLength = view.getUint16(at + 26, true);
    const name = text(bytes.subarray(at + 30, at + 30 + nameLength)), data = bytes.subarray(at + 30 + nameLength, at + 30 + nameLength + size);
    expect(view.getUint32(at + 14, true)).toBe(crc32(data));
    out[name] = text(data); at += 30 + nameLength + size;
  }
  return out;
}

describe('table export', () => {
  it('computes the standard CRC-32', () => {
    expect(crc32(new TextEncoder().encode('123456789'))).toBe(0xcbf43926);
  });
  it('writes a ZIP with a central directory and an end record', () => {
    const bytes = zip([{ name: 'a.txt', data: new TextEncoder().encode('hello') }]);
    const view = new DataView(bytes.buffer);
    expect(view.getUint32(bytes.length - 22, true)).toBe(0x06054b50);
    expect(view.getUint16(bytes.length - 12, true)).toBe(1);
    expect(entries(bytes)['a.txt']).toBe('hello');
  });
  it('writes one Excel sheet: bold header, numbers as numbers, text escaped, frozen header', () => {
    const files = entries(xlsx('Rolls / PO-2401', ['Roll', 'Length (m)'], [['R<1>', 82.5], ['R2 & "x"', null]]));
    expect(Object.keys(files)).toEqual(['[Content_Types].xml', '_rels/.rels', 'xl/workbook.xml', 'xl/_rels/workbook.xml.rels', 'xl/styles.xml', 'xl/worksheets/sheet1.xml']);
    const sheet = files['xl/worksheets/sheet1.xml']!;
    expect(sheet).toContain('<c r="A1" t="inlineStr" s="1"><is><t xml:space="preserve">Roll</t></is></c>');
    expect(sheet).toContain('<c r="B2"><v>82.5</v></c>');
    expect(sheet).toContain('R&lt;1&gt;');
    expect(sheet).toContain('R2 &amp; &quot;x&quot;');
    expect(sheet).toContain('state="frozen"');
    expect(files['xl/workbook.xml']).toContain('name="Rolls   PO-2401"');
  });
  it('writes RFC 4180 CSV with a byte-order mark for Excel', () => {
    expect(csv(['A', 'B'], [['x,y', 'he said "hi"'], [1, null]])).toBe('﻿A,B\r\n"x,y","he said ""hi"""\r\n1,\r\n');
  });
});

describe('CSV safety (fixui11, C11-61)', () => {
  it('puts an apostrophe before text a spreadsheet would run as a formula, as the Rust writers do', () => {
    const out = csv(['Buyer', 'Qty'], [['=HYPERLINK("http://x")', 5], ['+1 Buyer', -3], ['@SUM', null], ['Plain', 2]]);
    expect(out).toContain(`"'=HYPERLINK(""http://x"")",5`);
    expect(out).toContain(`'+1 Buyer,-3`);
    expect(out).toContain(`'@SUM,`);
    expect(out).toContain('Plain,2');
  });
});
