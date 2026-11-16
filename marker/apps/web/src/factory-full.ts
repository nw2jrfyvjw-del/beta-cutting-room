import { apiFetch, isDesktop } from './transport';
import { installDesktop } from '../../desktop/src/native';
import { installMarkerWorkspace } from './editor-workspace';
import { installShell } from './shell';
import { staticMode, installStaticNotices } from './static-mode';
import { label } from './floor-i18n';
import './style.css';
// Screen styles after the design system so they can refine it.
import './quick/quick.css';
import './style/style.css';
import './tour/tour.css';
import './launch.css';
// The shell frame last: it sizes the work screens (they used to size themselves to the window).
import './shell/shell.css';
import { find } from './screens';
import { bootStep } from './boot';

export async function startFactory(onShellReady?: (shell: ReturnType<typeof installShell>) => void): Promise<ReturnType<typeof installShell>> {
bootStep(70, 'Starting the app…');
const app = find<HTMLDivElement>('#app')!;
app.innerHTML = `<header class="topbar"><span id="server-status" class="connection" role="status">Checking local server…</span></header>`;
// The marker workspace (and the screens that share its document) builds first; the shell then arranges every screen.
const marker = installMarkerWorkspace(app, { askToken: () => shell.askToken() });
const message = marker.message;
const $ = <T extends Element = HTMLElement>(selector: string): T => find<T>(selector)!;
const shell = installShell({ show: index => marker.show(index), message, recheck: checkHealth, state: marker.state });
function checkHealth(): void {
  if (staticMode()) { marker.setServerOnline(false); browserStatus(); return; }
  void apiFetch('/api/health').then(async response => {
    if (response.status === 401 && !isDesktop()) { $('#server-status').textContent = 'Server needs an access token'; $('#server-status').classList.remove('connected'); shell.askToken(); return; }
    if (!response.ok) throw new Error();
    const health = await response.json() as { ok: boolean; version: string }; if (!health.ok) throw new Error();
    marker.setServerOnline(true);
    delete $('#server-status').dataset.floorLabel; $('#server-status').removeAttribute('title');
    $('#server-status').textContent = `${isDesktop() ? 'Desktop app' : 'Local server'} · v${health.version}`; $('#server-status').classList.add('connected');
    whereText(isDesktop() ? 'status_desktop' : 'status_server');
  }).catch(() => { marker.setServerOnline(false); browserStatus(); if (!staticMode()) whereText('status_offline_server'); });
}
/** One line in the status popover: where BETA runs and what that means. The static build adds its own note there. */
function whereText(key: 'status_desktop' | 'status_server' | 'status_offline_server'): void {
  const where = find<HTMLElement>('#status-where'); if (!where) return;
  where.textContent = label(key);
}
/** No server: the Rust engine runs in this browser (drawing, grading, checks and nesting). One plain status. */
function browserStatus(): void {
  const status = $('#server-status');
  status.textContent = label('status_browser');
  status.title = label(staticMode() ? 'status_browser_tip' : 'status_offline_tip'); status.classList.add('connected');
}
checkHealth();
installStaticNotices(message, (text, yes) => shell.confirm(text, yes));

window.dispatchEvent(new Event('beta-jobdb'));
void installDesktop({ get: marker.state, open: next => marker.open(next), busy: marker.busy, message, planning: marker.planning, saved: marker.saved, restorePlanning: value => marker.restorePlanning(value) });

onShellReady?.(shell);
await marker.ready;
return shell;
}
