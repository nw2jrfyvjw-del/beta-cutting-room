import { finalizeAssets } from './scripts/finalize-assets.mjs';
import { defineConfig } from 'vite';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { gzipSync } from 'node:zlib';
const pkg = fileURLToPath(new URL('../../packages/marker-wasm/pkg/', import.meta.url));
const base = process.env.BETA_WEB_BASE || './';
if (base !== './' && (!base.startsWith('/') || base.startsWith('//') || !base.endsWith('/'))) {
  throw new Error('BETA_WEB_BASE must be ./ or a same-origin path ending in /.');
}
/** C14-36: the compressed download of each engine (JavaScript + WASM), measured from the built files, in MB with one
 * decimal. The tour and Shop say these numbers; they were typed in by hand and went stale (2.4 MB said, 9.2 MB loaded). */
function downloadMb(): Record<string, number> {
  const mb = (names: string[]) => Math.round(names.reduce((n, f) => n + (existsSync(join(pkg, f)) ? gzipSync(readFileSync(join(pkg, f))).length : 0), 0) / 1e5) / 10;
  const engine = (name: string) => mb([`${name}.js`, `${name}_bg.wasm`]);
  const out: Record<string, number> = { pattern: engine('beta_pattern_wasm'), marker: engine('beta_marker_wasm'), cutroom: engine('beta_marker_cutroom_wasm'), floor: engine('beta_marker_floor'), jobdb: engine('beta_marker_jobdb'), jobdbStartup: engine('beta_marker_jobdb_startup') };
  out.all = Math.round(Object.values(out).reduce((a, b) => a + b, 0) * 10) / 10;
  return out;
}
/** Content addresses prevent a cached or half-deployed engine from being mixed with another build. */
function engineAssets() {
  const names: Record<string,string>={},sizes:Record<string,number>={},files:Array<{fileName:string;source:Buffer}>=[];
  if(!existsSync(pkg))return {names,sizes,files};
  const registry=JSON.parse(readFileSync(fileURLToPath(new URL('../../deploy/wasm-artifacts.json',import.meta.url)),'utf8')) as string[];
  const inputs=registry.flatMap(name=>[name+'.js',name+'_bg.wasm']).filter(name=>existsSync(join(pkg,name)));
  for(const name of inputs.filter(n=>n.endsWith('.wasm'))){const bytes=readFileSync(join(pkg,name)),hash=createHash('sha256').update(bytes).digest('hex').slice(0,16);names[name]=name.replace(/\.wasm$/,`-${hash}.wasm`);sizes[name]=bytes.length;files.push({fileName:'wasm/'+names[name],source:bytes});}
  for(const name of inputs.filter(n=>n.endsWith('.js'))){let source=readFileSync(join(pkg,name),'utf8');for(const [plain,hashed]of Object.entries(names))source=source.replaceAll(plain,hashed);const bytes=Buffer.from(source),hash=createHash('sha256').update(bytes).digest('hex').slice(0,16);names[name]=name.replace(/\.js$/,`-${hash}.js`);sizes[name]=bytes.length;files.push({fileName:'wasm/'+names[name],source:bytes});}
  return {names,sizes,files};
}
const engines=engineAssets();
const startupWorkers=new Set<string>();

type Item = { type: 'chunk'; name: string; moduleIds?: string[]; code: string; isEntry: boolean; facadeModuleId: string | null; imports: string[]; dynamicImports: string[]; viteMetadata?: { importedCss: Set<string>; importedAssets: Set<string> } } | { type: 'asset'; source: string | Uint8Array };
/** Files Small shop mode can use: the entry, everything reachable from src/shop/shop.ts, and any built file whose
 * name appears in that code (workers, WASM engines, the sample photo), plus public files. Never the factory chunk. */
