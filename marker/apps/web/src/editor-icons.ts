/** Extra 24 x 24 stroke icons for the marker workspace (original, Apache-2.0). Same format as icons.ts, kept here so
 * the shared icon set does not change in this round. Use mwIcon(name) next to a visible label or inside a button that
 * has an aria-label. */
const PATHS: Record<string, string> = {
  grid: '<rect x="3.5" y="3.5" width="17" height="17" rx="1"/><path d="M9.2 3.5v17M14.8 3.5v17M3.5 9.2h17M3.5 14.8h17"/>',
  ruler: '<path d="M3 16.5L16.5 3 21 7.5 7.5 21z"/><path d="M7 12.5l2 2M9.8 9.7l1.5 1.5M12.5 7l2 2M15.3 4.2l1.5 1.5"/>',
  'zoom-select': '<path d="M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4"/><rect x="8" y="8" width="8" height="8" rx="1"/>',
  tag: '<path d="M3.5 12.2V4.5a1 1 0 0 1 1-1h7.7L21 12.3 12.3 21z"/><circle cx="8" cy="8" r="1.4"/>',
  plot: '<path d="M6 9V3.5h12V9"/><rect x="3" y="9" width="18" height="8" rx="1.5"/><path d="M7 14h10v6.5H7z"/><path d="M17.5 12h.01"/>',
  batch: '<rect x="3.5" y="3.5" width="17" height="4" rx="1"/><rect x="3.5" y="10" width="17" height="4" rx="1"/><rect x="3.5" y="16.5" width="11" height="4" rx="1"/>',
  bank: '<rect x="3.5" y="3.5" width="7" height="7" rx="1"/><rect x="13.5" y="3.5" width="7" height="7" rx="1"/><rect x="3.5" y="13.5" width="7" height="7" rx="1"/><path d="M14 17h6M17 14v6"/>',
  props: '<rect x="3.5" y="3.5" width="17" height="17" rx="1.5"/><path d="M14.5 3.5v17M7 8h4.5M7 12h4.5M7 16h4.5"/>',
  checks: '<path d="M4 6.5l1.8 1.8L9 5M4 12.5l1.8 1.8L9 11M4 18.5l1.8 1.8L9 17"/><path d="M12 7h8M12 13h8M12 19h8"/>',
  quality: '<path d="M12 3l2.6 5.6 6 .7-4.5 4.1 1.2 6L12 16.4 6.7 19.4l1.2-6L3.4 9.3l6-.7z"/>',
};
export function mwIcon(name: string, extra = ''): string {
  return `<svg class="icon${extra ? ` ${extra}` : ''}" viewBox="0 0 24 24" aria-hidden="true" focusable="false">${PATHS[name] ?? ''}</svg>`;
}
