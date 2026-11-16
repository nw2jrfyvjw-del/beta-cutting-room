import { normalizeBuying } from './buying';
import { icon } from './art';
import { decimal, metresText, t, whole } from './i18n';
import { a4Pages, chalkPage, outlines, markerCore } from './engines';
import { fromMm, layGarments, layRange, markerGroups } from './logic';
import type { LayView, ShopResult } from './store';
import { whatName } from './flows';
import { esc, type Route, type ShopContext } from './util';

/** The answer in one big number, the marker picture, and three ways to use it: print on A4, send, save. */
const widthText = (r: ShopResult): string => r.unit === 'inch' ? `${decimal(fromMm(r.widthMm, 'inch'))} ${t('unit_inch')}` : `${decimal(fromMm(r.widthMm, 'cm'))} ${t('unit_cm')}`;
const pictures = new Map<string, string>();
const SIZE_ORDER = ['FREE', 'XS', 'S', 'M', 'L', 'XL', 'XXL', '3XL'];
let pdf: { key: string; blob: Blob; url: string; pages: number; name: string } | null = null, making = '', failed = '';
const keyOf = (r: ShopResult, lay: number) => `${r.at}:${lay}`;
/** A4 page counts per marker, worked out in the background so each Print button can say how many pages it makes. */
const pageCounts = new Map<string, number>();
/** Chalk guide page counts (int13): a long marker's guide can take two pages, so the button says how many. */
const chalkCounts = new Map<string, number>();
const unitsOf = (r: ShopResult): 'cm' | 'inch' => r.unit === 'inch' ? 'inch' : 'cm';
/** Above this, a full-size print is a big job: the chalk guide (one or two pages) comes first (C11-79). */
const MANY_PAGES = 20;
const totalGarments = (lay: Pick<LayView, 'ratio'>): number => Object.values(lay.ratio).reduce((a, b) => a + b, 0);
/** Lays of another fabric (C13-01) are numbered from EXTRA × (fabric + 1), so one print path serves every fabric. */
const EXTRA = 1000;
const layAt = (r: ShopResult, index: number): LayView => index < EXTRA ? r.lays[index]! : r.extras![Math.floor(index / EXTRA) - 1]!.lays[index % EXTRA]!;
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
/** "Neck rib (85% neckline length)" -> "neck rib": the piece as a tailor says it, without the drafting note. */
const pieceWords = (names: string[]): string => names.map(n => n.replace(/\s*\([^)]*\)/g, '').trim()).map(n => n.charAt(0).toLowerCase() + n.slice(1)).join(', ');
/** "Rib: 0.32 m" lines for the other fabrics, for the screen and the message. */
const extraLine = (r: ShopResult): string => (r.extras ?? []).map(e => t('result_extra_line', { fabric: cap(e.label), m: metresText(e.buyMm) })).join(', ');


const checkingBuying = new WeakSet<ShopResult>();
const buyingErrors = new WeakMap<ShopResult, string>();
async function checkSavedBuying(ctx: ShopContext, result: ShopResult): Promise<void> {
  checkingBuying.add(result);
  try {
    const core = await markerCore();
    const rounded = normalizeBuying(result, mm => core.buying_length_mm(mm));
    if (ctx.store.data.result === result) ctx.store.change('check buying minimum', d => ({ ...d, result: rounded }), false);
  } catch {
    buyingErrors.set(result, 'Reload the app or retry.');
  }
  checkingBuying.delete(result);
  ctx.render();
}

