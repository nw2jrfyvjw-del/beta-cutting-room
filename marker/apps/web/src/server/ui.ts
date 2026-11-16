/** Shared job database on a BETA server, in the app (C14-01): sign-in and first-run setup, the user and role in the
 * status bar, controls the role may not use (disabled, with the reason), the connection state, and for admins the
 * audit log and the users.
 *
 * Nothing here runs in browser-only use: connectShared() answers false at once when the page did not come from a
 * BETA server with a job file. The rules themselves are in Rust on the server (roles, conflicts, identity). */
import './server.css';
import type { Engine, JobDatabase, Project, SessionEngine } from '../jobdb/contract';
import { ask as confirmAsk } from '../ask';
import { icon } from '../icons';
import { localDateTimeText, localDay } from '../dates';
import { currentOrderId } from '../library/context';
import { describeAction, auditRows, type AuditRow } from './audit-view';
import { applyRules, lockedReason, type Locks } from './permissions';
import { setMenuGuard } from '../shell/contextmenu';
import { call, changePassword, forgetServer, probe, ServerError, sessionToken, setSessionToken, setup, signIn, signInToken, signOut, type Probe, type SessionInfo } from './session';
import { createSharedDatabase, editing, type Connection, type SharedDatabase } from './shared-db';

const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));

interface ViewHost {
  attach(db: JobDatabase, live: boolean): Promise<void>;
  refreshView(): Promise<void>;
  execute(command: import('../jobdb/contract').Command): Promise<unknown>;
}
interface SharedState { info: SessionInfo; db: SharedDatabase; connection: Connection; detail: string }
let shared: SharedState | null = null;

/** Status of the shared database for the shell's status bar; null in browser-only use. */
export function sharedSource(): { user: string; role: string; connection: Connection; revision: number } | null {
  if (!shared?.info.user) return null;
  return { user: shared.info.user.name, role: shared.info.user.role_label, connection: shared.connection, revision: shared.db.revision() };
}

/** Show a line in the app's message area (the toast). */
function say(text: string, error = false): void {
  const el = document.getElementById('message');
  if (!el) return;
  el.hidden = !text; el.textContent = text; el.classList.toggle('error', error);
}

// ----- Dialogs -----

function dialog(): HTMLDialogElement {
  let d = document.getElementById('server-dialog') as HTMLDialogElement | null;
  if (d) return d;
  document.body.insertAdjacentHTML('beforeend', `<dialog id="server-dialog" class="server-dialog" aria-labelledby="srv-title" aria-describedby="srv-text"><form class="dialog-body" id="srv-form" novalidate>
    <div class="srv-brand">${icon('library')}<span>BETA Cutting Room · shared job database</span></div>
    <h2 id="srv-title"></h2><p id="srv-text"></p><div id="srv-fields" class="srv-fields"></div>
    <p id="srv-error" class="error-text" role="alert"></p>
    <div class="dialog-actions" id="srv-actions"></div></form></dialog>`);
  d = document.getElementById('server-dialog') as HTMLDialogElement;
  // Sign-in is needed to use the shared data: Escape does not close it.
  d.addEventListener('cancel', event => event.preventDefault());
  return d;
}

interface Field { id: string; label: string; type?: string; autocomplete?: string; hint?: string }
interface Form { title: string; text: string; fields: Field[]; submit: string; extra?: string; remember?: boolean }
/** A problem with the last answer, shown when the form appears again; typed values (not passwords) stay. */
let pendingError = '';
const typedValues: Record<string, string> = {};
/** Show one form in the server dialog and resolve with its values when the person submits it. A second button
 * (data-alt) resolves with `{ alt: '<value>' }`. */
