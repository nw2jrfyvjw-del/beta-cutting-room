import { installFocusVisibility } from '../focus-visibility';
import { bootDone } from '../boot';
import { t, metresText } from './i18n';
import { createStore } from './store';
import { esc, whatName, type Route, type ShopContext, type View } from './util';
import { icon, PICTURES } from './art';
import { switchMode } from './mode';
import { registerOffline, type OfflineState } from './offline';
import './shop.css';
import { applyPaperCss } from '../paper';

/** Small shop mode: one task per screen, big buttons, plain numbers, Undo on every screen, saved on this phone.
 * Routes live in the address (#/shop/...), so the phone's Back button goes back one step. */
export type { View, Route, ShopContext } from './util';

export function startShop(app: HTMLElement): void {
  installFocusVisibility(app);
  applyPaperCss();
  const store = createStore((() => { try { return localStorage; } catch { return null; } })());
  app.innerHTML = `<div class="shop" id="shop">
    <header class="shop-bar"><button type="button" class="bar-btn" id="shop-back" data-act="back">${icon('back')}<span class="sr-only" data-t="back"></span></button>
      <h1 id="shop-title" tabindex="-1"></h1>
      <button type="button" class="bar-btn" id="shop-undo" data-act="undo">${icon('undo')}<span class="bar-label" data-t="undo"></span></button>
      <button type="button" class="bar-btn" id="shop-menu-btn" data-act="menu" aria-haspopup="dialog">${icon('menu')}<span class="sr-only" data-t="menu"></span></button></header>
    <main id="shop-main" class="shop-main"></main>
    <div id="shop-toast" class="shop-toast" inert aria-hidden="true" role="status" aria-live="polite"></div>
    <dialog id="shop-menu" class="shop-menu" aria-labelledby="shop-menu-title"></dialog>
  </div><div id="shop-print" class="shop-print"></div>`;
  const $ = <T extends HTMLElement = HTMLElement>(sel: string) => app.querySelector<T>(sel)!;
  const main = $('#shop-main'), title = $('#shop-title'), menu = $<HTMLDialogElement>('#shop-menu');
  let offline: OfflineState = 'later', toastTimer = 0, toastAt = 0, lastRoute = '', toastCarried = false;
  // Hashes visited in this page, to tell whether Back can go back in history or must open the parent step.
  const visited: string[] = [location.hash];

  const routes: Record<string, Route> = {
    '': home, guide, sheet,
  };
  // The other screens load after the first one is drawn (or at once for a deep link such as #/shop/result).
  const LAZY = /^(calc|photo|result)(\/|$)/;
  let more: Promise<void> | undefined;
  // fix14a (C14-57): once the lazy screens are loaded, an address with no screen (#/shop/photo, #/shop/calc) goes to the
  // Shop home instead of loading again forever (100 % CPU).
  let moreLoaded = false;
  const loadMore = () => (more ??= import('./screens').then(m => { Object.assign(routes, m.routes); moreLoaded = true; }).catch(error => { more = undefined; throw error; }));
  const ctx: ShopContext = {
    store, esc,
    go(route, replace = false) {
      const hash = `#/shop${route ? `/${route}` : ''}`;
      if (location.hash === hash) { render(); return; }
      if (replace) { history.replaceState(null, '', hash); visited[visited.length - 1] = hash; render(); return; }
      location.hash = hash;
    },
    render: () => render(),
    toast(text, undo = false) {
      const box = $('#shop-toast');
      box.innerHTML = `<span>${esc(text)}</span>${undo && store.canUndo() ? `<button type="button" data-act="undo">${icon('undo')}${esc(t('undo'))}</button>` : ''}`;
      box.inert = false; box.removeAttribute('aria-hidden');
      box.classList.add('show'); clearTimeout(toastTimer); toastAt = Date.now(); toastCarried = false;
      toastTimer = window.setTimeout(hideToast, undo ? 6000 : 3500);
    },
  };

  function hideToast(): void {
    const box = $('#shop-toast');
    if (box.contains(document.activeElement)) title.focus();
    box.inert = true; box.setAttribute('aria-hidden', 'true'); box.classList.remove('show');
  }

  function routeOf(): { name: string; rest: string[] } {
    const parts = location.hash.replace(/^#\/shop\/?/, '').split('/').filter(Boolean);
    // Two-part routes ("calc/sizes") first, then one-part ("guide/2" → guide with rest ["2"]).
    if (parts.length >= 2 && routes[`${parts[0]}/${parts[1]}`]) return { name: `${parts[0]}/${parts[1]}`, rest: parts.slice(2) };
    if (parts.length && routes[parts[0]!]) return { name: parts[0]!, rest: parts.slice(1) };
    return { name: '', rest: [] };
  }
  let parent = '';
  function render(): void {
    const path = location.hash.replace(/^#\/shop\/?/, '');
    if (LAZY.test(path) && !moreLoaded && !routes[path.split('/').slice(0, 2).join('/')] && !routes[path.split('/')[0]!]) {
      main.innerHTML = '<p class="loading" role="status"><span class="spinner"></span></p>';
      void loadMore().then(render, () => { main.innerHTML = `<p class="error" role="alert">${icon('alert')}${esc(t('run_offline'))}</p>`; });
      return;
    }
    const { name, rest } = routeOf();
    // C14-57: an address with no screen goes to the Shop home (the address changes too).
    if (!name && path && (moreLoaded || !LAZY.test(path))) { ctx.go('', true); return; }
    const view = routes[name]!(ctx, rest);
    if ('redirect' in view) { ctx.go(view.redirect, true); return; }
    const focusId = document.activeElement instanceof HTMLElement && main.contains(document.activeElement) ? document.activeElement.id : '';
    // The first screen keeps the browser's focus (and forces no extra layout); later steps move focus to the title.
    const routeChanged = lastRoute !== '' && location.hash !== lastRoute; lastRoute = location.hash;
    // A message belongs to the step where it was said: the next step clears it (C11-29). A message said while
    // moving on (for example "It matches") stays on the new step until its timer ends.
    // C12-22: it is carried to that one next step only; the step after clears it.
    if (routeChanged) {
      if (!toastCarried && Date.now() - toastAt <= 1200) toastCarried = true;
      else { clearTimeout(toastTimer); hideToast(); }
    }
    parent = view.parent ?? '';
    document.title = `${view.title} · BETA`;
    title.textContent = view.title;
    $('#shop-back').hidden = name === '';
    $('#shop-back').setAttribute('aria-label', t('back'));
    $('#shop-menu-btn').setAttribute('aria-label', t('menu'));
    const undo = $<HTMLButtonElement>('#shop-undo');
    undo.hidden = !!view.noUndo; undo.disabled = !store.canUndo();
    app.querySelectorAll<HTMLElement>('[data-t]').forEach(el => { el.textContent = t(el.dataset.t!); });
    main.innerHTML = `${store.saved() ? '' : `<p class="warn" role="alert">${icon('alert')}<span>${esc(t('err_storage'))}</span></p>`}${view.html}`;
    main.dataset.route = name || 'home';
    view.bind?.(main);
    if (routeChanged) { window.scrollTo(0, 0); title.focus({ preventScroll: true }); }
    else if (focusId) document.getElementById(focusId)?.focus();
  }

  // ---------- Home ----------
  function home(): View {
    const d = store.data, r = d.result;
    const tile = (route: string, art: string, name: string, text: string, id: string, extra = '') => `<a class="tile" href="#/shop/${route}" id="${id}"${extra}>${art}<span><strong>${esc(name)}</strong><small>${esc(text)}</small></span>${icon('next')}</a>`;
    const offlineText = { ready: 'offline_ready', saving: 'offline_saving', later: 'offline_later', no: 'offline_no' }[offline];
    return {
      title: t('app_name'), noUndo: !store.canUndo(),
      html: `<section class="home" data-shop-ready aria-labelledby="home-q"><h2 id="home-q" class="screen-q">${esc(t('home_title'))}</h2>
        <nav class="tiles" aria-labelledby="home-q">
          ${tile(d.guideSeen ? 'photo/start' : 'guide/1/photo', `<span class="tile-art">${icon('camera')}</span>`, t('home_photo'), t('home_photo_text'), 'shop-photo')}
          ${tile('calc/garment', `<span class="tile-art">${icon('calc')}</span>`, t('home_calc'), t('home_calc_text'), 'shop-calc')}
          ${r ? tile('result', `<span class="tile-art">${icon('print')}</span>`, t('home_print'), r.buyingRounded ? t('home_print_last', { what: whatName(r), m: metresText(r.buyMm) }) : 'Open the saved result to check the cloth amount', 'shop-print-tile')
            : `<div class="tile tile-off" id="shop-print-tile" aria-disabled="true"><span class="tile-art">${icon('print')}</span><span><strong>${esc(t('home_print'))}</strong><small>${esc(t('home_print_none'))}</small></span></div>`}
        </nav>
        <div class="home-links"><a class="link-btn" href="#/shop/guide/1" id="shop-guide">${icon('guide')}${esc(t('home_guide'))}</a><a class="link-btn" href="#/shop/sheet" id="shop-sheet-link">${icon('print')}${esc(t('home_sheet'))}</a></div>
        <p class="offline-line ${offline}" id="shop-offline">${icon(offline === 'ready' ? 'check' : 'offline')}<span>${esc(t(offlineText))}</span></p>
      </section>`,
    };
  }

  // ---------- 3-step guide ----------
  // fix16c (C16-31): Shop opens on its Home (the cloth calculator is one tap away). The photo guide shows the first
  // time Photo of paper pattern is chosen ("guide/1/photo"); from there Skip and Start both go on to the photo.
  function guide(_: ShopContext, rest: string[]): View {
    const n = Math.min(3, Math.max(1, Number(rest[0]) || 1));
    const pic = (['layout', 'photo', 'measure'] as const)[n - 1]!;
    const fromPhoto = rest[1] === 'photo', tail = fromPhoto ? '/photo' : '';
    return {
      title: t('guide_title'), parent: n > 1 ? `guide/${n - 1}${tail}` : '',
      html: `<section class="guide" data-shop-ready aria-labelledby="guide-h"><p class="step-count">${esc(t('guide_step', { n }))}</p>
        <div class="guide-pic">${PICTURES[pic]}</div><h2 id="guide-h" class="screen-q">${esc(t(`guide${n}_title`))}</h2><p class="lead">${esc(t(`guide${n}_text`))}</p>
        <ol class="dots" aria-hidden="true">${[1, 2, 3].map(k => `<li class="${k === n ? 'on' : ''}"></li>`).join('')}</ol>
        ${n === 3 ? `<a class="link-btn" href="#/shop/sheet" id="guide-sheet">${icon('print')}${esc(t('guide_print'))}</a>` : ''}
        <div class="actions">${n < 3 ? `<button type="button" class="btn ghost" data-act="guide-done" id="guide-skip">${esc(t('skip'))}</button><a class="btn primary" href="#/shop/guide/${n + 1}${tail}" id="guide-next">${esc(t('next'))}${icon('next')}</a>` : `<button type="button" class="btn primary wide" data-act="guide-done" id="guide-start">${icon('camera')}${esc(t('start'))}</button>`}</div></section>`,
      bind(root) {
        root.querySelectorAll('[data-act="guide-done"]').forEach(b => b.addEventListener('click', () => {
          if (!store.data.guideSeen) store.change('guide', d => ({ ...d, guideSeen: true }), false);
          if (n === 3 || fromPhoto) ctx.go('photo/start'); else ctx.go('', true);
        }));
      },
    };
  }

  // ---------- Printable A4 photo guide ----------
  function sheetHtml(): string {
    const bad = (pic: 'tilted' | 'shadow' | 'cutoff', key: string) => `<figure class="sheet-bad">${PICTURES[pic]}<figcaption>${icon('close')}${esc(t(key))}</figcaption></figure>`;
    return `<article class="sheet"><header class="sheet-head"><svg width="40" height="40" viewBox="0 0 64 64" aria-hidden="true"><rect width="64" height="64" rx="15" fill="#176b52"/><path d="M16 11H26V53H16V36L19.5 32L16 28Z" fill="#fff"/><path d="M29 11H38.5A10 10 0 0 1 38.5 31H29Z" fill="#f4b740"/><path d="M29 34H40.5A9.5 9.5 0 0 1 40.5 53H29Z" fill="#c9ecd9"/></svg><h2>${esc(t('sheet_title'))}</h2></header>
      <div class="sheet-good"><figure>${PICTURES.layout}<figcaption>${icon('check')}${esc(t('sheet_good'))}</figcaption></figure><figure>${PICTURES.photo}<figcaption>${icon('check')}${esc(t('sheet_good'))}</figcaption></figure></div>
      <ol class="sheet-steps">${[1, 2, 3, 4, 5, 6, 7].map(k => `<li>${esc(t(`sheet_s${k}`))}</li>`).join('')}</ol>
      <p class="sheet-bad-title">${esc(t('sheet_bad'))}</p><div class="sheet-bads">${bad('tilted', 'sheet_bad1')}${bad('shadow', 'sheet_bad2')}${bad('cutoff', 'sheet_bad3')}</div>
      <footer>${esc(t('sheet_footer'))}</footer></article>`;
  }
  function sheet(): View {
    return {
      title: t('home_sheet'), parent: '',
      html: `<div class="sheet-preview">${sheetHtml()}</div><div class="actions sticky"><button type="button" class="btn primary wide" id="sheet-print">${icon('print')}${esc(t('print_a4'))}</button></div>`,
      bind(root) { root.querySelector('#sheet-print')!.addEventListener('click', () => printSheet()); },
    };
  }
  function printSheet(): void {
    $('#shop-print').innerHTML = sheetHtml();
    document.documentElement.classList.add('printing-sheet');
    const done = () => { document.documentElement.classList.remove('printing-sheet'); $('#shop-print').innerHTML = ''; window.removeEventListener('afterprint', done); };
    window.addEventListener('afterprint', done);
    window.print();
    // Some phone browsers never send afterprint.
    setTimeout(done, 60000);
  }

  // ---------- Menu ----------
  function openMenu(): void {
    menu.innerHTML = `<div class="menu-head"><h2 id="shop-menu-title">${esc(t('menu'))}</h2><button type="button" class="bar-btn" data-act="menu-close" aria-label="${esc(t('close'))}">${icon('close')}</button></div>
      <ul class="menu-list">
        <li><a href="#/shop/guide/1" data-act="menu-close">${icon('guide')}${esc(t('home_guide'))}</a></li>
        <li><a href="#/shop/sheet" data-act="menu-close">${icon('print')}${esc(t('home_sheet'))}</a></li>
        <li><button type="button" data-act="factory" id="menu-factory">${icon('factory')}<span><strong>${esc(t('menu_factory'))}</strong><small>${esc(t('menu_factory_text'))}</small></span></button></li>
        <li><button type="button" data-act="clear" class="danger">${icon('trash')}${esc(t('menu_clear'))}</button></li>
      </ul><p class="menu-about">${esc(t('menu_about'))}</p>`;
    menu.showModal();
  }

  app.addEventListener('click', event => {
    const target = event.target as Element;
    const act = target.closest<HTMLElement>('[data-act]')?.dataset.act;
    switch (act) {
      case 'back':
        if (visited.length > 1) history.back(); else ctx.go(parent, true);
        break;
      case 'undo': {
        const label = store.undo();
        ctx.toast(label ? t('undone') : t('nothing_undo'));
        render(); break;
      }
      case 'menu': openMenu(); break;
      case 'menu-close': menu.close(); break;
      case 'factory': switchMode('factory'); break;
      case 'clear':
        if (confirm(t('menu_clear_confirm'))) { store.clear(); menu.close(); ctx.toast(t('cleared')); ctx.go('', true); }
        break;
    }
  });
  menu.addEventListener('click', event => { if (event.target === menu) menu.close(); });
  window.addEventListener('hashchange', () => {
    if (!location.hash.startsWith('#/shop')) { history.replaceState(null, '', '#/shop'); }
    if (visited.length > 1 && visited[visited.length - 2] === location.hash) visited.pop(); else visited.push(location.hash);
    render();
  });
  store.onChange(() => { const u = app.querySelector<HTMLButtonElement>('#shop-undo'); if (u) u.disabled = !store.canUndo(); });

  render();
  bootDone();
  // The next screens, once the first one is on the phone.
  setTimeout(() => { void loadMore().catch(() => {}); }, 400);
  registerOffline(state => { offline = state; const line = app.querySelector('#shop-offline'); if (line && routeOf().name === '') render(); });
}
