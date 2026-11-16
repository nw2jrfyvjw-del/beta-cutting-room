// Full-size paper pattern sample (C13-06), generated from the real Rust T-shirt block, size M.
// A real tailor's layout: front, back, one sleeve (cut as a pair) and the neck binding at full size,
// beside an A4 sheet, on a dark floor, photographed square-on at about 12 megapixels.
// SVG is presentation only; Rust WASM supplies every cut outline and grain line.
//
//   node make-paper-sample.mjs <pattern-wasm-pkg> <out-dir> [chrome.exe]
//
// Writes sample-tshirt.jpg (the app's sample photo), sample-truth.json (piece names in scan order,
// sizes and the two straight edges the tape check uses) and the SVG. No AI image generation,
// downloaded textures, fonts or third-party photos.
import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { execFileSync } from 'node:child_process';

const [pkgArg, outArg, chromeArg] = process.argv.slice(2);
if (!pkgArg || !outArg) { console.error('Usage: node make-paper-sample.mjs <pattern-wasm-pkg> <out-dir> [chrome.exe]'); process.exit(2); }
const pkg = resolve(pkgArg), out = resolve(outArg);
mkdirSync(out, { recursive: true });
const raw = await import(pathToFileURL(join(pkg, 'beta_pattern_wasm.js')).href);
raw.initSync({ module: readFileSync(join(pkg, 'beta_pattern_wasm_bg.wasm')) });
const call = r => JSON.parse(raw.style_command(JSON.stringify(r)));
const chart = call({ action: 'size_chart', preset: 'indian_adult' });
chart.sizes = ['M']; chart.base_size = 'M'; chart.measurements = { M: chart.measurements.M };
const doc = call({ action: 'create', request: { name: 'Sample T-shirt', block: 't_shirt', chart } });
// Every fabric of the block: the tee's neck rib is its own fabric in Rust; on paper it is one more piece.
const pieces = [];
let groups;
try { groups = call({ action: 'fabric_groups', document: doc }); }
catch { groups = [...new Set(doc.pieces.map(p => p.material ?? 'shell'))].map(material => ({ material })); } // older WASM
for (const g of groups) {
  const job = call({ action: 'to_job', document: doc, settings: { fabric: { width: 1500 }, spacing: { piece_gap: 2, edge_gap: 5 }, ratio: { M: 1 }, ...(g.material ? { material: g.material } : {}) } });
  pieces.push(...job.pieces);
}
const find = word => { const p = pieces.find(p => p.name.toLowerCase().includes(word)); if (!p) throw Error(`Missing ${word}`); return p; };