function ask(form: Form): Promise<Record<string, string>> {
  const d = dialog();
  const $ = <T extends HTMLElement>(sel: string) => d.querySelector<T>(sel)!;
  $('#srv-title').textContent = form.title;
  $('#srv-text').textContent = form.text;
  $('#srv-error').textContent = pendingError;
  const hadError = !!pendingError;
  pendingError = '';
  $('#srv-fields').innerHTML = form.fields.map(f => `<label>${esc(f.label)}<input id="${f.id}" name="${f.id}" type="${f.type ?? 'text'}" autocomplete="${f.autocomplete ?? 'off'}" spellcheck="false" required${f.hint ? ` aria-describedby="${f.id}-hint"` : ''}></label>${f.hint ? `<p class="hint" id="${f.id}-hint">${esc(f.hint)}</p>` : ''}`).join('')
    + (form.remember ? '<label class="srv-check"><input type="checkbox" id="srv-remember" checked> Stay signed in on this computer (for 7 days; untick on a shared computer: then 12 hours or until the browser closes)</label>' : '');
  $('#srv-actions').innerHTML = `${form.extra ?? ''}<button type="submit" class="primary" id="srv-submit">${esc(form.submit)}</button>`;
  for (const f of form.fields) if (f.type !== 'password' && typedValues[f.id]) d.querySelector<HTMLInputElement>(`#${f.id}`)!.value = typedValues[f.id]!;
  if (!d.open) d.showModal();
  // After a refusal the cursor goes to the first password (or empty) field, so the person can type again at once.
  const inputs = Array.from(d.querySelectorAll<HTMLInputElement>('#srv-fields input'));
  (hadError ? inputs.find(i => i.type === 'password' || !i.value) : inputs[0])?.focus();
  return new Promise(resolve => {
    const form$ = $<HTMLFormElement>('#srv-form');
    const done = (values: Record<string, string>) => { form$.onsubmit = null; d.querySelectorAll<HTMLButtonElement>('[data-alt]').forEach(b => b.onclick = null); resolve(values); };
    form$.onsubmit = event => {
      event.preventDefault();
      const values: Record<string, string> = {};
      for (const f of form.fields) { values[f.id] = (d.querySelector<HTMLInputElement>(`#${f.id}`)!.value); if (f.type !== 'password') typedValues[f.id] = values[f.id]!; }
      const empty = form.fields.find(f => !values[f.id]?.trim());
      if (empty) { $('#srv-error').textContent = `Type the ${empty.label.toLowerCase()}.`; d.querySelector<HTMLInputElement>(`#${empty.id}`)!.focus(); return; }
      values.remember = d.querySelector<HTMLInputElement>('#srv-remember')?.checked === false ? '' : '1';
      done(values);
    };
    d.querySelectorAll<HTMLButtonElement>('[data-alt]').forEach(b => b.onclick = () => done({ alt: b.dataset.alt ?? '' }));
  });
}
function formError(text: string): void { pendingError = text; const e = document.querySelector('#srv-error'); if (e) e.textContent = text; }
function busy(on: boolean): void { const b = document.querySelector<HTMLButtonElement>('#srv-submit'); if (b) { b.disabled = on; b.setAttribute('aria-busy', String(on)); } }
function closeDialog(): void { const d = document.getElementById('server-dialog') as HTMLDialogElement | null; if (d?.open) d.close(); }

/** Ask until the person is signed in. Returns the session, or null when they chose this browser only. */
async function signInFlow(first: Probe): Promise<SessionInfo | null> {
  let p = first;
  for (;;) {
    if (p.kind === 'none') return null;
    if (p.kind === 'unreachable') {
      const v = await Promise.race([
        ask({ title: 'The BETA server does not answer', text: `This app was opened from a BETA server with a shared job database, but the server does not answer now (${p.error}). The data is on the server, so it cannot be shown or changed until the connection is back. BETA tries again every 10 seconds.`, fields: [], submit: 'Try again',
          extra: '<button type="button" data-alt="local" class="ghost">Use this browser only</button>' }),
        new Promise<Record<string, string>>(resolve => setTimeout(() => resolve({}), 10000)),
      ]);
      if (v.alt === 'local') {
        forgetServer(); closeDialog();
        say('This browser now uses its own job database. It is not shared. Open the server address again to use the shared one.');
        return null;
      }
      p = await probe(); continue;
    }
    if (p.kind === 'token') {
      const v = await ask({ title: 'Server access token', text: 'This BETA server keeps one shared job database and is protected with one access token (it has no user accounts). Type the token your administrator gave you.', fields: [{ id: 'srv-token', label: 'Access token', type: 'password' }], submit: 'Connect', remember: true });
      busy(true);
      try { await signInToken(v['srv-token']!.trim(), !!v.remember); p = await probe(); }
      catch (error) { formError((error as ServerError).status === 401 ? 'That is not the server\'s access token.' : (error as Error).message); }
      busy(false);
      if (p.kind === 'token' && !pendingError) formError('That is not the server\'s access token.');
      continue;
    }
    const info = p.info;
    if (info.user) { closeDialog(); return info; }
    if (info.setup) {
      const recovery = !!info.recovery;
      const v = await ask({
        title: recovery ? 'Make an admin for this BETA server' : 'Set up this BETA server',
        text: recovery
          ? 'No admin can sign in on this server (every admin was stopped or removed). Enter the recovery code shown in the window where the server was started. The name you type becomes an admin with this password: an existing user keeps their name, or a new user is added. The code works once.'
          : 'This server has a shared job database but no users yet. Make the first admin. The setup code is shown in the window where the server was started; it works once.',
        fields: [{ id: 'srv-code', label: recovery ? 'Recovery code' : 'Setup code', hint: 'Like ABCD-EFGH-JKMN.' }, { id: 'srv-name', label: recovery ? 'Admin name' : 'Your name', autocomplete: 'username' },
          { id: 'srv-pass', label: 'Password', type: 'password', autocomplete: 'new-password', hint: PASSWORD_RULE }, { id: 'srv-pass2', label: 'Password again', type: 'password', autocomplete: 'new-password' }],
        submit: 'Make admin and sign in', remember: true });
      if (v['srv-pass'] !== v['srv-pass2']) { formError('The two passwords are not the same.'); continue; }
      busy(true);
      try { await setup(v['srv-code']!, v['srv-name']!.trim(), v['srv-pass']!, !!v.remember); setSessionToken(); p = await probe(); }
      catch (error) { formError((error as Error).message); }
      busy(false); continue;
    }
    if (info.users === false) { p = { kind: 'token' }; continue; }
    const v = await ask({ title: 'Sign in', text: 'This BETA server keeps one job database for the whole factory. Sign in with the user name and password your admin gave you.',
      fields: [{ id: 'srv-name', label: 'User name', autocomplete: 'username' }, { id: 'srv-pass', label: 'Password', type: 'password', autocomplete: 'current-password' }],
      submit: 'Sign in', remember: true, extra: '<button type="button" data-alt="token" class="ghost">Use an API token instead</button>' });
    busy(true);
    try {
      if (v.alt === 'token') {
        busy(false);
        const t = await ask({ title: 'Sign in with a token', text: 'A per-user API token from the users file (for test machines and scripts). Most people sign in with a name and password.', fields: [{ id: 'srv-token', label: 'API token', type: 'password' }], submit: 'Sign in', remember: true });
        busy(true);
        await signInToken(t['srv-token']!.trim(), !!t.remember); setSessionToken();
      } else {
        await signIn(v['srv-name']!.trim(), v['srv-pass']!, !!v.remember); setSessionToken();
      }
      p = await probe();
    } catch (error) { formError((error as Error).message); }
    busy(false);
  }
}

