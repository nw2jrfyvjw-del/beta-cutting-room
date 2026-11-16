/** Stock commands and answers (stock10). Rust (beta-marker-jobdb, stock.rs) owns every rule:
 * free cloth, holds, shade, best fit, overcut limits and plan quantities. Screens only draw these answers. */
export interface RollUse { roll_id: string; length_m: number }
export interface StockDefect { id: string; along_m: number; across_mm: number; length_mm: number; width_mm: number; points: number; defect_type: string; action?: 'ignore' | 'cut_around' | 'cut_out' }
export interface StockLedger {
  movements?: { id: string; at: number; user: string; kind: string; roll_id: string; lay_ids: string[]; length_m: number; remnant_id?: string | null; note: string }[];
  remnants?: Record<string, { parent_roll_id: string; return_id: string; start_m: number; length_m: number; shade_verified: boolean; inspection_verified: boolean; verified_by?: string | null; verified_at?: number | null; defects_moved: string[]; defects_dropped: string[] }>;
  overcut?: OvercutApproval[];
  plans?: Record<string, unknown>;
}
export interface OvercutApproval { id: string; order_id: string; colour: string; size: string; quantity: number; reason: string; user: string; at: number;
  /** The person who approved (int13); older approvals name only `user`. */
  by?: string }
export interface ReturnInput {
  id: string; roll_id: string; remnant_id?: string | null; length_m: number; width_mm?: number | null; start_m?: number | null;
  shade_verified: boolean; shade_group?: string | null; inspected: boolean; new_defects?: StockDefect[]; note?: string;
}
export interface PlanColoursInput {
  id: string; order_id: string; fabric_group_id: string; marker_ids: string[]; max_plies: number;
  colours?: string[]; passes?: Record<string, Record<string, number>>; use_stock?: boolean; dry_run?: boolean;
  /** fix13a (C13-07): fabric at each end of every pass, mm (the cut plan default when left out). */
  end_allowance_mm?: number;
}
export type StockCommand =
  | { op: 'stock_issue'; id: string; roll_id: string; lay_ids: string[]; /** fix15a (C15-01): a lay over the order starts only with who decided it and why. */ by?: string; reason?: string }
  | ({ op: 'stock_return' } & ReturnInput)
  | { op: 'stock_verify'; id: string; roll_id: string; shade_group: string; defects?: StockDefect[] | null; note?: string }
  | { op: 'stock_allocate'; id: string; lay_id: string; allocations: RollUse[] }
  | { op: 'stock_suggest'; lay_id: string }
  | { op: 'stock_list' }
  | { op: 'stock_ticket'; roll_id: string }
  | { op: 'approve_overcut'; id: string; order_id: string; colour: string; size: string; quantity: number; reason: string; by?: string }
  | ({ op: 'plan_colours' } & PlanColoursInput)
  | { op: 'reconcile'; order_id: string };

export interface StockRow {
  id: string; kind: 'roll' | 'remnant'; status: string; fabric_group_id: string; colour: string; lot: string; dye_lot: string; shade: string;
  measured_m: number; width_mm: number; allocated_m: number; free_m: number; lays: string[]; on_table: string[]; defects: number;
  /** Longest end Return an end accepts, and why (C12-30). */
  max_end_m?: number; max_end_reason?: string;
  /** fix13a (C13-02, C13-23): cloth the lays use (as the floor measured it, once measured), ends already received
   * from this roll, and a failed four-point inspection (its cloth is not free stock). */
  used_m?: number; ends_m?: number; inspection_failed?: boolean;
  parent: string | null; remnants: string[]; hold: string | null; received_at: number | null; updated_at: number;
}
export interface StockMovementRow { id: string; at: number; user: string; kind: string; roll_id: string; lay_ids: string[]; length_m: number; remnant_id: string | null; note: string }
export interface StockList { rows: StockRow[]; free: { fabric_group_id: string; colour: string; free_m: number; remnants: number; failed_m?: number }[]; movements: StockMovementRow[] }
export interface Suggestion {
  lay_id: string; colour: string; fabric_group_id: string; passes: number; pass_m: number; need_m: number; status: string;
  allocations: RollUse[]; kind: 'single' | 'shade' | null; text: string;
  pieces: { roll_id: string; remnant: boolean; free_m: number; passes: number; shade: string }[];
}
export interface Ticket {
  id: string; kind: 'roll' | 'remnant'; status: string; fabric_group_id: string; colour: string; lot: string; dye_lot: string; shade: string;
  length_m: number; free_m: number; width_mm: number; parent: string | null; start_on_parent_m: number | null; shade_checked: boolean; inspected: boolean;
  checked_by: string | null; defects: { id: string; along_m: number; across_mm: number; length_mm: number; width_mm: number; type: string; points: number }[];
  code: string; qr_svg: string;
}
export interface ReturnResult { id: string; roll_id: string; remnant_id: string | null; status: string; length_m?: number; used_m?: number; defects_moved?: string[]; defects_dropped?: string[]; hold?: string | null; replay?: boolean;
  /** fix13a (C13-02): false when the roll keeps cloth after this end; then `left_on_roll_m` is still on it. */
  roll_closed?: boolean; left_on_roll_m?: number }
export interface PlanSizeRow { size: string; ordered: number; approved_overcut: number; planned_before: number; planned_now: number; planned: number; short: number; over: number }
export interface PlanLayRow { id: string; marker: string; passes: number; plies: number; length_m: number; fabric_m: number; rolls: RollUse[]; stock_short_m: number }
export interface PlanColourRow {
  colour: string; plan_id: string | null; ordered: number; approved_overcut: number; planned_before: number; planned_now: number; planned: number;
  short: number; over: number; lays: PlanLayRow[]; fabric_m: number; allocated_m: number; stock_short_m: number; free_before_m: number; sizes: PlanSizeRow[];
}
export interface PlanColoursResult {
  id: string; order_id: string; po: string; fabric_group_id: string; main_fabric: boolean; colours: PlanColourRow[];
  totals: Record<string, number>; problems: string[]; saved: boolean; dry_run: boolean; replay?: boolean;
  markers: { id: string; name: string; ratio: Record<string, number>; length_m: number }[];
}
export interface ReconcileRow { colour: string; size: string; ordered: number; approved_overcut: number; allowed: number; planned: number; spread: number; cut: number; issued: number; overcut_planned: number; overcut_cut: number; not_planned: number; status: 'ok' | 'short' | 'over' }
export interface Reconcile {
  order_id: string; po: string; rows: ReconcileRow[]; colours: (Omit<ReconcileRow, 'size' | 'status' | 'not_planned'> & { colour: string })[];
  totals: Record<string, number>; approvals: OvercutApproval[]; ok: boolean; problems: string[];
}
