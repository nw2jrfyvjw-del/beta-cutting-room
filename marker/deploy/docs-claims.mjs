import {verifyReadiness} from './checks/readiness-evidence.mjs';
// (No "#!" line: with Windows line endings it stops the test runner from loading this file; run it with node.)
// Check the facts that public documents state against the repository itself, and fail when they disagree.
// C14-21..26, C14-36, C14-55: documents named scripts that were not exported, menus that did not exist, a wrong number
// of WASM modules, private commits as the way to repeat a benchmark, and a download size typed in by hand.
//
//   node marker/deploy/docs-claims.mjs <root> [--tests <folder> | --source-only]   prints each problem; exit 1 if any
//   node marker/deploy/docs-claims.mjs --self-test                  proves the check finds planted wrong claims
//
// <root> is a public export (README.md at its root) or the development repository (the public README is then
// marker/docs/public-root/README.md). --tests reads vitest-pre.log, vitest.log, rust-marker.log and rust-pattern.log (the output of
// both `npm test` phases and the two `cargo test` runs of the README) and compares them with the release table.
// The CLI defaults to <root>/.claims; without evidence it fails. --source-only explicitly omits test totals.
//
// What is checked, in the current documents (historical release notes and reports keep the facts of their day):
//   paths      every repository path in backticks, links and website <code> exists (or is a build output);
//   scripts    `npm run <name> [-w <workspace>]` names a script of that package; `node <file>` exists;
//   crates     `cargo … -p <crate>` names a crate; `--example`/`--bin` exist;
//   commands   `beta-marker <command>` is a command of the CLI; a list of "every command" is the whole list;
//   binaries   `<tool> --help` names a binary that the source code builds;
//   versions   "BETA Cutting Room X.Y.Z", "version X.Y.Z" and package file names use the release version;
//   commits    no development commit hash is given as the way to repeat a result;
//   modules    "<N> WASM modules" matches the number of WASM build scripts;
//   sizes      app texts do not type a download size by hand (they use the measured {mb});
//   menus      FEATURES "Screen or menu" cells that start with a menu name name an item of that menu;
//   manual     (fix16c) the HTML user manual's menu paths exist, and it names the release version;
//   public     (fix16c) a path a document or the website's benchmark data names is one the public export keeps;
//   stale      (fix16c) no current document repeats a statement that was true before 1.0 and is false now;
//   tests      (--tests) the release notes' test counts match the test run.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, sep } from 'node:path';
import { tmpdir } from 'node:os';

const posix = p => p.split(sep).join('/');
const read = p => (existsSync(p) ? readFileSync(p, 'utf8') : null);
const first = (root, ...candidates) => candidates.map(c => join(root, c)).find(existsSync) ?? null;

/** Current public documents (relative to the root; the first existing candidate is used). */
function documents(root) {
  // In the development repository the public root files live in marker/docs/public-root (its README.md is the
  // monorepo's own); in a public export they are at the root.
  const dev = existsSync(join(root, 'marker/docs/public-root/README.md'));
  const docs = [
    dev ? ['marker/docs/public-root/README.md'] : ['README.md'], ['SECURITY.md', 'marker/SECURITY.md'],
    dev ? ['marker/docs/public-root/CONTRIBUTING.md'] : ['CONTRIBUTING.md'], ['marker/README.md'], ['marker/SECURITY.md'],
    ['marker/bench/public/README.md'], ['marker/deploy/checks/README.md'], ['marker/apps/web/README.md'],
  ];
  for (const name of ['FEATURES', 'FAQ', 'INSTALL', 'GETTING-STARTED', 'SELF-HOSTING', 'SHOP-MODE', 'JOB-DATABASE', 'JOB-API',
    'RELEASE-1.0.0', 'WHATS-NEW-1.0', 'ROADMAP', 'PRIVACY', 'benchmarks', 'INTERCHANGE-1.0', 'PLIES', 'BROWSER-CUTROOM-API',
    'BROWSER-EXPORT-API', 'QUICK-MARKER-API']) docs.push([`marker/docs/${name}.md`]);
  const out = [];
  for (const c of docs) { const f = first(root, ...c); if (f && !out.includes(f)) out.push(f); }
  const site = join(root, 'marker/apps/site/src');
  if (existsSync(join(site, 'pages'))) for (const n of readdirSync(join(site, 'pages'))) if (n.endsWith('.ts')) out.push(join(site, 'pages', n));
  for (const n of ['faq.ts', 'config.ts']) if (existsSync(join(site, n))) out.push(join(site, n));
  // fix16c (C16-29): the benchmark page links the "url" and "doc" paths of its data files.
  const data = join(root, 'marker/apps/site/data/benchmark');
  if (existsSync(data)) for (const n of readdirSync(data)) if (n.endsWith('.json')) out.push(join(data, n));
  return out;
}
/** fix16c (C16-12): the HTML documents of marker/docs (the user manual, also the app's Help screen) that the export
 * keeps. */