// ----- Status bar, account panel, connection -----

function statusItem(): HTMLButtonElement | null {
  let b = document.getElementById('sb-server') as HTMLButtonElement | null;
  if (b) return b;
  const source = document.getElementById('sb-source');
  if (!source) return null;
  source.insertAdjacentHTML('afterend', '<button type="button" class="sb-item sb-server" id="sb-server" aria-haspopup="dialog"></button>');
  b = document.getElementById('sb-server') as HTMLButtonElement;
  b.addEventListener('click', openAccount);
  return b;
}
/** The password rule people see (the server checks it: check_password in beta-marker-jobdb server.rs). */
const PASSWORD_RULE = 'At least 8 characters. Not only digits, not one character repeated, not a run like abcdefgh, not a common password like password123, not your name.';
const CONNECTION: Record<Connection, { text: string; tip: string }> = {
  online: { text: 'Connected', tip: 'Changes are saved on the server at once. Other people\'s changes appear within a few seconds.' },
  checking: { text: 'Checking…', tip: 'The answer to your last change was lost. BETA is asking the server whether it was saved; changes wait until then.' },
  offline: { text: 'No connection', tip: 'The server does not answer. You can look at the data on screen; changes are refused until the connection is back.' },
  'signed-out': { text: 'Signed out', tip: 'Your sign-in has ended. Sign in again to change data.' },
};
function renderStatus(): void {
  const b = statusItem();
  if (!b || !shared?.info.user) return;
  const u = shared.info.user, c = CONNECTION[shared.connection];
  b.dataset.connection = shared.connection;
  b.innerHTML = `${icon(shared.connection === 'online' ? 'library' : 'alert')}<span class="sb-server-user">${esc(u.name)} · ${esc(u.role_label)}</span><span class="sb-server-dot" aria-hidden="true"></span><span class="sb-server-state">${esc(c.text)}</span>`;
  b.title = `Shared job database on this server, revision ${shared.db.revision()}. Signed in as ${u.name} (${u.role_label}). ${c.tip}`;
  b.setAttribute('aria-label', `Shared job database: signed in as ${u.name}, role ${u.role_label}, ${c.text}. Open account and server options.`);
  document.documentElement.dataset.shared = shared.connection;
  // C15-12: the browser edition's status says "Runs in this browser"; on a server the data is on the server.
  const where = document.getElementById('server-status');
  if (where) {
    where.textContent = 'Shared job database on this server';
    where.title = 'Orders, styles, markers, cut plans, lays, rolls and floor records are saved on this BETA server for everyone who signs in. Drawing, nesting and files are worked out in this browser.';
  }
  // The browser edition's "where BETA runs" note says work stays in this browser; on a server it does not.
  const note = document.querySelector('#static-mode-note');
  if (note && !note.hasAttribute('data-shared')) {
    note.setAttribute('data-shared', '');
    note.querySelector('strong')!.textContent = 'Shared job database on this server';
    note.querySelector('p')!.textContent = 'Orders, styles, markers, cut plans, lays, rolls and floor records are saved on this BETA server, for everyone who signs in. Drawing, nesting, plans and files are worked out in this browser. Marker and pattern work in progress (before you save it to the job database) stays in this browser.';
  }
  window.dispatchEvent(new Event('beta-shared'));
}

