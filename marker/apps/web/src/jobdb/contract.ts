/** Stable JSON contract. Times are Unix milliseconds. Lengths are metres, widths mm.
 * Rust owns validation, transitions and totals. JSON uses snake_case on every transport. */
export type Ratio = Record<string, number>;
export type LayType = 'open' | 'folded' | 'tube';
export interface FabricGroup {
    id: string;
    name: string;
    width_mm: number;
    gsm: number;
    lay_type: LayType;
    price: number;
    price_unit: 'per_m' | 'per_kg';
}
export interface Quantity {
    colour: string;
    size: string;
    quantity: number;
}
export interface LegacyRoll {
    id: string;
    lot: string;
    dye_lot: string;
    shade_group: string;
    ticket_length_m: number;
    measured_length_m: number;
    usable_width_mm: number;
    shrinkage: {
        length_pct: number;
        width_pct: number;
    };
    defects: unknown[];
}
export type Entity = {
    kind: 'style';
    data: {
        name: string;
        style_file: unknown;
        piece_ids: string[];
        size_chart: unknown;
    };
} | {
    kind: 'order';
    data: {
        po_number: string;
        buyer_ref: string | null;
        delivery_date: string;
        style_id: string;
        quantities: Quantity[];
        fabric_groups: FabricGroup[];
    };
} | {
    kind: 'marker_order';
    data: {
        order_id: string;
        fabric_group_id: string;
        size_ratio: Ratio;
        width_mm: number;
        lay_type: LayType;
        rules: unknown;
        quality_preset: string;
    };
} | {
    kind: 'marker';
    data: {
        name: string;
        marker_order_id: string;
        result: unknown;
        length_m: number;
        efficiency: number;
        version: number;
    };
} | {
    kind: 'cut_plan';
    data: {
        order_id: string;
        name: string;
        legacy_v2: unknown | null;
    };
} | {
    kind: 'lay';
    data: {
        cut_plan_id: string;
        marker_id: string;
        plies: number;
        colour: string;
        assigned_rolls: {
            roll_id: string;
            length_m: number;
        }[];
    };
} | {
    kind: 'roll';
    data: {
        fabric_group_id: string;
        colour: string;
        roll: LegacyRoll;
    };
} | {
    kind: 'bundle';
    data: {
        lay_id: string;
        size: string;
        quantity: number;
        legacy_bundle: unknown | null;
    };
} | {
    kind: 'floor_record';
    data: {
        bundle_id: string;
        stage: string;
        quantity: number;
        date: string;
        legacy_record: unknown | null;
    };
} | {
    /** Locked snapshot of a style's pattern. Made only by `approve_pattern_revision`. */
    kind: 'pattern_revision';
    data: {
        style_id: string;
        number: number;
        pattern_hash: string;
        style_file: unknown;
        measurements: Record<string, Record<string, number>>;
        grading_rules: Record<string, unknown>;
        sample_notes: SampleNote[];
        change_note: string;
        changes: string[];
    };
};
/** Sewn-sample or fit note. Notes never change geometry. */
export interface SampleNote { date: string; size: string; by: string; text: string; fit_ok?: boolean | null }
/** The pattern a marker or cut plan was made from. */
export interface PatternBasis { style_id: string; revision_id: string | null; pattern_hash: string; at: number }
/** A marker or cut plan whose pattern changed after it was made. Its approval cannot be reused. */
export interface StaleMark { style_id: string; reason: string; changes: string[]; since: number; user: string }
/** One committed history import. `source` is the original file, unchanged. */
export interface ImportBatch { id: string; fingerprint: string; source_kind: 'floor_backup' | 'project_backup'; file_name: string; at: number; user: string; record_ids: string[]; summary: MigrationCounts; source: unknown }
export interface MigrationMapping {
    /** Old PO -> existing order ID, "new" or "skip". */
    orders?: Record<string, string>;
    /** Old style text -> existing style ID, "new" or "skip". */
    styles?: Record<string, string>;
    /** Old lay ID -> "skip", or "add" to keep a suspected duplicate. */
    lays?: Record<string, string>;
    fabric?: { name?: string; gsm: number; price?: number; price_unit?: 'per_m' | 'per_kg'; width_mm?: number | null; lay_type?: LayType | null } | null;
    accept_uncounted_kits?: boolean;
}
export interface MigrationItem { kind: string; source: string; target: string | null; action: 'add' | 'link' | 'already' | 'skip' | 'review' | 'conflict'; message: string; choices: string[] }
export interface KitRow { lay: string; size: string; complete: number; incomplete: number; unclear: number; issued: number; physical_parts: number; notes: string[] }
export interface MigrationCounts { new: Record<string, number>; already: number; garments: number; issued_garments: number; uncounted_kits: number; physical_parts: number }
export interface MigrationPreview {
    key: string; fingerprint: string; source_kind: 'floor_backup' | 'project_backup'; file_name: string;
    already_imported: { batch: string; at: number; user: string; file_name: string; records: number } | null;
    can_commit: boolean; blocking: string[]; items: MigrationItem[]; kits: KitRow[]; counts: MigrationCounts;
}
export interface RevisionSummary { id: string; number: number; status: 'approved' | 'superseded'; at: number; user: string; change_note: string; changes: string[]; sample_notes: SampleNote[]; measurement_count: number; rule_count: number }
export interface RevisionHistory {
    style: { id: string; name: string };
    working: { hash: string; matches_revision: number | null; changed_since_latest: boolean; has_pattern: boolean };
    revisions: RevisionSummary[];
    dependents: Array<{ id: string; kind: 'marker' | 'cut_plan'; name: string; status: string; revision: number | null; stale: StaleMark | null }>;
    stale_count: number;
}
export interface PieceSizeChange { piece: string; name: string; size: string; shift_mm: number; width_mm: number; length_mm: number; cut_perimeter_mm: number; seam_mm: number; area_cm2: number; allowance_mm: number | null; notches: number; drills: number; grain_deg: number | null }
export interface RevisionDiff {
    from: string; to: string; geometry_changed: boolean; max_shift_mm: number | null;
    measurements: Array<{ size: string; name: string; from_mm: number | null; to_mm: number | null; delta_mm: number | null }>;
    rules: Array<{ rule: string; size: string; from: [number, number]; to: [number, number]; shift_mm: number }>;
    pieces: Array<{ piece: string; name: string; change: 'added' | 'removed' | 'changed'; sizes?: PieceSizeChange[] }>;
    errors: string[]; summary: string[];
}
export type JobRecord = Entity & {
    id: string;
    created_at: number;
    updated_at: number;
    user: string;
    status: string;
    history: {
        at: number;
        user: string;
        action: string;
    }[];
};
export interface Project {
    floor?: import("../floor-types").FloorState;
    floor_links?: Record<string,string>;
    /** Stock movements, remnants and overcut approvals (stock10); Rust validates it. */
    stock?: import('../stock/contract').StockLedger;
    /** Marker or cut plan ID -> the pattern it was made from (Rust keeps this). */
    pattern_basis?: Record<string, PatternBasis>;
    /** Marker or cut plan ID -> why its approval cannot be reused. */
    stale?: Record<string, StaleMark>;
    imports?: ImportBatch[];
    schema_version: 1;
    audit?: {
        at: number;
        user: string;
        action: string;
        /** What the change did, field by field (fix14b, C14-20). Absent before 1.0. */
        changes?: { record: string; field: string; old?: string; new?: string }[];
    }[];
    revision: number;
    name: string;
    records: Record<string, JobRecord>;
}
export interface Filter {
    text?: string;
    kind?: Entity['kind'];
    status?: string;
    updated_from?: number;
    updated_to?: number;
}
export type Command = import('../stock/contract').StockCommand | {
    op: 'save_production_plan'; id:string; order_id:string; fabric_group_id:string; colour:string; job:unknown; plan:unknown;
    /** Keeps a plan that needs more fabric than the approved marker alone; audited. */
    keep_reason?: string;
} | { /** Save a style from "Make a style" (style_file = pattern document) or from a marker (job), fix12 C12-01.
     * Rust reads the pieces and sizes. Returns { id, created, changed }. */
    op:'save_style'; id?:string; name:string; style_file?:unknown; job?:unknown; fabrics?:FabricGroup[];
} | { op:'plan_markers'; order_id:string; fabric_group_id:string;
} | { /** Rolls as the floor register format: the one roll store (C11-13). Returns { register, rows }. */
    op:'roll_register'; order_id?:string; fabric_group_id?:string; colour?:string; all?:boolean; min_width_mm?:number; available_only?:boolean;
} | { /** Order lines checked by the Cutting floor import preview, saved as job-database orders (C12-10). Returns { orders }. */
    op:'import_orders'; lines:unknown[]; fabric_groups?:FabricGroup[];
} | { /** Add a roll list (also moves an old browser register in; dry_run previews). Returns { added, updated, unchanged, conflicts }. */
    op:'receive_rolls'; order_id:string; fabric_group_id:string; colour:string; register:{ rolls: unknown[] }; dry_run?:boolean;
} | { /** fix13a (C13-09): add one four-point observation; Rust appends it (empty id = next D<n>). Returns { roll_id, defect_id, observations }. */
    op:'roll_add_defect'; roll_id:string; defect:unknown;
} | { /** fix13a (C13-04): accept a flaw (ignore) or cut it out at spreading (cut_out), recorded with who, date and why. */
    op:'roll_defect_decision'; roll_id:string; defect_id:string; action:'ignore'|'cut_out'|'cut_around'; by?:string; date:string; note?:string;
} | { /** fix14b (C14-63): correct the lot, dye lot or shade of a roll already in a started lay, with the reason. */
    op:'correct_roll'; roll_id:string; lot?:string; dye_lot?:string; shade_group?:string;
    /** fix15a (C15-08): measured length (m) and usable width (mm), locked like lot and shade once the roll is in a started lay. */
    measured_length_m?:number; usable_width_mm?:number; reason:string;
} | { op:'floor'; data:unknown; floor_op:string;
} | { op:'migrate_floor'; state:import('../floor-types').FloorState;
} | {
    op: 'set_order_quantity'; order_id:string; colour:string; size:string; quantity:number;
} | {
    op: 'put';
    id: string;
    status: string;
    entity: Entity;
    /** fix15a (C15-01): a lay step of a lay over the order needs who decided it and why. */
    by?: string;
    reason?: string;
} | {
    op: 'delete';
    id: string;
} | {
    op: 'search';
    filter: Filter;
} | {
    op: 'progress';
    order_id: string;
} | {
    op: 'totals';
    order_id?: string;
    open_only?: boolean;
} | {
    op: 'alerts';
    date: string;
} | {
    op: 'statuses';
    kind: Entity['kind'];
} | {
    op: 'next_version';
    order_id: string;
    fabric_group_id: string;
    name: string;
} | {
    op: 'validate';
} | {
    op: 'overview'; date?:string;
} | {
    op: 'open_sample';
} | {
    op: 'open_project';
    json: string;
} | { op: 'approve_pattern_revision'; style_id: string; change_note: string; sample_notes?: SampleNote[];
} | { op: 'add_sample_note'; revision_id: string; note: SampleNote;
} | { op: 'revision_history'; style_id: string;
} | { op: 'compare_revisions'; style_id: string; from?: string | null; to?: string | null;
} | { op: 'migration_preview'; source: unknown; mapping?: MigrationMapping; file_name?: string;
} | { op: 'migration_commit'; source: unknown; mapping?: MigrationMapping; file_name?: string; preview_key: string;
} | { /** fix14a (C14-04): cancel a lay with a reason (planned/prepared: stock freed; spread: cloth stays used). */
    op: 'cancel_lay'; lay_id: string; reason: string; by?: string;
} | { /** fix14a (C14-03): fewer plies for a planned lay the order does not need in full. */
    op: 'shorten_lay'; reverse_cut?: boolean; lay_id: string; plies: number; reason: string; by?: string;
} | { /** fix14a (C14-04): cancel an order half-way; open lays are cancelled, cut lays stay. */
    op: 'cancel_order'; order_id: string; reason: string; by?: string;
} | { /** fix14a (C14-04): take back a marker approval; lays not yet spread cannot use it. */
    op: 'withdraw_approval'; marker_id: string; reason: string; by?: string;
} | { /** fix14a (C14-03): garments planned above the order and the lays it does not need. */
    op: 'order_surplus'; order_id: string;
};
/** fix14a (C14-03): Rust `corrections::Surplus`. */
export interface OrderSurplus {
  cells: { colour: string; size: string; ordered: number; overcut: number; planned: number; over: number }[];
  /** fix15a (C15-01): planned, prepared and spread lays (an over-order lay keeps its tag until it is cut); `accepted`
   * and `decision` when a named person accepted the garments over the order. */
  lays: { lay: string; colour: string; status: string; garments: number; over: number; over_by_size: Record<string, number>; whole: boolean; accepted?: number; decision?: string }[];
  started_over: Record<string, number>;
  over: number;
}
export interface Request {
    project: Project;
    command: Command;
    user: string;
    now: number;
}
export interface Response {
    project: Project;
    data: unknown;
}
export type Engine = (request: Request) => Promise<Response>;
/** fix15a (C15-04, C15-05): what one command changed (Rust `delta::Delta`, the shared server's shape). */
export interface Delta {
    from: number;
    to: number;
    /** New or changed records; null = removed. */
    records: Record<string, JobRecord | null>;
    /** Changed top-level fields (floor, stock, floor_links, pattern_basis, stale, imports, name, schema_version); null = empty. */
    parts: Record<string, unknown>;
    /** Audit entries from index `audit_from` on. */
    audit: NonNullable<Project['audit']>;
    audit_from: number;
}
/** fix15a (C15-04, C15-05): the job database open in the Rust worker. A command sends only the command and returns
 * its answer and the delta of what it changed. */
