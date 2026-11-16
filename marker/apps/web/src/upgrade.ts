/** Upgrades from older BETA versions (fix14b, C14-16, C14-59). The rules are in Rust (beta-marker-jobdb migration.rs);
 * this module asks the person and starts the import.
 *
 * - C14-16: BETA 0.8 asked for the roll width in cm and kept a width typed in mm ten times too large (1550 -> 15500 mm).
 *   1.0 refuses widths above 5 m, so such files were called "damaged". Now BETA names the rolls and offers the
 *   corrected width before it opens the file.
 * - C14-59: work kept in this browser by 0.8 (floor records, rolls, cut plan) did not show in Home or the Library
 *   after the upgrade. On the first start with such work and an empty job database, BETA offers to bring it in with
 *   the History import, where the person checks it first. */
import { ask } from './ask';

export interface WidthRepair { roll: string; width_mm: number; suggested_mm: number }
const UPGRADE_KEY = 'beta-upgrade-08';

const cm = (mm: number) => `${Math.round(mm) / 10} cm`;
/** The question for widths an 0.8 file kept ten times too large. Pure; tested in upgrade.test.ts. */
export function widthQuestion(repairs: WidthRepair[], fileName: string): { text: string; yes: string } {
  const rolls = repairs.map(r => r.roll);
  const same = repairs.every(r => r.suggested_mm === repairs[0]!.suggested_mm && r.width_mm === repairs[0]!.width_mm);
  const list = rolls.length > 4 ? `${rolls.slice(0, 4).join(', ')} and ${rolls.length - 4} more` : rolls.join(', ');
  const what = same
    ? `${rolls.length === 1 ? 'Roll' : 'Rolls'} ${list} ${rolls.length === 1 ? 'has' : 'have'} a usable width of ${cm(repairs[0]!.width_mm)} (${(repairs[0]!.width_mm / 1000).toFixed(1)} m)`
    : `Rolls ${list} have usable widths over 5 m (${repairs.map(r => `${r.roll} ${cm(r.width_mm)}`).join(', ')})`;
  return {
    text: `${fileName}: ${what}. No fabric is that wide: BETA 0.8 kept a width typed in millimetres in its centimetre field ten times too large. Use ${same ? cm(repairs[0]!.suggested_mm) : 'the corrected widths'}? The rest of the file is not changed.`,
    yes: same ? `Use ${cm(repairs[0]!.suggested_mm)}` : 'Use the corrected widths',
  };
}

/** The file with 0.8 widths corrected after the person agreed; the file itself when it has none; null when they
 * said no (then nothing is opened). */
export async function repairWidths<T>(value: T, fileName: string): Promise<T | null> {
  let repairs: WidthRepair[] = [], fixed: T | null = null;
  try {
    const { loadJobDbWasm } = await import('./jobdb');
    const rust = await loadJobDbWasm();
    const reply = JSON.parse(rust.jobdb_legacy_widths(JSON.stringify(value))) as { repairs: WidthRepair[]; fixed: T | null };
    repairs = reply.repairs; fixed = reply.fixed;
  } catch { return value; }
  if (!repairs.length || fixed == null) return value;
  const q = widthQuestion(repairs, fileName);
  return (await ask(q.text, q.yes)) ? fixed : null;
}

/** What 0.8 kept in this browser, in words ("floor lay UP08-LAY4, 3 rolls, a cut plan"), or '' when there is none. */
export function legacySummary(storage: Pick<Storage, 'getItem'>): string {
  const parts: string[] = [];
  try {
    const floor = JSON.parse(storage.getItem('beta-floor-v1') ?? 'null') as { lays?: Array<{ id: string }>; register?: { rolls?: unknown[] } } | null;
    const lays = floor?.lays ?? [], rolls = floor?.register?.rolls ?? [];
    if (lays.length) parts.push(`${lays.length === 1 ? 'floor lay' : `${lays.length} floor lays:`} ${lays.slice(0, 3).map(l => l.id).join(', ')}${lays.length > 3 ? '…' : ''}`);
    if (rolls.length) parts.push(`${rolls.length} roll${rolls.length === 1 ? '' : 's'}`);
  } catch { /* unreadable: the import screen explains */ }
  // Only 0.8 kept floor records in the browser (1.0 never writes that key). The cut plan screen's own key is still
  // used by 1.0, so it alone is not old work; it is named only next to old floor records.
  if (!parts.length) return '';
  if (storage.getItem('beta-cutting-room-v1')) parts.push('a cut plan and roll list');
  return parts.join(', ');
}

/** True when the person chose to bring 0.8 work in with the History import: the Cutting floor then does not also move
 * the old floor records in on its own (that made duplicates, C14-59). */
export function legacyImportChosen(): boolean { try { return ['import', 'done'].includes(localStorage.getItem(UPGRADE_KEY) ?? ''); } catch { return false; } }