function openAccount(): void {
  if (!shared?.info.user) return;
  let d = document.getElementById('account-dialog') as HTMLDialogElement | null;
  if (!d) {
    document.body.insertAdjacentHTML('beforeend', '<dialog id="account-dialog" class="account-dialog" aria-labelledby="acct-title"><div class="dialog-body" id="acct-body"></div></dialog>');
    d = document.getElementById('account-dialog') as HTMLDialogElement;
    d.addEventListener('click', event => {
      const t = (event.target as Element).closest<HTMLElement>('[data-acct]');
      if (!t) return;
      const act = t.dataset.acct;
      if (act === 'close') d!.close();
      else if (act === 'audit' || act === 'users') { d!.close(); void openAdmin(act); }
      else if (act === 'reload') { void shared?.db.reload().then(changed => say(changed ? 'Loaded the latest data from the server.' : 'You already have the latest data.')); d!.close(); }
      else if (act === 'signout') { void signOut().then(() => location.reload()); }
      else if (act === 'password') showPasswordForm(d!);
    });
  }
  const u = shared.info.user, perms = shared.info.permissions ?? {};
  const role = shared.info.roles?.find(r => r.role === u.role);
  const can = Object.entries(perms).filter(([k, p]) => p.allowed && !k.startsWith('put:')).length;
  const admin = u.role === 'admin';
  d.querySelector('#acct-body')!.innerHTML = `<h2 id="acct-title">${esc(u.name)}</h2>
    <dl class="facts"><div><dt>Role</dt><dd><strong>${esc(u.role_label)}</strong>${role ? ` · ${esc(role.summary)}` : ''}</dd></div>
      <div><dt>Job database</dt><dd>Shared on this server · revision ${shared.db.revision()}</dd></div>
      <div><dt>Connection</dt><dd>${esc(CONNECTION[shared.connection].text)}. ${esc(CONNECTION[shared.connection].tip)}</dd></div></dl>
    <p class="hint">${admin ? 'You can change everything.' : can ? 'Buttons your role cannot use are greyed out; hold the pointer on one to see why.' : 'You can look at everything. Buttons that change data are greyed out.'} Every change is recorded with your name in the audit log.</p>
    ${admin && shared.info.problem ? `<p class="error-text" role="alert">${esc(shared.info.problem)}</p>` : ''}
    ${admin ? '<p class="hint">Download a backup: one file with the whole job database as it is now, also while people work. Keep it on another computer; the users file is not in it.</p>' : ''}
    <div class="dialog-actions">${admin ? `<button type="button" data-acct="audit">${icon('text')}Audit log</button><button type="button" data-acct="users">${icon('key')}Users</button><a class="button" href="/api/jobdb/backup" download data-acct="backup">${icon('download')}Download a backup</a>` : ''}<button type="button" data-acct="reload">${icon('rotate')}Load latest now</button>${shared.info.users !== false ? `<button type="button" data-acct="password">${icon('key')}Change my password…</button>` : ''}<button type="button" data-acct="signout" class="danger">Sign out</button><button type="button" data-acct="close" class="primary">Close</button></div>`;
  d.showModal();
}

/** Change my own password in the account dialog. The server ends my other sign-ins (C15-09). */
function showPasswordForm(d: HTMLDialogElement): void {
  const body = d.querySelector('#acct-body')!;
  body.querySelector('#acct-pass')?.remove();
  body.insertAdjacentHTML('beforeend', `<form id="acct-pass" class="acct-pass" novalidate><h3>Change my password</h3>
    <label>Current password<input id="acct-old" type="password" autocomplete="current-password"></label>
    <label>New password<input id="acct-new" type="password" autocomplete="new-password" aria-describedby="acct-new-hint"></label>
    <label>New password again<input id="acct-new2" type="password" autocomplete="new-password"></label>
    <p class="hint" id="acct-new-hint">${esc(PASSWORD_RULE)} Your sign-ins on other computers end.</p>
    <p class="error-text" id="acct-pass-error" role="alert"></p>
    <div class="dialog-actions"><button type="submit" class="primary">Change password</button></div></form>`);
  const form = body.querySelector<HTMLFormElement>('#acct-pass')!;
  form.querySelector<HTMLInputElement>('#acct-old')!.focus();
  form.addEventListener('submit', async event => {
    event.preventDefault();
    const v = (id: string) => form.querySelector<HTMLInputElement>(id)!.value;
    const error = form.querySelector('#acct-pass-error')!;
    if (v('#acct-new') !== v('#acct-new2')) { error.textContent = 'The two new passwords are not the same.'; return; }
    try { const r = await changePassword(v('#acct-old'), v('#acct-new')); form.remove(); say(r.done); }
    catch (e) { error.textContent = (e as Error).message; }
  });
}

