/** Reveal keyboard focus within scroll panes and the space left by sticky UI bars. */
const installed = new WeakSet<HTMLElement>();
const BARS = 'header.topbar,.screenbar,#statusbar,.shop-bar,.st-bar,.actions.sticky,.st-back,.st-next-wrap,.q-dock';
export function installFocusVisibility(root: HTMLElement): void {
  if (installed.has(root)) return;
  installed.add(root);
  root.addEventListener('focusin', event => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    requestAnimationFrame(() => {
      if (!target.isConnected || document.activeElement !== target) return;
      const modal = target.closest('dialog[open],[aria-modal="true"],#sidebar');
      const scope = modal ?? root;
      const chrome = !!target.closest(BARS);
      const bounds = () => {
        let top = 0, bottom = innerHeight;
        const r = target.getBoundingClientRect();
        if (chrome) return { top, bottom };
        for (const bar of Array.from(scope.querySelectorAll<HTMLElement>(BARS))) {
          if (bar.contains(target) || target.contains(bar)) continue;
          const s = getComputedStyle(bar), b = bar.getBoundingClientRect();
          if (!b.width || !b.height || !['fixed', 'sticky'].includes(s.position)) continue;
          if (bar.matches('.st-back,.st-next-wrap') && s.position === 'fixed') { bottom = Math.min(bottom, b.top - 8); continue; }
          if (b.right <= r.left || b.left >= r.right) continue;
          const overlap = r.top < b.bottom && r.bottom > b.top;
          if (s.bottom !== 'auto' && b.top > innerHeight / 2 && (s.position === 'fixed' || Math.abs(b.bottom - innerHeight) < 3 || overlap)) bottom = Math.min(bottom, b.top);
          else if (s.top !== 'auto' && b.top < innerHeight / 2 && (s.position === 'fixed' || Math.abs(b.top - Number.parseFloat(s.top)) < 3 || overlap)) top = Math.max(top, b.bottom);
        }
        return { top: top + 2, bottom: bottom - 2 };
      };
      for (let pass = 0; pass < 2; pass++) {
        const view = bounds();
        for (let p = target.parentElement; p; p = p.parentElement) {
          if (p === root || p === document.body || p === document.documentElement) break;
          const s = getComputedStyle(p), clip = p.getBoundingClientRect(), r = target.getBoundingClientRect();
          const left = Math.max(0, clip.left + p.clientLeft) + 2;
          const right = Math.min(innerWidth, clip.left + p.clientLeft + p.clientWidth) - 2;
          const table = target.closest('table');
          const head = table?.parentElement === p && !target.closest('thead') ? table.querySelector('thead') : null;
          const headerHeight = head?.getBoundingClientRect().height ?? 0;
          const top = Math.max(view.top, clip.top + p.clientTop + headerHeight);
          const bottom = Math.min(view.bottom, clip.top + p.clientTop + p.clientHeight);
          if (/auto|scroll|hidden/.test(s.overflowX) && p.scrollWidth > p.clientWidth && r.width <= right - left) {
            if (r.left < left) p.scrollLeft -= left - r.left;
            else if (r.right > right) p.scrollLeft += r.right - right;
          }
          if (/auto|scroll|hidden/.test(s.overflowY) && p.scrollHeight > p.clientHeight && r.height <= p.clientHeight - headerHeight) {
            if (r.top < top) p.scrollTop -= top - r.top;
            else if (r.bottom > bottom) p.scrollTop += r.bottom - bottom;
          }
          if (p === modal) break;
        }
        const r = target.getBoundingClientRect();
        if (!chrome && r.height <= view.bottom - view.top) {
          const dy = r.top < view.top ? r.top - view.top : r.bottom > view.bottom ? r.bottom - view.bottom : 0;
          if (dy) window.scrollBy(0, dy);
        }
      }
    });
  });
}
