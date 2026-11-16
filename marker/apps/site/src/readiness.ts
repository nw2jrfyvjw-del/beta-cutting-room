import {readFileSync} from 'node:fs';
import {readinessHtml} from '../../../deploy/checks/readiness-evidence.mjs';
import {html,raw,type Raw} from './html.ts';
/** One measured data source for the website and release table. No timings typed in page templates. */
export function measuredReadiness():Raw {
 const data=JSON.parse(readFileSync(new URL('../../../docs/readiness-1.0.0.json',import.meta.url),'utf8'));
 return html`${raw(readinessHtml(data))}<p class="small muted">The slow-link profile uses a shared 1.6 Mbit/s pipe, 150 ms per response and Chrome CPU throttle 4x. Unthrottled results use localhost, not a WAN. Second visits restart the browser after the offline copy completes. These are desktop measurements, not a real-phone prediction. See the release notes and raw evidence for host activity and exact endpoints.</p>`;
}
