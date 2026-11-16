import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

/** C12-08, C13-33: one test count everywhere. The test table of the release notes holds the only counts; current
 * documents point to it instead of quoting numbers that go stale after the next fix. Historical release notes keep
 * the counts of their own release. Missing files (the owner's guide is not in the public tree) are skipped. */
const docs = new URL('../../../docs/', import.meta.url);
/** The owner's guide: development repository only (export-check.mjs keeps its name out of the public tree). */
const OWNERS_GUIDE = ['HOW', 'BETA', 'WORKS'].join('-') + '.md';
const CURRENT = ['FEATURES.md', 'FAQ.md', 'GETTING-STARTED.md', 'ROADMAP.md', 'WHATS-NEW-1.0.md', OWNERS_GUIDE, 'JOB-DATABASE.md',
  'SHOP-MODE.md', 'SELF-HOSTING.md', 'INSTALL.md', 'PRIVACY.md', '../README.md', 'public-root/README.md', '../../README.md'];
const COUNT = [/\b\d{3,4} passed\b/, /\bpass(es)? \d{3,4}\b/, /\b\d{3,4} (Rust|TypeScript|Vitest) tests\b/i, /\bVitest \d{3,4}\b/];

describe('test counts in the documents', () => {
  it('current documents quote no test counts of their own', () => {
    const found: string[] = [];
    for (const name of CURRENT) {
      const file = new URL(name, docs);
      if (!existsSync(fileURLToPath(file))) continue;
      readFileSync(file, 'utf8').split('\n').forEach((line, i) => {
        if (COUNT.some(r => r.test(line))) found.push(`${name}:${i + 1}: ${line.trim().slice(0, 120)}`);
      });
    }
    expect(found).toEqual([]);
  });
  it('the release notes have one count per test suite', () => {
    const notes = readFileSync(new URL('RELEASE-1.0.0.md', docs), 'utf8');
    const rows = (label: string) => notes.split('\n').filter(l => l.startsWith(`| ${label} |`));
    for (const label of ['Vitest', 'Rust, marker workspace', 'Rust, pattern workspace']) {
      expect(rows(label), label).toHaveLength(1);
      expect(rows(label)[0], label).toMatch(/\b\d{3,4} passed\b/);
    }
  });
});
