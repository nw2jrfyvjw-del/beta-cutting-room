import { backupFileName, backupProblem, makeBackup, restoreBackup } from './browser-store';
import { icon } from './icons';
import { find, byId } from './screens';
import { jobDb, sharedJobDb } from './library/jobdb';
import { repairWidths } from './upgrade';
/** Set by build:static. Native deployments retain their existing API transport. */
export const staticMode = (): boolean => import.meta.env.VITE_BETA_STATIC === '1';
export const SERVER_FEATURE_MESSAGE =
  'This feature needs the BETA desktop app or a local BETA server. In this browser edition, use Photo to marker for scanning; everything else works on this device.';

type Say = (text: string, error?: boolean) => void;
/** An in-app question (the shell's confirm dialog); the browser's own box only when the shell is not there. */
type Ask = (text: string, yes: string) => Promise<boolean>;
let ask: Ask = async text => window.confirm(text);

/** Save the project file: all BETA work kept in this browser (styles, cut plan, rolls, floor records, settings)
 * and the job database (orders, markers, lays, rolls), in one file. */
export async function saveBackupFile(say: Say): Promise<void> {
  try {
    const backup: Record<string, unknown> = { ...(await makeBackup()) };
    const db = await jobDb.saveProject();
    if (db) backup.job_database = JSON.parse(await db.text());
    // One line, no indentation: a pretty-printed project file was three times larger (8.4 MB for 2.8 MB, C13-37).
    const blob = new Blob([JSON.stringify(backup)], { type: 'application/json' });
    const url = URL.createObjectURL(blob), link = document.createElement('a');
    link.href = url; link.download = backupFileName(); link.click();
    setTimeout(() => URL.revokeObjectURL(url), 2000);
    say('Project file saved to your downloads. It holds all work in this browser and the job database.');
  } catch (error) { say(`Backup failed: ${error instanceof Error ? error.message : String(error)}`, true); }
}
/** Replace this browser's BETA work with a backup file, then reload.
 * C11-51: the file is read and checked first; only a good project file leads to the question, asked in the app.
 * A wrong file gets a plain sentence, never parser text. */
