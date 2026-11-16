import type { Mode } from './mode';
import './chooser.css';

/** First visit: "Small shop" or "Factory office". No other app code has loaded yet. */
const SHOP_ART = `<svg viewBox="0 0 96 96" aria-hidden="true" focusable="false"><rect x="26" y="8" width="44" height="80" rx="8" class="mc-a"/><rect x="31" y="17" width="34" height="56" rx="2" class="mc-b"/><path d="M36 26h12l3 5h9v26H36z" class="mc-c"/><path d="M36 60h24" class="mc-d"/><circle cx="48" cy="80" r="3" class="mc-b"/><path d="M8 70l14-8M8 78l14 0" class="mc-e"/><circle cx="7" cy="68" r="4" class="mc-f"/><circle cx="7" cy="80" r="4" class="mc-f"/><path d="M74 22h14v54H74z" class="mc-g"/><path d="M74 30h5M74 38h8M74 46h5M74 54h8M74 62h5M74 70h8" class="mc-h"/></svg>`;
const FACTORY_ART = `<svg viewBox="0 0 96 96" aria-hidden="true" focusable="false"><path d="M6 86V44l18 10V44l18 10V44l18 10V24h14v62z" class="mc-a"/><rect x="62" y="12" width="10" height="14" class="mc-a"/><rect x="14" y="64" width="10" height="10" class="mc-b"/><rect x="32" y="64" width="10" height="10" class="mc-b"/><rect x="50" y="64" width="10" height="10" class="mc-b"/><rect x="58" y="44" width="34" height="24" rx="3" class="mc-g"/><rect x="61" y="47" width="28" height="18" class="mc-b"/><path d="M64 51h10M64 56h18M64 61h14" class="mc-h"/><path d="M70 68h10v6H70z" class="mc-g"/></svg>`;

export function renderChooser(app: HTMLElement, choose: (mode: Mode) => void): void {
  const root = document.createElement('main');
  root.className = 'mode-chooser'; root.setAttribute('aria-labelledby', 'mc-title');
  app.replaceChildren(root);
  root.innerHTML = `<div class="mc-wrap">
      <p class="mc-brand"><svg width="36" height="36" viewBox="0 0 64 64" aria-hidden="true" focusable="false"><rect width="64" height="64" rx="15" fill="#176b52"/><path d="M16 11H26V53H16V36L19.5 32L16 28Z" fill="#fff"/><path d="M29 11H38.5A10 10 0 0 1 38.5 31H29Z" fill="#f4b740"/><path d="M29 34H40.5A9.5 9.5 0 0 1 40.5 53H29Z" fill="#c9ecd9"/></svg><span><b>BETA</b> Cutting Room</span></p>
      <h1 id="mc-title">How will you use BETA?</h1>
      <div class="mc-cards">
        <button type="button" class="mc-card mc-shop" data-mode="shop" id="mc-shop">${SHOP_ART}<span><strong>Small shop</strong><small>Phone, paper patterns and a tape. Cloth calculator, photo to marker, print.</small></span></button>
        <button type="button" class="mc-card" data-mode="factory" id="mc-factory">${FACTORY_ART}<span><strong>Factory office</strong><small>Orders, markers, rolls and lays on a computer.</small></span></button>
      </div>
      <p class="mc-later">You can change this later.</p></div>`;
  root.addEventListener('click', event => {
    const card = (event.target as Element).closest<HTMLElement>('[data-mode]');
    if (card) { root.remove(); choose(card.dataset.mode as Mode); }
  });
  root.querySelector<HTMLElement>('#mc-shop')?.focus({ preventScroll: true });
}
