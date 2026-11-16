use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
pub type Ratio = BTreeMap<String, u32>;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct History {
    pub at: u64,
    pub user: String,
    pub action: String,
    /// What this change did, field by field (C14-20). Only on project audit entries; empty in
    /// projects made before 1.0 and on per-record history.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Change>,
}
impl History {
    pub fn new(at: u64, user: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            at,
            user: user.into(),
            action: action.into(),
            changes: Vec::new(),
        }
    }
}
/// One changed field of one record, with readable old and new values (C14-20).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// Record id, or `floor` / `stock` for the floor and stock ledgers.
    pub record: String,
    /// What changed, in plain words, for example `quantity Navy S` or `delivery date`.
    pub field: String,
    /// Empty when the record or value is new.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub old: String,
    /// Empty when the record or value was removed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub new: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub user: String,
    pub status: String,
    pub history: Vec<History>,
    #[serde(flatten)]
    pub entity: Entity,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quantity {
    pub colour: String,
    pub size: String,
    pub quantity: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayType {
    Open,
    Folded,
    Tube,
}
impl LayType {
    pub fn layers(&self) -> u32 {
        match self {
            Self::Open => 1,
            _ => 2,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FabricGroup {
    pub id: String,
    pub name: String,
    pub width_mm: f64,
    pub gsm: f64,
    pub lay_type: LayType,
    pub price: f64,
    pub price_unit: PriceUnit,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceUnit {
    PerM,
    PerKg,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollUse {
    pub roll_id: String,
    pub length_m: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum Entity {
    Style {
        name: String,
        style_file: Value,
        piece_ids: Vec<String>,
        size_chart: Value,
    },
    Order {
        po_number: String,
        buyer_ref: Option<String>,
        delivery_date: String,
        style_id: String,
        quantities: Vec<Quantity>,
        fabric_groups: Vec<FabricGroup>,
    },
    MarkerOrder {
        order_id: String,
        fabric_group_id: String,
        size_ratio: Ratio,
        width_mm: f64,
        lay_type: LayType,
        rules: Value,
        quality_preset: String,
    },
    Marker {
        name: String,
        marker_order_id: String,
        result: Value,
        length_m: f64,
        efficiency: f64,
        version: u32,
    },
    CutPlan {
        order_id: String,
        name: String,
        legacy_v2: Option<Value>,
    },
    Lay {
        cut_plan_id: String,
        marker_id: String,
        plies: u32,
        colour: String,
        assigned_rolls: Vec<RollUse>,
    },
    Roll {
        fabric_group_id: String,
        colour: String,
        roll: beta_marker_roll::Roll,
    },
    Bundle {
        lay_id: String,
        size: String,
        quantity: u32,
        legacy_bundle: Option<beta_marker_floor::bundles::Bundle>,
    },
    FloorRecord {
        bundle_id: String,
        stage: String,
        quantity: u32,
        date: String,
        legacy_record: Option<Value>,
    },
    /// Approved snapshot of a style's pattern. Rust creates it; see `revisions.rs`.
    PatternRevision {
        style_id: String,
        number: u32,
        /// Hash of the pattern geometry, measurements and grading rules.
        pattern_hash: String,
        style_file: Value,
        /// Size -> measurement name -> millimetres, copied from the pattern.
        measurements: Value,
        /// Grading rules, copied from the pattern.
        grading_rules: Value,
        #[serde(default)]
        sample_notes: Vec<SampleNote>,
        change_note: String,
        /// Plain-English changes against the previous approved revision.
        #[serde(default)]
        changes: Vec<String>,
    },
}
/// A sewn-sample or fit note. Notes never change geometry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleNote {
    /// YYYY-MM-DD.
    pub date: String,
    pub size: String,
    pub by: String,
    pub text: String,
    /// True when the sewn sample fits, false when it needs a change.
    #[serde(default)]
    pub fit_ok: Option<bool>,
}
/// The pattern state a marker or cut plan was made from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatternBasis {
    pub style_id: String,
    /// Latest approved revision when the record was made, if any.
    pub revision_id: Option<String>,
    pub pattern_hash: String,
    pub at: u64,
}
/// A marker or cut plan whose pattern changed after it was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaleMark {
    pub style_id: String,
    /// Plain-English reason shown to users.
    pub reason: String,
    /// Main changes in millimetres.
    #[serde(default)]
    pub changes: Vec<String>,
    pub since: u64,
    pub user: String,
}
/// One committed historical import. The original source is kept unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportBatch {
    pub id: String,
    /// Hash of the source file content; the same file is imported once.
    pub fingerprint: String,
    /// floor_backup or project_backup.
    pub source_kind: String,
    pub file_name: String,
    pub at: u64,
    pub user: String,
    /// Records this import added. Existing records are never changed.
    pub record_ids: Vec<String>,
    /// Counts shown in the import report.
    pub summary: Value,
    /// The original file content, kept for audit and export.
    pub source: Value,
}
impl Entity {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Style { .. } => "style",
            Self::Order { .. } => "order",
            Self::MarkerOrder { .. } => "marker_order",
            Self::Marker { .. } => "marker",
            Self::CutPlan { .. } => "cut_plan",
            Self::Lay { .. } => "lay",
            Self::Roll { .. } => "roll",
            Self::Bundle { .. } => "bundle",
            Self::FloorRecord { .. } => "floor_record",
            Self::PatternRevision { .. } => "pattern_revision",
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<beta_marker_floor::floor::FloorState>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub floor_links: BTreeMap<String, String>,
    /// Stock movements, remnants and overcut approvals (stock10). Empty in older projects.
    #[serde(default, skip_serializing_if = "crate::stock::StockLedger::is_empty")]
    pub stock: crate::stock::StockLedger,
    /// Marker or cut plan ID -> the pattern it was made from.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pattern_basis: BTreeMap<String, PatternBasis>,
    /// Marker or cut plan ID -> why its approval cannot be reused.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stale: BTreeMap<String, StaleMark>,
    /// Committed historical imports with their original files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<ImportBatch>,
    pub schema_version: u32,
    #[serde(default)]
    pub audit: Vec<History>,
    pub revision: u64,
    pub name: String,
    /// fix15a (C15-04): shared between versions; a change copies only the records it changes.
    pub records: crate::Records,
}
impl Default for Project {
    fn default() -> Self {
        Self {
            schema_version: 1,
            floor: None,
            floor_links: BTreeMap::new(),
            stock: Default::default(),
            pattern_basis: BTreeMap::new(),
            stale: BTreeMap::new(),
            imports: Vec::new(),
            audit: Vec::new(),
            revision: 0,
            name: "New factory".into(),
            records: crate::Records::new(),
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Filter {
    pub text: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub updated_from: Option<u64>,
    pub updated_to: Option<u64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    SaveProductionPlan {
        id: String,
        order_id: String,
        fabric_group_id: String,
        colour: String,
        job: beta_marker_core::Job,
        plan: Value,
        /// Why a plan that needs more fabric than the order's approved marker alone is
        /// kept anyway. Empty: such a plan is refused (C11-65).
        #[serde(default, skip_serializing_if = "String::is_empty")]
        keep_reason: String,
    },
    /// Rolls as the floor register format: the one roll store (C11-13).
    RollRegister(crate::rolls::RegisterQuery),
    /// Receive a roll list into the job database (also moves an old browser register in).
    ReceiveRolls(crate::rolls::ReceiveRolls),
    /// fix13a (C13-09): add one four-point observation to a roll (Rust appends it).
    RollAddDefect(crate::rolls::AddDefect),
    /// fix13a (C13-04): accept a flaw or cut it out at spreading, with a recorded decision.
    RollDefectDecision(crate::rolls::DefectDecisionInput),
    /// fix14b (C14-63): correct the lot, dye lot or shade of a roll that is already in a
    /// started lay (where an ordinary edit is refused), with the reason. Admins only on a server.
    CorrectRoll {
        roll_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lot: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dye_lot: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shade_group: Option<String>,
        /// fix15a (C15-08): the measured length (m) and usable width (mm) of a roll in a started
        /// lay are locked like its lot and shade; an admin corrects them here with the reason.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        measured_length_m: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usable_width_mm: Option<f64>,
        reason: String,
    },
    /// The order's approved markers for one fabric group, for the cut planner.
    PlanMarkers {
        order_id: String,
        fabric_group_id: String,
    },
    Floor {
        floor_op: String,
        data: Value,
    },
    /// Issue a whole roll to the cutting table for one or more lays that allocate it.
    StockIssue {
        id: String,
        roll_id: String,
        lay_ids: Vec<String>,
        /// fix15a (C15-01): a planned lay that cuts more than its order needs starts only with
        /// the name of the person who decided it (`by`) and the reason.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        by: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        reason: String,
    },
    /// Close an issued roll and receive its measured usable end as a new remnant.
    StockReturn(crate::stock::ReturnInput),
    /// Check a held remnant's shade and inspection, then release it for lays.
    StockVerify {
        id: String,
        roll_id: String,
        shade_group: String,
        #[serde(default)]
        defects: Option<Vec<beta_marker_roll::RollDefect>>,
        #[serde(default)]
        note: String,
    },
    /// Replace the stock of one planned lay. Rust checks free cloth, shade and holds.
    StockAllocate {
        id: String,
        lay_id: String,
        allocations: Vec<RollUse>,
    },
    /// Best-fit stock for a lay: the smallest piece that holds the whole lay.
    StockSuggest {
        lay_id: String,
    },
    /// Rolls and remnants with free cloth, holds and parents.
    StockList,
    /// Printable label data and QR for one roll or remnant.
    StockTicket {
        roll_id: String,
    },
    /// Approve a bounded overcut for one colour and size (who, how much, why).
    ApproveOvercut {
        id: String,
        order_id: String,
        colour: String,
        size: String,
        quantity: u32,
        reason: String,
        /// int13 (C13-19): the person who approves. Needed when the app has no signed-in
        /// user (`local`); a server user's name is used when it is empty.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        by: String,
    },
    /// Plan several colours in one atomic action, each against its own stock.
    PlanColours(crate::stock::PlanColoursInput),
    /// Save a style made in "Make a style" (a pattern document) or from a marker opened from
    /// a DXF file or a photo, so a new user can make the first order (fix12, C12-01).
    /// Returns `{ id, created, changed }`.
    /// Order lines from the Cutting floor import (CSV or Excel), checked by its preview, saved
    /// as job-database orders (fix12, C12-10). Returns `{ orders: [PO...] }`.
    ImportOrders {
        lines: Vec<beta_marker_floor::intake::OrderLine>,
        #[serde(default)]
        fabric_groups: Vec<FabricGroup>,
    },
    SaveStyle {
        #[serde(default)]
        id: Option<String>,
        name: String,
        #[serde(default)]
        style_file: Option<Value>,
        #[serde(default)]
        job: Option<beta_marker_core::Job>,
        /// Fabric groups a new order of this style starts with.
        #[serde(default)]
        fabrics: Vec<FabricGroup>,
    },
    /// Ordered, approved overcut, planned, spread, cut and issued per colour and size.
    Reconcile {
        order_id: String,
    },
    MigrateFloor {
        state: beta_marker_floor::floor::FloorState,
    },
    /// Apply one order-grid edit to the latest serialized project.
    SetOrderQuantity {
        order_id: String,
        colour: String,
        size: String,
        quantity: u32,
    },
    Put {
        id: String,
        status: String,
        entity: Entity,
        /// fix15a (C15-01): a lay status step (start spreading, spread, cut) of a lay that cuts
        /// more than its order needs is refused unless it names the person who decided it
        /// (`by`) and the reason. A shared server replaces `by` with the signed-in user.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        by: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        reason: String,
    },
    Delete {
        id: String,
    },
    Search {
        filter: Filter,
    },
    Progress {
        order_id: String,
    },
    Totals {
        order_id: Option<String>,
        #[serde(default)]
        open_only: bool,
    },
    Alerts {
        date: String,
    },
    Statuses {
        kind: String,
    },
    NextVersion {
        order_id: String,
        fabric_group_id: String,
        name: String,
    },
    /// All order progress and totals in one validated response.
    Overview {
        #[serde(default)]
        date: Option<String>,
    },
    Validate,
    /// Snapshot the style's current pattern as the next approved revision.
    ApprovePatternRevision {
        style_id: String,
        change_note: String,
        #[serde(default)]
        sample_notes: Vec<SampleNote>,
    },
    /// Add a sewn-sample note to an approved revision. Geometry stays locked.
    AddSampleNote {
        revision_id: String,
        note: SampleNote,
    },
    /// Revisions, working-copy state and dependent markers of one style.
    RevisionHistory {
        style_id: String,
    },
    /// What changed, in millimetres. Empty `from` = latest approved; empty `to` = working copy.
    CompareRevisions {
        style_id: String,
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        to: Option<String>,
    },
    /// Check an old floor or project backup without changing the project.
    MigrationPreview {
        source: Value,
        #[serde(default)]
        mapping: crate::migration::Mapping,
        #[serde(default)]
        file_name: String,
    },
    /// Commit a reviewed preview in one transaction. `preview_key` must match the preview.
    MigrationCommit {
        source: Value,
        #[serde(default)]
        mapping: crate::migration::Mapping,
        #[serde(default)]
        file_name: String,
        preview_key: String,
    },
    OpenSample,
    OpenProject {
        json: String,
    },
    /// fix14a (C14-04): cancel a lay with a reason. A planned or prepared lay frees its
    /// stock; a spread lay keeps the cloth it used. Cut lays stay (their garments exist).
    CancelLay(crate::corrections::CancelLay),
    /// fix14a (C14-03): fewer passes for a planned lay the order no longer needs in full.
    ShortenLay(crate::corrections::ShortenLay),
    /// fix14a (C14-04): cancel an order half-way. Its open lays are cancelled; cut lays and
    /// their garments stay in its history.
    CancelOrder(crate::corrections::CancelOrder),
    /// fix14a (C14-04): take back a marker approval. Lays not yet spread cannot use it.
    WithdrawApproval(crate::corrections::WithdrawApproval),
    /// fix14a (C14-03, C14-04): the order's lays the order no longer needs, and why.
    OrderSurplus {
        order_id: String,
    },
}
impl Command {
    /// Commands that change the project. Servers persist only these.
    pub fn is_write(&self) -> bool {
        matches!(
            self,
            Self::Put { .. }
                | Self::SaveProductionPlan { .. }
                | Self::Floor { .. }
                | Self::MigrateFloor { .. }
                | Self::SetOrderQuantity { .. }
                | Self::Delete { .. }
                | Self::OpenSample
                | Self::OpenProject { .. }
                | Self::ApprovePatternRevision { .. }
                | Self::AddSampleNote { .. }
                | Self::MigrationCommit { .. }
                | Self::StockIssue { .. }
                | Self::StockReturn(..)
                | Self::StockVerify { .. }
                | Self::StockAllocate { .. }
                | Self::ApproveOvercut { .. }
                | Self::PlanColours(..)
                | Self::ReceiveRolls(..)
                | Self::RollAddDefect(..)
                | Self::RollDefectDecision(..)
                | Self::CorrectRoll { .. }
                | Self::SaveStyle { .. }
                | Self::ImportOrders { .. }
                | Self::CancelLay(..)
                | Self::ShortenLay(..)
                | Self::CancelOrder(..)
                | Self::WithdrawApproval(..)
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub project: Project,
    pub command: Command,
    pub user: String,
    pub now: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub project: Project,
    pub data: Value,
}