// ----- Admin screen: audit log and users -----

let auditFilter = { text: '', user: '', from: '' }, auditLimit = 200;
async function openAdmin(tab: 'audit' | 'users'): Promise<void> {
  if (shared?.info.user?.role !== 'admin') return;
  let d = document.getElementById('server-admin') as HTMLDialogElement | null;
  if (!d) {
    document.body.insertAdjacentHTML('beforeend', `<dialog id="server-admin" class="server-admin" aria-labelledby="adm-title"><div class="dialog-body">
      <header class="adm-head"><h2 id="adm-title">Server</h2><div class="tabbar" role="tablist" aria-label="Server">
        <button type="button" role="tab" id="adm-tab-audit" data-adm-tab="audit" aria-controls="adm-panel">${icon('text')}Audit log</button>
        <button type="button" role="tab" id="adm-tab-users" data-adm-tab="users" aria-controls="adm-panel">${icon('key')}Users</button></div>
        <button type="button" class="icon-btn ghost" data-adm-close aria-label="Close">${icon('close')}</button></header>
      <div id="adm-panel" role="tabpanel" class="adm-panel"></div></div></dialog>`);
    d = document.getElementById('server-admin') as HTMLDialogElement;
    d.addEventListener('click', event => {
      const t = event.target as Element;
      if (t.closest('[data-adm-close]')) d!.close();
      const tabButton = t.closest<HTMLElement>('[data-adm-tab]');
      if (tabButton) void showAdminTab(tabButton.dataset.admTab as 'audit' | 'users');
    });
  }
  if (!d.open) d.showModal();
  await showAdminTab(tab);
}
async function showAdminTab(tab: 'audit' | 'users'): Promise<void> {
  const d = document.getElementById('server-admin')!;
  d.dataset.tab = tab;
  for (const b of Array.from(d.querySelectorAll<HTMLElement>('[data-adm-tab]'))) { const on = b.dataset.admTab === tab; b.setAttribute('aria-selected', String(on)); b.tabIndex = on ? 0 : -1; }
  d.querySelector('#adm-panel')!.setAttribute('aria-labelledby', `adm-tab-${tab}`);
  if (tab === 'audit') renderAudit(); else await renderUsers();
}