/** On the first start of 1.0 in a browser that has 0.8 work and an empty job database: offer the History import. */
export async function offerLegacyImport(view: { orders(): unknown[]; floorSnapshot(): unknown }): Promise<void> {
  let asked = '';
  try { asked = localStorage.getItem(UPGRADE_KEY) ?? ''; } catch { return; }
  if (asked === 'import') { await resumeLegacyImport(); return; }
  if (asked || view.orders().length || view.floorSnapshot()) return;
  const summary = legacySummary(localStorage);
  if (!summary) return;
  // After the first screen is up and no other dialog is open.
  for (let i = 0; i < 40 && document.querySelector('dialog[open]'); i++) await new Promise(r => setTimeout(r, 500));
  const yes = await ask(`This browser has work from BETA 0.8: ${summary}. Version 1.0 keeps orders, lays and rolls in the job database, so Home, the Library and Reports do not show it yet. Bring it in? You check every item on the History import screen first; nothing changes until you choose Import.`, 'Check and bring it in');
  try { localStorage.setItem(UPGRADE_KEY, yes ? 'import' : 'later'); } catch { /* asked again next time */ }
  if (!yes) return;
  await resumeLegacyImport();
}
let resuming = false;
let noticeObserver: MutationObserver | undefined;
let retainedNotice: HTMLElement | undefined;
const floatingNotice = 'position:fixed;left:12px;right:12px;bottom:36px;z-index:10000;max-width:640px;padding:12px;border:1px solid currentColor;background:Canvas;color:CanvasText';
function placeLegacyNotice(): void {
  const notice = retainedNotice ?? document.getElementById('legacy-import-pending'); if (!notice) return;
  const panel = document.getElementById('rv-panel-history');
  if (panel?.getClientRects().length) {
    if (notice.parentElement !== panel) panel.prepend(notice);
    notice.setAttribute('style', 'padding:12px;border:1px solid currentColor;margin-bottom:12px');
  } else {
    if (notice.parentElement !== document.body) document.body.append(notice);
    notice.setAttribute('style', floatingNotice);
  }
}
function clearLegacyNotice(): void {
  noticeObserver?.disconnect(); noticeObserver = undefined;
  retainedNotice?.remove(); retainedNotice = undefined;
  document.getElementById('legacy-import-pending')?.remove();
}
/** Durable acceptance is cleared only by a completed import or an explicit decline. */
export async function resumeLegacyImport(): Promise<void> {
  if (resuming) return;
  resuming = true;
  const fileName = 'Work from BETA 0.8 in this browser';
  let notice = retainedNotice ?? document.getElementById('legacy-import-pending');
  if (!notice) {
    notice = document.createElement('aside'); notice.id = 'legacy-import-pending'; notice.setAttribute('role', 'status');
    notice.setAttribute('style', floatingNotice);
    const text = document.createElement('p');
    text.textContent = 'Your BETA 0.8 work is still in this browser. It is not in the job database yet. Review it in File > Import > Import old floor records or backup.';
    const retry = document.createElement('button'); retry.textContent = 'Review old work'; retry.onclick = () => { void resumeLegacyImport(); };
    const decline = document.createElement('button'); decline.textContent = 'Keep old work without importing'; decline.onclick = () => finishLegacyImport('later');
    notice.append(text, retry, decline); document.body.append(notice); retainedNotice = notice;
    if (typeof MutationObserver !== 'undefined') {
      noticeObserver = new MutationObserver(placeLegacyNotice);
      noticeObserver.observe(document.getElementById('app') ?? document.body, { attributes: true, subtree: true, attributeFilter: ['hidden', 'data-active-screen'] });
    }
  }
  try {
    const win = window as Window & { __betaPrepareImport?: () => Promise<unknown>; __betaCommand?: (id: string) => boolean };
    await win.__betaPrepareImport?.();
    if (!win.__betaCommand?.('import.history')) throw Error('Import tools are not ready.');
    // Promotion resolves after installShell has installed History's source listener.
    const saved = localStorage.getItem('beta-upgrade-08-source');
    const { makeBackup } = await import('./browser-store');
    const source = saved ? JSON.parse(saved) as unknown : await repairWidths(await makeBackup(), fileName);
    if (!source) { finishLegacyImport('later'); return; }
    try { localStorage.setItem('beta-upgrade-08-source', JSON.stringify(source)); } catch { /* acceptance and original keys still survive */ }
    window.dispatchEvent(new CustomEvent('beta-history-source', { detail: { source, fileName } }));
    placeLegacyNotice();
  } catch { /* The persistent notice offers retry after an offline lazy-load failure. */ }
  finally { resuming = false; }
}
export function finishLegacyImport(choice = 'done'): void {
  localStorage.setItem(UPGRADE_KEY, choice);
  localStorage.removeItem('beta-upgrade-08-source');
  clearLegacyNotice();
}
if (typeof window !== 'undefined') window.addEventListener('storage', event => {
  if (event.key === UPGRADE_KEY && event.newValue === 'import') void resumeLegacyImport();
  else if (event.key === UPGRADE_KEY) clearLegacyNotice();
});
