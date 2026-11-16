/** fix15a: regression tests for the fifth review of the 1.0 candidate. */
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { percentOf, percentText } from './jobdb';

describe('C15-06 headline percentages', () => {
  it('use the share Rust counted per colour and size, and never round a gap up to 100 %', () => {
    expect(percentText(percentOf({ ordered: 1803, percent: { planned: 99.8 } }, 'planned', 1800))).toBe('99.8 %');
    // An old engine without `percent`: rounded down too.
    expect(percentText(percentOf({ ordered: 1803 }, 'planned', 1800))).toBe('99.8 %');
    expect(percentText(percentOf({ ordered: 1205 }, 'cut', 1800))).toBe('100 %');
    expect(percentText(percentOf({ ordered: 1205, percent: { cut: 50.2 } }, 'cut', 1200))).toBe('50.2 %');
    expect(percentText(percentOf({ ordered: 0 }, 'cut', 5))).toBe('0 %');
  });
});

describe('C15-18 inch mode', () => {
  it('the View menu says where yards and where metres are used, as the screens show them', () => {
    const shell = readFileSync(new URL('../shell.ts', import.meta.url), 'utf8');
    expect(shell).not.toMatch(/lengths stay in metres/);
    expect(shell).toMatch(/Units: inches \(marker lengths in yards; rolls, cut plans and costs in metres\)/);
  });
});