function shopFiles(bundle: Record<string, unknown>, all: string[]): string[] {
  const items = bundle as Record<string, Item>;
  const start = Object.keys(items).filter(f => { const c = items[f]!; return c.type === 'chunk' && (c.isEntry || c.name === 'shop'); });
  if (start.length < 2) return [];
  const factory = Object.keys(items).find(f => { const c = items[f]!; return c.type === 'chunk' && c.name === 'factory'; });
  const out = new Set<string>(), queue = [...start];
  const names = Object.keys(items);
  while (queue.length) {
    const f = queue.pop()!;
    if (out.has(f) || f === factory || !items[f]) continue;
    out.add(f);
    const c = items[f]!;
    let text = '';
    if (c.type === 'chunk') {
      text = c.code;
      // The entry only names the factory chunk to import it on demand; do not follow that.
      queue.push(...c.imports, ...c.dynamicImports.filter(d => d !== factory));
      for (const css of c.viteMetadata?.importedCss ?? []) queue.push(css);
      for (const asset of c.viteMetadata?.importedAssets ?? []) queue.push(asset);
    } else if (typeof c.source === 'string') text = c.source;
    else if (/\.js$/.test(f)) text = new TextDecoder().decode(c.source);
    if (!text) continue;
    for (const n of names) { const base = n.split('/').pop()!; if (!out.has(n) && n !== factory && text.includes(base)) queue.push(n); }
    for (const engine of ['beta_marker_wasm', 'beta_pattern_wasm', 'beta_marker_cutroom_wasm']) if (text.includes(`${engine}.js`)) { queue.push(`wasm/${engine}.js`, `wasm/${engine}_bg.wasm`); }
  }
  const publicFiles = all.filter(f => !items[f] || f === 'index.html');
  return [...new Set([...out, ...publicFiles])].filter(f => all.includes(f) && !/\.map$/.test(f)).sort();
}
/** Returning visitors: start the chosen mode's chunk with the page, not after the entry
 * script has run. The rule matches src/shop/mode.ts startMode. */