function manuals(root) {
  const dir = join(root, 'marker/docs'), ignored = exportIgnored(root);
  return existsSync(dir) ? readdirSync(dir).filter(n => n.endsWith('.html')).map(n => `marker/docs/${n}`).filter(r => !ignored.includes(r)) : [];
}
/** fix16c: statements that were true before 1.0 and are false now. A current document must not repeat them. */
const STALE = [
  { re: /IndexedDB journal first|compacts it into the snapshot/, why: 'the browser job database keeps one entry per record, written in one strict transaction (1.0)' },
  { re: /Non-loopback addresses require an access token|will not start on the network without one\./i, why: 'per-person sign-in (BETA_JOB_USERS) also lets the server listen on the network' },
  { re: /Help tab with the same information/, why: 'the app has a Help menu; Help › User manual is the same manual as the website' },
  { re: /written for version 0\.\d/i, why: 'a current document says it was written for an older version' },
  { re: /PDF human text font is ASCII|ASCII-limited|ASCII-only/i, why: 'tickets, stickers, lay sheets and marker PDFs print names in other scripts since 1.0' },
  { re: /loopback Rust server for native operations/, why: 'the browser runs the Rust engine as WASM; no local server is needed' },
  { re: /A workflow bar links the eight steps|Every control is at least 40 px high/, why: 'old web app layout' },
  { re: /\bFloor (→|›) (Orders and rolls|Spreading|Tracking|Re-cuts|Issue to sewing|Dashboard)/, why: 'there is no Floor menu: the screen is Cutting floor, with tabs' },
];


