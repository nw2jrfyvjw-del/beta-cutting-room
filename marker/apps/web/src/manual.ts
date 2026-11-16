/** fix16c (C16-12, C16-37): the user manual inside the app. One file, marker/docs/USER-MANUAL.html, is the website's
 * manual, the Help screen and the Cutting floor's User manual tab, so they always say the same. It loads when it is
 * first shown, not at start-up. Its pictures (marker/docs/manual/*.webp) are files of this build, so the offline
 * copy keeps them; "Download" puts them inside the HTML file, so the saved manual works on its own. */
const pictures = import.meta.glob<string>('../../../docs/manual/*.webp', { query: '?url', import: 'default', eager: true });
const PICTURE = /\bsrc="manual\/([\w.-]+\.webp)"/g;

let raw: Promise<string> | null = null;
const source = (): Promise<string> => (raw ??= import('../../../docs/USER-MANUAL.html?raw').then(m => m.default));

/** Where a picture of the manual is in this build ("" when the build has no such picture). */
export function pictureUrl(name: string, base = location.href): string {
  const url = pictures[`../../../docs/manual/${name}`];
  return url ? new URL(url, base).href : '';
}

/** The manual with its pictures pointing at this build's files, for an iframe's srcdoc. */
export async function manualHtml(): Promise<string> {
  return (await source()).replace(PICTURE, (whole, name: string) => { const url = pictureUrl(name); return url ? `src="${url}"` : whole; });
}

/** The manual as one self-contained file: every picture inside it as a data: address. */
export async function selfContainedManual(): Promise<string> {
  const html = await source();
  const names = [...new Set([...html.matchAll(PICTURE)].map(m => m[1]!))];
  const inline = new Map<string, string>();
  await Promise.all(names.map(async name => {
    const url = pictureUrl(name); if (!url) return;
    try {
      const blob = await (await fetch(url)).blob();
      inline.set(name, await new Promise<string>((resolve, reject) => { const r = new FileReader(); r.onload = () => resolve(String(r.result)); r.onerror = () => reject(r.error); r.readAsDataURL(blob); }));
    } catch { /* A picture that cannot be read stays a link. */ }
  }));
  return html.replace(PICTURE, (whole, name: string) => (inline.has(name) ? `src="${inline.get(name)}"` : whole));
}

/** Help screen (index 3): the manual loads the first time Help is shown. */
export function installHelpManual(download: (blob: Blob, name: string) => Promise<unknown>, say: (text: string, error?: boolean) => void): void {
  const frame = () => document.getElementById('help-manual-frame') as HTMLIFrameElement | null;
  const show = (): void => { const f = frame(); if (f && !f.srcdoc) void manualHtml().then(html => { f.srcdoc = html; }).catch(e => say(String(e), true)); };
  window.addEventListener('beta-screen', event => { if ((event as CustomEvent<number>).detail === 3) show(); });
  document.addEventListener('click', event => {
    const target = event.target as Element;
    if (target.closest('#help-manual-print')) { show(); frame()?.contentWindow?.print(); }
    if (target.closest('#help-manual-save')) void selfContainedManual().then(html => download(new Blob([html], { type: 'text/html;charset=utf-8' }), 'BETA-Cutting-Room-User-Manual.html')).catch(e => say(String(e), true));
  });
}
