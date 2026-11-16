/** DXF import report (round 1.0): what was read, what was not, and the round-trip result.
 * Rust (beta-marker-dxf) makes every number here; this file only draws it. */
import type { ImportReport, RoundTrip, UnsupportedItem } from '@beta/marker-wasm';
import { icon } from '../icons';

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const UNITS: Record<string, string> = { mm: 'millimetres', cm: 'centimetres', inch: 'inches', auto: 'not stated' };
const mm = (v: number | null | undefined, digits = 3): string => v == null || !Number.isFinite(v) ? '—' : `${v.toFixed(digits)} mm`;

/** Counts by mark kind over all pieces. */
function markCounts(report: ImportReport): Record<string, number> {
  const out: Record<string, number> = { notch: 0, drill: 0, line: 0, sew: 0, text: 0 };
  for (const p of report.pieces) for (const m of p.marks ?? []) {
    if (m.kind === 'line' && (m.text ?? '').toLowerCase().startsWith('sew line')) out.sew!++;
    else out[m.kind] = (out[m.kind] ?? 0) + 1;
  }
  return out;
}

/** Summary chips + unsupported table + warnings. Used in the DXF check and after opening a DXF. */
export function importReportHtml(report: ImportReport, fileName: string): string {
  const counts = markCounts(report);
  const unsupported: UnsupportedItem[] = report.unsupported ?? [];
  const grainless = report.pieces.filter(p => !p.grain).length;
  return `<div class="ir">
    <div class="ir-facts" role="list">
      <span class="ir-fact" role="listitem"><small>File</small><strong>${esc(fileName)}</strong></span>
      <span class="ir-fact" role="listitem"><small>Format</small><strong>${esc(report.dialect.toUpperCase())}</strong></span>
      <span class="ir-fact" role="listitem"><small>Units</small><strong>${esc(UNITS[report.units] ?? report.units)}</strong></span>
      <span class="ir-fact" role="listitem"><small>Pieces</small><strong>${report.pieces.length}</strong></span>
      <span class="ir-fact" role="listitem"><small>Sizes</small><strong>${esc(report.sizes.join(' ') || '—')}</strong></span>
      <span class="ir-fact" role="listitem"><small>Notches</small><strong>${counts.notch}</strong></span>
      <span class="ir-fact" role="listitem"><small>Drill holes</small><strong>${counts.drill}</strong></span>
      <span class="ir-fact" role="listitem"><small>Internal lines</small><strong>${counts.line}</strong></span>
      <span class="ir-fact" role="listitem"><small>Sew lines</small><strong>${counts.sew}</strong></span>
    </div>
    ${unsupported.length ? `<section class="ir-block" aria-labelledby="ir-unsup-h"><h3 id="ir-unsup-h">${icon('alert')}Not imported (${unsupported.reduce((a, u) => a + u.count, 0)})</h3>
      <table class="ir-table"><thead><tr><th scope="col">What</th><th scope="col">Layer</th><th scope="col" class="num">Count</th><th scope="col">What happened</th></tr></thead>
      <tbody>${unsupported.map(u => `<tr><td>${esc(u.item)}</td><td>${esc(u.layer)}</td><td class="num">${u.count}</td><td>${esc(u.result)}</td></tr>`).join('')}</tbody></table></section>`
      : `<p class="ir-ok">${icon('check-circle')}All drawing content was used. Nothing was left out.</p>`}
    ${grainless ? `<p class="notice warn">${grainless} piece${grainless === 1 ? ' has' : 's have'} no grain line. The piece x axis is used as the grain. Check before cutting.</p>` : ''}
    ${report.warnings.length ? `<details class="ir-block" ${unsupported.length ? '' : 'open'}><summary>Notes from the reader (${report.warnings.length})</summary><ul class="ir-notes">${report.warnings.map(w => `<li>${esc(w)}</li>`).join('')}</ul></details>` : ''}
  </div>`;
}

