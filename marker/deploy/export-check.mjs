#!/usr/bin/env node
// Check a public export for owner-only and internal files and for internal process wording
// (C12-09, C13-34). public-export.sh and clean-clone-check.sh run it on every export.
//
//   node marker/deploy/export-check.mjs <export-root>     prints each problem; exit 1 if any
//   node marker/deploy/export-check.mjs --self-test       proves the check fails on planted files
//
// The internal files are the ones marker/.gitattributes marks export-ignore. Keep both lists in step.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, relative, sep, resolve, isAbsolute } from 'node:path';
import { tmpdir } from 'node:os';
import {sourceFingerprint} from './checks/readiness-evidence.mjs';

/** Paths (relative to the export root) that must never be exported. A trailing "/" means a folder. */
export const INTERNAL_PATHS = [
  'marker/.gitattributes',
  'marker/deploy/critic/',
  'marker/docs/public-root/',
  'marker/docs/CRITIC-1.0.md', 'marker/docs/CRITIC-1.0-R2.md', 'marker/docs/CRITIC-1.0-R3.md',
  'marker/docs/DOCS8-HANDOFF.md', 'marker/docs/NATIVE-WORKSPACE-WIRING.patch',
  'marker/docs/HOW-BETA-WORKS.md', 'marker/docs/HOW-BETA-WORKS-CARDS.md',
  'marker/docs/AUDIT-0.7.md', 'marker/docs/QA-0.8.md', 'marker/docs/QA-2026-10-19.md',
  'marker/docs/IMPROVEMENTS-2026-10-20.md', 'marker/docs/INTEGRATION-0.9.json', 'marker/docs/INDUSTRIAL-0.9.md',
  'marker/docs/WORKFLOW-IMPROVEMENTS-2026-10-25.md', 'marker/docs/RELEASE-CHECKLIST.md',
  'marker/docs/V04-RESEARCH.md', 'marker/docs/CUTTING-ROOM-PLAN.md',
  'marker/docs/NESTING-EFFICIENCY-2026-10-24.md', 'marker/docs/NESTING-THREE-IMPROVEMENTS-2026-10-24.md',
  'marker/docs/efficiency8/', 'marker/docs/efficiency9/', 'marker/docs/efficiency10/',
  // fix15a (C15-11): agent work reports, handoffs and validation logs of earlier rounds.
  'marker/apps/desktop/DESKTOP_REPORT.md', 'marker/apps/web/FLOOR_REPORT.md', 'marker/apps/web/PATTERN_UI_REPORT.md',
  'marker/apps/web/UI3_REPORT.md', 'marker/bench/results/2026-10-18-implementation.md',
  'marker/bench/results/2026-10-18-round2-handoff.md', 'marker/bench/results/2026-10-18-round2-manifest.md',
  'marker/bench/results/2026-10-18-academic-tooling-smoke.md', 'marker/bench/results/2026-10-19-v03-handoff.md',
  'marker/crates/beta-marker-cluster/RESULTS.md', 'marker/crates/beta-marker-gpu/RESULTS.md',
  'marker/crates/beta-marker-learn/RESULTS.md', 'marker/crates/beta-marker-learn/INTEGRATION.md',
  'marker/crates/beta-marker-nest/ENGINE_UPGRADE.md', 'marker/crates/beta-marker-nest/LAUNCH_FIX.md',
  'marker/crates/beta-marker-plan/INTEGRATE_REPORT.md', 'marker/crates/beta-marker-plan/OPS_REPORT.md',
  'marker/crates/beta-marker-plan/REPORT.md', 'marker/crates/beta-marker-cutroom/VALIDATION.md',
  'marker/deploy/video/QA-0.8.md', 'marker/deploy/video/AUDIO-COMPARISON.md',
  // fix16c (C16-13): the web app's design log of rounds 0.5 to 0.9.
  'marker/apps/web/UX.md',
  'pattern/.gitattributes', 'pattern/crates/beta-pattern-core/REPORT.md', 'pattern/docs/PATTERN2-REPORT.md',
  'pattern/docs/STYLE-REPORT.md',
];
/** Any file whose name matches is internal, wherever it is. */
const INTERNAL_NAMES = [/^CRITIC-.*\.md$/i, /^HOW-BETA-WORKS.*\.md$/i];