// Layout in millimetres (1 SVG unit = 1 mm). The A4 sheet sits top right, portrait.
// The sheet lies between the pieces, as the app's photo tips say: scale error grows with distance from it.
const W = 1480, H = 1110, A4 = [635, 200, 210, 297];
const place = [
  { word: 'front', name: 'Front', pair: false, x: 50, y: 50 },
  { word: 'back', name: 'Back', pair: false, x: 880, y: 50 },
  { word: 'sleeve', name: 'Sleeve', pair: true, x: 640, y: 810 },
  { word: 'neck', name: 'Neck binding', pair: false, x: 60, y: 900 },
];
let svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}mm" height="${H}mm" viewBox="0 0 ${W} ${H}"><defs><linearGradient id="floor" x2="1" y2="1"><stop stop-color="#2a4243"/><stop offset="1" stop-color="#22383a"/></linearGradient></defs><rect width="${W}" height="${H}" fill="url(#floor)"/>`;
svg += `<rect x="${A4[0]}" y="${A4[1]}" width="${A4[2]}" height="${A4[3]}" fill="#f5f3ec"/>`;
const truth = [];
for (const spec of place) {
  const p = find(spec.word);
  const xs = p.outline.map(q => q[0]), ys = p.outline.map(q => q[1]);
  const minX = Math.min(...xs), maxY = Math.max(...ys);
  const at = ([px, py]) => [spec.x + (px - minX), spec.y + (maxY - py)];
  const points = p.outline.map(at);
  const w = Math.max(...xs) - minX, h = maxY - Math.min(...ys);
  if (spec.x + w > W - 20 || spec.y + h > H - 20) throw Error(`${spec.name} does not fit the layout (${w.toFixed(0)} x ${h.toFixed(0)} mm)`);
  for (const t of [...truth, { name: 'the A4 sheet', centre: [A4[0] + A4[2] / 2, A4[1] + A4[3] / 2], widthMm: A4[2], heightMm: A4[3] }]) {
    const [cx, cy] = t.centre, gap = 30;
    if (Math.abs(cx - (spec.x + w / 2)) < (t.widthMm + w) / 2 + gap && Math.abs(cy - (spec.y + h / 2)) < (t.heightMm + h) / 2 + gap) throw Error(`${spec.name} touches ${t.name}`);
  }
  let grain = p.grain.map(at);
  if (spec.word === 'neck') grain = [[spec.x + 40, spec.y + h / 2], [spec.x + w - 40, spec.y + h / 2]];
  const [a, b] = grain;
  svg += `<path d="M${points.map(q => q.map(v => v.toFixed(2)).join(',')).join('L')}Z" fill="#ded5bf"/>`;
  svg += `<path d="M${a}L${b}" stroke="#263b43" stroke-width="2.6"/>`;
  // A slender open arrowhead keeps the grain line readable to the scanner's line detector.
  const len = Math.hypot(b[0] - a[0], b[1] - a[1]), ux = (b[0] - a[0]) / len, uy = (b[1] - a[1]) / len;
  svg += `<path d="M${b[0] - 10 * ux - 4.5 * uy},${b[1] - 10 * uy + 4.5 * ux}L${b}L${b[0] - 10 * ux + 4.5 * uy},${b[1] - 10 * uy - 4.5 * ux}" fill="none" stroke="#263b43" stroke-width="2"/>`;
  // Straight edges for the tape check: longest edge along the grain (length) and across it (width).
  // Straight lines on paper: the longest span of outline points on one vertical (along the grain of the body
  // pieces) or one horizontal line (the hem). The scanner reads the hem as one 550 mm line, not two halves.
  // A run of consecutive outline points on one vertical or horizontal line is one straight edge.
  const span = (key, other) => {
    let best = 0, run = [points[0]];
    // Twice round the outline, so a line that crosses the starting point is seen whole.
    for (const q of [...points.slice(1), ...points]) {
      if (Math.abs(q[key] - run[0][key]) < 0.01) run.push(q);
      else { best = Math.max(best, Math.abs(run.at(-1)[other] - run[0][other])); run = [run.at(-1), q]; }
    }
    return Math.max(best, Math.abs(run.at(-1)[other] - run[0][other]));
  };
  const vertical = span(0, 1), horizontal = span(1, 0);
  const along = spec.word === 'neck' ? horizontal : vertical, across = spec.word === 'neck' ? vertical : horizontal;
  truth.push({ name: spec.name, pair: spec.pair, top: spec.y, widthMm: +w.toFixed(1), heightMm: +h.toFixed(1), centre: [spec.x + w / 2, spec.y + h / 2], straightAlongMm: +along.toFixed(2), straightAcrossMm: +across.toFixed(2) });
}
svg += '</svg>';
writeFileSync(join(out, 'sample-tshirt.svg'), svg);

// Render at 1.4 px per mm (2072 x 1554): the scanner reads photos at 2000 px across, so more pixels add only bytes.
// A slight perspective, as a held phone gives.
const PX = 1.4, pw = Math.round(W * PX), ph = Math.round(H * PX);
const html = `<!doctype html><meta charset="utf-8"><style>html,body{margin:0;background:#22383a}svg{display:block;width:${pw}px;height:${ph}px;transform:perspective(16000px) rotateX(.12deg) rotateY(-.12deg)}</style>${svg}`;
writeFileSync(join(out, 'render.html'), html);
const chrome = chromeArg ?? process.env.CHROME_PATH ?? 'C:/Program Files/Google/Chrome/Application/chrome.exe';
if (!existsSync(chrome)) throw Error(`Chrome not found: ${chrome}`);
const png = join(out, 'sample-tshirt.png');
execFileSync(chrome, ['--headless', '--disable-gpu', '--hide-scrollbars', `--user-data-dir=${join(out, 'chrome-profile')}`, `--window-size=${pw},${ph}`, `--screenshot=${png}`, pathToFileURL(join(out, 'render.html')).href], { stdio: 'inherit' });
// Scan order: the Rust scanner reports pieces by their top edge, then left to right (checked by sample-scan.mjs).
truth.sort((a, b) => Math.round(a.top / 10) - Math.round(b.top / 10) || a.centre[0] - b.centre[0]);
// The tape checks use the front's straight side (along the grain) and its straight hem (across).
const front = truth.find(t => t.name === 'Front');
writeFileSync(join(out, 'sample-truth.json'), JSON.stringify({ size: 'M', scale: 1, pxPerMm: PX, a4: A4, tapeLengthMm: front.straightAlongMm, tapeWidthMm: front.straightAcrossMm, pieces: truth }, null, 2));
console.log(JSON.stringify({ png, pixels: [pw, ph], pieces: truth.map(t => `${t.name} ${t.widthMm} x ${t.heightMm} mm`), tape: [front.straightAlongMm, front.straightAcrossMm] }));