export async function restoreBackupFile(file: File, say: Say): Promise<void> {
  const notProject = `${file.name} is not a BETA project file. Choose a file saved with File › Save project file.`;
  let value: { format?: unknown; job_database?: unknown; local?: Record<string, string> };
  let canonical: unknown;
  try {
    try { value = JSON.parse(await file.text()) as typeof value; } catch { say(notProject, true); return; }
    if (!value || typeof value !== 'object' || (!/^beta-cutting-room\.backup\//.test(String(value.format ?? '')) && !value.job_database)) { say(notProject, true); return; }
    // fix14b (C14-16): a file from 0.8 with roll widths ten times too large: offer the corrected widths first.
    const repaired = await repairWidths(value, file.name);
    if (!repaired) { say(`${file.name} was not opened. Nothing was changed.`, true); return; }
    value = repaired;
    let legacyFloor: unknown;
    try { legacyFloor = value.local?.['beta-floor-v1'] ? JSON.parse(value.local['beta-floor-v1']) : undefined; } catch { legacyFloor = undefined; }
    canonical = value.job_database ?? (legacyFloor ? { schema_version: 1, revision: 0, name: 'Imported floor backup', records: {}, floor: legacyFloor } : undefined);
    // A bad canonical project must not erase otherwise valid legacy floor/marker work.
    // jobdb_open validates/migrates without committing or changing the current database.
    if (canonical) {
      const { loadJobDbWasm } = await import('./jobdb');
      const rust = await loadJobDbWasm();
      try { rust.jobdb_open(new TextEncoder().encode(JSON.stringify(canonical))); }
      catch (error) { say(`${file.name} cannot be opened: ${plain(error)}. Nothing was changed.`, true); return; }
    }
  } catch (error) { say(`Could not read ${file.name}: ${plain(error)}`, true); return; }
  // fix15a (C15-23): every check before the question. A file with only a job database (no browser part) opens the
  // job database; a browser part that is not right is refused here, not after "Replace and open".
  const browserPart = (value as { local?: unknown; records?: unknown }).local !== undefined || (value as { records?: unknown }).records !== undefined;
  const problem = browserPart ? backupProblem(value) : canonical ? null : notProject;
  if (problem) { say(problem === notProject ? notProject : `${file.name} cannot be opened: ${problem} Nothing was changed.`, true); return; }
  if (!(await ask(`Open ${file.name}? It replaces ${sharedJobDb() ? 'the shared job database on this server, for everyone, and the work saved in this browser' : 'the work saved in this browser'} (orders, styles, markers, cut plans and floor records). Save a project file first if you may need the current work.`, 'Replace and open'))) return;
  try {
    const count = browserPart ? await restoreBackup(value) : 0;
    if (canonical) await jobDb.openProject(new Blob([JSON.stringify(canonical)], { type: 'application/json' }));
    say(`Restored ${count} saved items. Reloading…`);
    window.location.reload();
  } catch (error) { say(`Restore failed: ${plain(error)}`, true); }
}
/** An error as one plain sentence (no stack, no JSON position text). */
function plain(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  return /JSON|Unexpected token|position \d+/i.test(text) ? 'the file is not readable' : text.replace(/\s+/g, ' ').trim().slice(0, 200);
}

/** One "Save a backup file" button and one "Restore from a backup file" button (a hidden file input behind it). */
function backupButtons(prefix: string, say: Say, buttonClass = ''): HTMLElement[] {
  const save = document.createElement('button');
  save.type = 'button'; save.id = `${prefix}-save`; if (buttonClass) save.className = buttonClass;
  save.innerHTML = `${icon('download')}<span>Save project file</span>`;
  const file = document.createElement('input');
  file.type = 'file'; file.id = `${prefix}-restore`; file.accept = '.json,application/json'; file.hidden = true;
  file.setAttribute('aria-label', 'Project file to open');
  const restore = document.createElement('button');
  restore.type = 'button'; restore.id = `${prefix}-restore-button`; if (buttonClass) restore.className = buttonClass;
  restore.innerHTML = `${icon('upload')}<span>Open project file…</span>`;
  save.onclick = () => void saveBackupFile(say);
  restore.onclick = () => file.click();
  file.onchange = () => { const chosen = file.files?.[0]; file.value = ''; if (chosen) void restoreBackupFile(chosen, say); };
  return [save, restore, file];
}

/** Explain unavailable capabilities at their point of use without hiding local tools. */
export function installStaticNotices(say: Say = () => {}, confirm?: Ask): void {
  if (confirm) ask = confirm;
  if (!staticMode()) return;
  // The note sits in the top-bar status popover (one click away), not as a banner above every screen.
  const where = find('#status-where') ?? find('#content');
  const notice = document.createElement('div');
  notice.id = 'static-mode-note';
  notice.className = 'static-note no-print';
  const summary = document.createElement('strong');
  summary.textContent = 'Browser edition · no server or install needed';
  const text = document.createElement('p');
  text.textContent = 'Everything runs on this device: DXF import, photo scanning, nesting, editing, Pattern, cut plans, rolls, spreading, bundles and tickets, floor tracking, reports and factory files (PLT, DXF, PDF, SVG, ISO). Your work is saved in this browser only. Save a project file (File menu, Ctrl+S) to keep it or move it to another computer.';
  notice.append(summary, text);
  if (where?.id === 'status-where') { where.textContent = ''; where.append(notice); } else where?.prepend(notice);

  // Backup: in the "⋯" menu (every screen) and on the Cutting floor screen, next to the floor-record backup.
  const extra = find('#topbar-extra');
  if (extra) {
    extra.setAttribute('aria-label', 'Theme, backup and About');
    const about = find('#about-button');
    if (about?.parentElement === extra) about.before(...backupButtons('backup', say)); else extra.append(...backupButtons('backup', say));
    find('#topbar-more')?.setAttribute('data-tip', 'Theme, backup and About');
  }
  const floorBackups = find('.floor-backups');
  if (floorBackups) {
    // Two labelled groups, so nobody mistakes the floor-record backup for the whole-app one.
    const group = (id: string, title: string, items: Node[]) => {
      const box = document.createElement('div');
      box.className = 'backup-group'; box.setAttribute('role', 'group'); box.setAttribute('aria-labelledby', id);
      const head = document.createElement('span'); head.id = id; head.className = 'backup-group-title'; head.textContent = title;
      box.append(head, ...items); return box;
    };
    const floorOnly = group('floor-only-backup-title', 'Floor records only', Array.from(floorBackups.childNodes));
    floorBackups.append(group('app-backup-title', 'All work in this browser', backupButtons('floor-app-backup', say)), floorOnly);
  }

  // Only the board-photo digitizer still needs the desktop app or a server.
  const digitize = byId('screen-5');
  if (digitize) {
    const hint = document.createElement('p');
    hint.className = 'notice warn static-feature-note';
    hint.setAttribute('role', 'note');
    hint.textContent = 'This digitizing panel needs the desktop app or server. Use Photo to marker for scanning directly in this browser.';
    digitize.prepend(hint);
  }
  find<HTMLElement>('#token-button')?.setAttribute('hidden', '');
  const runs = find<HTMLInputElement>('#runs');
  if (runs) { runs.value = '1'; runs.disabled = true; runs.closest('label')?.setAttribute('hidden', ''); }
}
