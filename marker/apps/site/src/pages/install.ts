import { html, type Raw } from '../html.ts';
import { ext, pageHead, section } from '../layout.ts';
import { repoLink, site } from '../config.ts';
import { downloadButton, helpSection } from './home.ts';

export function installPage(): Raw {
  const win = site.downloads.windows;
  const port = site.downloads.portable;
  return html`
${pageHead('Install and self-host', 'BETA Cutting Room runs on computers you control. Install the desktop app on a Windows PC, or run the server on your own machine. No account, no cloud and no internet connection are needed for daily work.', 'Self-hosting')}

<div class="wrap">
  <nav class="toc" aria-label="On this page"><ul>
    <li><a href="#windows">Windows desktop app</a></li><li><a href="#portable">Portable ZIP</a></li><li><a href="#server">Server</a></li><li><a href="#requirements">System requirements</a></li><li><a href="#privacy">Privacy</a></li><li><a href="#offline">Offline use</a></li>
  </ul></nav>
</div>

${site.webAppUrl ? section('browser', 'Try it in your browser', html`
<div class="prose">${downloadButton(site.webAppUrl, 'Open the app in your browser', 'btn btn-secondary')}
<p class="small muted">Best for trying and small jobs; for big markers use the desktop app</p></div>`) : ''}

${section('windows', 'Windows desktop app', html`
<div class="split">
  <ol class="steps">
    <li><h3>Download the installer</h3><p>File: <code>${win.file}</code>${win.size ? ` (${win.size})` : ''}.</p>${downloadButton(win.url, 'Download for Windows')}</li>
    <li><h3>Check the file (recommended)</h3><p>Open PowerShell in your Downloads folder and run:</p><pre><code>Get-FileHash -Algorithm SHA256 '.\\${win.file}'</code></pre><p>The result must match the published checksum${win.sha256 ? html`: <code class="break">${win.sha256}</code>` : html` <span class="placeholder-text">(published with the download)</span>`}.</p></li>
    <li><h3>Run the installer</h3><p>It installs for your Windows user only, so you do not need administrator rights. The installer is not code-signed yet, so Windows SmartScreen may warn you. If the checksum matches, choose <strong>More info</strong>, then <strong>Run anyway</strong>.</p></li>
    <li><h3>Check WebView2 (Windows 10 only)</h3><p>The app uses Microsoft’s WebView2 runtime to draw its screens. Windows 11 already has it. Most Windows 10 PCs have it too. If the app does not open on Windows 10, install the <strong>WebView2 Runtime, Evergreen Standalone Installer</strong> from Microsoft. You can copy that installer to the factory PC on a USB drive; the BETA installer never downloads anything.</p></li>
    <li><h3>Start working</h3><p>Open <strong>BETA Cutting Room</strong> from the Start menu. Open a DXF pattern or a project and go from Pattern to Bundles. Projects (<code>.betaproj</code>) save automatically every few seconds and can be recovered after a crash.</p></li>
  </ol>
  <aside class="callout callout-plain">
    <h3>Uninstall</h3>
    <p>Windows Settings → Apps → Installed apps → BETA Cutting Room → Uninstall. Your project files stay where you saved them.</p>
    <h3>Updates</h3>
    <p>Install the new version over the old one. Copy it by USB if the PC has no internet.</p>
  </aside>
</div>`)}

${section('portable', 'Portable ZIP (no installation)', html`
<div class="prose">
  <p>The portable package runs the same app in your web browser, without installing anything. It suits a PC where you cannot install programs.</p>
  <ol>
    <li>Download <code>${port.file}</code>${port.size ? ` (${port.size})` : ''}.${port.url ? html` ${downloadButton(port.url, 'Download portable ZIP', 'btn btn-secondary btn-small')}` : ''}</li>
    <li>Check the file: <code>Get-FileHash -Algorithm SHA256 '.\\${port.file}'</code>. The result must be${port.sha256 ? html` <code class="break">${port.sha256}</code>` : html` <span class="placeholder-text">the published checksum</span>`}.</li>
    <li>Extract the ZIP to a folder you can write to, for example in Documents.</li>
    <li>Run <code>start-server.cmd</code>, then open <code>http://127.0.0.1:7878</code> in your browser. Leave the console window open; <kbd>Ctrl</kbd>+<kbd>C</kbd> stops it.</li>
  </ol>
  <p class="small muted">Browser drafts belong to the browser profile. Export your work before you clear browser data.</p>
</div>`, { cls: 'section-alt' })}

${section('server', 'Server: beta-marker serve', html`
<div class="prose">
  <p>The <code>beta-marker</code> command runs nesting, checks and exports, and can serve the full app to web browsers. Use it on a Linux or Windows machine where you prefer a browser to the desktop app, or for batch work and benchmarks.</p>
  <p>As a factory server it keeps one shared job database for everyone (<code>BETA_JOB_FILE</code>). With a users file (<code>BETA_JOB_USERS</code>) each person signs in with a name and password, has one of six roles (Admin, Pattern, Marker, Cutting, Store, Viewer), and every change is kept in an audit log with the old and new values.</p>
  <div class="callout callout-warn" role="note"><p><strong>Factory network:</strong> by default the server listens only on the same computer (address <code>127.0.0.1</code>). To let other factory PCs connect, start it with <code>--bind</code> and either per-person sign-in (<code>BETA_JOB_USERS</code>) or an access token (<code>--token</code> or <code>BETA_TOKEN</code>); it will not listen on the network without one of them. The server has no HTTPS of its own, so put it behind Caddy or nginx and a firewall. Never expose the server to the internet. Every step: ${repoLink('marker/docs/SELF-HOSTING.md') ? ext(repoLink('marker/docs/SELF-HOSTING.md')!, 'self-hosting guide') : html`<code>marker/docs/SELF-HOSTING.md</code>`}.</p></div>
  ${site.downloads.server.sha256 ? html`<p>Linux archive SHA-256: <code class="break">${site.downloads.server.sha256}</code>.</p>` : ''}
  <h3>Build from source</h3>
  <p>A ready-made Linux server download is ${site.downloads.server.url ? html`available on the <a href="index.html#download">download section</a>` : 'coming soon'}. It targets x86_64 Linux with glibc 2.31 or newer. The 0.7.0 and 0.8.0 archives were checked with Ubuntu glibc 2.31 and with glibc 2.43; the 1.0.0 archive is checked the same way when it is published. On other systems, build it from the source code. You need <strong>Rust</strong> (with the <code>wasm32-unknown-unknown</code> target and a matching <code>wasm-bindgen</code> tool) and <strong>Node.js</strong>.</p>
<pre><code># From the repository root (bash): the six WASM files, then the web app for the server
npm install
export CARGO_TARGET_DIR="$PWD/target"
npm run build:static -w @beta/marker-web
npm run build -w @beta/marker-web

# From marker/: build and start the server
cd marker
cargo run --release -p beta-marker-cli -- serve --port 7878</code></pre>
  <p>Open the address the server prints (for example <code>http://127.0.0.1:7878</code>) in a browser on the same computer. Stop it with <kbd>Ctrl</kbd>+<kbd>C</kbd>. Full details: <code>marker/docs/INSTALL.md</code>.</p>
  <h3>Command-line work</h3>
  <p>Run <code>beta-marker --help</code> to see every command: import, nest, validate, export, serve, bench, plan, pipeline, batch, roll, cutroom, queue and jobdb (backup, restore, check and repair of a shared job file). Each command also has its own <code>--help</code>.</p>
</div>`)}

${section('requirements', 'System requirements', html`
<div class="table-wrap" tabindex="0" role="region" aria-label="System requirements"><table class="data-table">
<caption class="sr-only">Minimum and suggested systems</caption>
<thead><tr><th scope="col"></th><th scope="col">Desktop app</th><th scope="col">Server</th></tr></thead>
<tbody>
<tr><th scope="row">Operating system</th><td>Windows 10 (22H2) or Windows 11, 64-bit</td><td>Linux or Windows, 64-bit</td></tr>
<tr><th scope="row">Processor</th><td>Any modern 64-bit processor. More cores give better markers in the same time.</td><td>Many cores help when several nests run at once.</td></tr>
<tr><th scope="row">Memory</th><td>8 GB suggested</td><td>8 GB or more suggested</td></tr>
<tr><th scope="row">Disk</th><td>About 12 MB to download, plus space for your projects</td><td>Space for the build and your data</td></tr>
<tr><th scope="row">Other</th><td>Microsoft WebView2 runtime (built into Windows 11)</td><td>Rust and Node.js to build from source</td></tr>
<tr><th scope="row">Internet</th><td>Not needed</td><td>Not needed after the build</td></tr>
</tbody></table></div>
<p class="small muted">Memory and processor values are suggestions, not tested minimums. The 1.0.0 packages are built and tested when they are published; the earlier installers (0.7.0 and 0.8.0) were tested on Windows 11. A clean Windows 10 PC has not been tested yet.</p>`, { cls: 'section-alt' })}

${section('privacy', 'Privacy', html`
<div class="prose">
  <ul class="check-list">
    <li>Your patterns, markers, orders and roll data stay on your computers. BETA has no cloud service.</li>
    <li>The app does not send usage data, crash reports or files anywhere. There is no tracking and no account.</li>
    <li>The server listens only on the computer it runs on, unless you start it with <code>--bind</code> and per-person sign-in or a token.</li>
    <li>Files you export (PLT, PDF, CSV, Excel) go only where you save them.</li>
    <li>This website has no trackers or cookies and loads nothing from other servers.</li>
  </ul>
  <p>If you send us sample markers for a comparison, we keep them private and never publish them without your written permission.</p>
</div>`)}

${section('offline', 'Offline use', html`
<div class="prose">
  <p>Everything the app needs is inside the installer: screens, help, fonts and the Rust engine. Daily work needs no internet connection. You can install and update from a USB drive. Help pages are included, and this website also works when opened from a folder on disk.</p>
  <p>For the WebView2 runtime on Windows 10, see ${ext('https://developer.microsoft.com/microsoft-edge/webview2/', 'Microsoft’s WebView2 page')}.</p>
</div>`, { cls: 'section-alt' })}

${helpSection()}
`;
}
