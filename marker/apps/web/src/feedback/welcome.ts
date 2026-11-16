import { logo } from '../brand';
import { servedByBeta } from '../server/session';
import { t, type FeedbackKey } from './i18n';
const esc=(v:string)=>v.replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]!));
const label=(key:FeedbackKey,tag='span',extra='')=>`<${tag} data-fb="${key}"${extra}>${esc(t(key))}</${tag}>`;
const svg=(paths:string)=>`<svg class="icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false">${paths}</svg>`;
const BUBBLE='<path d="M4 5h16v11H10l-5 4v-4H4z"/><path d="M8 9.5h8M8 12.5h5"/>';
export const feedbackBubbleIcon=():string=>svg(BUBBLE);
export const welcomeHtml=():string=>`<dialog id="fb-welcome" class="fb-welcome" aria-labelledby="fb-welcome-title" aria-describedby="fb-welcome-text"><div class="dialog-body">
    <div class="fb-welcome-head">${logo(52)}<div>${label('welcome_eyebrow', 'span', ' class="eyebrow"')}<h2 id="fb-welcome-title" data-fb="welcome_title">${esc(t('welcome_title'))}</h2></div></div>
    <div id="fb-welcome-text" class="fb-welcome-text">${label('welcome_p1', 'p')}${label('welcome_p2', 'p', ' class="fb-strong"')}${label('welcome_p3', 'p')}</div>
    <ul class="fb-points"><li>${svg(BUBBLE)}${label('welcome_point1')}</li><li>${svg('<rect x="5" y="10" width="14" height="10" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>')}${label(servedByBeta() ? 'welcome_point2_shared' : 'welcome_point2')}</li></ul>
    <div class="dialog-actions"><button type="button" data-fb-welcome="feedback">${label('welcome_feedback')}</button><button type="button" class="primary" data-fb-welcome="start">${label('welcome_start')}</button></div>
  </div></dialog>`;
