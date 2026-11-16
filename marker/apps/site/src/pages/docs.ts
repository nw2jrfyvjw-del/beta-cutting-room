import { measuredReadiness } from '../readiness.ts';
import { html, type Raw } from '../html.ts';
import { ext, pageHead, section } from '../layout.ts';
import { repoLink } from '../config.ts';
import { helpSection } from './home.ts';
import { faqList, topFaq } from '../faq.ts';
import type { Run } from '../benchmark.ts';

const technical: [string, string, string][] = [
  ['marker/docs/FAQ.md', 'Questions and answers', 'Every common question, with the honest limits.'],
  ['marker/docs/PLIES.md', 'Plies, passes and lays', 'One meaning for each word, on open, folded and tube fabric.'],
  ['marker/README.md', 'BETA Marker overview', 'What the marker engine does, how it is built and where each part lives.'],
  ['marker/SPEC.md', 'Specification', 'Data formats, garment rules, units and the validator.'],
  ['marker/docs/benchmarks.md', 'Benchmark method', 'Every benchmark rule, assumption, result and command.'],
  ['marker/docs/RELEASE-1.0.0.md', 'Release notes 1.0.0', 'What is new, the honest limits and how the tests were counted.'],
  ['marker/docs/FEATURES.md', 'Every feature', 'Each function and where to find it in the app.'],
  ['marker/docs/SHOP-MODE.md', 'Small shop mode', 'The phone-first mode for tailors and small units.'],
  ['marker/docs/JOB-DATABASE.md', 'Job database', 'Orders, markers, lays, rolls and stock in one database, in the browser or on your server.'],
  ['marker/docs/SELF-HOSTING.md', 'Self-hosting', 'Factory server, sign-in, roles, HTTPS and backups.'],
  ['marker/docs/INSTALL.md', 'Installation and source builds', 'Windows app, server and building from the source code.'],
  ['marker/apps/desktop/README.md', 'Desktop app', 'How the Windows app is built and tested.'],
  ['marker/apps/web/README.md', 'Web app source', 'How the browser app is built, run and tested, and where each screen lives.'],
  ['CONTRIBUTING.md', 'Contributing', 'How to propose changes and what each change needs.'],
];

/** Practical questions after the shared top eight (see src/faq.ts). The full list is marker/docs/FAQ.md. */
const moreFaq: [string, Raw][] = [
  ['Which pattern files can I open?', html`DXF-AAMA and ASTM pattern files, BETA pattern and style files, and a supported subset of Seamly2D files. Test a few of your own styles first, because each CAD writes DXF a little differently.`],
  ['Can it drive my plotter or cutter?', html`It writes PLT/HPGL and 1:1 PDF for plotters, and a generic ISO file for cutters. Profiles for specific machines are not certified yet. Plot the 100 mm test square (File → Plot and print marker → calibration) and measure it before production.`],
  ['Which languages are supported?', html`English only. Screens, printouts, the manual and support are in English.`],
  ['Do I need a powerful computer?', html`Small shop mode is designed for phones, but no measured low-end-phone minimum is published. Factory office downloads a database engine on its first visit. Big markers and long cut plans benefit from a desktop app or factory server.`],
  ['How long does the first load take?', html`See the ${docLink('marker/docs/RELEASE-1.0.0.md', 'release readiness measurements')}. The check waits for the database and a working first interaction, using fresh desktop-browser profiles on a shared 1.6 Mbit/s link with CPU slowdown. It does not measure a real phone.`],
];

function docLink(path: string, title: string): Raw {
  const href = repoLink(path);
  return href ? ext(href, title) : html`${title}`;
}
/** A repository document as a card button (same look as the manual's button). */
function docButton(path: string, title: string): Raw {
  const href = repoLink(path);
  return href ? html`<a class="btn btn-secondary" href="${href}" rel="noopener noreferrer external">${title}<span class="sr-only"> (external site)</span></a>` : html`<code>${path}</code>`;
}

export function docsPage(hasManual: boolean, runs: Run[] = []): Raw {
  // fix16c (C16-12, C16-37): Help starts with the 1.0 user manual, the 10-minute guides and the feature list.
  return html`
${pageHead('Help and documentation', 'Start with the user manual or a 10-minute guide. The technical documents explain how BETA works, how it is tested and what is still missing.', 'Help')}

${section('manual', 'Start here', html`
<div class="card-grid card-grid-3">
  <article class="card">
    <h3>User manual</h3>
    <p>The common jobs step by step, with pictures of the 1.0 app: Small shop, orders, styles and markers, cut plans, rolls, spreading, cutting, bundles, stock and backups.</p>
    ${hasManual ? html`<a class="btn btn-secondary" href="docs/user-manual.html">Open the user manual</a>` : html`<span class="btn btn-secondary btn-disabled" aria-disabled="true">Manual coming soon</span>`}
  </article>
  <article class="card">
    <h3>Four 10-minute starts</h3>
    <p>Small shop on a phone, a paper pattern, the sample factory, or a style from a block: one short guided start for each.</p>
    ${docButton('marker/docs/GETTING-STARTED.md', 'Open the 10-minute starts')}
  </article>
  <article class="card">
    <h3>Every feature</h3>
    <p>Each function of 1.0 and where to find it in the app, with what is still experimental.</p>
    ${docButton('marker/docs/FEATURES.md', 'Open the feature list')}
  </article>
</div>
<p class="note">Help inside the app: <strong>Help › User manual</strong> opens the same manual, also without internet. Every command-line tool explains itself: <code>beta-marker --help</code> (in the downloads), and, when you build from the source code, <code>beta-pattern --help</code> and <code>beta-digitize --help</code>.</p>`)}

${section('startup', 'Measured first load', measuredReadiness())}
${section('technical', 'Technical documents', html`
<p class="small muted">These documents are in the source code. ${repoLink('x') ? 'Links open the public repository.' : 'The public repository link will be added at release; until then each document is listed with its path.'}</p>
<ul class="doc-list">
  ${technical.map(([path, title, text]) => html`<li><span class="doc-title">${docLink(path, title)}</span><span>${text}</span><code>${path}</code></li>`)}
</ul>`, { cls: 'section-alt' })}

${section('faq', 'Common questions', html`${faqList([...topFaq(runs), ...moreFaq])}
<p class="note">${docLink('marker/docs/FAQ.md', 'All questions and answers (FAQ)')}</p>`)}

${helpSection('section-alt')}
`;
}
