/** One label for a job-database status everywhere (C11-08): sentence case, "in_production" -> "In production". */
export function statusLabel(status: string): string {
  const s = String(status ?? '').replace(/_/g, ' ').trim().toLowerCase();
  return s ? s[0]!.toUpperCase() + s.slice(1) : '';
}