export const resultRoute: Route = (ctx: ShopContext) => {
  const r = ctx.store.data.result;
  if (!r) return { redirect: '' };
  if (!r.buyingRounded) {
    const error = buyingErrors.get(r);
    if (!error && !checkingBuying.has(r)) void checkSavedBuying(ctx, r);
    return { title: 'Cloth to buy', parent: '', noUndo: true,
      html: error ? `<p role="alert">The saved cloth amount could not be checked: ${esc(error)}</p><button class="btn primary" id="retry-buying">Retry</button>` : '<p role="status">Checking the saved cloth amount…</p>',
      bind(root) { root.querySelector('#retry-buying')?.addEventListener('click', () => { buyingErrors.delete(r); checkingBuying.delete(r); ctx.render(); }); },
    };
  }

  const what = whatName(r), many = r.lays.length > 1, groups = markerGroups(r.lays), several = groups.length > 1;
  // A planned lay (more than one layer) lists its layers even when the plan has one lay.
  const listLays = many || r.lays.some(l => l.plies > 1);
  const rank = (z: string) => { const k = SIZE_ORDER.indexOf(z); return k < 0 ? 99 : k; };
  const sizes = (lay: LayView) => Object.entries(lay.ratio).filter(([, n]) => n > 0).sort(([a], [b]) => rank(a) - rank(b) || a.localeCompare(b)).map(([s, n]) => `${s === 'FREE' ? t('size_free') : s} × ${whole(n)}`).join(', ');
  void drawPicture(ctx, r);
  const pic = pictures.get(keyOf(r, 0));
  const ready = pdf && pdf.key.startsWith(`${r.at}:`) ? pdf : null;
  return {
    title: t('result_title'), parent: '',
    html: `<section class="result" aria-labelledby="buy-h">
      ${r.practice ? `<p class="warn">${icon('alert')}${esc(t('result_practice'))}</p>` : ''}
      ${r.stopped ? `<p class="hint">${esc(t('result_stopped'))}</p>` : ''}
      <div class="buy"><span class="buy-label" id="buy-h">${esc(t(r.extras?.length ? 'result_buy_main' : 'result_buy'))}</span><strong class="buy-number" id="buy-metres">${esc(t('result_metres', { m: metresText(r.buyMm) }))}</strong>
        <span class="buy-for">${esc(t('result_for', { n: r.garments, what, w: widthText(r) }))}</span>
        <span class="buy-per">${esc(t('result_per', { m: metresText(r.buyMm / Math.max(1, r.garments)) }))}</span></div>
      ${r.extras?.length ? `<section class="also" id="also-buy" aria-labelledby="also-h"><h3 id="also-h">${esc(t('result_also'))}</h3><ul>${r.extras.map((e, k) => `<li id="extra-${k}"><strong>${esc(t('result_extra_line', { fabric: cap(e.label), m: metresText(e.buyMm) }))}</strong><small>${esc(t('result_extra_for', { list: pieceWords(e.pieces) || e.label, w: widthText(r) }))}${e.lays.length > 1 ? ` ${esc(t('result_lays', { n: e.lays.length }))}.` : ''}</small>${Object.keys(e.shortfall).length ? `<span class="error">${esc(t('result_short', { list: Object.entries(e.shortfall).map(([z, n]) => `${z} × ${whole(n)}`).join(', ') }))}</span>` : ''}</li>`).join('')}</ul></section>` : ''}
      ${Object.keys(r.shortfall).length ? `<p class="error" role="alert">${icon('alert')}${esc(t('result_short', { list: Object.entries(r.shortfall).map(([s, n]) => `${s} × ${whole(n)}`).join(', ') }))}</p>` : ''}
      <figure class="marker-pic"><figcaption>${esc(t('result_picture'))}</figcaption><div id="marker-pic">${pic ?? '<span class="spinner"></span>'}</div></figure>
      ${listLays ? `<h3>${esc(t('result_lays', { n: r.lays.length }))}${several ? ` · ${esc(t('result_markers', { n: groups.length }))}` : ''}</h3><ol class="lays">${groups.map(g => {
        const first = r.lays[g.lays[0]!]!;
        const byPlies = new Map<number, number[]>(); for (const i of g.lays) { const p = r.lays[i]!.plies; byPlies.set(p, [...(byPlies.get(p) ?? []), i]); }
        const layers = [...byPlies].map(([p, list]) => t('result_lay_layers', { lays: layRange(list), layers: t('layers_n', { n: p }), n: list.length })).join('; ');
        return `<li><strong>${esc(several || g.lays.length > 1 ? t('result_marker_group', { x: g.letter, lays: layRange(g.lays), n: g.lays.length }) : t('result_lay', { i: g.lays[0]! + 1, g: layGarments(first), layers: t('layers_n', { n: first.plies }), m: metresText(first.lengthMm) }))}</strong>
          <small>${esc(several || g.lays.length > 1 ? `${t('result_marker_length', { m: metresText(first.lengthMm), n: totalGarments(first) })} ${layers}.` : '')} ${esc(t('result_lay_sizes', { list: sizes(first) }))}</small></li>`; }).join('')}</ol>`
        : `<p class="hint">${esc(t('result_one_lay'))}</p>`}
      <p class="hint">${esc(t('result_ends', { cm: decimal(r.endMm / 10) }))} ${esc(t('result_extra'))}</p>
      <div class="actions stack">
        ${groups.map((g, k) => {
          const i = g.lays[0]!, pages = pageCounts.get(keyOf(r, i)), big = pages != null && pages > MANY_PAGES;
          const printText = several ? t('print_marker_x', { x: g.letter }) : t('print_a4');
          const chalkText = several ? t('chalk_marker_x', { x: g.letter }) : t('chalk');
          const print = `<button type="button" class="btn ${k || big ? '' : 'primary'} wide" data-print="${i}" id="print-${i}">${icon('print')}<span><strong>${esc(printText)}</strong><small id="print-pages-${i}">${esc(pages != null ? t('print_pages', { n: pages }) : t('print_a4_text'))}</small></span></button>`;
          const chalkN = chalkCounts.get(keyOf(r, i));
          const chalk = `<button type="button" class="btn ${!k && big ? 'primary' : ''} wide" data-chalk="${i}" id="chalk-${i}">${icon('guide')}<span><strong>${esc(chalkText)}</strong><small id="chalk-pages-${i}">${esc(chalkN != null ? t('chalk_pages', { n: chalkN }) : t('chalk_text'))}</small></span></button>`;
          const steer = big ? `<p class="hint many-pages" id="many-${i}">${icon('alert')}${esc(t('print_steer', { n: pages! }))}</p>` : '';
          return `${several ? `<h4 class="print-group">${esc(t('result_marker_group', { x: g.letter, lays: layRange(g.lays), n: g.lays.length }))}</h4>` : ''}${big ? chalk + print : print + chalk}${steer}`;
        }).join('')}
        ${(r.extras ?? []).map((e, k) => {
          // fix14a (C14-11): every marker of the rib (or other fabric) has its own print and chalk guide.
          const eg = markerGroups(e.lays), many = eg.length > 1;
          return `<h4 class="print-group">${esc(cap(e.label))}</h4>${eg.map(g => {
            const i = (k + 1) * EXTRA + g.lays[0]!, pages = pageCounts.get(keyOf(r, i)), chalkN = chalkCounts.get(keyOf(r, i));
            const sub = many ? `<p class="print-sub">${esc(t('result_marker_group', { x: g.letter, lays: layRange(g.lays), n: g.lays.length }))}</p>` : '';
            return `${sub}<button type="button" class="btn wide" data-print="${i}" id="print-${i}">${icon('print')}<span><strong>${esc(many ? t('print_extra_x', { fabric: e.label, x: g.letter }) : t('print_extra', { fabric: e.label }))}</strong><small id="print-pages-${i}">${esc(pages != null ? t('print_pages', { n: pages }) : t('print_a4_text'))}</small></span></button><button type="button" class="btn wide" data-chalk="${i}" id="chalk-${i}">${icon('guide')}<span><strong>${esc(many ? t('chalk_extra_x', { fabric: e.label, x: g.letter }) : t('chalk_extra', { fabric: e.label }))}</strong><small id="chalk-pages-${i}">${esc(chalkN != null ? t('chalk_pages', { n: chalkN }) : t('chalk_text'))}</small></span></button>`;
          }).join('')}`; }).join('')}
        <button type="button" class="btn wide" id="result-send">${icon('send')}<span><strong>${esc(t('send'))}</strong><small>${esc(t('send_text'))}</small></span></button>
      </div>
      <div role="status" id="print-status">${making ? `<p class="loading"><span class="spinner"></span>${esc(t('print_making'))}</p>` : failed ? `<p class="error">${icon('alert')}${esc(failed)}</p>` : ready ? `<p class="ok">${icon('check')}${esc(t('print_ready', { n: ready.pages }))}${ready.pages > 60 ? ` ${esc(t('print_many', { n: ready.pages }))}` : ''}</p>
        <div class="actions row"><a class="btn primary" href="${ready.url}" target="_blank" rel="noopener" id="pdf-open">${icon('print')}PDF</a><button type="button" class="btn" id="pdf-save">${icon('save')}${esc(t('save_pdf'))}</button><button type="button" class="btn" id="pdf-send">${icon('send')}${esc(t('send'))}</button></div>` : ''}</div>
      <details class="print-help" ${ready ? 'open' : ''}><summary>${esc(t('print_help_title'))}</summary><ol><li>${esc(t('print_help1'))}</li><li>${esc(t('print_help2'))}</li><li>${esc(t('print_help3'))}</li></ol></details>
      <div class="actions row"><a class="btn ghost" href="#/shop/${r.flow === 'calc' ? 'calc/garment' : 'photo/start'}" id="result-new">${icon('plus')}${esc(t('new_calc'))}</a><a class="btn ghost" href="#/shop" id="result-home">${esc(t('home'))}</a></div>
    </section>`,
    bind(root) {
      root.querySelectorAll<HTMLElement>('[data-print]').forEach(b => b.addEventListener('click', () => void makePdf(ctx, r, Number(b.dataset.print), 'a4')));
      root.querySelectorAll<HTMLElement>('[data-chalk]').forEach(b => b.addEventListener('click', () => void makePdf(ctx, r, Number(b.dataset.chalk), 'chalk')));
      void countPages(ctx, r, groups.map(g => g.lays[0]!));
      root.querySelector('#result-send')!.addEventListener('click', () => void send(ctx, r, ready));
      root.querySelector('#pdf-save')?.addEventListener('click', () => { if (ready) { save(ready.blob, ready.name); ctx.toast(t('saved_file', { name: ready.name })); } });
      root.querySelector('#pdf-send')?.addEventListener('click', () => void send(ctx, r, ready));
      // fix16c (C16-32): a new calculation starts with no garment and no quantities (Undo brings the last ones back).
      root.querySelector('#result-new')?.addEventListener('click', event => {
        if (r.flow !== 'calc') return;
        event.preventDefault();
        ctx.store.change('new calculation', d => ({ ...d, calc: { ...d.calc, block: null, qty: {} } }));
        ctx.go('calc/garment');
      });
    },
  };
};

