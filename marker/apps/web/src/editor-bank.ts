import type { Job, Placement } from '@beta/marker-wasm';

/** Piece bank of the marker workspace: placed and required copies per piece, grouped by size or by piece name.
 * Counting only (no geometry): required copies come from the Rust demand list, unplaced copies from the Rust editor
 * inspection. Without demands (engine still loading), required = placed and the screen shows "?". */
export type BankView = 'size' | 'piece';
export interface BankRow {
  pieceId: string; name: string; label: string; size: string | null;
  placed: number; required: number; mirrored: number;
  /** Indexes into the editor's unplaced list (the `place` command takes one). */
  unplaced: number[];
}
export interface BankGroup { key: string; label: string; swatchSize?: string | null; placed: number; required: number; rows: BankRow[] }

export function bankGroups(job: Job, placements: Placement[], demands: { piece_id: string; count: number }[] | undefined, unplaced: Pick<Placement, 'piece_id'>[],
  view: BankView, filter: string, sizeOrder: (a: string, b: string) => number): BankGroup[] {
  const add = <K>(map: Map<K, number>, key: K, n = 1) => map.set(key, (map.get(key) ?? 0) + n);
  const required = new Map<string, number>(), placedN = new Map<string, number>(), mirroredN = new Map<string, number>(), missing = new Map<string, number[]>();
  for (const d of demands ?? []) add(required, d.piece_id, d.count);
  for (const p of placements) { add(placedN, p.piece_id); if (p.mirrored) add(mirroredN, p.piece_id); }
  unplaced.forEach((u, i) => missing.set(u.piece_id, [...missing.get(u.piece_id) ?? [], i]));
  const needle = filter.trim().toLowerCase();
  const rows: BankRow[] = job.pieces.map(piece => {
    const placed = placedN.get(piece.id) ?? 0;
    return { pieceId: piece.id, name: piece.name, label: view === 'size' ? piece.name : piece.size || 'No size', size: piece.size ?? null,
      placed, required: demands ? required.get(piece.id) ?? 0 : placed, mirrored: mirroredN.get(piece.id) ?? 0, unplaced: missing.get(piece.id) ?? [] };
  }).filter(r => !(demands && r.required === 0 && r.placed === 0))
    .filter(r => !needle || r.name.toLowerCase().includes(needle) || (r.size ?? '').toLowerCase() === needle || (r.size ?? '').toLowerCase().includes(needle) && needle.length > 1);
  const groups = new Map<string, BankGroup>();
  for (const r of rows) {
    const key = view === 'size' ? r.size ?? '' : r.name;
    let g = groups.get(key);
    if (!g) { g = { key, label: view === 'size' ? r.size || 'No size' : r.name, swatchSize: view === 'size' ? r.size : undefined, placed: 0, required: 0, rows: [] }; groups.set(key, g); }
    g.rows.push(r); g.placed += r.placed; g.required += r.required;
  }
  const list = [...groups.values()];
  if (view === 'size') list.sort((a, b) => a.key === '' ? 1 : b.key === '' ? -1 : sizeOrder(a.key, b.key));
  else { list.sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true })); for (const g of list) g.rows.sort((a, b) => sizeOrder(a.size ?? '', b.size ?? '')); }
  return list;
}