/** Internal process wording that must not reach public text. Each rule says why. */
export const INTERNAL_WORDS = [
  { re: /\bthe lead\b(?![ -](time|in)\b)/i, why: 'internal role ("the lead"); say "the maintainer"' },
  { re: /\blead's\b/i, why: 'internal role ("lead\'s")' },
  { re: /competitive brief/i, why: 'competitor brief instructions' },
  { re: /\(agent `[\w-]+`\)/, why: 'work split by agent' },
  { re: /other agents' owned/i, why: 'work split by agent' },
  { re: /Branch: `marker\//, why: 'development branch name' },
  { re: /\bmarker\/(astra|critic\d|fix1\d|int1\d)[\w-]*/, why: 'development branch name' },
  { re: /\bHOW-BETA-WORKS\b/, why: "link to the owner's guide, which is not exported" },
  { re: /\bCRITIC-1\.0/, why: 'link to an internal review, which is not exported' },
  // fix15a (C15-11): words of agent work reports and handoff notes (Markdown only: code may say "branch").
  { re: /\b(integration|partial|development|immediate|full|round-?2|quality v0\.3) hand-?off\b|hand-?off and owner requests|before hand-?off|\bhand-?off artifact\b|^#{1,3} .*\b(and|Verification and|Artifacts and) hand-?off\b|^# .*\bhand-?off\s*$/i, why: 'internal handoff note', md: true },
  { re: /\b(this|other|matching) agent('s)?\b|\bother agent branches\b/i, why: 'work split by agent', md: true },
  { re: /\bthis branch('s)?\b|\bthe local branch\b/i, why: 'development branch', md: true },
  // (A benchmark run's own header says whether its working copy had changes: that is data, not process.)
  { re: /\bworktree-specific\b/i, why: 'development working copy', md: true },
  { re: /(evidence|retained|stored|kept)[^.]{0,40}\$BETA_DATA_DIR\/marker-bench|Evidence root: `\$BETA_DATA_DIR/i, why: 'private data folder of the developers; say the raw data is not public', md: true },
  { re: /maintainer (stopped|requested)/i, why: 'internal process note', md: true },
  // fix16c (C16-13, C16-28): the rest of this class, in Markdown, HTML documents and the website's text data.
  // Build advice written for development agents ("the assigned npm cache", "the shared machine").
  { re: /\b(the|its|your|checkout's) assigned\b|\bassigned (external|own|npm|build|pattern|marker|target|cargo|wasm|output)\b|<assigned [^>]*>/i, why: 'build advice for development agents; say what to set', doc: true },
  { re: /\bshared[ -](machine|laptop)s?\b/i, why: 'development machine wording; say "a computer that runs other programs" or give the setting', doc: true },
  // Agents, their working copies and their names.
  { re: /(?<!\b(user|AI|coding) )\bagents?\b(?!-)|\bagents'|\bAgent `/i, why: 'work split by agent', doc: true },
  { re: /\bworktree/i, why: 'development working copy; say "checkout" or "source folder"', doc: true },
  { re: /(?<![\w/.-])(qa|nest|plan|fold|fit|ux|shell|data|prod|workspace|stock|street|digitize|revise|critic|fix|int(?=9|1\d)|audit|astra|launch|match|export|docs|site|web|video|bench|efficiency|english|editor)\d{1,2}[abc]?(?:'s)?(?![\w.-])/, why: 'development agent or round name', doc: true },
  { re: /\bmarker\/(mvp|nest2|qa2|[a-z]+\d+[a-z]?)\b/, why: 'development branch name', doc: true },
  { re: /\bround\d\d-shots\b/i, why: 'internal evidence folder', doc: true },
  // Development rounds ("round 0.7", "round-2", "Round 1.0"): say the version ("0.7", "version 1.0") or the date.
  // A search round of the nesting engine ("round 0", "an interrupted round") is not a development round.
  { re: /\b[Rr]ound[ -](0\.\d|1\.\d|[1-9])(?![\d.]*[ -]?trips?\b)\b/, why: 'development round; say the version or the date', doc: true },
  { re: /\b(user|maintainer|owner)( explicitly)? authori[sz]ed\b/i, why: 'internal process note', doc: true },
  // Review findings are tracked in the development repository; a public document says what changed instead.
  { re: /\bC1[0-9]-\d\d\b/, why: 'internal review finding id', doc: true },
];
const TEXT = /\.(md|html|ts|tsx|mjs|js|json|toml|txt|css|rs)$/i;
/** fix16c: public text other than Markdown that the `doc` rules also read: HTML documents (the user manual) and the
 * website's benchmark data, which the benchmark page prints. */
const DOC_TEXT = /\.md$|^(marker|pattern)\/(docs|examples)\/.*\.html$|^marker\/apps\/site\/data\/.*\.json$/i;
const SKIP_DIRS = new Set(['node_modules', '.git', 'target', 'dist', 'out', 'testdata', 'vendor', 'pkg']);
/** Files allowed to name internal paths: this check and the export scripts that run it. */
const SELF = new Set(['marker/deploy/export-check.mjs', 'marker/deploy/public-export.sh', 'marker/deploy/clean-clone-check.sh']);

export function check(root) {
  const problems = [];
  const evidence=join(root,'marker/docs/readiness-1.0.0.json');
  if(existsSync(evidence)&&JSON.parse(readFileSync(evidence,'utf8')).sourceFingerprint!==sourceFingerprint(root).sha256)problems.push('Readiness source mismatch: rebuild the final source, run load-profiles.mjs, then publish-readiness.mjs before exporting.');
  const workflows = join(root, '.github/workflows');
  if (existsSync(workflows)) for (const name of readdirSync(workflows)) {
    const text = readFileSync(join(workflows, name), 'utf8');
    const required = new Set();
    if (/npm ci|cache: npm/.test(text)) required.add('package-lock.json');
    if (/npm ci/.test(text)) required.add('package.json');
    for (const m of text.matchAll(/(?:cache-dependency-path:|--(?:config|file))\s+['"]?([\w./-]+)/g)) required.add(m[1]);
    for (const call of text.matchAll(/hashFiles\(([^)]+)\)/g)) {
      for (const arg of call[1].matchAll(/'([^'*{}]+)'/g)) required.add(arg[1]);
    }
    for (const m of text.matchAll(/- workspace:\s*(\w+)/g)) {
      required.add(`${m[1]}/Cargo.toml`); required.add(`${m[1]}/Cargo.lock`);
    }
    for (const m of text.matchAll(/(?:node|bash|python3?)\s+([\w./-]+\.(?:mjs|js|sh|py))/g)) required.add(m[1]);
    for (const file of required) if (!existsSync(join(root, file))) problems.push(`CI ${name} requires missing file: ${file}`);
  }
  const lock = join(root, 'package-lock.json');
  if (existsSync(lock)) {
    const data = JSON.parse(readFileSync(lock, 'utf8'));
    for (const [name, entry] of Object.entries(data.packages ?? {})) {
      if (!entry.resolved) continue;
      if (entry.link) {
        const target = resolve(root, entry.resolved), rel = relative(resolve(root), target);
        if (/^[a-z][a-z0-9+.-]*:/i.test(entry.resolved) || isAbsolute(entry.resolved) || isAbsolute(rel) || rel === '..' || rel.startsWith(`..${sep}`)) problems.push(`Workspace lock link leaves the export: ${name}`);
        else if (!existsSync(join(target, 'package.json'))) problems.push(`Missing workspace manifest required by npm ci: ${entry.resolved}/package.json`);
      } else if (!entry.resolved.startsWith('https://registry.npmjs.org/')) problems.push(`Non-public lock resolution: ${name}`);
    }
  }
  for (const p of INTERNAL_PATHS) if (existsSync(join(root, p))) problems.push(`internal file exported: ${p}`);
  (function walk(dir) {
    for (const name of readdirSync(dir)) {
      if (SKIP_DIRS.has(name)) continue;
      const full = join(dir, name), rel = relative(root, full).split(sep).join('/');
      if (statSync(full).isDirectory()) { walk(full); continue; }
      if (INTERNAL_NAMES.some(r => r.test(name)) && !INTERNAL_PATHS.includes(rel)) problems.push(`internal file exported: ${rel}`);
      if (!TEXT.test(name) || SELF.has(rel) || statSync(full).size > 4_000_000) continue;
      const lines = readFileSync(full, 'utf8').split('\n');
      lines.forEach((line, i) => {
        for (const w of INTERNAL_WORDS) {
          if (w.md && !name.endsWith('.md')) continue;
          if (w.doc && !DOC_TEXT.test(rel)) continue;
          if (w.re.test(line)) problems.push(`${rel}:${i + 1}: ${w.why}: ${line.trim().slice(0, 140)}`);
        }
      });
    }
  })(root);
  return problems;
}

function selfTest() {
  const dir = mkdtempSync(join(tmpdir(), 'beta-export-check-'));
  try {
    mkdirSync(join(dir, 'marker/docs'), { recursive: true });
    writeFileSync(join(dir, 'marker/docs/FEATURES.md'), 'Ordinary public text. Lead time is 3 days.\n');
    const clean = check(dir);
    if (clean.length) throw new Error(`clean tree flagged: ${clean.join('; ')}`);
    writeFileSync(join(dir, 'marker/docs/V04-RESEARCH.md'), 'x\n');
    mkdirSync(join(dir, 'marker/docs/efficiency9'));
    writeFileSync(join(dir, 'marker/docs/efficiency9/summary.json'), '{}\n');
    writeFileSync(join(dir, 'marker/docs/STATUS.md'), 'Remaining items are for the lead.\nIn progress (agent `plan`).\nInclude it in any new competitive brief.\n# Quality v0.3 handoff\nRaw evidence is stored below `$BETA_DATA_DIR/marker-bench/q`.\n');
    mkdirSync(join(dir, 'marker/apps/desktop'), { recursive: true });
    writeFileSync(join(dir, 'marker/apps/desktop/DESKTOP_REPORT.md'), 'x\n');
    // fix16c (C16-13, C16-28): the wording of agent environments and development rounds.
    mkdirSync(join(dir, 'marker/apps/web'), { recursive: true });
    writeFileSync(join(dir, 'marker/apps/web/UX.md'), 'x\n');
    writeFileSync(join(dir, 'marker/apps/web/README.md'), 'Install root workspaces with the assigned npm cache.\nnpm install --cache <assigned npm cache>\nSet `CARGO_BUILD_JOBS` for the shared machine.\n');
    writeFileSync(join(dir, 'marker/docs/FOLD.md'), '# Folded markers: round 0.7 (fold7)\nThis laptop is shared with other agents.\nChecks (worktree root).\nThe user explicitly authorized the run.\nAfter the `qa2` merge on `marker/nest2`.\nFixed in C15-11.\nCompare with the round-2 laptop.\n');
    mkdirSync(join(dir, 'marker/apps/site/data/benchmark'), { recursive: true });
    writeFileSync(join(dir, 'marker/apps/site/data/benchmark/run.json'), '{ "title": "Lectra (round-2 laptop)" }\n');
    // True sentences that must stay allowed.
    writeFileSync(join(dir, 'marker/docs/OK.md'), 'DXF round trips (round-trip check). Search round 0 keeps the seed. Log off when you leave a shared PC.\nThe user agent string. Codes are not assigned fabric meanings. Shape hashes are int64.\n');
    mkdirSync(join(dir, '.github/workflows'), { recursive: true });
    writeFileSync(join(dir, '.github/workflows/ci.yml'), 'run: npm ci\nrun: node marker/deploy/missing.mjs\nkey: hashFiles(\'marker/Cargo.lock\', \'pattern/Cargo.lock\')\n');
    const found = check(dir);
    if (!found.some(p => p.includes('requires missing file: pattern/Cargo.lock'))) throw Error('Missing second CI cache input was not detected');
    if (!found.some(p => p.includes('requires missing file: marker/deploy/missing.mjs'))) throw Error('Missing CI script was not detected');
    if (!found.some(p => p.includes('requires missing file: package-lock.json'))) throw Error('Missing CI lockfile was not detected');
    const want = ['V04-RESEARCH.md', 'efficiency9/', 'the lead', 'agent', 'competitor brief', 'handoff', 'private data folder', 'DESKTOP_REPORT.md',
      'marker/apps/web/UX.md', 'README.md:1: build advice', 'README.md:2: build advice', 'README.md:3: development machine', 'FOLD.md:1: development round', 'FOLD.md:1: development agent or round name',
      'FOLD.md:2: work split by agent', 'FOLD.md:3: development working copy', 'FOLD.md:4: internal process note', 'FOLD.md:5: development branch name', 'FOLD.md:6: internal review finding id',
      'FOLD.md:7: development round', 'run.json:1: development round'];
    for (const w of want) if (!found.some(f => f.includes(w))) throw new Error(`planted problem not found: ${w}\n${found.join('\n')}`);
    const wrong = found.filter(f => f.includes('docs/OK.md'));
    if (wrong.length) throw new Error(`true sentences were flagged:\n${wrong.join('\n')}`);
    writeFileSync(join(dir, 'package-lock.json'), JSON.stringify({packages:{'node_modules/private-link':{link:true,resolved:'../not-exported'},'node_modules/missing-link':{link:true,resolved:'missing-workspace'}}}));
    const links = check(dir);
    if (!links.some(p => p.includes('Workspace lock link leaves the export')) || !links.some(p => p.includes('Missing workspace manifest required by npm ci'))) throw Error('Invalid workspace lock links were accepted');
    console.log(`self-test PASS: a clean tree passes; ${found.length} planted problems found`);
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

// Run only as a script, so tools and tests can import the rules (fix16c).
const arg = process.argv[1] && /export-check\.mjs$/.test(process.argv[1]) ? process.argv[2] : undefined;
if (arg === '--self-test') selfTest();
else if (arg) {
  const problems = check(arg);
  for (const p of problems) console.log(p);
  console.log(problems.length ? `FAIL: ${problems.length} export checks failed` : 'PASS: export source evidence and file checks');
  process.exit(problems.length ? 1 : 0);
} else if (process.argv[1] && /export-check\.mjs$/.test(process.argv[1])) { console.error('Usage: node export-check.mjs <export-root> | --self-test'); process.exit(2); }