async function drawPicture(ctx: ShopContext, r: ShopResult): Promise<void> {
  const key = keyOf(r, 0);
  if (pictures.has(key)) return;
  pictures.set(key, '<span class="spinner"></span>');
  const lay = r.lays[0]!;
  try {
    const shapes = await outlines(lay.job, lay.result);
    const w = lay.result.width, l = Math.max(lay.result.length, 1);
    // Marker coordinates: x along the cloth length, y across the width (y up). Drawn lengthwise, left to right.
    pictures.set(key, `<svg viewBox="0 ${-w} ${l} ${w}" preserveAspectRatio="xMidYMid meet" role="img" aria-label="${esc(t('result_picture'))}"><rect class="cloth" x="0" y="${-w}" width="${l}" height="${w}"/>${shapes.map((s, k) => `<path class="pp p${k % 4}" d="${s.map(([x, y], i) => `${i ? 'L' : 'M'}${x.toFixed(1)} ${(-y).toFixed(1)}`).join('')}Z"/>`).join('')}</svg>`);
  } catch { pictures.set(key, ''); }
  const box = document.getElementById('marker-pic');
  if (box && location.hash === '#/shop/result') box.innerHTML = pictures.get(key)!;
}

async function makePdf(ctx: ShopContext, r: ShopResult, index: number, kind: 'a4' | 'chalk'): Promise<void> {
  if (making) return;
  making = 'yes'; failed = ''; ctx.render();
  try {
    const lay = layAt(r, index), extra = index >= EXTRA ? r.extras![Math.floor(index / EXTRA) - 1]! : null;
    const bytes = kind === 'a4' ? await a4Pages(lay.job, lay.result, unitsOf(r)) : await chalkPage(lay.job, lay.result, unitsOf(r));
    const pages = pageCount(bytes);
    const letter = markerGroups(r.lays).find(g => g.lays.includes(index));
    const extraGroups = extra ? markerGroups(extra.lays) : [], extraLetter = extraGroups.length > 1 ? extraGroups.find(g => g.lays.includes(index % EXTRA))?.letter : undefined;
    const name = extra ? `beta-${kind === 'a4' ? 'marker' : 'chalk-guide'}-${slug(whatName(r))}-${slug(extra.label)}-${(extra.buyMm / 1000).toFixed(2)}m${extraLetter ? `-${extraLetter}` : ''}.pdf`
      : `beta-${kind === 'a4' ? 'marker' : 'chalk-guide'}-${slug(whatName(r))}-${(r.buyMm / 1000).toFixed(2)}m${markerGroups(r.lays).length > 1 && letter ? `-${letter.letter}` : ''}.pdf`;
    if (kind === 'a4') pageCounts.set(keyOf(r, index), pages); else chalkCounts.set(keyOf(r, index), pages);
    if (pdf) URL.revokeObjectURL(pdf.url);
    const blob = new Blob([bytes as BlobPart], { type: 'application/pdf' });
    pdf = { key: keyOf(r, index), blob, url: URL.createObjectURL(blob), pages, name };
  } catch (error) { failed = `${t('print_failed')} ${error instanceof Error ? error.message : ''}`; }
  making = '';
  if (location.hash === '#/shop/result') { ctx.render(); document.getElementById('pdf-open')?.focus(); }
}
/** Work out each marker's A4 page count once the screen is up (Rust makes the same PDF as the Print button). */
let counting = '';
async function countPages(ctx: ShopContext, r: ShopResult, firsts: number[]): Promise<void> {
  const todo = firsts.filter(i => !pageCounts.has(keyOf(r, i)) || !chalkCounts.has(keyOf(r, i)));
  if (!todo.length || counting === r.at) return;
  counting = r.at;
  try {
    for (const i of todo) {
      await new Promise(resolve => setTimeout(resolve, 250));
      if (location.hash !== '#/shop/result' || ctx.store.data.result?.at !== r.at) return;
      const lay = r.lays[i]!;
      pageCounts.set(keyOf(r, i), pageCount(await a4Pages(lay.job, lay.result, unitsOf(r))));
      chalkCounts.set(keyOf(r, i), pageCount(await chalkPage(lay.job, lay.result, unitsOf(r))));
    }
  } catch { return; } finally { counting = ''; }
  if (location.hash === '#/shop/result' && firsts.some(i => (pageCounts.get(keyOf(r, i)) ?? 0) > MANY_PAGES)) ctx.render();
  else for (const i of firsts) {
    const small = document.getElementById(`print-pages-${i}`); const n = pageCounts.get(keyOf(r, i)); if (small && n != null) small.textContent = t('print_pages', { n });
    const chalk = document.getElementById(`chalk-pages-${i}`); const c = chalkCounts.get(keyOf(r, i)); if (chalk && c != null) chalk.textContent = t('chalk_pages', { n: c });
  }
}
/** Pages in the PDF: one /Type /Page object each (the overview map counts as page 1). */
function pageCount(bytes: Uint8Array): number {
  const text = new TextDecoder('latin1').decode(bytes);
  return (text.match(/\/Type\s*\/Page(?!s)/g) ?? []).length;
}
const slug = (s: string) => s.normalize('NFKD').replace(/[^\w]+/g, '-').replace(/^-|-$/g, '').toLowerCase() || 'marker';
function save(blob: Blob, name: string): void {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob); a.download = name; document.body.append(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 30000);
}
/** Web Share with the PDF when the phone can share files; else the text only; else copy the text and save the PDF. */
async function send(ctx: ShopContext, r: ShopResult, ready: typeof pdf): Promise<void> {
  const also = extraLine(r);
  const text = also ? t('send_message_also', { what: whatName(r), m: metresText(r.buyMm), w: widthText(r), also }) : t('send_message', { what: whatName(r), m: metresText(r.buyMm), w: widthText(r) });
  const nav = navigator as Navigator & { canShare?: (data: ShareData) => boolean };
  try {
    if (ready && nav.canShare?.({ files: [new File([ready.blob], ready.name, { type: 'application/pdf' })] })) {
      await navigator.share({ files: [new File([ready.blob], ready.name, { type: 'application/pdf' })], text });
      return;
    }
    if (navigator.share) { await navigator.share({ text }); return; }
  } catch (error) { if ((error as Error).name === 'AbortError') return; }
  try { await navigator.clipboard.writeText(text); ctx.toast(t('copied')); } catch { ctx.toast(text); }
  if (ready) { save(ready.blob, ready.name); }
}
