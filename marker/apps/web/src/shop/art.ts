/** Shop icons and pictures: original inline SVG, no fonts or downloads. Icons use currentColor. */
const i = (body: string, extra = '') => `<svg class="si" viewBox="0 0 24 24" aria-hidden="true" focusable="false"${extra}>${body}</svg>`;
const S = 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"';
export const ICONS = {
  back: i(`<path ${S} d="M15 5l-7 7 7 7"/>`),
  undo: i(`<path ${S} d="M9 14L4 9l5-5"/><path ${S} d="M4 9h10a6 6 0 0 1 0 12h-3"/>`),
  menu: i(`<path ${S} d="M4 7h16M4 12h16M4 17h16"/>`),
  close: i(`<path ${S} d="M6 6l12 12M18 6L6 18"/>`),
  camera: i(`<path ${S} d="M4 8h3l2-3h6l2 3h3v11H4z"/><circle ${S} cx="12" cy="13" r="3.5"/>`),
  gallery: i(`<rect ${S} x="3" y="5" width="18" height="14" rx="2"/><path ${S} d="M3 16l5-5 4 4 3-3 6 6"/><circle cx="16" cy="9" r="1.6" fill="currentColor"/>`),
  sample: i(`<path ${S} d="M5 5h9l5 5v9H5z"/><path ${S} d="M14 5v5h5"/><path ${S} d="M8 14h8M8 17h5"/>`),
  calc: i(`<rect ${S} x="5" y="3" width="14" height="18" rx="2"/><path ${S} d="M8 7h8"/><path fill="currentColor" d="M8 11h2v2H8zM11 11h2v2h-2zM14 11h2v2h-2zM8 15h2v2H8zM11 15h2v2h-2zM14 15h2v2h-2z"/>`),
  print: i(`<path ${S} d="M7 9V3h10v6"/><rect ${S} x="3" y="9" width="18" height="8" rx="2"/><path ${S} d="M7 14h10v7H7z"/>`),
  send: i(`<path ${S} d="M21 3L10 14"/><path ${S} d="M21 3l-7 18-4-7-7-4z"/>`),
  save: i(`<path ${S} d="M12 3v12M7 10l5 5 5-5"/><path ${S} d="M4 19h16"/>`),
  check: i(`<path ${S} d="M5 12l5 5 9-10"/>`),
  plus: i(`<path ${S} d="M12 5v14M5 12h14"/>`),
  minus: i(`<path ${S} d="M5 12h14"/>`),
  guide: i(`<path ${S} d="M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2z"/><path ${S} d="M4 21V5M9 8h6M9 12h6"/>`),
  factory: i(`<path ${S} d="M3 21V11l5 3v-3l5 3v-3l5 3V4h3v17z"/>`),
  next: i(`<path ${S} d="M9 5l7 7-7 7"/>`),
  alert: i(`<path ${S} d="M12 3l10 18H2z"/><path ${S} d="M12 10v5"/><circle cx="12" cy="18" r="1.2" fill="currentColor"/>`),
  turn: i(`<path ${S} d="M20 12a8 8 0 1 1-3-6.2"/><path ${S} d="M20 4v5h-5"/>`),
  trash: i(`<path ${S} d="M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13"/>`),
  tape: i(`<rect ${S} x="2" y="8" width="20" height="8" rx="1"/><path ${S} d="M6 8v3M10 8v4M14 8v3M18 8v4"/>`),
  offline: i(`<path ${S} d="M12 3v12M7 10l5 5 5-5"/><path ${S} d="M5 21h14"/>`),
  phone: i(`<rect ${S} x="7" y="2" width="10" height="20" rx="2"/><path ${S} d="M11 18h2"/>`),
} as const;
export type IconName = keyof typeof ICONS;
export const icon = (name: IconName): string => ICONS[name];

/** Garment pictures for the calculator (block ids from the Rust pattern engine). */
const G = 'class="sg" stroke-linejoin="round"';
export const GARMENTS: Record<string, string> = {
  t_shirt: `<path ${G} d="M22 10l10-4h16l10 4 14 12-8 10-8-6v40H24V26l-8 6-8-10z"/><path class="sl" d="M32 6c2 6 14 6 16 0"/>`,
  shirt: `<path ${G} d="M22 10l10-4h16l10 4 14 12-6 30-8-2 0-24v42H22V26l0 24-8 2-6-30z"/><path class="sl" d="M32 6l8 10 8-10M40 16v50"/><circle class="sd" cx="40" cy="26" r="1.6"/><circle class="sd" cx="40" cy="36" r="1.6"/><circle class="sd" cx="40" cy="46" r="1.6"/>`,
  kurta: `<path ${G} d="M24 8l10-3h12l10 3 12 12-6 26-6-2v30H24V44l-6 2-6-26z"/><path class="sl" d="M34 5l6 8 6-8M40 13v16"/>`,
  trouser: `<path ${G} d="M24 6h32l4 70H44l-4-46-4 46H20z"/><path class="sl" d="M24 12h32"/>`,
  a_line_skirt: `<path ${G} d="M28 8h24l14 64H14z"/><path class="sl" d="M28 14h24"/>`,
  polo: `<path ${G} d="M22 10l10-4h16l10 4 14 12-8 10-8-6v40H24V26l-8 6-8-10z"/><path class="sl" d="M32 6l8 8 8-8M40 14v12"/><circle class="sd" cx="40" cy="19" r="1.4"/><circle class="sd" cx="40" cy="24" r="1.4"/>`,
  track_pant: `<path ${G} d="M24 6h32l4 66-4 4H44l-4-44-4 44H24l-4-4z"/><path class="sl" d="M24 12h32M22 68h14M44 68h14"/><path class="ss" d="M26 14l-2 54M54 14l2 54"/>`,
};
export const garmentArt = (block: string): string => `<svg class="garment-art" viewBox="0 0 80 80" aria-hidden="true" focusable="false">${GARMENTS[block] ?? GARMENTS.t_shirt}</svg>`;