export interface SessionEngine {
    load(project: Project, user: string, now: number): Promise<{ delta: Delta | null }>;
    request(command: Command, user: string, now: number): Promise<{ data: unknown; delta: Delta | null }>;
    apply(delta: Delta): Promise<void>;
}
/** Commands that never change the job database (no "Saving…", no leave warning). */
export const READ_OPS: ReadonlySet<string> = new Set(['search', 'progress', 'totals', 'alerts', 'statuses', 'next_version', 'overview', 'stock_suggest', 'stock_list', 'stock_ticket', 'reconcile', 'revision_history', 'compare_revisions', 'migration_preview', 'plan_markers', 'roll_register', 'validate', 'order_surplus']);
export interface JobDatabase {
    snapshot(): Project;
    /** The current project without a copy, for read-only views (fixui11: a copy of a big project blocked the page
     * after every command, C11-66/C11-84). Never change the returned object. */
    peek?(): Readonly<Project>;
    execute(command: Command): Promise<unknown>;
    flush(): Promise<void>;
    saveProject(): Promise<Blob>;
    openProject(file: Blob): Promise<void>;
    close(): Promise<void>;
    /** fix15a (C15-05): true while a change is not yet stored (the page asks before it closes). */
    saving?(): boolean;
}
export const emptyProject = (): Project => ({ schema_version: 1, revision: 0, name: 'New factory', records: {} });