function modePreload(): { name: string; enforce: 'post'; configResolved(c: { base: string }): void; transformIndexHtml: { order: 'post'; handler(html: string, ctx: { bundle?: Record<string, unknown> }): string } } {
  let base = './';
  return {
    name: 'mode-preload', enforce: 'post',
    configResolved(c) { base = c.base; },
    transformIndexHtml: { order: 'post', handler(html, ctx) {
      if (!ctx.bundle) return html;
      const items = ctx.bundle as Record<string, Item>;
      const find = (name: string) => Object.keys(items).find(f => { const c = items[f]!; return c.type === 'chunk' && c.name === name && !c.isEntry; });
      const deps = (f: string | undefined): string[] => {
        if (!f) return [];
        const c = items[f]!; if (c.type !== 'chunk') return [];
        return [f, ...c.imports.filter(i => !(items[i] as { isEntry?: boolean })?.isEntry), ...(c.viteMetadata ? [...c.viteMetadata.importedCss] : [])].map(x => base + x);
      };
      const map = { shop: deps(find('shop')), factory: deps(find('factory')) };
      if (!map.shop.length && !map.factory.length) return html;
      const core=['beta_marker_jobdb_startup.js','beta_marker_jobdb_startup_bg.wasm'].map(n=>engines.names[n]).filter(Boolean).map(n=>base+'wasm/'+n);
      const script = `<script>(function(){var m=${JSON.stringify(map)},core=${JSON.stringify(core)},s=null;function preload(d){if(!m[d])return;var urls=m[d].concat(d==='factory'&&!document.querySelector('meta[name="beta-server"]')?core:[]);urls.forEach(function(u){if(document.querySelector('link[href="'+u+'"]'))return;var k=document.createElement('link');if(/\\.css$/.test(u)){k.rel='preload';k.as='style'}else if(/\\.wasm$/.test(u)){k.rel='preload';k.as='fetch';k.type='application/wasm'}else{k.rel='modulepreload'}k.crossOrigin='';k.href=u;document.head.appendChild(k)})}window.__betaPreloadFactory=function(){preload('factory')};try{s=localStorage.getItem('beta-mode')}catch(e){}var h=location.hash,a=/[?&]mode=(shop|factory)\\b/.exec(location.search),d=a?a[1]:/^#\\/shop(\\/|$)/.test(h)?'shop':h&&h!=='#'&&h!=='#/'?'factory':s;if(d)preload(d)})();</script>`;

      // Before the entry script and its stylesheet: an inline script after a stylesheet waits for that stylesheet.
      const at = html.indexOf('<script type="module"');
      return at < 0 ? html.replace('</head>', `${script}</head>`) : html.slice(0, at) + script + html.slice(at);
    } },
  };
}
// Generated files stay optional: a viewer-only build must work before Rust is built.
export default defineConfig({
  define: { __BETA_DOWNLOAD_MB__: JSON.stringify(downloadMb()), __BETA_WASM_FILES__: JSON.stringify(engines.names), __BETA_WASM_BYTES__: JSON.stringify(engines.sizes) },
  base,
  // fix15a (C15-21): the Factory office screens are one lazy chunk of about 1.1 MB (loaded after the home screen,
  // cached by the service worker; the Small shop never loads it). The limit says so instead of warning on every build.
  build: { chunkSizeWarningLimit: 1400 },
  server: { watch: { ignored: ['**/.qa/**'] }, proxy: { '/api': process.env.BETA_MARKER_API_URL || 'http://127.0.0.1:7878' } },
  worker: { plugins: () => [{ name:'startup-worker-budget',generateBundle(_options:unknown,bundle:Record<string,unknown>){const chunks=Object.values(bundle) as Item[];if(chunks.some(c=>c.type==='chunk'&&c.facadeModuleId?.replaceAll('\\','/').includes('/src/jobdb/worker.ts')))for(const [name,c]of Object.entries(bundle))if((c as Item).type==='chunk')startupWorkers.add(name);}}] },
  plugins: [modePreload(), {
    name: 'local-marker-wasm',
    configureServer(server) {
      server.middlewares.use('/wasm', (request, response, next) => {
        const name = request.url?.split('?')[0]?.replace(/^\//, '');
        const addressed = engines.files.find(file => file.fileName === 'wasm/' + name);
        if (addressed) {
          response.setHeader('Content-Type', name?.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
          response.end(addressed.source);
          return;
        }
        if (!name || !['beta_marker_wasm.js', 'beta_marker_wasm_bg.wasm', 'beta_pattern_wasm.js', 'beta_pattern_wasm_bg.wasm', 'beta_marker_floor.js', 'beta_marker_floor_bg.wasm', 'beta_marker_cutroom_wasm.js', 'beta_marker_cutroom_wasm_bg.wasm', 'beta_marker_jobdb.js', 'beta_marker_jobdb_bg.wasm', 'beta_marker_jobdb_startup.js', 'beta_marker_jobdb_startup_bg.wasm'].includes(name) || !existsSync(join(pkg, name))) return next();
        response.setHeader('Content-Type', name.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
        response.end(readFileSync(join(pkg, name)));
      });
    },
    generateBundle() {
      if (!existsSync(pkg)) { this.warn('WASM has not been built. The viewer will work without live checks.'); return; }
      for(const file of engines.files)this.emitFile({type:'asset',...file});
      this.emitFile({type:'asset',fileName:'engine-files.json',source:JSON.stringify({files:engines.names,bytes:engines.sizes})});
    },
  }, {
    name: 'static-licences',
    generateBundle() {
      // Every web build (static site, local server, desktop) carries the full licence and notice texts (C11-59).
      for (const [fileName, relative] of [
        ['LICENSE.txt', '../../../LICENSE'],
        ['NOTICE.txt', '../../NOTICE'],
        ['THIRD-PARTY-LICENSES.txt', '../../THIRD-PARTY-LICENSES.md'],
        ['THIRD-PARTY-NOTICES.txt', '../desktop/THIRD_PARTY_NOTICES.txt'],
      ]) {
        this.emitFile({ type: 'asset', fileName, source: readFileSync(fileURLToPath(new URL(relative, import.meta.url))) });
      }
    },
  }, (() => {
    let outDir='';const critical=new Set<string>();
    return {name:'verified-offline-and-startup-budget',enforce:'post',
      configResolved(config:{root:string;build:{outDir:string}}){outDir=resolve(config.root,config.build.outDir);},
      generateBundle(_options:unknown,bundle:Record<string,unknown>){
        const items=bundle as Record<string,Item>;
        const roots=['/src/factory.ts','/src/factory-start.ts','/src/home.ts','/src/library/jobdb.ts','/src/jobdb/index.ts'];
        const visit=(file:string)=>{if(critical.has(file))return;const c=items[file];if(!c)return;critical.add(file);if(c.type==='chunk'){for(const dep of c.imports)visit(dep);for(const css of c.viteMetadata?.importedCss??[])visit(css);for(const asset of c.viteMetadata?.importedAssets??[])visit(asset);}};
        for(const [file,c]of Object.entries(items))if(c.type==='chunk'&&(c.isEntry||c.moduleIds?.some(id=>roots.some(r=>id.replaceAll('\\','/').endsWith(r)))))visit(file);
        for(const file of startupWorkers)critical.add(file);
        for(const name of ['beta_marker_jobdb_startup.js','beta_marker_jobdb_startup_bg.wasm'])if(engines.names[name])critical.add('wasm/'+engines.names[name]);
        if(process.env.VITE_BETA_STATIC==='1'&&!startupWorkers.size)throw Error('Startup worker missing from critical-chain analysis.');
      },
      closeBundle(){finalizeAssets(outDir,[...critical],process.env.VITE_BETA_STATIC==='1');}
    };
  })()],
});