/** Step pictures for the guide and the printable sheet. */
const PIECES = `<path class="pp" d="M20 26h26l4 7h7v32H20z"/><path class="pp" d="M64 22h24v30H64z"/><path class="pp" d="M22 72h30l5 18H22z"/><path class="pp" d="M68 60h22l5 12-5 12H68z"/>`;
const A4 = (x: number, y: number) => `<rect class="a4" x="${x}" y="${y}" width="34" height="48"/><text class="a4t" x="${x + 17}" y="${y + 28}" text-anchor="middle">A4</text>`;
export const PICTURES = {
  layout: `<svg class="pic" viewBox="0 0 160 110" aria-hidden="true" focusable="false"><rect class="floor" x="2" y="2" width="156" height="106" rx="6"/>${PIECES}${A4(112, 14)}</svg>`,
  photo: `<svg class="pic" viewBox="0 0 160 110" aria-hidden="true" focusable="false"><rect class="floor" x="2" y="52" width="156" height="56" rx="6"/><path class="pp" d="M22 66h22l3 6h6v26H22z"/><path class="pp" d="M62 64h20v26H62z"/><rect class="a4" x="104" y="62" width="26" height="36"/><rect class="ph" x="62" y="6" width="36" height="22" rx="4"/><circle class="lens" cx="80" cy="17" r="5"/><path class="ray" d="M66 30L18 58M94 30l48 28"/><path class="arr" d="M80 32v14M75 41l5 5 5-5"/></svg>`,
  measure: `<svg class="pic" viewBox="0 0 160 110" aria-hidden="true" focusable="false"><rect class="floor" x="2" y="2" width="156" height="106" rx="6"/><path class="pp" d="M18 22h56l8 12h12v52H18z"/><path class="red" d="M18 92h76"/><rect class="tp" x="14" y="94" width="86" height="10"/><path class="tpm" d="M22 94v4M30 94v6M38 94v4M46 94v6M54 94v4M62 94v6M70 94v4M78 94v6M86 94v4M94 94v6"/><rect class="num" x="108" y="34" width="44" height="28" rx="5"/><text class="numt" x="130" y="53" text-anchor="middle">2.4 m</text></svg>`,
  tilted: `<svg class="pic" viewBox="0 0 160 110" aria-hidden="true" focusable="false"><rect class="floor" x="2" y="2" width="156" height="106" rx="6"/><path class="pp" d="M40 30h40l10 50H22z"/><path class="a4" d="M100 34h30l8 44h-46z"/><path class="bad" d="M12 12l136 86M148 12L12 98"/></svg>`,
  shadow: `<svg class="pic" viewBox="0 0 160 110" aria-hidden="true" focusable="false"><rect class="floor" x="2" y="2" width="156" height="106" rx="6"/>${PIECES}${A4(112, 14)}<ellipse class="shade" cx="54" cy="58" rx="40" ry="26"/><path class="bad" d="M12 12l136 86M148 12L12 98"/></svg>`,
  cutoff: `<svg class="pic" viewBox="0 0 160 110" aria-hidden="true" focusable="false"><rect class="floor" x="2" y="2" width="156" height="106" rx="6"/>${PIECES}<rect class="a4" x="132" y="14" width="34" height="48"/><path class="bad" d="M12 12l136 86M148 12L12 98"/></svg>`,
  result: `<svg class="pic" viewBox="0 0 160 110" aria-hidden="true" focusable="false"><rect class="floor" x="2" y="2" width="156" height="106" rx="6"/><rect class="cloth" x="12" y="22" width="136" height="54"/><path class="pp" d="M16 26h30v46H16zM50 26h24v22H50zM50 52h24v20H50zM78 26h30l6 10v36H78zM118 26h26v46h-26z"/><path class="arr" d="M14 92h132M20 87l-6 5 6 5M140 87l6 5-6 5"/></svg>`,
} as const;
export type PictureName = keyof typeof PICTURES;

/** Layer choices: a small stack of cloth with scissors or a machine. */
export function layersArt(n: number): string {
  const layers = Math.min(6, n <= 2 ? 2 : n <= 10 ? 3 : n <= 20 ? 4 : 6);
  const stack = Array.from({ length: layers }, (_, k) => `<rect class="cloth" x="8" y="${44 - k * 5}" width="44" height="4"/>`).join('');
  const tool = n <= 2 ? `<circle class="tool" cx="62" cy="20" r="5"/><circle class="tool" cx="62" cy="34" r="5"/><path class="tool" d="M66 22l10 6M66 32l10-6"/>` : `<rect class="tool" x="58" y="8" width="16" height="12" rx="2"/><path class="tool" d="M66 20v28"/>`;
  return `<svg class="layers-art" viewBox="0 0 80 52" aria-hidden="true" focusable="false">${stack}${tool}</svg>`;
}
