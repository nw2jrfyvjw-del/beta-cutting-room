import { describe, expect, it } from 'vitest';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { importedText } from './workflows';
import { statusLabel } from './status-label';

/** Screen text checks (fixui11, round 1.1). Plain wording is part of the product. */
const root = new URL('.', import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1');
function files(dir: string): string[] {
  return readdirSync(dir).flatMap(name => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return name === 'node_modules' ? [] : files(path);
    return /\.(ts|json)$/.test(name) && !/\.test\.ts$/.test(name) ? [path] : [];
  });
}

describe('screen text', () => {
  it('has no broken apostrophes ("order?s", C11-10)', () => {
    expect(files(root).length).toBeGreaterThan(50);
    const broken = files(root).flatMap(path => readFileSync(path, 'utf8').split('\n')
      .flatMap((line, i) => /[A-Za-z]\?(s|t|re|ll|ve|d|m) [a-z]/.test(line) ? [`${path}:${i + 1}`] : []));
    expect(broken).toEqual([]);
  });
  it('says piece and copy counts in plain English (C11-45, C11-75)', () => {
    expect(importedText([{ quantity: 1 }], [], false)).toBe('Imported 1 piece.');
    expect(importedText([{ quantity: 1 }, { quantity: 2 }], ['S', 'M'], false)).toBe('Imported 2 pieces (3 copies to cut) in sizes S, M.');
    expect(importedText([{ quantity: 1, mirror_quantity: 1 }], ['M'], true)).toBe('Imported 1 piece (2 copies to cut) in size M, graded from the base size with the .RUL rules.');
  });
  it('writes every status in sentence case (C11-08)', () => {
    expect(statusLabel('in_production')).toBe('In production');
    expect(statusLabel('In Production')).toBe('In production');
    expect(statusLabel('planned')).toBe('Planned');
    expect(statusLabel('')).toBe('');
  });
});