/** Per-piece round-trip table: export in the same units, import again, compare in mm. */
export function roundTripHtml(rt: RoundTrip): string {
  const bad = rt.pieces.filter(p => !p.ok).length + rt.problems.length;
  const verdict = rt.ok
    ? `<p class="ir-verdict ok" role="status">${icon('check-circle')}<strong>Round trip passed.</strong> Every cut line, grain line and mark came back within ${rt.tolerance_mm} mm (largest change ${mm(rt.max_outline_mm)} on cut lines, ${mm(rt.max_marks_mm)} on marks).</p>`
    : `<p class="ir-verdict bad" role="status">${icon('alert')}<strong>Round trip found ${bad} problem${bad === 1 ? '' : 's'}.</strong> ${esc(rt.problems.join(' '))}</p>`;
  const counts = (p: RoundTrip['pieces'][number], k: string) => { const c = p.marks[k] ?? [0, 0]; return c[0] === c[1] ? String(c[0]) : `${c[0]} → ${c[1]}`; };
  return `${verdict}<div class="ir-scroll"><table class="ir-table rt"><caption class="sr-only">Round-trip result per piece</caption>
    <thead><tr><th scope="col">Piece</th><th scope="col">Size</th><th scope="col" class="num">Cut line moved</th><th scope="col" class="num">Marks moved</th><th scope="col" class="num">Notches</th><th scope="col" class="num">Drills</th><th scope="col" class="num">Lines</th><th scope="col" class="num">Grain turn</th><th scope="col" class="num">Seam allowance</th><th scope="col">Result</th></tr></thead>
    <tbody>${rt.pieces.map(p => `<tr class="${p.ok ? '' : 'bad'}"><th scope="row">${esc(p.name)}</th><td>${esc(p.size ?? '—')}</td><td class="num">${mm(p.outline_mm)}</td><td class="num">${mm(p.marks_mm)}</td><td class="num">${counts(p, 'notch')}</td><td class="num">${counts(p, 'drill')}</td><td class="num">${counts(p, 'line')}</td>
      <td class="num">${p.grain_deg == null ? '—' : `${p.grain_deg.toFixed(3)}°`}</td>
      <td class="num">${p.allowance_mm ? `${p.allowance_mm[1][0].toFixed(1)}–${p.allowance_mm[1][1].toFixed(1)} mm` : '—'}</td>
      <td>${p.ok ? `<span class="st-tag ok">OK</span>` : `<span class="st-tag bad">Check</span> ${esc(p.problems.join('; '))}`}</td></tr>`).join('')}</tbody></table></div>`;
}

let dialog: HTMLDialogElement | null = null, openedOn: string | undefined;
const activeScreen = (): string | undefined => document.querySelector<HTMLElement>('#app')?.dataset.activeScreen;
/** After a DXF opens in the marker editor: show what was left out. Quiet when nothing was. */
export function showImportReport(report: ImportReport, fileName: string): void {
  if (!(report.unsupported?.length) && !report.warnings.length) return;
  if (!dialog) {
    document.body.insertAdjacentHTML('beforeend', `<dialog id="import-report-dialog" class="ir-dialog" aria-labelledby="ir-title"><form method="dialog" class="dialog-body">
      <h2 id="ir-title">Import report</h2><div id="ir-body"></div>
      <div class="dialog-actions"><button type="button" id="ir-check" class="small">${icon('check')}Check round trip…</button><button type="submit" class="primary" value="ok">Close</button></div></form></dialog>`);
    dialog = document.getElementById('import-report-dialog') as HTMLDialogElement;
    dialog.querySelector('#ir-check')!.addEventListener('click', () => { dialog!.close(); window.dispatchEvent(new CustomEvent('beta-command', { detail: 'import.dxf-check' })); });
    // C12-29: the report belongs to the file just opened; moving to another screen closes it.
    window.addEventListener('beta-screen', () => { if (dialog?.open && activeScreen() !== openedOn) dialog.close(); });
    window.addEventListener('hashchange', () => { if (dialog?.open) dialog.close(); });
  }
  dialog.querySelector('#ir-body')!.innerHTML = importReportHtml(report, fileName);
  dialog.showModal(); openedOn = activeScreen();
}
