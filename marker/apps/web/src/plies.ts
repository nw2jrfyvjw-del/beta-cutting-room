/** One meaning everywhere (marker/docs/PLIES.md): a ply is one fabric layer; a pass is one length laid from the roll.
 * Open fabric: 1 ply per pass. Folded or tube fabric: 2 plies per pass.
 * Roll, spreading, bundle and Floor records count passes; their JSON fields keep the older name `plies`. */
export const PASS_TIP = '1 pass = one length from the roll; folded or tube = 2 plies.';

/** "40 plies · 20 passes"; one number when they are the same (open fabric, or a v1 plan without passes). */
export function pliesAndPasses(plies: number, passes?: number | null): string {
  const ply = `${plies} ${plies === 1 ? 'ply' : 'plies'}`;
  return passes == null || passes === plies ? ply : `${ply} · ${passes} ${passes === 1 ? 'pass' : 'passes'}`;
}

/** Table header cell; "Passes" gets its tooltip. */
export function headCell(head: string, esc: (v: unknown) => string): string {
  return `<th scope="col"${head === 'Passes' ? ` title="${esc(PASS_TIP)}"` : ''}>${esc(head)}</th>`;
}