/** Build outputs that the README or Install steps make (not in a fresh clone). */
const OUTPUTS = [/\/tmp\//, /^(marker\/)?out(\/|$)/, /^target(\/|$)/, /^(marker\/)?packages\/marker-wasm\/pkg(\/|$)/, /^(marker\/)?apps\/(web|site)\/dist(\/|$)/, /node_modules/];
const PATH = /^(?:\.\.?\/)*(?:marker|pattern|docs|deploy|apps|crates|bench|packages|scripts|data|kit|research|\.github)\/[A-Za-z0-9_.@\/-]+$/;

function crateNames(root) {
  const names = new Map();
  const walk = (dir, depth) => {
    if (depth > 4 || !existsSync(dir)) return;
    for (const n of readdirSync(dir)) {
      if (['node_modules', 'target', '.git', 'out', 'dist', 'testdata'].includes(n)) continue;
      const p = join(dir, n);
      if (statSync(p).isDirectory()) { walk(p, depth + 1); continue; }
      if (n !== 'Cargo.toml') continue;
      const toml = readFileSync(p, 'utf8');
      const pkg = /\[package\][^[]*?\bname\s*=\s*"([^"]+)"/.exec(toml)?.[1];
      if (pkg) names.set(pkg, dirname(p));
    }
  };
  walk(join(root, 'marker'), 0); walk(join(root, 'pattern'), 0);
  return names;
}
function binaries(root, crates) {
  const out = new Set();
  for (const [name, dir] of crates) {
    const toml = readFileSync(join(dir, 'Cargo.toml'), 'utf8');
    for (const m of toml.matchAll(/\[\[bin\]\][^[]*?\bname\s*=\s*"([^"]+)"/g)) out.add(m[1]);
    if (existsSync(join(dir, 'src/main.rs'))) out.add(name);
    if (existsSync(join(dir, 'src/bin'))) for (const f of readdirSync(join(dir, 'src/bin'))) out.add(f.replace(/\.rs$/, ''));
  }
  return out;
}
/** The `beta-marker` commands: the variants of `enum Command` in the CLI, in kebab case. */
function cliCommands(root) {
  const main = read(join(root, 'marker/crates/beta-marker-cli/src/main.rs')) ?? '';
  const body = /enum Command\s*\{([\s\S]*?)\n\}/.exec(main)?.[1] ?? '';
  return new Set([...body.matchAll(/^\s*([A-Z][A-Za-z]+)\s*[({,]/gm)].map(m => m[1].replace(/([a-z])([A-Z])/g, '$1-$2').toLowerCase()));
}
function workspaces(root) {
  const out = new Map();
  const add = p => { const j = read(p); if (!j) return; try { const pkg = JSON.parse(j); out.set(pkg.name ?? '', { dir: dirname(p), scripts: pkg.scripts ?? {} }); } catch { /* not JSON */ } };
  add(join(root, 'package.json')); add(join(root, 'marker/docs/public-root/package.json'));
  for (const base of ['marker/apps', 'marker/packages', 'apps', 'packages']) {
    const d = join(root, base); if (!existsSync(d)) continue;
    for (const n of readdirSync(d)) add(join(d, n, 'package.json'));
  }
  return out;
}
/** Command labels of each menu, read from the app shell (addCommands and screenCmd). */
function menus(root) {
  const shell = read(join(root, 'marker/apps/web/src/shell.ts')) ?? '';
  const out = new Map();
  const add = (menu, label) => { if (!out.has(menu)) out.set(menu, new Set()); out.get(menu).add(label.replace(/…$/, '').trim()); };
  for (const m of shell.matchAll(/label: '([^']+)', menu: '(\w+)'/g)) add(m[2], m[1]);
  for (const m of shell.matchAll(/screenCmd\([^,]+, '[\w.]+', (?:staticMode\(\) \? '[^']+' : )?'([^']+)', '(\w+)'/g)) add(m[2], m[1]);
  for (const m of shell.matchAll(/exportCmd\('\w+', '([^']+)'\)/g)) add('file', m[1]);
  if (out.has('file')) out.get('file').add('Export marker');
  for (const m of shell.matchAll(/submenu: '([^']+)'/g)) add('file', m[1]);
  return out;
}

/** fix15a (C15-11): every Markdown file the public export has. In a development tree: marker/ and pattern/ without
 * the files their .gitattributes leave out, plus the public root files kept in marker/docs/public-root. */
/** Paths (relative to the root) that marker/.gitattributes and pattern/.gitattributes leave out of the export. */
function exportIgnored(root) {
  const ignored = [];
  for (const base of ['marker', 'pattern']) {
    const t = read(join(root, base, '.gitattributes')); if (!t) continue;
    for (const line of t.split('\n')) { const m = /^(\S+)\s+export-ignore/.exec(line.trim()); if (m) ignored.push(`${base}/${m[1].replace(/\/\*\*$/, '')}`); }
  }
  return ignored;
}
function exportedMarkdown(root) {
  const ignored = exportIgnored(root);
  const skip = new Set(['node_modules', '.git', 'target', 'dist', 'out', 'vendor', 'pkg']);
  const out = [];
  const walk = dir => {
    if (!existsSync(dir)) return;
    for (const name of readdirSync(dir)) {
      if (skip.has(name)) continue;
      const full = join(dir, name), rel = posix(relative(root, full));
      if (ignored.some(p => rel === p || rel.startsWith(`${p}/`))) continue;
      if (statSync(full).isDirectory()) walk(full); else if (name.endsWith('.md')) out.push(full);
    }
  };
  walk(join(root, 'marker')); walk(join(root, 'pattern'));
  const publicRoot = join(root, 'marker/docs/public-root');
  const rootDir = existsSync(publicRoot) ? publicRoot : root;
  // The root Markdown files public-export.sh writes.
  for (const name of ['README.md', 'CONTRIBUTING.md', 'CODE_OF_CONDUCT.md']) if (existsSync(join(rootDir, name))) out.push(join(rootDir, name));
  return out;
}
/** Words people may take for a menu of the app, which has none of that name. */
const NOT_MENUS = ['Server', 'Settings', 'Admin', 'Preferences', 'Options', 'Window', 'Account'];
/** Dated and historical records keep the menu names of their day. */
const HISTORICAL = /RELEASE-0\.|WHATS-NEW-0\.|CHANGELOG|-20\d\d-\d\d-\d\d|PLATFORM-0\.|PRODUCTION-0\.|CUTTING-ROOM-STATUS|\/PLAN\.md$|\/UX\.md$|\/bench\/|\/crates\/|\/testdata\//;

export function check(root, { tests, readiness = true } = {}) {
  const problems = [];
  const say = (file, line, text) => problems.push(`${posix(relative(root, file))}:${line}: ${text}`);
  const crates = crateNames(root), bins = binaries(root, crates), commands = cliCommands(root), packages = workspaces(root);
  const version = JSON.parse(read(join(root, 'marker/apps/web/package.json')) ?? '{}').version;
  const wasmScripts = [join(root, 'marker/packages/marker-wasm/scripts'), join(root, 'marker/apps/web/scripts')]
    .flatMap(d => (existsSync(d) ? readdirSync(d).filter(n => /^build-.*wasm.*\.mjs$/.test(n)) : []));
  const artifactRegistry=read(join(root,'marker/deploy/wasm-artifacts.json'));
  const wasmCount=artifactRegistry?JSON.parse(artifactRegistry).length:wasmScripts.length;
  const menuItems = menus(root);
  const ignored = exportIgnored(root);
  const MENU = { File: 'file', Edit: 'edit', View: 'view', Job: 'job', Marker: 'marker', Cutting: 'cutting', Tools: 'tools', Help: 'help' };

  for (const file of documents(root)) {
    const text = readFileSync(file, 'utf8');
    const lines = text.split('\n');
    const isSite = file.endsWith('.ts');
    const dir = dirname(file);
    // The public root files of a development repository (docs/images, .github) are in marker/docs/public-root.
    const publicRoot = join(root, 'marker/docs/public-root');
    const exists = p => {
      const clean = p.replace(/^\.\//, '').replace(/[#?].*$/, '').replace(/\/$/, '');
      if (OUTPUTS.some(r => r.test(clean.replace(/^(\.\.\/)+/, '')))) return true;
      const bases = [root, join(root, 'marker'), dir, join(root, 'marker/apps/web'), join(root, 'pattern')];
      // fix16c (C16-29): a file the export leaves out is not in the public repository.
      const isPublic = full => { const rel = posix(relative(root, full)); return !ignored.some(q => rel === q || rel.startsWith(`${q}/`)); };
      if (bases.some(b => existsSync(join(b, clean)) && isPublic(join(b, clean)))) return true;
      if (!existsSync(publicRoot)) return false;
      return bases.some(b => { const rel = posix(relative(root, join(b, clean))); return !rel.startsWith('..') && existsSync(join(publicRoot, rel)); });
    };
    lines.forEach((line, i) => {
      const n = i + 1;
      // Paths: backtick spans, Markdown link targets, website <code> and docRef/repoLink strings.
      const spans = [...line.matchAll(/`([^`\s]+)`/g), ...line.matchAll(/\]\(([^)\s#]+)(?:#[^)]*)?\)/g),
        ...(isSite ? [...line.matchAll(/<code>([^<\s]+)<\/code>/g), ...line.matchAll(/(?:docRef|repoLink)\('([^']+)'/g)] : []),
        ...(file.endsWith('.json') ? [...line.matchAll(/"(?:url|doc)":\s*"([^"\s]+)"/g)] : [])].map(m => m[1]);
      for (const s of spans) {
        if (/[<>*{}$]|\.\.\.|…|^https?:/.test(s) || !PATH.test(s)) continue;
        if (!exists(s)) say(file, n, `names a path that is not in the repository: ${s}`);
      }
      // node <file>
      for (const m of line.matchAll(/\bnode (?:--[\w-]+ )*((?:\.{1,2}\/)?[\w./-]+\.(?:m?js|ts))/g)) if (!exists(m[1])) say(file, n, `runs a script that is not in the repository: node ${m[1]}`);
      // npm run <script> [-w <workspace>]
      for (const m of line.matchAll(/\bnpm run ([\w:.-]+)(?: (?:-w|--workspace) (@?[\w/.-]+))?/g)) {
        const ws = m[2] ? packages.get(m[2]) : packages.get('project-beta') ?? packages.get('') ?? [...packages.values()][0];
        if (m[2] && !packages.has(m[2])) say(file, n, `npm workspace not found: ${m[2]}`);
        else if (ws && !Object.hasOwn(ws.scripts, m[1]) && !(!m[2] && [...packages.values()].some(p => p.dir === root && Object.hasOwn(p.scripts, m[1])))) say(file, n, `npm script not found: npm run ${m[1]}${m[2] ? ` -w ${m[2]}` : ''}`);
      }
      // cargo … -p <crate> [--example <x>] [--bin <x>]
      for (const m of line.matchAll(/\bcargo [^`\n;&|]*?-p ([\w-]+)([^`\n;&|]*)/g)) {
        if (!crates.has(m[1])) { say(file, n, `cargo package not found: -p ${m[1]}`); continue; }
        const ex = /--example ([\w-]+)/.exec(m[2])?.[1];
        if (ex && !existsSync(join(crates.get(m[1]), 'examples', `${ex}.rs`)) && !existsSync(join(crates.get(m[1]), 'examples', ex))) say(file, n, `cargo example not found: ${m[1]} --example ${ex}`);
        const bin = /--bin ([\w-]+)/.exec(m[2])?.[1];
        if (bin && !bins.has(bin)) say(file, n, `cargo binary not found: --bin ${bin}`);
      }
      // beta-marker <command>
      for (const m of line.matchAll(/\bbeta-marker (?!--)([a-z][\w-]*)/g)) if (!commands.has(m[1]) && !['cli', 'web', 'site', 'wasm', 'desktop', 'core', 'api', 'serve.'].includes(m[1])) say(file, n, `beta-marker has no command "${m[1]}"`);
      // "every command: a, b and c" is the whole list.
      const every = /every command[^:]*:\s*([a-z, -]+?(?: and [a-z-]+))\b/i.exec(line.replace(/<[^>]+>/g, ''));
      if (every && commands.size) {
        const listed = new Set(every[1].split(/,\s*|\s+and\s+/).map(s => s.trim()).filter(Boolean));
        const missing = [...commands].filter(c => !listed.has(c)), extra = [...listed].filter(c => !commands.has(c));
        if (missing.length || extra.length) say(file, n, `"every command" list differs from the CLI: missing ${missing.join(', ') || '-'}; not a command ${extra.join(', ') || '-'}`);
      }
      // <tool> --help names a binary.
      for (const m of line.matchAll(/\b(beta-[\w-]+) --help\b/g)) if (!bins.has(m[1])) say(file, n, `no binary named ${m[1]}`);
      // Versions of the current release.
      if (version) for (const m of line.matchAll(/\b(?:BETA Cutting Room|[Vv]ersion|Cutting-Room_)[ _]?v?(\d+\.\d+\.\d+)\b/g)) {
        const historical = /RELEASE-0|WHATS-NEW-0|0\.[4-9]\.0 (and|or)|\b(earlier|older|previous|historical|since)\b/i.test(line);
        if (m[1] !== version && !historical && /^1\./.test(m[1])) say(file, n, `version ${m[1]} is not the release version ${version}`);
      }
      // Development commits given as the way to repeat something.
      for (const m of line.matchAll(/`([0-9a-f]{7,40})`/g)) if (/[a-f]/.test(m[1]) && /\d/.test(m[1])) say(file, n, `names a development commit (${m[1]}); the public repository has release tags only`);
      if (/\b(?:checkout|commit) [0-9a-f]{7,40}\b/.test(line)) say(file, n, 'names a development commit; use a release tag');
      // Number of WASM modules.
      const words = { one: 1, two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7 };
      for (const m of line.matchAll(/\b(one|two|three|four|five|six|seven|\d)\s+WASM (?:modules|files)\b/gi)) {
        const k = /\d/.test(m[1]) ? Number(m[1]) : words[m[1].toLowerCase()];
        if (wasmCount && k !== wasmCount) say(file, n, `says ${m[1]} WASM files; the build has ${wasmCount}`);
      }
      // FEATURES: menu names.
      if (/FEATURES\.md$/.test(file) && /^\|/.test(line)) {
        const cells = line.split('|').map(c => c.trim()).filter(Boolean);
        const where = cells[1] ?? '';
        if (/More tools|Cutting floor →/.test(where)) say(file, n, `names a menu or screen that does not exist: ${where}`);
        for (const part of where.split(/;|\//)) {
          const steps = part.split(/→|›/).map(s => s.trim()).filter(Boolean);
          const menu = MENU[steps[0]];
          if (!menu || steps.length < 2 || !menuItems.has(menu)) continue;
          const item = steps[1].replace(/…$/, '').replace(/\s*\(Ctrl.*$/, '').trim();
          if (![...menuItems.get(menu)].some(l => l === item || l.startsWith(item) || item.startsWith(l))) say(file, n, `${steps[0]} menu has no item "${item}"`);
        }
      }
    });
  }
  // fix15a (C15-11): menu paths ("Tools › Order and roll import") in every exported Markdown file name a menu the app
  // has, and (outside dated records) an item of that menu.
  for (const file of exportedMarkdown(root)) {
    const rel = posix(relative(root, file));
    if (/FEATURES\.md$/.test(rel)) continue; // checked above, cell by cell
    const text = (read(file) ?? '').replace(/```[\s\S]*?```/g, m => m.replace(/[^\n]/g, ' '));
    text.split('\n').forEach((line, i) => {
      // (\x60 is a backtick: a literal one here confuses the module scanner of the test runner.)
      for (const m of line.matchAll(/\b([A-Z][a-z]+)\s*(?:›|→)\s*([A-Z][^›→|.,;:)"\x60*\]]*)/g)) {
        const before = line.slice(0, m.index).trimEnd();
        if (/[›→>]$/.test(before)) continue; // a step inside a longer path, not a menu
        const first = m[1], item = m[2].replace(/…$/, '').trim();
        if (NOT_MENUS.includes(first)) { say(file, i + 1, `names a menu the app does not have: ${first} › ${item}`); continue; }
        const menu = MENU[first];
        if (!menu || !menuItems.has(menu) || HISTORICAL.test(`/${rel}`)) continue;
        if (![...menuItems.get(menu)].some(l => l === item || l.startsWith(item) || item.startsWith(l))) say(file, i + 1, `${first} menu has no item "${item}"`);
      }
    });
  }
  // fix16c (C16-12): the HTML user manual names menus the app has, and the release version.
  const menuPath = (file, line, n, historical) => {
    for (const m of line.matchAll(/\b([A-Z][a-z]+)\s*(?:›|→)\s*([A-Z][^›→|.,;:)"\x60*\]]*)/g)) {
      const before = line.slice(0, m.index).trimEnd();
      if (/[›→>]$/.test(before)) continue;
      const first = m[1], item = m[2].replace(/…$/, '').trim();
      if (NOT_MENUS.includes(first)) { say(file, n, `names a menu the app does not have: ${first} › ${item}`); continue; }
      if (historical) continue;
      if (first === 'Floor') { say(file, n, `names a menu the app does not have: ${first} › ${item} (the screen is Cutting floor)`); continue; }
      const menu = MENU[first];
      if (!menu || !menuItems.has(menu)) continue;
      if (![...menuItems.get(menu)].some(l => l === item || l.startsWith(item) || item.startsWith(l))) say(file, n, `${first} menu has no item "${item}"`);
    }
  };
  const plain = html => html.replace(/<style[\s\S]*?<\/style>/g, m => m.replace(/[^\n]/g, ' ')).replace(/<[^>]+>/g, '').replace(/&amp;/g, '&').replace(/&nbsp;/g, ' ');
  for (const rel of manuals(root)) {
    const f = join(root, rel), t = read(f); if (t === null) continue;
    plain(t).split('\n').forEach((line, i) => menuPath(f, line, i + 1, false));
    const v = /<meta name="beta-version" content="([^"]+)"/.exec(t)?.[1];
    if (version && v !== version) say(f, 1, `the manual is for version ${v ?? '(none named)'}; the release is ${version}`);
  }
  const current = [...documents(root), ...exportedMarkdown(root).filter(f => !HISTORICAL.test(`/${posix(relative(root, f))}`)), ...manuals(root).map(r => join(root, r))];
  for (const f of new Set(current)) {
    (read(f) ?? '').split('\n').forEach((line, i) => { for (const st of STALE) if (st.re.test(line)) say(f, i + 1, `states what is no longer true: ${st.why}`); });
    const rel=posix(relative(root,f));
    if(!rel.endsWith('RELEASE-1.0.0.md')&&!HISTORICAL.test('/'+rel))
      (read(f)??'').split('\n').forEach((line,i)=>{if(/(?:\bVitest\b|cargo test[^\n]*workspace|(?:marker|pattern)[^\n]*workspace)[^\n]*\b\d+ (?:passed|tests)\b/i.test(line))say(f,i+1,'Publish current suite totals only in the release table, where same-run logs verify them');});
  }
  // Download sizes in app texts are measured at build time ({mb}), never typed.
  for (const rel of ['marker/apps/web/src/tour/locales/en.json', 'marker/apps/web/src/shop/locales/en.json']) {
    const f = join(root, rel), t = read(f); if (!t) continue;
    t.split('\n').forEach((line, i) => { if (/downloads? about \d/.test(line)) say(f, i + 1, 'types a download size by hand; use the measured {mb}'); });
  }
  // Versions agree across package and crate manifests.
  const cargo = read(join(root, 'marker/Cargo.toml')) ?? '';
  const crateVersion = /\[workspace\.package\][^[]*?version\s*=\s*"([^"]+)"/.exec(cargo)?.[1];
  if (version && crateVersion && crateVersion !== version) problems.push(`marker/Cargo.toml: workspace version ${crateVersion} differs from the app ${version}`);
  // Test counts of the release notes against a test run.
  if (tests) {
    const notes = read(join(root, 'marker/docs/RELEASE-1.0.0.md')) ?? '';
    const row = label => notes.split('\n').find(l => l.startsWith(`| ${label} |`)) ?? '';
    const vitest = read(join(tests, 'vitest.log')), rm = read(join(tests, 'rust-marker.log')), rp = read(join(tests, 'rust-pattern.log'));
    const cargoSum = log => { let p = 0, ig = 0; for (const m of (log ?? '').matchAll(/test result: \w+\. (\d+) passed; \d+ failed; (\d+) ignored/g)) { p += Number(m[1]); ig += Number(m[2]); } return { p, ig }; };
    const strip = s => (s ?? '').replace(/\x1b\[[0-9;]*m/g, '');
    for (const name of ['vitest-pre.log', 'vitest.log', 'rust-marker.log', 'rust-pattern.log']) {
      const log = read(join(tests, name));
      if (!log) problems.push(`Missing same-run test evidence: ${name}`);
      else if (/test result: \w+\. \d+ passed; [1-9]\d* failed|Tests[^\n]*\b[1-9]\d* failed/.test(strip(log))) problems.push(`${name} reports failed tests`);
    }
    const pre = strip(read(join(tests, 'vitest-pre.log')));
    const prePassed = /Tests\s+(\d+) passed/.exec(pre)?.[1];
    const preClaim = /(\d+) passed, (\d+) skipped/.exec(row('Vitest before the WASM build'));
    const preSkipped = /Tests[^\n]*?(\d+) skipped/.exec(pre)?.[1] ?? '0';
    if (!preClaim || preClaim[1] !== prePassed || preClaim[2] !== preSkipped) problems.push('RELEASE-1.0.0 pre-WASM Vitest count differs from this run');
    if (vitest) {
      const v = strip(vitest), tp = /Tests\s+(\d+) passed/.exec(v)?.[1], tf = /Test Files\s+(\d+) passed/.exec(v)?.[1];
      const claim = /(\d+) passed in (\d+) files/.exec(row('Vitest'));
      const skipped = /Tests[^\n]*?(\d+) skipped/.exec(v)?.[1] ?? '0';
      const claimedSkipped = /, (\d+) skipped/.exec(row('Vitest'))?.[1] ?? '0';
      if (skipped !== claimedSkipped) problems.push('RELEASE-1.0.0 post-WASM skipped total differs from this run');
      if (!claim || claim[1] !== tp || claim[2] !== tf) problems.push(`RELEASE-1.0.0 Vitest row says ${claim ? `${claim[1]} passed in ${claim[2]} files` : 'nothing'}; the run had ${tp} passed in ${tf} files`);
    }
    if (rm) {
      const { p, ig } = cargoSum(strip(rm)), claim = /(\d+) passed, (\d+) declared ignores/.exec(row('Rust, marker workspace'));
      if (!claim || Number(claim[1]) !== p || Number(claim[2]) !== ig) problems.push(`RELEASE-1.0.0 marker Rust row says ${claim ? `${claim[1]} passed, ${claim[2]} ignored` : 'nothing'}; the run had ${p} passed, ${ig} ignored`);
    }
    if (rp) {
      const { p } = cargoSum(strip(rp)), claim = /(\d+) passed/.exec(row('Rust, pattern workspace'));
      if (!claim || Number(claim[1]) !== p) problems.push(`RELEASE-1.0.0 pattern Rust row says ${claim ? claim[1] : 'nothing'} passed; the run had ${p}`);
    }
  }
  if(readiness)problems.push(...verifyReadiness(root));
  return problems;
}

function selfTest() {
  const dir = mkdtempSync(join(tmpdir(), 'beta-docs-claims-'));
  const put = (p, t) => { mkdirSync(dirname(join(dir, p)), { recursive: true }); writeFileSync(join(dir, p), t); };
  try {
    put('marker/apps/web/package.json', JSON.stringify({ name: '@beta/marker-web', version: '1.0.0', scripts: { 'build:static': 'x' } }));
    put('package.json', JSON.stringify({ name: 'root', scripts: { test: 'vitest' } }));
    put('marker/Cargo.toml', '[workspace.package]\nversion = "1.0.0"\n');
    put('marker/crates/beta-marker-cli/Cargo.toml', '[package]\nname = "beta-marker-cli"\n[[bin]]\nname = "beta-marker"\n');
    put('marker/crates/beta-marker-cli/src/main.rs', 'enum Command {\n    Import(a),\n    Serve(b),\n    Queue(c),\n}\n');
    put('marker/packages/marker-wasm/scripts/build-wasm.mjs', ''); put('marker/apps/web/scripts/build-floor-wasm.mjs', '');
    put('marker/deploy/checks/csrf-check.mjs', '');
    put('marker/apps/web/src/shell.ts', "{ id: 'x', label: 'Open sample factory', menu: 'file' }\nscreenCmd(1, 'go.plan', 'Cut plan', 'cutting')\n");
    put('README.md', 'Run `npm run build:static -w @beta/marker-web` and `node marker/deploy/checks/csrf-check.mjs`. BETA Cutting Room 1.0.0. Two WASM modules.\n');
    const clean = check(dir);
    if (clean.length) throw new Error(`clean tree flagged:\n${clean.join('\n')}`);
    put('marker/docs/FEATURES.md', '| Plan | More tools → Cut plan |\n| Open | File → Open the moon |\n| Plan | Cutting → Cut plan |\n');
    put('SECURITY.md', 'Run `node deploy/critic/csrf-check.mjs` and `npm run build:nothing`. BETA Cutting Room 1.0.1 on commit `a2d5de2`. Run `beta-marker frobnicate` or `beta-pattern --help`. All three WASM modules. Run `beta-marker --help` to see every command: import and serve.\n');
    put('marker/apps/web/src/tour/locales/en.json', '{ "x": "The first time it downloads about 2.4 MB." }\n');
    // fix15a (C15-11): a menu path in any exported Markdown file.
    put('marker/docs/JOB-API.md', 'An admin adds them in the app (Server › Users). Open it with File › Open sample factory.\n');
    put('marker/crates/x/README.md', 'Use Help › Fly to the moon.\n');
    // fix16c.
    put('marker/docs/USER-MANUAL.html', '<meta name="beta-version" content="0.4.0">\n<p>Open <b>Cutting › Make soup</b>.</p>\n');
    put('marker/docs/SHOP-MODE.md', 'Every acknowledged edit is saved in an IndexedDB journal first.\nOpen Floor → Tracking.\n');
    put('marker/.gitattributes', 'docs/SECRET.md export-ignore\n');
    put('marker/docs/SECRET.md', 'x\n');
    put('marker/apps/site/data/benchmark/run.json', '{ "doc": "marker/docs/SECRET.md" }\n');
    const found = check(dir);
    const want = ['Cutting menu has no item "Make soup"', 'the manual is for version 0.4.0', 'one entry per record', 'there is no Floor menu', 'path that is not in the repository: marker/docs/SECRET.md',
      'More tools', 'Open the moon', 'deploy/critic/csrf-check.mjs', 'build:nothing', '1.0.1', 'a2d5de2', 'frobnicate', 'beta-pattern', 'three WASM', 'missing queue', 'download size', 'menu the app does not have: Server › Users'];
    for (const w of want) if (!found.some(f => f.includes(w))) throw new Error(`planted wrong claim not found: ${w}\n${found.join('\n')}`);
    if (found.some(f => f.includes('Cutting menu has no item "Cut plan"'))) throw new Error('a true menu item was flagged');
    if (found.some(f => f.includes('Open sample factory') || f.includes('Fly to the moon'))) throw new Error('a true menu path or a dated crate note was flagged');
    // Test counts.
    put('marker/docs/FAQ.md','Vitest: 999 passed.');
    if(!check(dir).some(f=>f.includes('Publish current suite totals only in the release table')))throw Error('A second published suite count bypassed the evidence table');
    put('marker/docs/FAQ.md','Current counts are in RELEASE-1.0.0.md.');
    put('marker/docs/RELEASE-1.0.0.md', '| Vitest | x | 10 passed in 2 files |\n| Rust, marker workspace | x | 5 passed, 1 declared ignores |\n| Rust, pattern workspace | x | 3 passed |\n');
    put('logs/vitest-pre.log', ' Tests 9 passed | 2 skipped\n');
    put('logs/vitest.log', ' Test Files  2 passed (2)\n      Tests  11 passed (11)\n');
    put('logs/rust-marker.log', 'test result: ok. 5 passed; 0 failed; 1 ignored; 0 measured\n');
    put('logs/rust-pattern.log', 'test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured\n');
    const counts = check(dir, { tests: join(dir, 'logs') });
    if (!counts.some(f => f.includes('pre-WASM'))) throw Error('Stale pre-WASM claim passed');
    put('logs/rust-marker.log', 'test result: ok. 6 passed; 0 failed; 1 ignored; 0 measured\n');
    put('logs/rust-pattern.log', 'test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured\n');
    const stale = check(dir, { tests: join(dir, 'logs') });
    if (!stale.some(f => f.includes('marker Rust row')) || !stale.some(f => f.includes('pattern Rust row'))) throw Error('Stale native totals passed');
    put('logs/rust-marker.log', 'test result: FAILED. 5 passed; 1 failed; 1 ignored; 0 measured\n');
    if (!check(dir, { tests: join(dir, 'logs') }).some(f => f.includes('rust-marker.log reports failed tests'))) throw Error('A failed run with matching pass totals was accepted');
    rmSync(join(dir, 'logs/vitest-pre.log'));
    if (!check(dir, { tests: join(dir, 'logs') }).some(f => f.includes('Missing same-run'))) throw Error('Missing evidence passed');
    if (!counts.some(f => f.includes('Vitest row says 10 passed')) || counts.some(f => /marker Rust row|pattern Rust row/.test(f))) throw new Error(`test count check wrong:\n${counts.join('\n')}`);
    console.log(`docs-claims self-test: PASS (${found.length} planted problems found, test counts compared)`);
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

if (process.argv[1] && process.argv[1].endsWith('docs-claims.mjs')) {
  const args = process.argv.slice(2);
  if (args[0] === '--self-test') { selfTest(); process.exit(0); }
  const root = args[0];
  if (!root) { console.error('Usage: node docs-claims.mjs <root> [--tests <folder> | --source-only] | --self-test'); process.exit(2); }
  const t = args.indexOf('--tests');
  const evidence = t >= 0 ? args[t + 1] : existsSync(join(root, '.claims')) ? join(root, '.claims') : undefined;
  const sourceOnly = args.includes('--source-only');
  const problems = check(root, { tests: sourceOnly ? undefined : evidence, readiness: !sourceOnly });
  if (!sourceOnly && !evidence && existsSync(join(root, 'marker/docs/RELEASE-1.0.0.md'))) problems.push('Test evidence required: run clean-clone-check.sh --full or supply --tests; --source-only checks source claims only');
  for (const p of problems) console.log(p);
  console.log(problems.length ? `FAIL: ${problems.length} document claims differ from the repository` : (!sourceOnly && evidence ? 'PASS: source claims and all four test totals match this run' : 'PASS: source claims match; test totals and measured readiness NOT checked (use --tests with same-run logs)'));
  process.exit(problems.length ? 1 : 0);
}