function renderAudit(): void {
  const panel = document.getElementById('adm-panel');
  if (!panel || !shared) return;
  const project = shared.db.peek?.() as Project | undefined;
  const rows = auditRows(project?.audit ?? [], project?.records ?? {});
  const users = [...new Set(rows.map(r => r.user))].sort();
  const text = auditFilter.text.trim().toLowerCase();
  const shown = rows.filter(r => (!auditFilter.user || r.user === auditFilter.user) && (!auditFilter.from || localDay(r.at) >= auditFilter.from)
    && (!text || `${r.user} ${r.what} ${r.changes.map(c => `${c.record} ${c.field} ${c.old} ${c.new}`).join(' ')}`.toLowerCase().includes(text)));
  panel.innerHTML = `<div class="adm-tools"><label>Search<input type="search" id="adm-q" value="${esc(auditFilter.text)}" placeholder="Order, roll, field…"></label>
      <label>User<select id="adm-user"><option value="">Everyone</option>${users.map(u => `<option${u === auditFilter.user ? ' selected' : ''}>${esc(u)}</option>`).join('')}</select></label>
      <label>From<input type="date" id="adm-from" value="${esc(auditFilter.from)}"></label>
      <span class="push"></span><button type="button" class="small" id="adm-csv">${icon('download')}Download CSV</button></div>
    <p class="hint" role="status">${shown.length} of ${rows.length} changes, newest first. Every change made on this server is here with the person's name and the time on this computer's clock. Each entry lists up to 200 changed fields; a bigger change ends with “and N more changes”.${rows.some(r => !r.changes.length) ? ' Changes made before version 1.0 show what was done, without the old and new values.' : ''}</p>
    <div class="table-wrap"><table class="adm-table"><caption class="sr-only">Audit log</caption><thead><tr><th scope="col">When</th><th scope="col">Who</th><th scope="col">What</th><th scope="col">Changes</th></tr></thead>
    <tbody>${shown.slice(0, auditLimit).map(auditRow).join('') || '<tr><td colspan="4">No changes match.</td></tr>'}</tbody></table></div>
    ${shown.length > auditLimit ? `<p><button type="button" class="small" id="adm-more">Show ${Math.min(200, shown.length - auditLimit)} more</button></p>` : ''}`;
  const q = panel.querySelector<HTMLInputElement>('#adm-q')!;
  q.addEventListener('input', () => { auditFilter.text = q.value; auditLimit = 200; const at = q.selectionStart; renderAudit(); const n = document.querySelector<HTMLInputElement>('#adm-q'); n?.focus(); n?.setSelectionRange(at, at); });
  panel.querySelector<HTMLSelectElement>('#adm-user')!.addEventListener('change', e => { auditFilter.user = (e.target as HTMLSelectElement).value; renderAudit(); });
  panel.querySelector<HTMLInputElement>('#adm-from')!.addEventListener('change', e => { auditFilter.from = (e.target as HTMLInputElement).value; renderAudit(); });
  panel.querySelector('#adm-more')?.addEventListener('click', () => { auditLimit += 200; renderAudit(); });
  panel.querySelector('#adm-csv')!.addEventListener('click', () => {
    const cell = (v: string) => /[",\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v;
    const lines = ['When,Who,What,Record,Field,Old,New', ...shown.flatMap(r => (r.changes.length ? r.changes : [{ record: '', field: '', old: '', new: '' }])
      .map(c => [localDateTimeText(r.at), r.user, r.what, c.record, c.field, c.old, c.new].map(v => cell(String(v ?? ''))).join(',')))];
    const url = URL.createObjectURL(new Blob([`﻿${lines.join('\r\n')}\r\n`], { type: 'text/csv' }));
    const a = document.createElement('a'); a.href = url; a.download = `beta-audit-${localDay(Date.now())}.csv`; a.click(); setTimeout(() => URL.revokeObjectURL(url), 2000);
  });
}
function auditRow(r: AuditRow): string {
  const changes = r.changes.map(c => `<li><span class="adm-rec">${esc(c.record)}</span> ${esc(c.field)}${c.old || c.new ? `: <span class="adm-old">${esc(c.old || '—')}</span> → <span class="adm-new">${esc(c.new || '—')}</span>` : ''}</li>`).join('');
  return `<tr><td class="nowrap">${esc(localDateTimeText(r.at))}</td><td>${esc(r.user)}</td><td>${esc(r.what)}</td><td>${changes ? `<ul class="adm-changes">${changes}</ul>` : '<span class="hint">—</span>'}</td></tr>`;
}

interface UserRow { name: string; role: string; role_label: string; password: boolean; token: boolean; disabled: boolean }
/** fix16b (C16-25): how many computers and names wait after wrong passwords. */
function pauseText(p?: { computers: number; names: number }): string {
  if (!p || (!p.computers && !p.names)) return 'Nobody is paused now.';
  const part = (n: number, one: string, many: string) => n ? `${n} ${n === 1 ? one : many}` : '';
  return `Paused now: ${[part(p.computers, 'computer', 'computers'), part(p.names, 'name', 'names')].filter(Boolean).join(' and ')}.`;
}
async function renderUsers(note = ''): Promise<void> {
  const panel = document.getElementById('adm-panel');
  if (!panel || !shared) return;
  let data: { users: UserRow[]; roles: { role: string; label: string; summary: string }[]; revision?: string; problem?: string | null; paused?: { computers: number; names: number } };
  try { data = await call('/api/jobdb/users'); }
  catch (error) { panel.innerHTML = `<p class="error-text" role="alert">${esc((error as Error).message)}</p>`; return; }
  const me = shared.info.user?.name;
  const roleSelect = (id: string, value: string) => `<select id="${id}" aria-label="Role">${data.roles.map(r => `<option value="${r.role}"${r.role === value ? ' selected' : ''}>${esc(r.label)}</option>`).join('')}</select>`;
  panel.innerHTML = `${note ? `<p class="notice" role="status">${esc(note)}</p>` : ''}${data.problem ? `<p class="notice error-text" role="alert"><strong>The users file has a problem.</strong> ${esc(data.problem)}</p>` : ''}
    <div class="table-wrap"><table class="adm-table"><caption class="sr-only">Users</caption><thead><tr><th scope="col">User</th><th scope="col">Role</th><th scope="col">Signs in with</th><th scope="col">Actions</th></tr></thead><tbody>
    ${data.users.map((u, i) => `<tr data-user="${esc(u.name)}"${u.disabled ? ' class="adm-off"' : ''}><td><strong>${esc(u.name)}</strong>${u.name === me ? ' <span class="hint">(you)</span>' : ''}${u.disabled ? ' <span class="tag">sign-in stopped</span>' : ''}</td>
      <td>${roleSelect(`adm-role-${i}`, u.role)}</td><td>${[u.password ? 'password' : '', u.token ? 'API token' : ''].filter(Boolean).join(' and ') || '—'}</td>
      <td><div class="adm-actions"><button type="button" class="small" data-uact="password">New password…</button><button type="button" class="small" data-uact="${u.disabled ? 'enable' : 'disable'}">${u.disabled ? 'Allow sign-in' : 'Stop sign-in'}</button><button type="button" class="small danger" data-uact="remove">Remove</button></div></td></tr>`).join('')}
    </tbody></table></div>
    <form id="adm-add" class="adm-add" novalidate><h3>Add a user</h3><div class="fields"><label>Name<input id="adm-new-name" autocomplete="off"></label><label>Role${roleSelect('adm-new-role', 'viewer')}</label><label>First password<input id="adm-new-pass" type="password" autocomplete="new-password" aria-describedby="adm-new-hint"></label></div>
      <p class="hint" id="adm-new-hint">${esc(PASSWORD_RULE)} Give it to the person; they sign in with it and can change it (their name › Change my password). ${data.roles.map(r => `${r.label}: ${r.summary.toLowerCase()}.`).join(' ')}</p>
      <p class="error-text" id="adm-error" role="alert"></p><button type="submit" class="primary small">${icon('plus')}Add user</button></form>
    <div class="adm-add"><h3>Sign-in pauses</h3><p class="hint" id="adm-pause-hint">${pauseText(data.paused)} After many wrong passwords a computer or a name waits a few minutes. People who signed in on a computer before can still sign in there.</p><button type="button" class="small" data-uact-pauses aria-describedby="adm-pause-hint"${data.paused && (data.paused.computers || data.paused.names) ? '' : ' disabled'}>Clear sign-in pauses</button></div>`;
  panel.querySelector('[data-uact-pauses]')?.addEventListener('click', () => { void change({ action: 'clear_pauses' }); });
  const change = async (body: Record<string, unknown>) => {
    try { const r = await call<{ done: string }>('/api/jobdb/users', { method: 'POST', body: { ...body, revision: data.revision } }); await renderUsers(`Done: ${r.done}. It is in the audit log.`); }
    catch (error) {
      // Another admin changed the users first: show their change, then the person decides again.
      if ((error as ServerError).status === 409) { await renderUsers((error as Error).message); return; }
      const e = panel.querySelector('#adm-error'); if (e) e.textContent = (error as Error).message; say((error as Error).message, true);
    }
  };
  panel.querySelectorAll<HTMLSelectElement>('select[id^="adm-role-"]').forEach(s => s.addEventListener('change', () => { void change({ action: 'role', name: s.closest<HTMLElement>('tr')!.dataset.user, role: s.value }); }));
  panel.querySelectorAll<HTMLButtonElement>('[data-uact]').forEach(b => b.addEventListener('click', async () => {
    const name = b.closest<HTMLElement>('tr')!.dataset.user!, act = b.dataset.uact!;
    if (act === 'password') {
      // An inline field in the row (no browser box): type, then Save.
      const cell = b.closest('td')!;
      cell.innerHTML = `<label class="adm-pass">New password for ${esc(name)}<input type="password" autocomplete="new-password" aria-describedby="adm-pass-hint"></label><span class="hint" id="adm-pass-hint">${esc(PASSWORD_RULE)} Their other sign-ins end.</span><button type="button" class="small primary" data-pass-save>Save</button><button type="button" class="small" data-pass-cancel>Cancel</button>`;
      const input = cell.querySelector<HTMLInputElement>('input')!; input.focus();
      cell.querySelector('[data-pass-save]')!.addEventListener('click', () => { void change({ action: 'password', name, password: input.value }); });
      cell.querySelector('[data-pass-cancel]')!.addEventListener('click', () => { void renderUsers(); });
      return;
    }
    if (act === 'remove' && !(await confirmAsk(`Remove ${name}? They can no longer sign in. Their name stays in the audit log.`, 'Remove user'))) return;
    await change({ action: act, name });
  }));
  panel.querySelector<HTMLFormElement>('#adm-add')!.addEventListener('submit', event => {
    event.preventDefault();
    const v = (id: string) => panel.querySelector<HTMLInputElement>(id)!.value;
    void change({ action: 'add', name: v('#adm-new-name').trim(), role: v('#adm-new-role'), password: v('#adm-new-pass') });
  });
}

/** The order screen keeps its quantity grid while people type (C11-48), so other people's quantity changes are put
 * into the cells here: only cells nobody is typing in and that still show the old saved value. */
function patchGrid(next: Project, before: Project): void {
  const cells = Array.from(document.querySelectorAll<HTMLInputElement>('input[data-qty-colour]'));
  if (!cells.length) return;
  const id = currentOrderId() ?? '';
  const find = (p: Project) => { const r = p.records[id] ?? Object.values(p.records).find(x => x.kind === 'order' && x.data.po_number === id); return r?.kind === 'order' ? r.data.quantities : undefined; };
  const now = find(next), old = find(before);
  if (!now) return;
  const value = (list: typeof now | undefined, c: HTMLInputElement) => list?.find(q => q.colour === c.dataset.qtyColour && q.size === c.dataset.qtySize)?.quantity;
  for (const c of cells) {
    const v = value(now, c), was = value(old, c);
    if (v === undefined || c === document.activeElement || String(v) === c.value) continue;
    if (was !== undefined && c.value !== String(was)) continue; // typed but not saved yet: keep what the person typed
    c.value = String(v);
    c.dispatchEvent(new Event('input', { bubbles: true }));
  }
}

// ----- Start -----

let locks: Locks | null = null;
function permissionsNow(): Record<string, { allowed: boolean; reason: string }> {
  const perms = shared?.info.permissions ?? {};
  if (!shared || shared.connection === 'online') return perms;
  const reason = shared.connection === 'offline' ? 'No connection to the server: changes are paused until it is back.'
    : shared.connection === 'checking' ? 'BETA is checking your last change with the server: wait a moment.'
    : 'Your sign-in has ended: sign in again to change data.';
  return Object.fromEntries(Object.keys(perms).map(k => [k, { allowed: false, reason }]));
}

/** Use the server's shared job database when this page came from one. Returns false for browser-only use. */
export async function connectShared(view: ViewHost, worker: () => { engine: Engine; session?: SessionEngine }, onShared?: () => void): Promise<boolean> {
  if ((window as { __TAURI__?: unknown }).__TAURI__) return false;
  const first = await probe();
  if (first.kind === 'none') return false;
  const info = await signInFlow(first);
  if (!info) return false;
  // int15: reads run in the worker's Rust session (the project stays open there; only questions and deltas move).
  const { engine, session: workerSession } = worker();
  let db: SharedDatabase;
  try {
    db = await createSharedDatabase({ session: info, engine, worker: workerSession, busy: editing,
      // The result of a change whose answer was lost; when it was saved, the status bar says Saved again.
      onNotice: (text, error) => { say(text, error); if (!error) window.dispatchEvent(new CustomEvent('beta-saved', { detail: { where: 'server' } })); },
      onRemote: async (next, before) => { await view.refreshView(); patchGrid(next, before); renderStatus(); if (document.getElementById('server-admin')?.dataset.tab === 'audit') renderAudit(); },
      // fix16b (C16-09): the page loaded the whole job database again because its copy did not match the server's.
      onMismatch: reason => { (window as Window & { __betaMismatches?: string[] }).__betaMismatches = [...((window as Window & { __betaMismatches?: string[] }).__betaMismatches ?? []), reason]; },
      onConnection: (state, detail) => {
        if (!shared) return;
        shared.connection = state; shared.detail = detail; renderStatus(); locks?.refresh();
        if (state === 'offline') say('No connection to the BETA server. The data on screen may be old; changes are paused until the connection is back.', true);
        else if (state === 'checking') say('The answer to your change was lost on the way. BETA is asking the server whether it was saved…');
        else if (state === 'online') say('Connected to the BETA server again.');
        else if (state === 'signed-out') void signInFlow({ kind: 'shared', info: { ...info, user: undefined } }).then(next => { if (next) { shared!.info = next; shared!.connection = 'online'; renderStatus(); locks?.refresh(); void db.reload(); } });
      } });
  } catch (error) {
    // Signed in, but the project did not load (an old sign-in, a server error): start again.
    setSessionToken('', false);
    say(`The shared job database did not load: ${(error as Error).message}`, true);
    return connectShared(view, worker, onShared);
  }
  shared = { info, db, connection: 'online', detail: '' };
  // fix16b (C16-11): an admin is told at once when the server repaired its change journal.
  if (info.problem && info.user?.role === 'admin') say(`The server says: ${info.problem}`, true);
  onShared?.();
  await view.attach(db, true);
  renderStatus();
  window.addEventListener('beta-jobdb', renderStatus);
  locks = applyRules(document, () => permissionsNow(), reason => say(reason, true));
  // Right-click and Row actions entries that change data (Cancel lay, Withdraw approval …) follow the same table.
  setMenuGuard(need => { const p = permissionsNow()[need]; return p && !p.allowed ? p.reason || 'Your role cannot do this.' : ''; }, reason => say(reason, true));
  window.addEventListener('beta-saved', renderStatus);
  window.addEventListener('beta-open-server-admin', () => void openAdmin('audit'));
  // For QA drivers (like window.__betaCommand): the same commands the screens send, through the same view.
  (window as Window & { __betaShared?: unknown }).__betaShared = {
    execute: (command: import('../jobdb/contract').Command) => view.execute(command),
    revision: () => db.revision(), connection: () => shared?.connection, user: () => shared?.info.user, peek: () => db.peek?.(),
    consistency: () => db.consistency(),
  };
  return true;
}

/** The reason a control is locked for the signed-in role, or '' (for tests and screens that want to explain). */
export { lockedReason, describeAction, sessionToken };
