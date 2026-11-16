import { describe, expect, it } from 'vitest';
import { existsSync, openSync, readFileSync, readSync, closeSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

/** int15: scripts keep LF line endings on every computer. A Windows checkout (core.autocrlf=true) turned
 * deploy/docs-claims.mjs into CRLF and its "#!" line stopped the test runner; bash scripts fail the same way. The
 * public tree gets the rules from its root .gitattributes (marker/docs/public-root/.gitattributes, copied by
 * deploy/public-export.sh); the development tree from marker/.gitattributes. */
const root = fileURLToPath(new URL('../../../../', import.meta.url));
const devRules = join(root, 'marker/docs/public-root/.gitattributes');
const dev = existsSync(devRules);
const ruleFiles = dev ? [devRules, join(root, 'marker/.gitattributes')] : [join(root, '.gitattributes')];
const SCRIPT_EXT = ['.sh', '.mjs', '.py', '.service'];
const SKIP = new Set(['node_modules', '.git', 'target', 'dist', 'out', 'vendor', 'pkg', 'site-dist']);

/** File extensions an `*.ext text eol=lf` line keeps at LF. */
function lfExtensions(file: string): Set<string> {
  const out = new Set<string>();
  for (const line of readFileSync(file, 'utf8').split(/\r?\n/)) {
    const m = /^\*(\.[A-Za-z0-9]+)\s+(.*)$/.exec(line.trim());
    if (m && /\beol=lf\b/.test(m[2]!)) out.add(m[1]!);
  }
  return out;
}
function startsWithShebang(file: string): boolean {
  const fd = openSync(file, 'r');
  try { const b = Buffer.alloc(2); return readSync(fd, b, 0, 2, 0) === 2 && b.toString('latin1') === '#!'; } finally { closeSync(fd); }
}
function scripts(): string[] {
  const out: string[] = [];
  const walk = (dir: string) => {
    for (const name of readdirSync(dir)) {
      if (SKIP.has(name)) continue;
      const full = join(dir, name);
      const st = statSync(full);
      if (st.isDirectory()) walk(full);
      else if (SCRIPT_EXT.some(e => name.endsWith(e)) || (st.size > 2 && startsWithShebang(full))) out.push(relative(root, full).replace(/\\/g, '/'));
    }
  };
  for (const base of ['marker', 'pattern']) if (existsSync(join(root, base))) walk(join(root, base));
  return out;
}

describe('line endings of scripts', () => {
  it('every script (bash, Node, Python, "#!" files, service units) is kept at LF by .gitattributes', () => {
    const files = scripts();
    expect(files.length).toBeGreaterThan(20);
    for (const rules of ruleFiles) {
      const lf = lfExtensions(rules);
      for (const e of SCRIPT_EXT) expect(lf.has(e), `${rules}: *${e} text eol=lf`).toBe(true);
      const loose = files.filter(f => !SCRIPT_EXT.some(e => f.endsWith(e)) || ![...lf].some(e => f.endsWith(e)));
      expect(loose, `${rules}: scripts without an LF rule`).toEqual([]);
    }
  }, 60000);
  it.runIf(dev)('the public export copies the LF rules to its root', () => {
    const exporter = readFileSync(join(root, 'marker/deploy/public-export.sh'), 'utf8');
    expect(exporter).toMatch(/for f in [^;]*\.gitattributes[^;]*; do/);
  });
});
