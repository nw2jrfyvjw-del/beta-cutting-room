/** fix16c (C16-12, C16-13, C16-29): every link from the website into the source repository names a file that the
 * public repository has. The benchmark page linked a development manifest that the export leaves out, and Help linked
 * a web app README written for an older version. */
import { describe, expect, it } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';
import { site } from './config.ts';
import { loadRuns } from './benchmark.ts';
import { homePage } from './pages/home.ts';
import { benchmarkPage } from './pages/benchmark.ts';
import { installPage } from './pages/install.ts';
import { docsPage } from './pages/docs.ts';
import { openSourcePage } from './pages/open-source.ts';
import { comparePage } from './pages/compare.ts';
import type { BuildContext } from './pages/context.ts';
import { readHero } from './hero-live.ts';

const repo = fileURLToPath(new URL('../../../../', import.meta.url));
const dataDir = fileURLToPath(new URL('../data/benchmark/', import.meta.url));
const screensDir = fileURLToPath(new URL('../public/assets/screens/', import.meta.url));
const files = readdirSync(dataDir).filter((f) => f.endsWith('.json')).map((name) => ({ name, text: readFileSync(dataDir + name, 'utf8') }));
const hero = readHero(readFileSync(fileURLToPath(new URL('../data/hero-marker.json', import.meta.url)), 'utf8'));
const screens = new Set(existsSync(screensDir) ? readdirSync(screensDir).filter((f) => f.endsWith('.png')) : []);
const ctx: BuildContext = { runs: loadRuns(files).runs, screens, hero };
const pages: Record<string, string> = {
  'index.html': homePage(ctx).value, 'benchmark.html': benchmarkPage(ctx).value, 'compare.html': comparePage().value,
  'install.html': installPage().value, 'docs.html': docsPage(true, ctx.runs).value, 'open-source.html': openSourcePage().value,
};

/** Paths the public export leaves out: export-check's list, and (in the development repository) the export-ignore
 * lines of marker/.gitattributes and pattern/.gitattributes. */
async function leftOut(): Promise<string[]> {
  const script = new URL('../../../deploy/export-check.mjs', import.meta.url);
  const { INTERNAL_PATHS } = await import(/* @vite-ignore */ script.href) as { INTERNAL_PATHS: string[] };
  const out = [...INTERNAL_PATHS];
  for (const base of ['marker', 'pattern']) {
    const f = join(repo, base, '.gitattributes');
    if (!existsSync(f)) continue;
    for (const line of readFileSync(f, 'utf8').split(/\r?\n/)) {
      const m = /^(\S+)\s+export-ignore/.exec(line.trim());
      if (m) out.push(`${base}/${m[1]!.replace(/\/\*\*$/, '')}`);
    }
  }
  return out;
}

describe('website links into the repository', () => {
  const prefix = `${site.repoUrl!.replace(/\/$/, '')}/`;
  const links = Object.entries(pages).flatMap(([page, text]) =>
    [...text.matchAll(/href="([^"]+)"/g)].map((m) => m[1]!).filter((h) => h.startsWith(prefix)).map((href) => ({ page, href })));
  const pathOf = (href: string) => decodeURIComponent(href.slice(prefix.length).replace(/^(blob|tree)\/[^/]+\//, '').split('#')[0]!);

  it('finds the links (the pages are rendered)', () => {
    expect(links.filter((l) => /\/(blob|tree)\//.test(l.href)).length).toBeGreaterThan(15);
  });

  it('name files that exist and that the public export keeps', async () => {
    const internal = await leftOut();
    const bad = links.filter((l) => /\/(blob|tree)\//.test(l.href)).map((l) => ({ ...l, path: pathOf(l.href) }))
      .filter((l) => !existsSync(join(repo, l.path.replace(/\/$/, '')))
        // Root files of the public repository live in marker/docs/public-root in the development repository.
        && !existsSync(join(repo, 'marker/docs/public-root', l.path))
        || internal.some((p) => l.path === p.replace(/\/$/, '') || l.path.startsWith(p.endsWith('/') ? p : `${p}/`)));
    expect(bad.map((l) => `${l.page}: ${l.path}`)).toEqual([]);
  });

  it('Help starts with the 1.0 user manual and the 10-minute guides, and links no app README written for an older version', () => {
    const help = pages['docs.html']!;
    const manual = help.indexOf('docs/user-manual.html'), getting = help.indexOf('GETTING-STARTED.md'), technical = help.indexOf('id="technical"');
    expect(manual).toBeGreaterThan(0);
    expect(getting).toBeGreaterThan(0);
    expect(manual).toBeLessThan(technical);
    expect(getting).toBeLessThan(technical);
    expect(help).not.toContain('cutting-room-manual.html');
    const manualText = readFileSync(join(repo, 'marker/docs/USER-MANUAL.html'), 'utf8');
    expect(manualText).toMatch(/version 1\.0/i);
    expect(manualText).not.toMatch(/written for version 0\.4/i);
  });
});
