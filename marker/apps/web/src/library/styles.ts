/** Styles in the job database (fix12, C12-01). "Make a style" saves its style here as soon as it has a name and a
 * piece, and a marker opened from a DXF file or a photo can be saved as a style, so a new user can make the first
 * order. Rust reads the pieces and sizes and checks the record; this module only sends the command. */
import type { FabricGroup as DbFabricGroup } from '../jobdb/contract';
import { jobDb, type FabricGroup } from './jobdb';

export interface StyleSave { id?: string; name: string; styleFile?: unknown; job?: unknown; fabrics?: FabricGroup[] }
export interface StyleSaved { id: string; created: boolean; changed: boolean }

export const toDbFabric = (f: FabricGroup): DbFabricGroup => ({ id: f.id, name: f.name, width_mm: f.widthMm, gsm: f.gsm, price: f.price, price_unit: f.priceUnit, lay_type: f.layType as DbFabricGroup['lay_type'] });

export async function saveStyle(input: StyleSave): Promise<StyleSaved> {
  const data = await jobDb.execute({
    op: 'save_style', name: input.name, ...(input.id ? { id: input.id } : {}),
    ...(input.styleFile ? { style_file: input.styleFile } : {}), ...(input.job ? { job: input.job } : {}),
    fabrics: (input.fabrics ?? []).map(toDbFabric),
  }) as Partial<StyleSaved> | null;
  if (!data?.id) throw new Error('The style was not saved.');
  return { id: data.id, created: !!data.created, changed: !!data.changed };
}

/** GSM written in a fabric description ("Single jersey 180 GSM" -> 180), or 0: not set (fix16a, C16-16: a GSM the
 * user never typed is not stored as fact; the order and the Costing sheet say "not set"). */
export function gsmOf(text: string, fallback = 0): number {
  const m = /(\d+(?:\.\d+)?)\s*(?:gsm|g\/m2|g\/m²)/i.exec(text);
  const v = m ? Number(m[1]) : NaN;
  return Number.isFinite(v) && v > 0 ? v : fallback;
}