export type Style = Extract<JobRecord,{kind:'style'}>;
export type Order = Extract<JobRecord,{kind:'order'}>;
export type MarkerOrder = Extract<JobRecord,{kind:'marker_order'}>;
export type Marker = Extract<JobRecord,{kind:'marker'}>;
export type CutPlan = Extract<JobRecord,{kind:'cut_plan'}>;
export type Lay = Extract<JobRecord,{kind:'lay'}>;
export type Roll = Extract<JobRecord,{kind:'roll'}>;
export type Bundle = Extract<JobRecord,{kind:'bundle'}>;
export type PatternRevision = Extract<JobRecord,{kind:'pattern_revision'}>;
/** `planned` counts the main fabric; `planned_complete` garments with every fabric group planned; `planned_by_group` each group (C11-07). */
export interface ProgressRow {colour:string;size:string;ordered:number;planned:number;spread:number;cut:number;issued:number;planned_complete?:number;planned_by_group?:Record<string,number>}

export interface ProgressTotals {ordered:number;planned:number;spread:number;cut:number;issued:number;planned_complete?:number;/** fix14a (C14-03) */over_planned?:number;
  /** fix15a (C15-06): share of the order per figure, counted per colour and size up to the ordered quantity and
   * rounded down to 0.1 (Rust `percent_floor`); and the ordered garments in no lay. */
  percent?:Partial<Record<'planned'|'spread'|'cut'|'issued'|'planned_complete',number>>;not_in_lay?:number}
export interface ProgressOverview {/** fix16b (C16-26) */clock?:{latest_change:number;ahead_days:number};open_totals?:ProgressTotals;statuses?:Record<string,string[]>;alerts?:import("../library/jobdb").Alert[];orders:Record<string,{rows:ProgressRow[];totals:ProgressTotals;stage?:string;/** fix14a (C14-03) */surplus?:OrderSurplus}>;totals:ProgressTotals}
