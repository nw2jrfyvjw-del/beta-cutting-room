/** fix15a (C15-04, C15-05): one change of the job database as the records it changed.
 *
 * Rust (`beta_marker_jobdb::delta`) makes the delta; this file only copies it onto the page's copy of the project
 * and, for the small UI-only fixture, finds it by comparing record JSON. The shape is the shared server's. */
import type { Delta, JobRecord, Project } from './contract';

/** Top-level fields a delta may carry in `parts` (whole values; null = empty or absent). */
export const DELTA_PARTS = ['floor', 'floor_links', 'stock', 'pattern_basis', 'stale', 'imports', 'name', 'schema_version'] as const;

/** The project after the change. The old project object is left as it was (views may still hold it); only the records
 * map is copied, not the records. */
export function applyDelta(p: Project, d: Delta): Project {
  if (p.revision !== d.from) throw new Error(`These changes were made from revision ${d.from}, but this copy is at revision ${p.revision}. Reopen the page.`);
  const records: Record<string, JobRecord> = Object.assign({}, p.records);
  for (const [id, r] of Object.entries(d.records ?? {})) { if (r) records[id] = r; else delete records[id]; }
  const next = { ...p, records, revision: d.to } as Project & Record<string, unknown>;
  for (const [k, v] of Object.entries(d.parts ?? {})) { if (v === null || v === undefined) delete next[k]; else next[k] = v; }
  const audit = (p.audit ?? []).slice(0, d.audit_from ?? 0).concat(d.audit ?? []);
  if (audit.length) next.audit = audit; else delete next.audit;
  return next;
}

/** The delta from `a` to `b` by comparing JSON. Only for stateless engines (the UI-only fixture, tests): the Rust
 * session makes real deltas by record identity. */
export function diffProjects(a: Project, b: Project): Delta {
  const records: Record<string, JobRecord | null> = {};
  for (const [id, r] of Object.entries(b.records)) if (JSON.stringify(a.records[id]) !== JSON.stringify(r)) records[id] = r;
  for (const id of Object.keys(a.records)) if (!(id in b.records)) records[id] = null;
  const parts: Record<string, unknown> = {};
  const av = a as unknown as Record<string, unknown>, bv = b as unknown as Record<string, unknown>;
  for (const k of DELTA_PARTS) if (JSON.stringify(av[k] ?? null) !== JSON.stringify(bv[k] ?? null)) parts[k] = bv[k] ?? null;
  const before = a.audit ?? [], after = b.audit ?? [];
  const kept = after.length >= before.length && (before.length === 0 || JSON.stringify(before[before.length - 1]) === JSON.stringify(after[before.length - 1]));
  return { from: a.revision, to: b.revision, records, parts, audit: kept ? after.slice(before.length) : after, audit_from: kept ? before.length : 0 };
}
