//! One implementation of the cut-plan, roll and cutting-room API routes.
//!
//! `beta-marker serve`, the desktop app and the browser WASM module all call
//! these functions, so one request gives the same bytes on every transport.
//! Hosts own only transport details: HTTP headers, Tauri IPC or a Worker.
// fix15a (C15-21): `Context` is used only by the server routes, which the browser build leaves out.
#[cfg(not(target_arch = "wasm32"))]
use anyhow::Context;
use anyhow::{Result, ensure};
use beta_marker_core::{Job, MarkerResult};
use beta_marker_cutroom::bundles::{Bundle, BundleRules, CutPart, Lay, PieceKey, PlyRun};
/// fix16b (C16-11): the job file tools for `beta-marker jobdb` (backup, restore, check, repair).
#[cfg(not(target_arch = "wasm32"))]
pub use beta_marker_jobdb::server as jobdb_files;
use beta_marker_plan::{CutOrder, CutPlan, NestExecutor, PlanOptions};
use beta_marker_roll::{
    AllocationSettings, GroupingSettings, InspectionSettings, LayRequest, RollRegister,
    ShadePolicy, SpreadingPlan,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// A route's reply body. Hosts add their own JSON content type and headers.
#[derive(Debug)]
pub enum Output {
    Json(Vec<u8>),
    File {
        mime: &'static str,
        extension: Option<&'static str>,
        body: Vec<u8>,
    },
}
impl Output {
    fn json(value: impl Serialize) -> Result<Self> {
        Ok(Self::Json(serde_json::to_vec(&value)?))
    }
    /// Body bytes, whatever the kind.
    pub fn body(&self) -> &[u8] {
        match self {
            Self::Json(body) | Self::File { body, .. } => body,
        }
    }
}

/// Production report plus the numeric marker efficiency for browser tables.
#[derive(Debug, Serialize)]
pub struct ProductionReport {
    #[serde(flatten)]
    pub pack: beta_marker_cutroom::production::ReportPack,
    pub marker_efficiency: Option<f64>,
}
/// Reuse the established reports and add the missing production efficiency field.
pub fn production_report(
    input: &beta_marker_cutroom::production::ReportInput,
) -> Result<ProductionReport> {
    let mut pack = beta_marker_cutroom::production::build(input)?;
    let marker_efficiency = beta_marker_plan::cost::marker_efficiency(&input.job, &input.plan)?;
    pack.notes.insert(
        0,
        beta_marker_plan::cost::marker_efficiency_note(marker_efficiency),
    );
    Ok(ProductionReport {
        pack,
        marker_efficiency,
    })
}

/// Every POST route answered by [`cutroom`].
pub const CUTROOM_ROUTES: &[&str] = &[
    "/api/production/report",
    "/api/production/report/pdf",
    "/api/production/report/xlsx",
    "/api/production/report/csv",
    "/api/plan/cost",
    "/api/roll/inspect",
    "/api/roll/spread",
    "/api/cutroom/lay",
    "/api/cutroom/from-spread",
    "/api/cutroom/bundles",
    "/api/cutroom/tickets",
    "/api/cutroom/stickers",
    "/api/cutroom/cost",
    "/api/cutroom/recut",
    "/api/cutroom/report",
    "/api/cutroom/report-marker",
];

#[derive(Deserialize)]
struct InspectRequest {
    register: RollRegister,
    #[serde(default)]
    settings: InspectionSettings,
    #[serde(default)]
    grouping: GroupingSettings,
}
#[derive(Deserialize)]
struct SpreadRequest {
    register: RollRegister,
    #[serde(default)]
    lays: Vec<LayRequest>,
    #[serde(default)]
    markers: Vec<SpreadMarker>,
    #[serde(default)]
    shade_rule: ShadePolicy,
    #[serde(default)]
    eligible_roll_ids: Vec<String>,
    #[serde(default)]
    settings: AllocationSettings,
}
/// A checked marker to spread. `passes` are lengths taken from rolls; on
/// folded or tubular fabric each pass is two plies. `plies` is the older name.
#[derive(Deserialize)]
struct SpreadMarker {
    id: String,
    job: Job,
    result: MarkerResult,
    #[serde(alias = "plies")]
    passes: u32,
    #[serde(default)]
    end_allowance_mm: f64,
}
#[derive(Deserialize)]
struct FromSpreadRequest {
    job: Job,
    result: MarkerResult,
    register: RollRegister,
    spread: SpreadingPlan,
    lay_id: String,
    order: String,
    colour: String,
}
#[derive(Deserialize)]
struct BundleRequest {
    lay: Lay,
    #[serde(default)]
    rules: BundleRules,
}
#[derive(Deserialize)]
struct TicketRequest {
    bundles: Vec<Bundle>,
    paper: Option<String>,
}
#[derive(Deserialize)]
struct CostRequest {
    job: Job,
    garments: u32,
    price_per_m: f64,
}
#[derive(Deserialize)]
struct RecutRequest {
    bundle: Bundle,
    piece: PieceKey,
    id: String,
    reason: String,
}
/// A checked marker and its shade runs. Runs count passes, as on the spreading table.
#[derive(Deserialize)]
pub struct PhysicalLayRequest {
    pub job: Job,
    pub result: MarkerResult,
    pub id: String,
    pub order: String,
    pub colour: String,
    pub plies: Vec<PlyRun>,
}
#[derive(Deserialize)]
struct MarkerActualsRequest {
    source: PhysicalLayRequest,
    issued_mm: f64,
    end_bits_mm: f64,
    actual_piece_area_mm2: f64,
    actual_pieces: u64,
    recut_count: u64,
    end_allowance_per_ply_mm: f64,
}

/// Physical-layer expansion and garment numbering. Surplus layers are not parts.
pub fn physical_lay(input: PhysicalLayRequest) -> Result<Lay> {
    ensure!(
        beta_marker_core::validate(&input.job, &input.result).ok,
        "The marker must pass validation before bundling"
    );
    let mut parts = Vec::new();
    let mut slots = BTreeMap::new();
    for placement in &input.result.placements {
        let piece = input
            .job
            .pieces
            .iter()
            .find(|p| p.id == placement.piece_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown piece {}", placement.piece_id))?;
        let size = piece
            .size
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Piece needs a size"))?;
        for (garment, hand) in
            beta_marker_core::rules::layer_assignments(input.job.fabric.layout, placement)
        {
            let garment = garment.ok_or_else(|| {
                anyhow::anyhow!("Marker has no garment identities. Nest it again before bundling")
            })?;
            let slot = slots.entry((piece.id.clone(), garment, hand)).or_insert(0);
            parts.push(CutPart {
                piece_id: piece.id.clone(),
                size: size.clone(),
                garment,
                slot: *slot,
                mirrored: hand,
            });
            *slot += 1;
        }
    }
    Ok(Lay {
        id: input.id,
        style: input.job.name,
        order: input.order,
        colour: input.colour,
        plies: input.plies,
        parts,
    })
}

/// Answer a job database, roll or cutting-room request. `None` means this facade does not own the path.
pub fn cutroom(path: &str, body: &[u8]) -> Option<Result<Output>> {
    if path == "/api/jobdb/request" {
        return Some(jobdb(body));
    }
    if !CUTROOM_ROUTES.contains(&path) {
        return None;
    }
    Some(cutroom_route(path, body))
}

fn cutroom_route(path: &str, body: &[u8]) -> Result<Output> {
    match path {
        "/api/plan/cost" => {
            let input: beta_marker_plan::cost::CostRequest = serde_json::from_slice(body)?;
            let input = prepare_cost_comparison(&input)?;
            Output::json(beta_marker_plan::cost::compare(&input)?)
        }
        "/api/roll/inspect" => {
            let input: InspectRequest = serde_json::from_slice(body)?;
            Output::json(
                json!({"inspection": beta_marker_roll::inspect(&input.register, &input.settings)?,
                "groups": beta_marker_roll::group_rolls(&input.register, &input.grouping)?}),
            )
        }
        "/api/roll/spread" => {
            let mut input: SpreadRequest = serde_json::from_slice(body)?;
            ensure!(
                input.markers.is_empty() || input.lays.is_empty(),
                "Supply marker sources or lay requests, not both"
            );
            for marker in input.markers {
                ensure!(
                    marker.end_allowance_mm.is_finite() && marker.end_allowance_mm >= 0.0,
                    "End allowance must be non-negative"
                );
                let validation = beta_marker_core::validate(&marker.job, &marker.result);
                ensure!(validation.ok, "Marker {} must pass validation", marker.id);
                input.lays.push(LayRequest {
                    id: marker.id,
                    marker_length_m: beta_marker_core::rules::pass_length_mm(
                        beta_marker_core::rules::stripe_repeat_mm(&marker.job),
                        validation.length,
                        marker.end_allowance_mm,
                    ) / 1000.0,
                    plies: marker.passes,
                    fabric_width_mm: marker.job.fabric.width,
                    shade_rule: input.shade_rule.clone(),
                    eligible_roll_ids: input.eligible_roll_ids.clone(),
                    allow_splicing: false,
                    splice_zones: vec![],
                });
            }
            ensure!(!input.lays.is_empty(), "Supply at least one lay");
            let plan = beta_marker_roll::allocate(&input.register, &input.lays, &input.settings)?;
            beta_marker_roll::validate_plan(&input.register, &plan)?;
            Output::json(plan)
        }
        "/api/cutroom/from-spread" => {
            let input: FromSpreadRequest = serde_json::from_slice(body)?;
            beta_marker_roll::validate_plan(&input.register, &input.spread)?;
            let lay = input
                .spread
                .lays
                .iter()
                .find(|s| s.lay.id == input.lay_id)
                .ok_or_else(|| anyhow::anyhow!("Lay is not in the spreading plan"))?;
            Output::json(beta_marker_cutroom::integration::from_spread(
                &input.job,
                &input.result,
                &input.register,
                lay,
                &input.order,
                &input.colour,
            )?)
        }
        "/api/production/report"
        | "/api/production/report/pdf"
        | "/api/production/report/xlsx"
        | "/api/production/report/csv" => {
            use beta_marker_cutroom::production;
            let input: production::ReportInput = serde_json::from_slice(body)?;
            let report = production_report(&input)?;
            let pack = &report.pack;
            match path {
                "/api/production/report/pdf" => Ok(Output::File {
                    mime: "application/pdf",
                    extension: Some("pdf"),
                    body: production::pdf(pack)?,
                }),
                "/api/production/report/xlsx" => Ok(Output::File {
                    mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                    extension: Some("xlsx"),
                    body: beta_marker_export::canonical_xlsx(&production::xlsx(pack)?)?,
                }),
                "/api/production/report/csv" => Output::json(production::csv_files(pack)),
                _ => Output::json(report),
            }
        }
        "/api/cutroom/lay" => Output::json(physical_lay(serde_json::from_slice(body)?)?),
        "/api/cutroom/bundles" => {
            let input: BundleRequest = serde_json::from_slice(body)?;
            Output::json(beta_marker_cutroom::bundles::bundle_lay(
                &input.lay,
                input.rules,
            )?)
        }
        "/api/cutroom/tickets" | "/api/cutroom/stickers" => {
            let input: TicketRequest = serde_json::from_slice(body)?;
            let paper = match input.paper.as_deref().unwrap_or("a4") {
                "a4" => beta_marker_cutroom::tickets::TicketPaper::A4,
                "label100x50" => beta_marker_cutroom::tickets::TicketPaper::Label100x50,
                "letter" => beta_marker_cutroom::tickets::TicketPaper::Letter,
                _ => anyhow::bail!("Paper must be a4, letter or label100x50"),
            };
            let pdf = if path.ends_with("tickets") {
                beta_marker_cutroom::tickets::ticket_pdf(&input.bundles, paper)?
            } else {
                beta_marker_cutroom::tickets::sticker_pdf(&input.bundles, paper)?
            };
            Ok(Output::File {
                mime: "application/pdf",
                extension: None,
                body: pdf,
            })
        }
        "/api/cutroom/recut" => {
            let input: RecutRequest = serde_json::from_slice(body)?;
            Output::json(beta_marker_cutroom::recuts::Damage::record(
                input.id,
                &input.bundle,
                input.piece,
                input.reason,
            )?)
        }
        "/api/cutroom/report-marker" => {
            let input: MarkerActualsRequest = serde_json::from_slice(body)?;
            let validation = beta_marker_core::validate(&input.source.job, &input.source.result);
            ensure!(validation.ok, "The source marker must pass validation");
            let layers = if input.source.job.fabric.layout == beta_marker_core::Layout::Open {
                1.0
            } else {
                2.0
            };
            let width_mm = input.source.job.fabric.width * layers;
            let stripe_repeat_mm = beta_marker_core::rules::stripe_repeat_mm(&input.source.job);
            let lay = physical_lay(input.source)?;
            let plies = lay
                .plies
                .last()
                .ok_or_else(|| anyhow::anyhow!("Lay needs shade runs"))?
                .last;
            beta_marker_cutroom::bundles::bundle_lay(&lay, Default::default())?;
            let actuals = beta_marker_cutroom::reports::LayActuals {
                stripe_repeat_mm,
                lay: lay.id,
                order: lay.order,
                width_mm,
                marker_length_mm: validation.length,
                plies,
                end_allowance_per_ply_mm: input.end_allowance_per_ply_mm,
                piece_area_per_ply_mm2: validation.piece_area * layers,
                pieces_per_ply: u32::try_from(lay.parts.len())?,
                actual_piece_area_mm2: input.actual_piece_area_mm2,
                actual_pieces: input.actual_pieces,
                recut_count: input.recut_count,
                spreading: vec![beta_marker_cutroom::reports::SpreadingRecord {
                    issued_mm: input.issued_mm,
                    end_bits_mm: input.end_bits_mm,
                }],
            };
            Output::json(beta_marker_cutroom::reports::lay_report(&actuals)?)
        }
        "/api/cutroom/report" => Output::json(beta_marker_cutroom::reports::lay_report(
            &serde_json::from_slice(body)?,
        )?),
        "/api/cutroom/cost" => {
            let input: CostRequest = serde_json::from_slice(body)?;
            ensure!(
                input.price_per_m.is_finite() && input.price_per_m >= 0.0,
                "Price must be non-negative"
            );
            let estimate = beta_marker_cutroom::costing::estimate(
                &input.job,
                input.job.fabric.width,
                input.garments,
                &Default::default(),
            )?;
            let cost = estimate.fabric_per_garment_mm / 1000.0 * input.price_per_m;
            Output::json(
                json!({"estimate":estimate,"fabric_cost_per_garment":cost,"price_per_m":input.price_per_m}),
            )
        }
        _ => anyhow::bail!("Unknown cutting-room route"),
    }
}

/// Bounds for the interactive width/ratio comparison on all transports.
pub fn check_cost_comparison(input: &beta_marker_plan::cost::CostRequest) -> Result<()> {
    ensure_counts(&input.order.job).map_err(anyhow::Error::msg)?;
    ensure!(
        (1..=8).contains(&input.offers.len()),
        "Compare one to eight width offers."
    );
    ensure!(
        input.ratio_sets.len() <= 4 && input.offers.len() * input.ratio_sets.len().max(1) <= 16,
        "Compare at most sixteen width/ratio alternatives."
    );
    ensure!(
        input.ratio_sets.iter().all(|s| s.ratios.len() <= 32),
        "A ratio menu supports at most 32 ratios."
    );
    ensure!(
        (1..=4).contains(&input.finalists),
        "Choose one to four finalists."
    );
    ensure!(
        input.options.time_per_marker_s.is_finite()
            && (0.05..=30.0).contains(&input.options.time_per_marker_s)
            && input.final_time_s.is_finite()
            && input.final_time_s >= input.options.time_per_marker_s
            && input.final_time_s <= 120.0,
        "Use 0.05–30 seconds per short marker and at most 120 seconds per final marker."
    );
    ensure!(
        input.options.max_candidates <= 128
            && input.options.max_refinements <= 16
            && input.options.search_nodes <= 100_000,
        "Interactive planning supports at most 128 candidates, 16 refinements and 100000 states."
    );
    Ok(())
}

/// Carry the operator's physical table end into every width/ratio trial.
/// Saved cut sections need a section-aware planner and are explicitly rejected.
pub fn prepare_cost_comparison(
    input: &beta_marker_plan::cost::CostRequest,
) -> Result<beta_marker_plan::cost::CostRequest> {
    check_cost_comparison(input)?;
    #[derive(Deserialize, Default)]
    struct Boundaries {
        #[serde(default)]
        sections: Vec<f64>,
        #[serde(default)]
        table_length: Option<f64>,
    }
    let mut checked = input.clone();
    if let Some(value) = input.order.job.meta.get("editor_v1") {
        let boundaries: Boundaries = serde_json::from_value(value.clone())?;
        ensure!(
            boundaries.sections.is_empty(),
            "Width/ratio comparison does not yet support saved cut sections. Remove those lines before comparing."
        );
        if let Some(end) = boundaries.table_length {
            ensure!(
                end.is_finite() && end > 0.,
                "Saved table end must be finite and positive."
            );
            checked.order.job.fabric.max_length = Some(
                checked
                    .order
                    .job
                    .fabric
                    .max_length
                    .map_or(end, |maximum| maximum.min(end)),
            );
        }
    }
    Ok(checked)
}

/// Reject copy counts that would overflow before any geometry work starts.
pub fn ensure_counts(job: &Job) -> std::result::Result<(), String> {
    for piece in &job.pieces {
        let multiplier = beta_marker_core::rules::multiplier(job, piece);
        if piece.quantity.checked_mul(multiplier).is_none()
            || piece.mirror_quantity.checked_mul(multiplier).is_none()
        {
            return Err("Required copy count exceeds u32".into());
        }
    }
    Ok(())
}

/// Import a plotter marker (HPGL/PLT) as a job and its placed result.
/// Errors are request errors (HTTP 400 in hosts that use HTTP).
pub fn import_plt(body: &[u8], width: Option<&str>) -> std::result::Result<Output, String> {
    let Some(width) = width
        .and_then(|w| w.parse::<f64>().ok())
        .filter(|w| w.is_finite() && *w > 0.0)
    else {
        return Err("PLT import needs a positive fabric width in mm".into());
    };
    let opts = beta_marker_dxf::HpglOptions {
        width: Some(width),
        ..Default::default()
    };
    let report = beta_marker_dxf::import_hpgl(body, &opts).map_err(|e| format!("{e:#}"))?;
    Output::json(json!({
        "job": report.job,
        "result": report.result,
        "warnings": report.warnings,
    }))
    .map_err(|e| e.to_string())
}

/// A marker already measured for one ratio, for example from an earlier plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnownMarker {
    pub ratio: BTreeMap<String, u32>,
    pub result: MarkerResult,
    /// The order's approved marker (C11-65): always a plan candidate, even above
    /// `max_garments_per_marker`, and the plan never needs more fabric than it alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub approved: bool,
    /// Marker name for messages, for example "pique-SXXL-175".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}

fn marker_label(marker: &KnownMarker) -> String {
    if !marker.name.trim().is_empty() {
        return marker.name.trim().to_owned();
    }
    without_zeros(&marker.ratio)
        .iter()
        .map(|(s, n)| format!("{s}:{n}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `POST /api/plan` body. `markers` lets the planner reuse measured markers:
/// a marker is used only when it passes validation for the order's job.
#[derive(Deserialize)]
pub struct PlanRequest {
    pub order: CutOrder,
    pub options: PlanOptions,
    #[serde(default)]
    pub markers: Vec<KnownMarker>,
}

/// Input checks shared by every transport, before any nesting starts.
pub fn check_plan(input: &PlanRequest) -> std::result::Result<(), String> {
    let order = &input.order;
    let options = &input.options;
    if order.max_plies == 0
        || order.max_garments_per_marker == 0
        || order.quantities.values().all(|q| *q == 0)
        || !order.overcut_pct.is_finite()
        || order.overcut_pct < 0.0
        || !options.time_per_marker_s.is_finite()
        || options.time_per_marker_s <= 0.0
        || !options.final_time_s.is_finite()
        || !(0.0..=86400.0).contains(&options.final_time_s)
        || !options.end_allowance_mm.is_finite()
        || options.end_allowance_mm < 0.0
    {
        return Err("Plan needs positive quantities, ply and garment limits, positive time, and non-negative over-cut and end allowance".into());
    }
    ensure_counts(&order.job)
}

fn without_zeros(ratio: &BTreeMap<String, u32>) -> BTreeMap<&str, u32> {
    ratio
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|(s, n)| (s.as_str(), *n))
        .collect()
}

/// Plan a cut order. `nest` is the host's engine: native threads on a server or
/// desktop, one thread in a browser Worker. Known markers that pass validation
/// replace engine calls for their ratio. `progress` receives checked partial plans.
pub fn plan(
    input: &PlanRequest,
    nest: &mut NestExecutor<'_>,
    progress: impl FnMut(&CutPlan) -> Result<()>,
) -> Result<CutPlan> {
    check_plan(input).map_err(anyhow::Error::msg)?;
    let mut progress = progress;
    let known_for = |job: &Job| -> Option<MarkerResult> {
        let wanted = job.order.as_ref().map(|o| without_zeros(&o.sizes));
        input
            .markers
            .iter()
            .find(|m| Some(without_zeros(&m.ratio)) == wanted)
            .filter(|m| beta_marker_core::validate(job, &m.result).ok)
            .map(|m| m.result.clone())
    };
    let mut engine = |job: &Job, options: &beta_marker_nest::NestOptions| match known_for(job) {
        Some(known) => Ok(known),
        None => nest(job, options),
    };
    let approved: Vec<&KnownMarker> = input.markers.iter().filter(|m| m.approved).collect();
    if approved.is_empty() {
        return beta_marker_plan::plan_ratios_with_engine(
            &input.order,
            &input.options,
            &[],
            &mut progress,
            &mut engine,
        );
    }
    let seeds: Vec<beta_marker_plan::Seed> = approved
        .iter()
        .map(|m| beta_marker_plan::Seed {
            ratio: m.ratio.clone(),
            result: m.result.clone(),
        })
        .collect();
    let mut not_used = Vec::new();
    let mut usable = Vec::new();
    for (marker, seed) in approved.iter().zip(&seeds) {
        match beta_marker_plan::seed_problem(&input.order, seed) {
            Some(reason) => not_used.push(format!("{}: {reason}", marker_label(marker))),
            None => usable.push(*marker),
        }
    }
    let made = beta_marker_plan::plan_with_seeds(
        &input.order,
        &input.options,
        &seeds,
        &mut progress,
        &mut engine,
    )?;
    // The same order cut with the approved markers only, no new nesting.
    let alone = if usable.is_empty() {
        Err(anyhow::anyhow!("no approved marker fits this order"))
    } else {
        let mut order = input.order.clone();
        order.max_garments_per_marker = usable
            .iter()
            .map(|m| m.ratio.values().sum::<u32>())
            .chain([order.max_garments_per_marker])
            .max()
            .unwrap_or(order.max_garments_per_marker);
        let options = PlanOptions {
            final_time_s: 0.0,
            max_refinements: input.options.max_refinements.max(usable.len()),
            ..input.options.clone()
        };
        let menu: Vec<BTreeMap<String, u32>> = usable
            .iter()
            .map(|m| {
                m.ratio
                    .iter()
                    .filter(|(_, n)| **n > 0)
                    .map(|(s, n)| (s.clone(), *n))
                    .collect()
            })
            .collect();
        let mut known_only = |job: &Job, _: &beta_marker_nest::NestOptions| {
            known_for(job).ok_or_else(|| anyhow::anyhow!("not an approved marker"))
        };
        beta_marker_plan::plan_ratios_with_engine(
            &order,
            &options,
            &menu,
            |_| Ok(()),
            &mut known_only,
        )
    };
    let names: Vec<String> = approved.iter().map(|m| marker_label(m)).collect();
    let alone_ok = alone.as_ref().ok().filter(|p| p.complete).cloned();
    let alone_reason = match &alone {
        Ok(p) if !p.complete => Some(format!(
            "the approved markers alone cannot cut every ordered size ({})",
            p.shortfall
                .iter()
                .map(|(s, n)| format!("{s} short by {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Err(e) => Some(format!("{e:#}")),
        _ => None,
    };
    let replace = alone_ok
        .as_ref()
        .is_some_and(|a| !made.complete || a.total_fabric_m < made.total_fabric_m - 0.0005);
    let mut out = if replace {
        let mut a = alone_ok.clone().expect("checked");
        a.warnings.retain(|w| !w.starts_with("Evaluated "));
        a.markers_evaluated = made.markers_evaluated;
        a.runtime_s = made.runtime_s;
        a.options = made.options.clone();
        a
    } else {
        made.clone()
    };
    let used: Vec<String> = approved
        .iter()
        .filter(|m| {
            let ratio = without_zeros(&m.ratio);
            out.lays.iter().any(|l| without_zeros(&l.ratio) == ratio)
        })
        .map(|m| marker_label(m))
        .collect();
    for marker in &usable {
        let label = marker_label(marker);
        if !used.contains(&label) && !not_used.iter().any(|n| n.starts_with(&label)) {
            not_used.push(format!(
                "{label}: a mix with other markers uses less fabric"
            ));
        }
    }
    let saving_m = alone_ok
        .as_ref()
        .filter(|_| out.complete)
        .map(|a| ((a.total_fabric_m - out.total_fabric_m) * 1000.0).round() / 1000.0);
    let note = match (&alone_ok, replace) {
        (Some(a), true) => format!(
            "Uses the approved marker{} only: {:.2} m. New markers needed {:.2} m{}.",
            if used.len() == 1 { "" } else { "s" },
            a.total_fabric_m,
            made.total_fabric_m,
            if made.complete {
                ""
            } else {
                " and did not complete the order"
            }
        ),
        (Some(a), false) if saving_m.unwrap_or(0.0) > 0.0005 => format!(
            "Approved marker{} alone: {:.2} m. This plan: {:.2} m, saves {:.2} m ({:.1}%).",
            if names.len() == 1 { "" } else { "s" },
            a.total_fabric_m,
            out.total_fabric_m,
            saving_m.unwrap_or(0.0),
            100.0 * saving_m.unwrap_or(0.0) / a.total_fabric_m.max(1e-9)
        ),
        (Some(a), false) => format!(
            "Uses the approved marker{}: {:.2} m.",
            if used.len() == 1 { "" } else { "s" },
            a.total_fabric_m
        ),
        (None, _) => format!(
            "Approved marker{} not used alone: {}.",
            if names.len() == 1 { "" } else { "s" },
            alone_reason
                .as_deref()
                .unwrap_or("it cannot complete this order")
        ),
    };
    out.approved = Some(Box::new(beta_marker_plan::ApprovedCheck {
        markers: names,
        used,
        not_used,
        alone_fabric_m: alone_ok.as_ref().map(|a| a.total_fabric_m),
        alone_lays: alone_ok.as_ref().map(|a| a.lays.len()),
        alone_plies: alone_ok
            .as_ref()
            .map(|a| a.lays.iter().map(|l| l.plies).sum()),
        saving_m: saving_m.map(|s| s.max(0.0)),
        note,
        new_markers: {
            let mut ratios: Vec<_> = out
                .lays
                .iter()
                .map(|l| without_zeros(&l.ratio))
                .filter(|r| !approved.iter().any(|m| without_zeros(&m.ratio) == *r))
                .collect();
            ratios.sort();
            ratios.dedup();
            ratios.len()
        },
    }));
    if replace {
        progress(&out)?;
    }
    Ok(out)
}

/// The measured markers of a plan, ready to pass back as `PlanRequest.markers`.
pub fn known_markers(plan: &CutPlan) -> Vec<KnownMarker> {
    plan.lays
        .iter()
        .filter_map(|lay| {
            lay.result.as_ref().map(|result| KnownMarker {
                approved: false,
                name: String::new(),
                ratio: lay.ratio.clone(),
                result: result.clone(),
            })
        })
        .collect()
}

/// Portable job database boundary, identical to jobdb_request in WASM.
pub fn jobdb(body: &[u8]) -> Result<Output> {
    ensure!(body.len() <= 50_000_000, "Request exceeds 50 MB");
    let request = serde_json::from_slice(body)?;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = std::env::var_os("BETA_JOB_FILE") {
        return Output::json(beta_marker_jobdb::server::request(
            std::path::Path::new(&path),
            request,
        )?);
    }
    Output::json(beta_marker_jobdb::execute(request)?)
}

/// Read-only ERP views from the configured shared project.
#[cfg(not(target_arch = "wasm32"))]
pub fn jobdb_read(kind: &str) -> Result<Output> {
    let path = std::env::var_os("BETA_JOB_FILE")
        .ok_or_else(|| anyhow::anyhow!("Set BETA_JOB_FILE to enable shared storage"))?;
    Output::json(beta_marker_jobdb::server::read_api(
        std::path::Path::new(&path),
        kind,
    )?)
}

/// Per-user mode (`BETA_JOB_USERS`): the user of a session token or a per-user API token.
#[cfg(not(target_arch = "wasm32"))]
pub fn jobdb_user(token: &str) -> Result<Option<beta_marker_jobdb::server::LocalUser>> {
    std::env::var_os("BETA_JOB_USERS")
        .map(|path| beta_marker_jobdb::server::authenticate(std::path::Path::new(&path), token))
        .transpose()
}
#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}
/// The ERP/API request of a signed-in user: role checked, the user's name and the server time
/// replace whatever the caller sent (C14-19).
#[cfg(not(target_arch = "wasm32"))]
pub fn jobdb_authorized(
    body: &[u8],
    user: &beta_marker_jobdb::server::LocalUser,
) -> Result<Vec<u8>> {
    let mut request: beta_marker_jobdb::Request = serde_json::from_slice(body)?;
    beta_marker_jobdb::server::authorize(user, &request.command)?;
    request.now = now_ms()?;
    beta_marker_jobdb::server::bind_identity(&mut request.command, user, request.now)?;
    request.user = user.name.clone();
    Ok(serde_json::to_vec(&request)?)
}

/// True when a job-database error is a conflict with another user's change (HTTP 409).
#[cfg(not(target_arch = "wasm32"))]
pub fn is_conflict(e: &anyhow::Error) -> bool {
    e.downcast_ref::<beta_marker_jobdb::server::Conflict>()
        .is_some()
}

/// Check the users file when `serve` starts (C14-18): a bad file stops the server with the
/// entry named. Returns the lines to print: how many users, or the first-run setup code, or the
/// recovery code when no admin can sign in (C15-15).
#[cfg(not(target_arch = "wasm32"))]
pub fn jobdb_start() -> Result<Vec<String>> {
    let mut lines = Vec::new();
    // fix16b (C16-11): the job file is locked and its change journal checked before anyone can
    // sign in. A journal that cannot be used stops the start with the reason and the repair
    // command; a second server on the same file is refused.
    if let Some(job) = std::env::var_os("BETA_JOB_FILE") {
        let job = std::path::PathBuf::from(job);
        let start =
            beta_marker_jobdb::server::open_job(&job, beta_marker_jobdb::server::OpenMode::Serve)
                .map_err(|e| {
                anyhow::anyhow!(
                    "BETA_JOB_FILE ({}): {e:#}\nThe server did not start.",
                    job.display()
                )
            })?;
        lines.extend(start.lines);
        if let Some(problem) = start.problem {
            lines.push(format!("Admins see this in the app: {problem}"));
        }
    }
    let Some(path) = std::env::var_os("BETA_JOB_USERS") else {
        return Ok(lines);
    };
    let path = std::path::PathBuf::from(path);
    let info = beta_marker_jobdb::server::start(&path).map_err(|e| {
        anyhow::anyhow!(
            "BETA_JOB_USERS ({}): {e:#}. The server did not start.",
            path.display()
        )
    })?;
    lines.extend(match (info.setup_code, info.recovery) {
        (Some(code), false) => vec![
            "First-run setup: this server has no users yet.".into(),
            format!(
                "Open the app in a browser and enter this setup code to make the first admin: {code}"
            ),
            "The code works once and only until this server stops.".into(),
        ],
        (Some(code), true) => vec![
            format!(
                "Users: {} (no admin who can sign in). Recovery: open the app in a browser and enter this code to make an admin: {code}",
                info.users
            ),
            "The code works once and only until this server stops. It gives an existing user (or a new name) the Admin role and a new password.".into(),
        ],
        (None, _) => vec![format!(
            "Users: {} ({} admin{}). People sign in in the app.",
            info.users,
            info.admins,
            if info.admins == 1 { "" } else { "s" }
        )],
    });
    Ok(lines)
}

/// A reply of the app's job-database routes.
#[cfg(not(target_arch = "wasm32"))]
pub struct AppReply {
    pub status: u16,
    pub body: Vec<u8>,
    /// A `Set-Cookie` value: the sign-in cookie, or its removal.
    pub set_cookie: Option<String>,
    /// The body is the same for every caller with this key (the whole project of one revision
    /// for one audience), so the server may keep one compressed copy.
    pub cache_key: Option<String>,
    /// fix16b: more response headers (a download's file name, a backup's revision and hash).
    pub headers: Vec<(&'static str, String)>,
}
#[cfg(not(target_arch = "wasm32"))]
impl AppReply {
    fn json(status: u16, value: serde_json::Value) -> Self {
        Self {
            status,
            body: value.to_string().into_bytes(),
            set_cookie: None,
            cache_key: None,
            headers: Vec::new(),
        }
    }
    fn error(status: u16, message: impl std::fmt::Display) -> Self {
        Self::json(status, serde_json::json!({"error": message.to_string()}))
    }
}

/// The routes the app uses on a shared server. `None` = not one of them.
pub const APP_ROUTES: &[&str] = &[
    "/api/jobdb/session",
    "/api/jobdb/sign-in",
    "/api/jobdb/sign-out",
    "/api/jobdb/setup",
    "/api/jobdb/revision",
    "/api/jobdb/project",
    "/api/jobdb/changes",
    "/api/jobdb/command",
    "/api/jobdb/request-status",
    "/api/jobdb/password",
    "/api/jobdb/users",
    "/api/jobdb/backup",
];
/// App routes anyone may call: they never show or change factory data.
pub const OPEN_APP_ROUTES: &[&str] = &[
    "/api/jobdb/session",
    "/api/jobdb/sign-in",
    "/api/jobdb/setup",
];
/// The name of the sign-in cookie (HttpOnly, SameSite=Strict, Path=/api/).
pub const SESSION_COOKIE: &str = "beta_session";

/// One request to the app's job-database routes.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Default)]
pub struct AppRequest<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query: &'a str,
    pub body: &'a [u8],
    /// The `Authorization: Bearer` value (scripts, ERP links).
    pub bearer: Option<&'a str>,
    /// The sign-in cookie's value (the app in a browser).
    pub cookie: Option<&'a str>,
    /// True when the request has the `X-Beta-Request` header the app sends. A change made with
    /// the cookie needs it, so no other page can use the cookie (defence in depth beside
    /// SameSite and the Origin check).
    pub app_header: bool,
    /// `BETA_TOKEN`, if set.
    pub shared_token: Option<&'a str>,
    /// The computer that sent it, for the sign-in limits.
    pub address: &'a str,
    /// The page came over HTTPS (a proxy said so): the cookie gets `Secure`.
    pub secure: bool,
}

/// The `Set-Cookie` value for a new sign-in (or its removal with an empty token).
#[cfg(not(target_arch = "wasm32"))]
fn session_cookie(token: &str, remember: bool, secure: bool) -> String {
    let life = if token.is_empty() {
        "; Max-Age=0".to_string()
    } else if remember {
        format!("; Max-Age={}", beta_marker_jobdb::server::SESSION_MS / 1000)
    } else {
        String::new()
    };
    format!(
        "{SESSION_COOKIE}={token}; Path=/api/; HttpOnly; SameSite=Strict{life}{}",
        if secure { "; Secure" } else { "" }
    )
}

/// The app's routes on a shared server (C14-01): who is signed in and what their role may do,
/// sign-in and first-run setup, the shared project and its revision (for polling), commands
/// with per-record conflicts, and user management for admins.
/// `bearer` is the `Authorization: Bearer` value; `shared_token` is `BETA_TOKEN`, if set.
#[cfg(not(target_arch = "wasm32"))]
pub fn jobdb_app(
    method: &str,
    path: &str,
    query: &str,
    body: &[u8],
    bearer: Option<&str>,
    shared_token: Option<&str>,
) -> Option<AppReply> {
    jobdb_app_request(&AppRequest {
        method,
        path,
        query,
        body,
        bearer,
        shared_token,
        ..AppRequest::default()
    })
}

/// [`jobdb_app`] with the sign-in cookie, the caller's address and HTTPS (C15-02, C15-04, C15-09).
#[cfg(not(target_arch = "wasm32"))]
pub fn jobdb_app_request(req: &AppRequest) -> Option<AppReply> {
    use beta_marker_jobdb::server as srv;
    let (method, path, query, body) = (req.method, req.path, req.query, req.body);
    if !APP_ROUTES.contains(&path) {
        return None;
    }
    let job = std::env::var_os("BETA_JOB_FILE").map(std::path::PathBuf::from);
    let users = std::env::var_os("BETA_JOB_USERS").map(std::path::PathBuf::from);
    let Some(job) = job else {
        return Some(if path == "/api/jobdb/session" {
            AppReply::json(200, serde_json::json!({"shared": false}))
        } else {
            AppReply::error(404, "This server has no shared job database.")
        });
    };
    // The bearer header wins; the browser app uses the HttpOnly cookie.
    let from_cookie = req.bearer.is_none() && req.cookie.is_some_and(|c| !c.is_empty());
    let credential = req.bearer.or(req.cookie).filter(|c| !c.is_empty());
    // Without a users file the shared token (checked before this) is one user with every right.
    let token_user = || srv::LocalUser {
        name: "Shared token".into(),
        role: srv::Role::Admin,
    };
    let who = |credential: Option<&str>| -> Option<srv::LocalUser> {
        match (&users, credential) {
            (Some(u), Some(b)) => srv::authenticate(u, b).ok(),
            (None, Some(b)) => req
                .shared_token
                .is_some_and(|t| srv::same_secret(t, b))
                .then(token_user),
            _ => None,
        }
    };
    let roles = || {
        serde_json::json!(
            srv::Role::ALL
                .iter()
                .map(|r| serde_json::json!({"role": r, "label": r.label(), "summary": r.summary()}))
                .collect::<Vec<_>>()
        )
    };
    let session = |user: &srv::LocalUser, token: Option<&str>| {
        let mut v = serde_json::json!({
            "user": {"name": user.name, "role": user.role, "role_label": user.role.label()},
            "permissions": srv::permissions(user.role),
            "read_ops": srv::READ_OPS,
            "roles": roles(),
        });
        if let Some(t) = token {
            v["token"] = serde_json::json!(t);
        }
        // fix16b (C16-11): admins are told when the change journal was repaired at a start.
        if user.role == srv::Role::Admin
            && let Some(problem) = srv::start_problem(&job)
        {
            v["problem"] = serde_json::json!(problem);
        }
        v
    };
    let signed_in = |user: &srv::LocalUser, token: &str, remember: bool| AppReply {
        set_cookie: Some(session_cookie(token, remember, req.secure)),
        ..AppReply::json(200, session(user, Some(token)))
    };
    let parse = |body: &[u8]| -> Result<serde_json::Value> {
        ensure!(!body.is_empty(), "Send a JSON body.");
        Ok(serde_json::from_slice(body)?)
    };
    let text = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let remember = |v: &serde_json::Value| v["remember"].as_bool().unwrap_or(true);
    let param = |name: &str| {
        query.split('&').find_map(|p| {
            p.strip_prefix(name)
                .and_then(|rest| rest.strip_prefix('='))
                .map(str::to_string)
        })
    };
    // Refusals before the password was checked carry their own status (429 or 503).
    let refusal = |e: anyhow::Error, otherwise: u16| match e.downcast_ref::<srv::Refused>() {
        Some(r) => AppReply::error(r.status, &r.message),
        None => AppReply::error(otherwise, format!("{e:#}")),
    };
    let reply = (|| -> Result<AppReply> {
        Ok(match (method, path) {
            ("GET", "/api/jobdb/session") => {
                let setup = match &users {
                    Some(u) => srv::setup_kind(u)?,
                    None => None,
                };
                let user = who(credential);
                let mut v = serde_json::json!({
                    "shared": true,
                    "users": users.is_some(),
                    "setup": setup.is_some(),
                    "recovery": setup == Some("recovery"),
                    "revision": srv::revision(&job)?["revision"],
                    "version": beta_marker_core::VERSION,
                });
                if let Some(user) = user {
                    let extra = session(&user, None);
                    for (k, val) in extra.as_object().expect("object") {
                        v[k] = val.clone();
                    }
                }
                AppReply::json(200, v)
            }
            ("POST", "/api/jobdb/sign-in") => {
                let v = parse(body)?;
                let Some(u) = &users else {
                    // Shared-token mode: the token is the sign-in.
                    let t = text(&v, "token");
                    return Ok(match req.shared_token {
                        Some(s) if !t.is_empty() && srv::same_secret(s, &t) => {
                            signed_in(&token_user(), &t, remember(&v))
                        }
                        _ => AppReply::error(401, "That is not the server's access token."),
                    });
                };
                if !text(&v, "token").is_empty() {
                    match srv::sign_in_token(u, &text(&v, "token"), req.address, remember(&v)) {
                        Ok((t, user)) => signed_in(&user, &t, remember(&v)),
                        Err(e) => refusal(e, 401),
                    }
                } else {
                    match srv::sign_in_from(
                        u,
                        &text(&v, "name"),
                        &text(&v, "password"),
                        req.address,
                        remember(&v),
                    ) {
                        Ok((t, user)) => signed_in(&user, &t, remember(&v)),
                        Err(e) => refusal(e, 401),
                    }
                }
            }
            ("POST", "/api/jobdb/setup") => {
                let Some(u) = &users else {
                    return Ok(AppReply::error(404, "This server has no users file."));
                };
                let v = parse(body)?;
                match srv::setup_from(
                    u,
                    &text(&v, "code"),
                    &text(&v, "name"),
                    &text(&v, "password"),
                    req.address,
                    remember(&v),
                ) {
                    Ok((t, user, words)) => {
                        srv::audit_users_change(&job, &user, &words, now_ms()?)?;
                        signed_in(&user, &t, remember(&v))
                    }
                    Err(e) => refusal(e, 400),
                }
            }
            _ => {
                let Some(user) = who(credential) else {
                    return Ok(AppReply {
                        // A cookie that no longer works is removed.
                        set_cookie: from_cookie.then(|| session_cookie("", false, req.secure)),
                        ..AppReply::error(
                            401,
                            "Sign in first: your sign-in has ended or is not valid.",
                        )
                    });
                };
                if from_cookie && method == "POST" && !req.app_header {
                    return Ok(AppReply::error(
                        403,
                        "A change sent with the sign-in cookie needs the X-Beta-Request header (the app sends it).",
                    ));
                }
                let admin = user.role == srv::Role::Admin;
                match (method, path) {
                    ("POST", "/api/jobdb/sign-out") => {
                        if let (Some(u), Some(b)) = (&users, credential) {
                            srv::sign_out(u, b)?;
                        }
                        AppReply {
                            set_cookie: Some(session_cookie("", false, req.secure)),
                            ..AppReply::json(200, serde_json::json!({"ok": true}))
                        }
                    }
                    ("POST", "/api/jobdb/password") => {
                        let Some(u) = &users else {
                            return Ok(AppReply::error(
                                404,
                                "This server has one access token and no user passwords.",
                            ));
                        };
                        let v = parse(body)?;
                        match srv::change_own_password(
                            u,
                            &user,
                            &text(&v, "current"),
                            &text(&v, "password"),
                            credential.unwrap_or(""),
                            req.address,
                        ) {
                            Ok(t) => {
                                srv::audit_users_change(
                                    &job,
                                    &user,
                                    &format!("{} changed their own password", user.name),
                                    now_ms()?,
                                )?;
                                let mut r = signed_in(&user, &t, true);
                                r.body = serde_json::json!({"ok": true, "token": t, "done": "Your password is changed. Your other sign-ins have ended."}).to_string().into_bytes();
                                r
                            }
                            Err(e) => refusal(e, 400),
                        }
                    }
                    ("GET", "/api/jobdb/revision") => AppReply::json(200, srv::revision(&job)?),
                    ("GET", "/api/jobdb/project") => {
                        let known = param("known").and_then(|v| v.parse::<u64>().ok());
                        let (rev, bytes) = srv::project_bytes(&job, admin)?;
                        if known == Some(rev) {
                            AppReply::json(
                                200,
                                serde_json::json!({"unchanged": true, "revision": rev}),
                            )
                        } else {
                            AppReply {
                                status: 200,
                                body: bytes.to_vec(),
                                set_cookie: None,
                                cache_key: Some(format!("project:{rev}:{admin}")),
                                headers: Vec::new(),
                            }
                        }
                    }
                    ("GET", "/api/jobdb/changes") => {
                        let since = param("since")
                            .and_then(|v| v.parse::<u64>().ok())
                            .context("Say since=<revision>.")?;
                        match srv::changes(&job, since, admin)? {
                            srv::Changes::Unchanged(rev) => AppReply::json(
                                200,
                                serde_json::json!({"unchanged": true, "revision": rev}),
                            ),
                            srv::Changes::Delta(rev, delta) => AppReply::json(
                                200,
                                serde_json::json!({"revision": rev, "delta": delta}),
                            ),
                            srv::Changes::Whole(_) => whole_project(&job, admin)?,
                        }
                    }
                    ("GET", "/api/jobdb/request-status") => {
                        let id = param("id").unwrap_or_default();
                        let rev = srv::revision(&job)?["revision"].clone();
                        match srv::request_status(&job, &id, &user.name)? {
                            Some((after, data)) => AppReply::json(
                                200,
                                serde_json::json!({"known": true, "saved_in": after, "data": data, "revision": rev}),
                            ),
                            None => AppReply::json(
                                200,
                                serde_json::json!({"known": false, "running": srv::request_running(&id, &user.name), "revision": rev}),
                            ),
                        }
                    }
                    ("POST", "/api/jobdb/command") => {
                        let v = parse(body)?;
                        let mut command: beta_marker_jobdb::Command =
                            serde_json::from_value(v["command"].clone())?;
                        let base = v["base_revision"]
                            .as_u64()
                            .context("base_revision is missing")?;
                        if let Err(e) = srv::authorize(&user, &command) {
                            return Ok(AppReply::error(403, e));
                        }
                        let now = now_ms()?;
                        // Per-user mode records the signed-in person (C14-19). With one shared
                        // token there is no person to record, so the names people type stay.
                        if users.is_some() {
                            srv::bind_identity(&mut command, &user, now)?;
                        }
                        let write = command.is_write();
                        let opts = srv::RunOptions {
                            request_id: text(&v, "request_id"),
                            client: text(&v, "client_id"),
                            admin,
                        };
                        match srv::run_with(&job, command, base, &user.name, now, &opts) {
                            Ok((_, r)) => {
                                let mut out =
                                    serde_json::json!({"data": r.data, "revision": r.revision});
                                if r.repeat {
                                    out["repeat"] = serde_json::json!(true);
                                }
                                if write && r.behind {
                                    match r.delta {
                                        Some(d) => out["delta"] = d,
                                        // The whole project, only when no delta can be made.
                                        None => {
                                            let (rev, bytes) = srv::project_bytes(&job, admin)?;
                                            out["project"] = serde_json::from_slice(&bytes)?;
                                            if let Ok((at, state)) = srv::state(&job)
                                                && at == rev
                                            {
                                                out["state"] = serde_json::json!(state);
                                            }
                                        }
                                    }
                                }
                                AppReply::json(200, out)
                            }
                            Err(e) if e.downcast_ref::<srv::Conflict>().is_some() => {
                                AppReply::json(
                                    409,
                                    serde_json::json!({"error": e.to_string(), "conflict": true}),
                                )
                            }
                            // fix16b (C16-11): the server's disk refused it; nothing was saved.
                            Err(e) if e.downcast_ref::<srv::Storage>().is_some() => {
                                AppReply::error(507, e)
                            }
                            Err(e) => AppReply::error(400, format!("{e:#}")),
                        }
                    }
                    // fix16b (C16-11): a consistent backup of the job database for admins: one
                    // whole job file of one revision, with every change of the journal in it.
                    ("GET", "/api/jobdb/backup") => {
                        if !admin {
                            return Ok(AppReply::error(
                                403,
                                "Only an admin can download a backup of the job database.",
                            ));
                        }
                        let b = srv::backup(&job)?;
                        AppReply {
                            status: 200,
                            body: b.bytes.to_vec(),
                            set_cookie: None,
                            cache_key: None,
                            headers: vec![
                                (
                                    "content-disposition",
                                    format!(
                                        "attachment; filename=\"{}\"",
                                        srv::backup_name(&job, b.revision)
                                    ),
                                ),
                                ("x-beta-revision", b.revision.to_string()),
                                ("x-beta-sha256", b.sha256),
                            ],
                        }
                    }
                    ("GET", "/api/jobdb/users") => {
                        let Some(u) = &users else {
                            return Ok(AppReply::error(404, "This server has no users file."));
                        };
                        if !admin {
                            return Ok(AppReply::error(403, "Only an admin can see the users."));
                        }
                        let state = srv::users_state(u)?;
                        AppReply::json(
                            200,
                            serde_json::json!({"users": state.users, "roles": roles(), "revision": state.revision, "problem": state.problem, "paused": {"computers": state.paused.0, "names": state.paused.1}}),
                        )
                    }
                    ("POST", "/api/jobdb/users") => {
                        let Some(u) = &users else {
                            return Ok(AppReply::error(404, "This server has no users file."));
                        };
                        if !admin {
                            return Ok(AppReply::error(403, "Only an admin can change users."));
                        }
                        let value = parse(body)?;
                        let revision = value["revision"].as_str().map(str::to_string);
                        let change: srv::UserChange = serde_json::from_value(value)
                            .map_err(|_| anyhow::anyhow!("Unknown user change."))?;
                        let rows = srv::users_change_rows(&change, &srv::users_state(u)?.users);
                        match srv::change_users_at(u, &user, change, revision.as_deref()) {
                            Ok(text) => {
                                srv::audit_users_change_with(&job, &user, &text, rows, now_ms()?)?;
                                let state = srv::users_state(u)?;
                                AppReply::json(
                                    200,
                                    serde_json::json!({"users": state.users, "revision": state.revision, "problem": state.problem, "paused": {"computers": state.paused.0, "names": state.paused.1}, "done": text}),
                                )
                            }
                            Err(e) if e.downcast_ref::<srv::Conflict>().is_some() => {
                                let state = srv::users_state(u)?;
                                AppReply::json(
                                    409,
                                    serde_json::json!({"error": e.to_string(), "conflict": true, "users": state.users, "revision": state.revision}),
                                )
                            }
                            Err(e) => refusal(e, 400),
                        }
                    }
                    _ => AppReply::error(405, "Use GET or POST as documented for this route."),
                }
            }
        })
    })();
    Some(reply.unwrap_or_else(|e| AppReply::error(400, format!("{e:#}"))))
}

/// `{"revision": n, "project": {...}}` with the cached project bytes, not parsed again.
#[cfg(not(target_arch = "wasm32"))]
fn whole_project(job: &std::path::Path, admin: bool) -> Result<AppReply> {
    let (rev, bytes) = beta_marker_jobdb::server::project_bytes(job, admin)?;
    // fix16b (C16-09): the hash of this version, so the page can tell a later copy of the same
    // revision with another history (a restored backup).
    let state = match beta_marker_jobdb::server::state(job) {
        Ok((at, state)) if at == rev => format!(",\"state\":\"{state}\""),
        _ => String::new(),
    };
    let mut body = format!("{{\"revision\":{rev}{state},\"project\":").into_bytes();
    body.extend_from_slice(&bytes);
    body.push(b'}');
    Ok(AppReply {
        status: 200,
        body,
        set_cookie: None,
        cache_key: Some(format!("whole:{rev}:{admin}")),
        headers: Vec::new(),
    })
}

#[cfg(test)]
#[test]
fn jobdb_reaches_the_shared_desktop_dispatcher() {
    let body=serde_json::to_vec(&serde_json::json!({"project":{"schema_version":1,"revision":0,"name":"Test","records":{}},"command":{"op":"validate"},"user":"local","now":0})).unwrap();
    let reply = cutroom("/api/jobdb/request", &body).unwrap().unwrap();
    let value: serde_json::Value = serde_json::from_slice(reply.body()).unwrap();
    assert_eq!(value["data"]["valid"], true);
}
