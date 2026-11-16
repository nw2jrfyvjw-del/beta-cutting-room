/** The audit log as people read it (C14-01, C14-20): who, when, what, and the changed fields with old and new values.
 * The entries and their changes come from Rust (`History.changes`, beta-marker-jobdb audit.rs); this only words the
 * action and names the records. */
import type { JobRecord } from '../jobdb/contract';
import { userText } from '../dates';

export interface AuditChange { record: string; field: string; old: string; new: string }
export interface AuditEntry { at: number; user: string; action: string; changes?: Array<Partial<AuditChange>> }
export interface AuditRow { at: number; user: string; what: string; changes: AuditChange[] }

/** "order PO-24117", "roll RF-26-001", or the id when the record is gone. */
export function recordName(id: string, records: Record<string, JobRecord>): string {
  const r = records[id];
  if (!r) return id;
  switch (r.kind) {
    case 'order': return `order ${r.data.po_number}`;
    case 'style': return `style ${r.data.name}`;
    case 'marker': return `marker ${r.data.name}`;
    case 'cut_plan': return `cut plan ${r.data.name || id}`;
    default: return `${r.kind.replace(/_/g, ' ')} ${id}`;
  }
}

const VERBS: Record<string, string> = {
  put: 'Changed', delete: 'Deleted', import: 'Imported', import_history: 'Imported old records', floor: 'Floor', production: 'Cut plan',
  open_project: 'Opened a project file', open_sample: 'Opened the sample factory', migrate_floor: 'Moved old floor records in', rename: 'Renamed',
  users: 'Users', correct_roll: 'Corrected roll',
};
/** One line for an audit action such as `put:order0`, `floor:prepare` or `users:added user Kiran as Cutting`. */
export function describeAction(action: string, records: Record<string, JobRecord>): string {
  const i = action.indexOf(':');
  const verb = i < 0 ? action : action.slice(0, i), rest = i < 0 ? '' : action.slice(i + 1);
  const word = VERBS[verb] ?? verb.replace(/_/g, ' ').replace(/^./, c => c.toUpperCase());
  if (!rest) return word;
  if (verb === 'put' || verb === 'delete' || verb === 'import') return `${word} ${recordName(rest, records)}`;
  if (verb === 'production') { const [id, ...status] = rest.split(':'); return `${word}: ${recordName(id ?? '', records)} ${status.join(' ').replace(/-/g, ' ')}`.trim(); }
  if (verb === 'correct_roll') { const j = rest.indexOf(':'); return j < 0 ? `${word} ${rest}` : `${word} ${rest.slice(0, j)} (${rest.slice(j + 1).trim()})`; }
  return `${word}: ${rest.replace(/_/g, ' ')}`;
}

/** Newest first, with readable record names in each change. */
export function auditRows(entries: AuditEntry[], records: Record<string, JobRecord>): AuditRow[] {
  return entries.map(e => ({
    at: e.at, user: userText(e.user), what: describeAction(e.action, records),
    changes: (e.changes ?? []).map(c => ({ record: c.record ? recordName(c.record, records) : '', field: c.field ?? '', old: c.old ?? '', new: c.new ?? '' })),
  })).reverse();
}
