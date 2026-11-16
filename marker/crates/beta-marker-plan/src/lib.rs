//! Cut order planning: validated markers, bounded integer search, and fabric totals.

/// Width and ratio comparisons with explicit fabric prices and stock balances.
pub mod cost;
mod integration;
mod optimizer;
mod quality;
pub use integration::{apply_roll_group, spreading_requests};
pub use quality::checked_nest;
#[cfg(test)]
mod cost_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_int13;

use anyhow::{Result, ensure};
use beta_marker_core::{Job, MarkerResult, Order};
use jagua_rs::Instant;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Application-owned nesting executor. The planner independently validates all
/// returned geometry. A queue can add bounded work, cancellation and disk saves.
pub type NestExecutor<'a> =
    dyn FnMut(&Job, &beta_marker_nest::NestOptions) -> Result<MarkerResult> + 'a;

/// Cut order JSON identifier. In v2, `max_plies` counts fabric plies (layers).
pub const CUT_ORDER_FORMAT: &str = "beta-marker.cutorder/v2";
/// Earlier cut orders. Their `max_plies` counted passes; it is read with that meaning.
pub const CUT_ORDER_FORMAT_V1: &str = "beta-marker.cutorder/v1";
/// Cut plan JSON identifier. In v2, each lay reports `plies` (layers) and `passes`.
pub const CUT_PLAN_FORMAT: &str = "beta-marker.cutplan/v2";
/// Earlier cut plans. Their lay `plies` counted passes; it is read as `passes`.
pub const CUT_PLAN_FORMAT_V1: &str = "beta-marker.cutplan/v1";

/// Fabric plies laid in one pass. Words used everywhere in BETA:
///
/// - **ply**: one layer of fabric.
/// - **pass**: one length of fabric laid from the roll. Open fabric gives one ply per
///   pass. Folded and tubular fabric arrive doubled, so one pass lays two plies.
/// - **lay** (spread): one marker spread over a number of plies. Garments per lay are
///   the marker ratio times the passes, because a two-layer marker already places
///   each garment across both layers.
pub fn plies_per_pass(layout: beta_marker_core::Layout) -> u32 {
    if layout == beta_marker_core::Layout::Open {
        1
    } else {
        2
    }
}

/// Pieces, quantities, and cutting-room limits. The job's original ratio is ignored.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CutOrder {
    /// [`CUT_ORDER_FORMAT`] or the older [`CUT_ORDER_FORMAT_V1`].
    pub format: String,
    /// Human-readable order name.
    pub name: String,
    /// Pattern pieces and fabric rules for all sizes.
    pub job: Job,
    /// Garments required per size.
    pub quantities: BTreeMap<String, u32>,
    /// Maximum fabric plies (layers) in one lay: the table or cutting-knife limit.
    /// On folded and tubular fabric one pass lays two plies, so the planner uses at
    /// most `max_plies / 2` passes. (v1 orders counted passes here.)
    pub max_plies: u32,
    /// Maximum garments in a marker ratio.
    pub max_garments_per_marker: u32,
    /// Maximum extra garments per size, rounded down to a whole garment.
    #[serde(default)]
    pub overcut_pct: f64,
}

/// A plan with measured markers and an explicit quantity balance.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CutPlan {
    /// [`CUT_PLAN_FORMAT`].
    pub format: String,
    /// Source order name.
    pub order_name: String,
    /// Search and costing controls used for this plan.
    pub options: PlanOptions,
    /// Each entry is one spreading and cutting operation.
    pub lays: Vec<Lay>,
    /// Sum of `(marker length + two end allowances) * passes`, in metres.
    pub total_fabric_m: f64,
    /// Fabric plus the configured cost per lay, in metre equivalents.
    pub objective_m: f64,
    /// Original quantities, for comparison with planned quantities.
    pub ordered: BTreeMap<String, u32>,
    /// Garments to be cut per size.
    pub planned: BTreeMap<String, u32>,
    /// Missing garments. Empty when every ordered quantity is met.
    pub shortfall: BTreeMap<String, u32>,
    /// Extra garments, within the order's limit.
    pub overcut: BTreeMap<String, u32>,
    /// True when every ordered quantity is met.
    pub complete: bool,
    /// True when a complete plan is optimal for the evaluated ratio table.
    pub optimal_for_evaluated_markers: bool,
    /// Number of real marker evaluations (one per distinct ratio).
    pub markers_evaluated: usize,
    /// Total wall-clock runtime, including nesting.
    pub runtime_s: f64,
    /// Search limits, unavailable markers, and nesting warnings.
    pub warnings: Vec<String>,
    /// How the plan compares with the order's approved markers, when they were given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<Box<ApprovedCheck>>,
}

/// The order's approved markers against this plan (C11-65). The planner never returns a
/// plan that needs more fabric than the approved markers alone.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApprovedCheck {
    /// Names of the approved markers that were given to the planner.
    pub markers: Vec<String>,
    /// Names of the approved markers that the plan's lays use.
    pub used: Vec<String>,
    /// Approved markers that could not be used, each with a plain reason.
    pub not_used: Vec<String>,
    /// Fabric, lays and plies when only the approved markers are used, if they can
    /// complete the order within its ply and overcut limits.
    pub alone_fabric_m: Option<f64>,
    pub alone_lays: Option<usize>,
    pub alone_plies: Option<u32>,
    /// Fabric saved by this plan against the approved markers alone (negative never happens).
    pub saving_m: Option<f64>,
    /// One plain sentence for the screen.
    pub note: String,
    /// fix13a (C13-38): size ratios of the plan that no approved marker has: markers still to
    /// check and approve. Zero means the plan uses approved markers only.
    #[serde(default)]
    pub new_markers: usize,
}

/// A marker that is already measured and must be offered to the planner, for example the
/// order's approved marker. Its garment count may exceed `max_garments_per_marker`.
#[derive(Debug, Clone)]
pub struct Seed {
    pub ratio: BTreeMap<String, u32>,
    pub result: MarkerResult,
}

/// One marker spread over a number of fabric plies. See [`plies_per_pass`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(from = "LayWire")]
pub struct Lay {
    /// Garments per size in one pass (the marker ratio).
    pub ratio: BTreeMap<String, u32>,
    /// Fabric plies (layers) in this lay: `passes * plies_per_pass(layout)`.
    pub plies: u32,
    /// Lengths of fabric laid from the roll. Garments are `ratio * passes`, and
    /// fabric is `(marker length + two end allowances) * passes`.
    pub passes: u32,
    /// Validated marker length, millimetres.
    pub marker_length_mm: f64,
    /// Fraction of the marker occupied by pattern pieces.
    pub efficiency: f64,
    /// Fabric consumed including end allowances, metres.
    pub fabric_m: f64,
    /// The validated marker used by this lay.
    #[serde(default)]
    pub result: Option<MarkerResult>,
}

/// Reads v2 lays and v1 lays, whose `plies` counted passes.
#[derive(Deserialize)]
struct LayWire {
    ratio: BTreeMap<String, u32>,
    plies: u32,
    #[serde(default)]
    passes: Option<u32>,
    marker_length_mm: f64,
    efficiency: f64,
    fabric_m: f64,
    #[serde(default)]
    result: Option<MarkerResult>,
}
impl From<LayWire> for Lay {
    fn from(w: LayWire) -> Self {
        Self {
            ratio: w.ratio,
            plies: w.plies,
            passes: w.passes.unwrap_or(w.plies),
            marker_length_mm: w.marker_length_mm,
            efficiency: w.efficiency,
            fabric_m: w.fabric_m,
            result: w.result,
        }
    }
}

impl CutOrder {
    /// Plies laid per pass for this order's fabric layout.
    pub fn plies_per_pass(&self) -> u32 {
        plies_per_pass(self.job.fabric.layout)
    }
    /// Most passes allowed in one lay. v1 orders stated this number directly.
    pub fn max_passes(&self) -> u32 {
        if self.format == CUT_ORDER_FORMAT_V1 {
            self.max_plies
        } else {
            self.max_plies / self.plies_per_pass()
        }
    }
}

/// Search and costing controls. Defaults suit a small order with four sizes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanOptions {
    /// Search seconds per short nest. Construction and validation add overhead.
    pub time_per_marker_s: f64,
    /// Final search seconds per selected ratio; zero disables final re-nesting.
    pub final_time_s: f64,
    /// Fabric at each end of each ply, millimetres.
    pub end_allowance_mm: f64,
    /// Cost of starting one lay, expressed as metres of fabric.
    pub lay_cost_m: f64,
    /// Initial area-to-length estimate: piece area / (width * efficiency).
    pub estimated_efficiency: f64,
    /// Most ratios to retain after ranking. Single-size ratios are always retained.
    pub max_candidates: usize,
    /// Most ratios to refine with real nesting. Must cover all ordered sizes.
    pub max_refinements: usize,
    /// Most branch-and-bound states per optimisation pass.
    pub search_nodes: usize,
    /// Reproducible base seed for nesting (wall-clock search may still vary).
    pub seed: u64,
    /// Also nest other ratios when an approved marker already cuts the order exactly
    /// (C12-24: off by default, so such a plan is ready at once).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub search_beyond_exact_cover: bool,
    /// fix13a (C13-08): fewest passes in one lay. A lay may have fewer only when its
    /// ratio cannot take more without cutting more than ordered plus the overcut.
    /// (Left out of the JSON at its default, so older plan files keep their exact form.)
    #[serde(skip_serializing_if = "is_default_min_passes")]
    pub min_passes_per_lay: u32,
    /// fix13a (C13-08): a new marker (not an approved one) stays in the plan only when it
    /// saves at least this much fabric, in metres, against the best plan without it.
    #[serde(skip_serializing_if = "is_default_saving_m")]
    pub marker_saving_m: f64,
    /// ...and at least this share of the plan's fabric, in percent.
    #[serde(skip_serializing_if = "is_default_saving_pct")]
    pub marker_saving_pct: f64,
    /// fix16c (C16-03): the stripe or check repeat of the order's fabric, in mm. The planner sets it from the order;
    /// each pass then takes whole repeats ([`PlanOptions::pass_mm`]), as on the lay sheet and the floor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stripe_repeat_mm: Option<f64>,
}
impl PlanOptions {
    /// Fabric for one pass of a marker of this length, in mm (end allowances and stripe alignment included).
    pub fn pass_mm(&self, marker_length_mm: f64) -> f64 {
        beta_marker_core::rules::pass_length_mm(
            self.stripe_repeat_mm,
            marker_length_mm,
            self.end_allowance_mm,
        )
    }
}
fn is_default_min_passes(v: &u32) -> bool {
    *v == defaults::MIN_PASSES_PER_LAY
}
fn is_default_saving_m(v: &f64) -> bool {
    *v == defaults::MARKER_SAVING_M
}
fn is_default_saving_pct(v: &f64) -> bool {
    *v == defaults::MARKER_SAVING_PCT
}

/// fix13a (C13-08): the one set of planning defaults. The app, the CLI and the API all
/// start from `PlanOptions::default()`; these constants are its values.
pub mod defaults {
    /// Fabric at each end of each pass, millimetres.
    pub const END_ALLOWANCE_MM: f64 = 20.0;
    /// Cost of one more lay (spreading, end cuts, marker on the table, cutting set-up),
    /// as metres of fabric.
    pub const LAY_COST_M: f64 = 1.5;
    /// Fewest passes in one lay when the order allows it.
    pub const MIN_PASSES_PER_LAY: u32 = 3;
    /// Least saving, in metres, that justifies one more new marker.
    pub const MARKER_SAVING_M: f64 = 1.0;
    /// Least saving, as a percent of the plan's fabric, that justifies one more new marker.
    pub const MARKER_SAVING_PCT: f64 = 0.5;

    /// int13: the Small shop's own defaults (a tailor with a phone and a short table). The
    /// tailor buys cloth by the metre and spreads a 2-3 m lay in minutes, so a lay "costs"
    /// little cloth; one layer is a normal lay; each extra marker is only one more chalk
    /// guide. More ratios are offered because a short table needs many small mixed markers.
    /// Measured on all seven Shop garments (int13 report): these and the factory defaults
    /// give the same cloth within the nesting noise once the planner respects the table;
    /// they stop a factory lay cost from trading a tailor's cloth for fewer lays.
    pub mod shop {
        pub const LAY_COST_M: f64 = 0.3;
        pub const MIN_PASSES_PER_LAY: u32 = 1;
        pub const MARKER_SAVING_M: f64 = 0.3;
        pub const MARKER_SAVING_PCT: f64 = 0.0;
        pub const MAX_CANDIDATES: usize = 48;
    }
}

impl PlanOptions {
    /// The Small shop's planning options (see [`defaults::shop`]); search times stay the
    /// caller's (the phone uses short ones).
    pub fn shop() -> Self {
        Self {
            lay_cost_m: defaults::shop::LAY_COST_M,
            min_passes_per_lay: defaults::shop::MIN_PASSES_PER_LAY,
            marker_saving_m: defaults::shop::MARKER_SAVING_M,
            marker_saving_pct: defaults::shop::MARKER_SAVING_PCT,
            max_candidates: defaults::shop::MAX_CANDIDATES,
            ..Self::default()
        }
    }
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            time_per_marker_s: 20.0,
            final_time_s: 0.0,
            end_allowance_mm: defaults::END_ALLOWANCE_MM,
            lay_cost_m: defaults::LAY_COST_M,
            estimated_efficiency: 0.75,
            max_candidates: 128,
            max_refinements: 16,
            search_nodes: 20_000,
            seed: 42,
            search_beyond_exact_cover: false,
            min_passes_per_lay: defaults::MIN_PASSES_PER_LAY,
            marker_saving_m: defaults::MARKER_SAVING_M,
            marker_saving_pct: defaults::MARKER_SAVING_PCT,
            stripe_repeat_mm: None,
        }
    }
}

/// int13 (Shop planning): a ratio whose estimated length is above the table limit by more
/// than this factor is not offered to the search. Estimates use piece area and
/// `estimated_efficiency`, so a mixed marker usually nests a little shorter than estimated;
/// a candidate that still nests too long is measured once and then left out.
pub(crate) const TABLE_FIT_SLACK: f64 = 1.15;

/// Is an estimated (not yet nested) length short enough to try on this table?
pub(crate) fn may_fit(order: &CutOrder, length: f64) -> bool {
    order
        .job
        .fabric
        .max_length
        .is_none_or(|limit| length <= limit * TABLE_FIT_SLACK)
}

#[derive(Clone)]
pub(crate) struct Candidate {
    pub ratio: Vec<u32>,
    pub length: f64,
    pub result: Option<MarkerResult>,
    /// An approved marker (a seed): using it needs no new marker.
    pub approved: bool,
}

/// fix14a (C14-43): the planner says it searched part of the plans, in plain words.
pub const SEARCH_LIMIT_NOTE: &str = "Other size mixes might use a little less fabric: this is the best plan the search found in its time.";
/// fix14a (C14-43): "S 1, M 2" in garment order, for notes (never `{"S": 1}`).
pub(crate) fn ratio_words(ratio: &BTreeMap<String, u32>) -> String {
    let mut v: Vec<(&String, &u32)> = ratio.iter().filter(|(_, n)| **n > 0).collect();
    v.sort_by(|a, b| {
        beta_marker_core::rules::size_order_key(a.0)
            .partial_cmp(&beta_marker_core::rules::size_order_key(b.0))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(b.0))
    });
    v.iter()
        .map(|(s, n)| format!("{s} {n}"))
        .collect::<Vec<_>>()
        .join(", ")
}
pub(crate) fn ratio_map(sizes: &[String], ratio: &[u32]) -> BTreeMap<String, u32> {
    sizes
        .iter()
        .cloned()
        .zip(ratio.iter().copied())
        .filter(|(_, n)| *n > 0)
        .collect()
}

fn validate_input(order: &CutOrder, opts: &PlanOptions) -> Result<()> {
    ensure!(
        order.format == CUT_ORDER_FORMAT || order.format == CUT_ORDER_FORMAT_V1,
        "unsupported cut order format"
    );
    ensure!(
        order.max_plies > 0 && order.max_garments_per_marker > 0,
        "ply and marker limits must be positive"
    );
    ensure!(
        order.max_passes() > 0,
        "Folded and tube fabric lays two plies in each pass: allow at least 2 plies per lay."
    );
    ensure!(
        order.quantities.len() <= 16,
        "at most 16 sizes are supported per order"
    );
    ensure!(
        order.overcut_pct.is_finite() && order.overcut_pct >= 0.0,
        "overcut_pct must be finite and nonnegative"
    );
    ensure!(
        opts.time_per_marker_s.is_finite()
            && opts.time_per_marker_s > 0.0
            && opts.time_per_marker_s <= 86_400.0,
        "time_per_marker_s must be in (0, 86400]"
    );
    ensure!(
        opts.final_time_s.is_finite() && (0.0..=86_400.0).contains(&opts.final_time_s),
        "final_time_s must be in [0, 86400]"
    );
    ensure!(
        opts.end_allowance_mm.is_finite()
            && opts.end_allowance_mm >= 0.0
            && opts.lay_cost_m.is_finite()
            && opts.lay_cost_m >= 0.0,
        "allowance and lay cost must be finite and nonnegative"
    );
    ensure!(
        opts.estimated_efficiency.is_finite()
            && opts.estimated_efficiency > 0.0
            && opts.estimated_efficiency <= 1.0,
        "estimated_efficiency must be in (0, 1]"
    );
    ensure!(
        opts.marker_saving_m.is_finite()
            && opts.marker_saving_m >= 0.0
            && opts.marker_saving_pct.is_finite()
            && (0.0..=100.0).contains(&opts.marker_saving_pct)
            && opts.min_passes_per_lay <= 10_000,
        "marker saving must be zero or more (percent at most 100) and fewest passes at most 10000"
    );
    ensure!(
        opts.search_nodes > 0 && opts.max_candidates > 0,
        "search and candidate limits must be positive"
    );
    let n = order.quantities.values().filter(|q| **q > 0).count();
    ensure!(
        order.job.fabric.width.is_finite() && order.job.fabric.width > 0.0,
        "fabric width must be finite and positive"
    );
    ensure!(
        n == 0 || opts.max_refinements > 0,
        "A nonempty order needs at least one real refinement."
    );
    for (size, &quantity) in &order.quantities {
        let upper = f64::from(quantity) * (1.0 + order.overcut_pct / 100.0);
        ensure!(
            upper.is_finite() && upper <= f64::from(u32::MAX),
            "quantity plus overcut overflows for {size}"
        );
        if quantity > 0 {
            ensure!(
                order
                    .job
                    .pieces
                    .iter()
                    .any(|p| p.size.as_ref() == Some(size)
                        && (p.quantity > 0 || p.mirror_quantity > 0)),
                "no pattern pieces for ordered size {size}"
            );
        }
    }
    if n == 0 {
        return Ok(());
    }
    let mut job = order.job.clone();
    job.order = Some(Order {
        sizes: order
            .quantities
            .iter()
            .filter(|(_, q)| **q > 0)
            .map(|(s, _)| (s.clone(), 1))
            .collect(),
    });
    let issues = beta_marker_core::check_job(&job);
    ensure!(
        issues.is_empty(),
        "invalid pattern job: {}",
        issues
            .iter()
            .map(|i| i.message.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    );
    Ok(())
}

fn generate(
    order: &CutOrder,
    opts: &PlanOptions,
    sizes: &[String],
    upper: &[u32],
) -> Result<(Vec<Candidate>, bool)> {
    let effective = beta_marker_core::rules::effective_job(&order.job);
    let areas: Vec<f64> = sizes
        .iter()
        .map(|s| {
            effective
                .pieces
                .iter()
                .filter(|p| p.size.as_ref() == Some(s))
                .map(|p| {
                    beta_marker_core::geometry::area(&p.outline)
                        * (f64::from(p.quantity) + f64::from(p.mirror_quantity))
                })
                .sum()
        })
        .collect();
    ensure!(
        areas.iter().all(|a| a.is_finite() && *a > 0.0),
        "each ordered size must have positive finite piece area"
    );
    let mut ratios = Vec::new();
    let mut truncated = false;
    fn visit(
        i: usize,
        left: u32,
        upper: &[u32],
        ratio: &mut [u32],
        out: &mut Vec<Vec<u32>>,
        truncated: &mut bool,
    ) {
        if out.len() >= 200_000 {
            *truncated = true;
            return;
        }
        if i == ratio.len() {
            if ratio.iter().any(|n| *n > 0) {
                out.push(ratio.to_vec());
            }
            return;
        }
        for n in 0..=left.min(upper[i]) {
            ratio[i] = n;
            visit(i + 1, left - n, upper, ratio, out, truncated);
            if *truncated {
                break;
            }
        }
        ratio[i] = 0;
    }
    visit(
        0,
        order.max_garments_per_marker,
        upper,
        &mut vec![0; sizes.len()],
        &mut ratios,
        &mut truncated,
    );
    // Guarantee a repair marker for every size even if enumeration was capped.
    for i in 0..sizes.len() {
        let mut r = vec![0; sizes.len()];
        r[i] = 1;
        ratios.push(r);
    }
    ratios.sort();
    ratios.dedup();
    // int13 (Shop planning): with a table limit, a mixed ratio that cannot fit the table takes
    // a candidate place and a nest for nothing; before this, the places went to long mixed
    // ratios and the plan fell back to one garment per marker (7 T-shirts on a 3 m table:
    // 7 lays). Single-size ratios stay: they are the plan's repair route.
    if order.job.fabric.max_length.is_some() {
        let estimate = |r: &[u32]| -> f64 {
            r.iter()
                .zip(&areas)
                .map(|(n, a)| f64::from(*n) * a)
                .sum::<f64>()
                / (order.job.fabric.width * opts.estimated_efficiency)
        };
        ratios.retain(|r| r.iter().sum::<u32>() == 1 || may_fit(order, estimate(r)));
    }
    let demand: Vec<f64> = sizes
        .iter()
        .map(|s| f64::from(order.quantities[s]))
        .collect();
    let total: f64 = demand.iter().sum();
    let rank = |r: &[u32]| {
        let count: f64 = r.iter().map(|n| f64::from(*n)).sum();
        let imbalance: f64 = r
            .iter()
            .zip(&demand)
            .map(|(n, q)| (f64::from(*n) / count - q / total).abs())
            .sum();
        imbalance + 0.15 / count
    };
    ratios.sort_by(|a, b| rank(a).total_cmp(&rank(b)).then_with(|| a.cmp(b)));
    let pruned = ratios.len() > opts.max_candidates;
    let singles: Vec<_> = ratios
        .iter()
        .filter(|r| r.iter().sum::<u32>() == 1)
        .cloned()
        .collect();
    ratios.retain(|r| r.iter().sum::<u32>() != 1);
    ratios.truncate(opts.max_candidates.saturating_sub(singles.len()));
    ratios.extend(singles);
    ratios.sort_by(|a, b| rank(a).total_cmp(&rank(b)).then_with(|| a.cmp(b)));
    let candidates = ratios
        .into_iter()
        .map(|ratio| {
            let area: f64 = ratio
                .iter()
                .zip(&areas)
                .map(|(n, a)| f64::from(*n) * a)
                .sum();
            Candidate {
                ratio,
                length: area / (order.job.fabric.width * opts.estimated_efficiency),
                result: None,
                approved: false,
            }
        })
        .collect();
    Ok((candidates, truncated || pruned))
}

/// Plan a cut order. Only independently validated real nests can appear in the result.
/// Search is exact for the evaluated table when it finishes within `search_nodes`.
/// Candidate pruning and bounded refinement make the overall planner a heuristic.
pub fn plan(order: &CutOrder, opts: &PlanOptions) -> Result<CutPlan> {
    plan_impl(
        order,
        opts,
        &[],
        &[],
        |_| Ok(()),
        &mut quality::checked_nest,
        false,
    )
}

/// Plan with a checked partial-plan checkpoint after every measured ratio.
/// Returning an error from the callback stops between engine calls. Callbacks
/// run synchronously and may persist a checkpoint or inspect cancellation.
pub fn plan_with_progress(
    order: &CutOrder,
    opts: &PlanOptions,
    progress: impl FnMut(&CutPlan) -> Result<()>,
) -> Result<CutPlan> {
    plan_ratios_with_progress(order, opts, &[], progress)
}

/// Plan using an explicit menu of ratios. An empty menu uses automatic ratios.
/// No single-size repair ratios are added to a nonempty menu.
pub fn plan_ratios_with_progress(
    order: &CutOrder,
    opts: &PlanOptions,
    ratios: &[BTreeMap<String, u32>],
    progress: impl FnMut(&CutPlan) -> Result<()>,
) -> Result<CutPlan> {
    plan_ratios_with_engine(order, opts, ratios, progress, &mut quality::checked_nest)
}

/// Planner with an application-owned nesting executor. A queue can slice and
/// checkpoint engine work while preserving the planner's independent validation.
pub fn plan_ratios_with_engine(
    order: &CutOrder,
    opts: &PlanOptions,
    ratios: &[BTreeMap<String, u32>],
    progress: impl FnMut(&CutPlan) -> Result<()>,
    engine: &mut NestExecutor<'_>,
) -> Result<CutPlan> {
    plan_impl(order, opts, ratios, &[], progress, engine, true)
}

/// Planner with measured markers that must be candidates (see [`Seed`]). Seeds are not
/// nested again and do not use the refinement budget. Seeds that do not fit the order
/// (unordered sizes, above the overcut limit, invalid layout) are left out with a warning.
pub fn plan_with_seeds(
    order: &CutOrder,
    opts: &PlanOptions,
    seeds: &[Seed],
    progress: impl FnMut(&CutPlan) -> Result<()>,
    engine: &mut NestExecutor<'_>,
) -> Result<CutPlan> {
    plan_impl(order, opts, &[], seeds, progress, engine, true)
}

/// Why a seed cannot be used for this order, in plain words; `None` when it can.
pub fn seed_problem(order: &CutOrder, seed: &Seed) -> Option<String> {
    let sizes: Vec<String> = order
        .quantities
        .iter()
        .filter(|(_, q)| **q > 0)
        .map(|(s, _)| s.clone())
        .collect();
    let upper: Vec<u32> = sizes
        .iter()
        .map(|s| {
            (f64::from(order.quantities[s]) * (1.0 + order.overcut_pct / 100.0)).floor() as u32
        })
        .collect();
    seed_row(order, &sizes, &upper, seed).err()
}

/// Estimated length of a ratio from piece area, before any real nest.
fn estimated_length(order: &CutOrder, opts: &PlanOptions, ratio: &BTreeMap<String, u32>) -> f64 {
    let mut job = order.job.clone();
    job.order = Some(Order {
        sizes: ratio.clone(),
    });
    let effective = beta_marker_core::rules::effective_job(&job);
    let area: f64 = beta_marker_core::demands(&effective)
        .iter()
        .map(|d| {
            beta_marker_core::geometry::area(&effective.pieces[d.piece_index].outline)
                * f64::from(d.count)
        })
        .sum();
    area / (job.fabric.width * opts.estimated_efficiency)
}

/// Check a seed against the order and return its ratio row and validated result.
fn seed_row(
    order: &CutOrder,
    sizes: &[String],
    upper: &[u32],
    seed: &Seed,
) -> std::result::Result<(Vec<u32>, MarkerResult), String> {
    let ratio: BTreeMap<String, u32> = seed
        .ratio
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|(s, n)| (s.clone(), *n))
        .collect();
    if ratio.is_empty() {
        return Err("it has no garments".into());
    }
    if let Some(size) = ratio.keys().find(|s| !sizes.contains(s)) {
        return Err(format!("it has size {size}, which this plan does not cut"));
    }
    let values: Vec<u32> = sizes
        .iter()
        .map(|s| ratio.get(s).copied().unwrap_or(0))
        .collect();
    if let Some((i, _)) = values
        .iter()
        .zip(upper)
        .enumerate()
        .find(|(_, (n, cap))| n > cap)
    {
        return Err(format!(
            "one lay of it already cuts more {} than ordered plus the allowed overcut",
            sizes[i]
        ));
    }
    let mut job = order.job.clone();
    job.order = Some(Order { sizes: ratio });
    let report = beta_marker_core::validate(&job, &seed.result);
    if !report.ok {
        // fix14a (C14-43): each reason once ("Piece 'placket-L' is not in the job." was said twice).
        let mut seen = Vec::new();
        for m in report.errors.iter().map(|i| i.message.as_str()) {
            if !seen.contains(&m) {
                seen.push(m);
            }
        }
        let reason = seen.into_iter().take(2).collect::<Vec<_>>().join("; ");
        return Err(format!(
            "its layout does not match this pattern and fabric ({reason})"
        ));
    }
    let mut result = seed.result.clone();
    result.length = report.length;
    result.piece_area = report.piece_area;
    result.efficiency = report.efficiency;
    result.useful_piece_area = report.useful_piece_area;
    result.useful_yield = report.useful_yield;
    result.surplus_copies = report.surplus_copies;
    Ok((values, result))
}

fn plan_impl(
    order: &CutOrder,
    opts: &PlanOptions,
    ratios: &[BTreeMap<String, u32>],
    seeds: &[Seed],
    mut progress: impl FnMut(&CutPlan) -> Result<()>,
    engine: &mut NestExecutor<'_>,
    checkpoints: bool,
) -> Result<CutPlan> {
    validate_input(order, opts)?;
    // fix16c (C16-03): passes on striped fabric take whole repeats, as on the lay sheet and the floor.
    let with_stripes = PlanOptions {
        stripe_repeat_mm: beta_marker_core::rules::stripe_repeat_mm(&order.job),
        ..opts.clone()
    };
    let opts = &with_stripes;
    if ratios.is_empty() {
        let n = order.quantities.values().filter(|q| **q > 0).count();
        ensure!(
            opts.max_refinements >= n && opts.max_candidates >= n,
            "Automatic candidate/refinement limits must cover all ordered sizes."
        );
    }
    let started = Instant::now();
    let mut sizes: Vec<_> = order
        .quantities
        .iter()
        .filter(|(_, q)| **q > 0)
        .map(|(s, _)| s.clone())
        .collect();
    let size_job = Job {
        order: Some(Order {
            sizes: sizes.iter().map(|s| (s.clone(), 1)).collect(),
        }),
        ..Default::default()
    };
    sizes = beta_marker_core::rules::bundle_sizes(&size_job)
        .into_iter()
        .flatten()
        .collect();
    let required: Vec<_> = sizes.iter().map(|s| order.quantities[s]).collect();
    let upper: Vec<_> = required
        .iter()
        .map(|q| (f64::from(*q) * (1.0 + order.overcut_pct / 100.0)).floor() as u32)
        .collect();
    let mut warnings = Vec::new();
    if sizes.is_empty() {
        return Ok(assemble(order, opts, &sizes, &[], &[], true, warnings));
    }
    let (mut candidates, pruned) = if ratios.is_empty() {
        generate(order, opts, &sizes, &upper)?
    } else {
        let mut rows = BTreeMap::new();
        for ratio in ratios {
            ensure!(
                ratio.values().map(|n| u64::from(*n)).sum::<u64>() > 0
                    && ratio.values().map(|n| u64::from(*n)).sum::<u64>()
                        <= u64::from(order.max_garments_per_marker),
                "Ratio must contain between 1 and max_garments_per_marker garments."
            );
            ensure!(
                ratio.iter().all(|(s, n)| *n == 0 || sizes.contains(s)),
                "Ratio refers to an unordered size."
            );
            let values: Vec<u32> = sizes
                .iter()
                .map(|s| ratio.get(s).copied().unwrap_or(0))
                .collect();
            ensure!(
                values.iter().zip(&upper).all(|(n, cap)| n <= cap),
                "Ratio exceeds the order quantity limit."
            );
            let mut job = order.job.clone();
            job.order = Some(Order {
                sizes: ratio.clone(),
            });
            let effective = beta_marker_core::rules::effective_job(&job);
            let area: f64 = beta_marker_core::demands(&effective)
                .iter()
                .map(|d| {
                    beta_marker_core::geometry::area(&effective.pieces[d.piece_index].outline)
                        * f64::from(d.count)
                })
                .sum();
            rows.insert(
                values.clone(),
                Candidate {
                    ratio: values,
                    length: area / (job.fabric.width * opts.estimated_efficiency),
                    result: None,
                    approved: false,
                },
            );
        }
        (rows.into_values().collect(), false)
    };
    if pruned {
        // fix14a (C14-43): one plain line (the same words for both search limits, shown once).
        warnings.push(SEARCH_LIMIT_NOTE.into());
    }
    // Measured seeds (approved markers) join the table before any engine call.
    let mut seeded = Vec::new();
    for seed in seeds {
        match seed_row(order, &sizes, &upper, seed) {
            Ok((values, result)) => {
                let i = match candidates.iter().position(|c| c.ratio == values) {
                    Some(i) => i,
                    None => {
                        candidates.push(Candidate {
                            length: estimated_length(order, opts, &ratio_map(&sizes, &values)),
                            ratio: values,
                            result: None,
                            approved: false,
                        });
                        candidates.len() - 1
                    }
                };
                seeded.push((i, result));
            }
            Err(reason) => {
                // fix16a (C16-15): the ratio in words ("S 1 M 1 L 1"), not JSON.
                warnings.push(format!(
                    "The approved marker with sizes {} was not used: {reason}.",
                    ratio_words(&seed.ratio)
                ))
            }
        }
    }
    let initial_lengths: Vec<_> = candidates.iter().map(|c| c.length).collect();
    let mut attempted = vec![false; candidates.len()];
    // C12-24: an approved marker that cuts the order exactly (same garments of every size, no
    // overcut) is the plan; nesting other ratios cannot cut the same garments with it and only
    // costs minutes.
    let exact_seed = !opts.search_beyond_exact_cover
        && seeded.iter().any(|(i, _)| {
            let ratio = &candidates[*i].ratio;
            let mut passes = None;
            ratio.iter().zip(&required).all(|(r, q)| match (*r, *q) {
                (0, 0) => true,
                (0, _) | (_, 0) => false,
                (r, q) if q % r == 0 => *passes.get_or_insert(q / r) == q / r,
                _ => false,
            }) && passes.is_some()
        });
    if exact_seed {
        warnings
            .push("The approved marker cuts the order exactly; no other ratio was nested.".into());
    }
    for (i, result) in seeded {
        attempted[i] = true;
        candidates[i].length = result.length;
        candidates[i].result = Some(result);
        candidates[i].approved = true;
    }
    // Single-size markers provide a feasible repair route before mixed ratios are tried.
    let mut pending: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| c.ratio.iter().sum::<u32>() == 1)
        .map(|(i, _)| i)
        .collect();
    // Include the ratio closest to the complete order before estimated-table repair.
    if !candidates.is_empty() && !pending.contains(&0) {
        pending.push(0);
    }
    let mut evaluations = 0;
    while !exact_seed && evaluations < opts.max_refinements {
        if pending.is_empty() {
            // int13: an unmeasured ratio whose estimates (first and calibrated) are both too
            // long for the table is not chosen for the next nest.
            let mut fitting = candidates.clone();
            for (k, c) in fitting.iter_mut().enumerate() {
                if !attempted[k] && !may_fit(order, c.length.min(initial_lengths[k])) {
                    c.length = f64::INFINITY;
                }
            }
            let estimated = optimizer::solve(&fitting, &required, &upper, order.max_passes(), opts);
            pending = estimated
                .actions
                .iter()
                .map(|(i, _)| *i)
                .filter(|i| !attempted[*i])
                .collect();
            pending.sort_unstable();
            pending.dedup();
            if pending.is_empty() {
                // Explore the next untried ratio that may fit the table (int13).
                if let Some(i) = (0..candidates.len()).find(|&k| {
                    !attempted[k] && may_fit(order, candidates[k].length.min(initial_lengths[k]))
                }) {
                    pending.push(i);
                } else {
                    break;
                }
            }
        }
        let i = pending.remove(0);
        if attempted[i] {
            continue;
        }
        attempted[i] = true;
        evaluations += 1;
        let mut job = order.job.clone();
        job.order = Some(Order {
            sizes: ratio_map(&sizes, &candidates[i].ratio),
        });
        let outcome = (|| -> Result<MarkerResult> {
            for p in &job.pieces {
                let m = beta_marker_core::rules::multiplier(&job, p);
                ensure!(
                    p.quantity.checked_mul(m).is_some()
                        && p.mirror_quantity.checked_mul(m).is_some(),
                    "piece count overflow: {}",
                    p.id
                );
            }
            let mut result = engine(
                &job,
                &beta_marker_nest::NestOptions {
                    time_limit_s: opts.time_per_marker_s,
                    workers: Some(2),
                    seed: Some(opts.seed.wrapping_add(i as u64)),
                    ..Default::default()
                },
            )?;
            ensure!(
                result.length.is_finite() && result.length > 0.0 && result.efficiency.is_finite(),
                "invalid marker metrics"
            );
            let report = beta_marker_core::validate(&job, &result);
            ensure!(report.ok, "marker failed independent validation");
            result.length = report.length;
            result.piece_area = report.piece_area;
            result.efficiency = report.efficiency;
            result.useful_piece_area = report.useful_piece_area;
            result.useful_yield = report.useful_yield;
            result.surplus_copies = report.surplus_copies;
            result
                .warnings
                .extend(report.warnings.into_iter().map(|w| w.message));
            Ok(result)
        })();
        match outcome {
            Ok(result) => {
                candidates[i].length = result.length;
                candidates[i].result = Some(result);
                // Keep unmeasured ratios on the same efficiency scale as real short
                // nests. Otherwise an optimistic/pessimistic initial guess changes
                // which ratios receive the limited refinement budget.
                let mut factors: Vec<_> = candidates
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.result.is_some())
                    .map(|(k, c)| c.length / initial_lengths[k])
                    .collect();
                factors.sort_by(f64::total_cmp);
                let factor = factors[factors.len() / 2];
                // int13: with a table limit, calibrate by garment count. One garment wastes
                // much more width than a mixed marker, so one factor from the single-size
                // repair nests made every mixed ratio look as wasteful, and the short table
                // plan kept one garment per marker. (Without a limit the plan is unchanged.)
                let by_count = order
                    .job
                    .fabric
                    .max_length
                    .is_some()
                    .then(|| class_factors(&candidates, &initial_lengths));
                for (k, c) in candidates
                    .iter_mut()
                    .enumerate()
                    .filter(|(k, _)| !attempted[*k])
                {
                    let f = by_count
                        .as_ref()
                        .map_or(factor, |s| quality::correction(c.ratio.iter().sum(), s));
                    c.length = initial_lengths[k] * f;
                }
            }
            Err(e) => {
                candidates[i].length = f64::INFINITY;
                warnings.push(format!(
                    "Ratio {:?} unavailable: {e:#}",
                    job.order.map(|o| o.sizes).unwrap_or_default()
                ));
            }
        }
        if checkpoints {
            let measured: Vec<_> = candidates
                .iter()
                .filter(|c| c.result.is_some())
                .cloned()
                .collect();
            let checkpoint =
                optimizer::solve(&measured, &required, &upper, order.max_passes(), opts);
            let mut partial = assemble(
                order,
                opts,
                &sizes,
                &measured,
                &checkpoint.actions,
                false,
                warnings.clone(),
            );
            partial.markers_evaluated = evaluations;
            partial.runtime_s = started.elapsed().as_secs_f64();
            progress(&partial)?;
        }
    }
    let mut measured: Vec<_> = candidates
        .into_iter()
        .filter(|c| c.result.is_some())
        .collect();
    // An exact approved-marker cover needs no calibration probes or final nests (C12-24).
    let solution = if exact_seed {
        optimizer::solve(&measured, &required, &upper, order.max_passes(), opts)
    } else {
        quality::select(
            order,
            opts,
            &sizes,
            &mut measured,
            (&required, &upper),
            &mut warnings,
            engine,
        )?
    };
    // fix13a (C13-08): leave out a new marker that saves too little fabric.
    let solution = optimizer::drop_small_markers(
        &measured,
        &required,
        &upper,
        order.max_passes(),
        opts,
        solution,
        |i| ratio_words(&ratio_map(&sizes, &measured[i].ratio)),
        &mut warnings,
    );
    if !solution.exhausted {
        warnings.push(SEARCH_LIMIT_NOTE.into());
    }
    warnings.push(format!("Evaluated {evaluations} real markers. Fabric optimality across unevaluated ratios is not guaranteed."));
    let mut plan = assemble(
        order,
        opts,
        &sizes,
        &measured,
        &solution.actions,
        solution.exhausted,
        warnings,
    );
    plan.optimal_for_evaluated_markers &= opts.final_time_s == 0.0;
    plan.markers_evaluated = evaluations;
    plan.runtime_s = started.elapsed().as_secs_f64();
    progress(&plan)?;
    Ok(plan)
}

/// Median measured/estimated length per garment count, for [`quality::correction`].
fn class_factors(candidates: &[Candidate], initial: &[f64]) -> Vec<(u32, f64)> {
    let mut by: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
    for (k, c) in candidates.iter().enumerate() {
        if c.result.is_some() && initial[k] > 0.0 && c.length.is_finite() {
            by.entry(c.ratio.iter().sum())
                .or_default()
                .push(c.length / initial[k]);
        }
    }
    by.into_iter()
        .map(|(n, mut v)| {
            v.sort_by(f64::total_cmp);
            (n, v[v.len() / 2])
        })
        .collect()
}

fn assemble(
    order: &CutOrder,
    opts: &PlanOptions,
    sizes: &[String],
    candidates: &[Candidate],
    actions: &[(usize, u32)],
    exhausted: bool,
    warnings: Vec<String>,
) -> CutPlan {
    let mut out = CutPlan {
        format: CUT_PLAN_FORMAT.into(),
        order_name: order.name.clone(),
        options: opts.clone(),
        ordered: order.quantities.clone(),
        planned: order.quantities.keys().map(|s| (s.clone(), 0)).collect(),
        optimal_for_evaluated_markers: exhausted,
        warnings,
        ..Default::default()
    };
    for &(i, passes) in actions {
        let c = &candidates[i];
        for (s, n) in ratio_map(sizes, &c.ratio) {
            *out.planned.entry(s).or_default() += n * passes;
        }
        let fabric_m = opts.pass_mm(c.length) * f64::from(passes) / 1000.0;
        out.total_fabric_m += fabric_m;
        if let Some(result) = &c.result {
            for w in &result.warnings {
                if !out.warnings.contains(w) {
                    out.warnings.push(w.clone());
                }
            }
        }
        out.lays.push(Lay {
            ratio: ratio_map(sizes, &c.ratio),
            plies: passes * order.plies_per_pass(),
            passes,
            marker_length_mm: c.length,
            efficiency: c.result.as_ref().map_or(0.0, |r| r.efficiency),
            fabric_m,
            result: c.result.clone(),
        });
    }
    for (s, q) in &order.quantities {
        let p = out.planned[s];
        if p < *q {
            out.shortfall.insert(s.clone(), q - p);
        }
        if p > *q {
            out.overcut.insert(s.clone(), p - q);
        }
    }
    out.complete = out.shortfall.is_empty();
    out.optimal_for_evaluated_markers &= out.complete;
    if !out.complete {
        out.warnings.push("Order could not be completed with the validated markers and search budget. Review shortfall; infeasibility is not proven unless the evaluated-table search exhausted all states.".into());
    }
    out.objective_m = out.total_fabric_m + opts.lay_cost_m * out.lays.len() as f64;
    out
}

/// Re-nest the distinct ratios of a feasible short plan, keeping every valid
/// incumbent, then recompute integer lays from actual final lengths.
pub fn refine_plan_with_progress(
    order: &CutOrder,
    opts: &PlanOptions,
    incumbent: &CutPlan,
    progress: impl FnMut(&CutPlan) -> Result<()>,
) -> Result<CutPlan> {
    refine_plan_with_engine(order, opts, incumbent, progress, &mut quality::checked_nest)
}

/// Refine a feasible plan using an application-owned bounded nesting executor.
pub fn refine_plan_with_engine(
    order: &CutOrder,
    opts: &PlanOptions,
    incumbent: &CutPlan,
    mut progress: impl FnMut(&CutPlan) -> Result<()>,
    engine: &mut NestExecutor<'_>,
) -> Result<CutPlan> {
    validate_input(order, opts)?;
    let with_stripes = PlanOptions {
        stripe_repeat_mm: beta_marker_core::rules::stripe_repeat_mm(&order.job),
        ..opts.clone()
    };
    let opts = &with_stripes;
    ensure!(
        incumbent.complete && incumbent.ordered == order.quantities,
        "Final refinement needs a complete plan for the same order."
    );
    let started = Instant::now();
    let mut sizes: Vec<_> = order
        .quantities
        .iter()
        .filter(|(_, q)| **q > 0)
        .map(|(s, _)| s.clone())
        .collect();
    sizes.sort_by(|a, b| {
        let a = beta_marker_core::rules::size_order_key(a);
        let b = beta_marker_core::rules::size_order_key(b);
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2))
    });
    let required: Vec<_> = sizes.iter().map(|s| order.quantities[s]).collect();
    let upper: Vec<_> = required
        .iter()
        .map(|q| (f64::from(*q) * (1.0 + order.overcut_pct / 100.0)).floor() as u32)
        .collect();
    let mut unique = BTreeMap::new();
    for lay in &incumbent.lays {
        let result = lay
            .result
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Incumbent lay has no marker."))?;
        let mut job = order.job.clone();
        job.order = Some(Order {
            sizes: lay.ratio.clone(),
        });
        let report = beta_marker_core::validate(&job, result);
        ensure!(
            report.ok,
            "Incumbent failed independent validation: {:?}",
            report.errors
        );
        let ratio: Vec<_> = sizes
            .iter()
            .map(|s| lay.ratio.get(s).copied().unwrap_or(0))
            .collect();
        unique.entry(ratio.clone()).or_insert(Candidate {
            ratio,
            length: report.length,
            result: Some(result.clone()),
            approved: false,
        });
    }
    let mut measured: Vec<_> = unique.into_values().collect();
    let mut warnings = incumbent.warnings.clone();
    // Each selected ratio is refined once. Publish checked progress between
    // calls so cancellation never discards earlier improvements.
    for c in &mut measured {
        if opts.final_time_s > 0.0
            && let Err(e) = quality::refine(order, opts, &sizes, c, opts.final_time_s, engine)
        {
            warnings.push(format!("Final ratio kept its validated incumbent: {e:#}"));
        }
        let mut partial = incumbent.clone();
        for lay in &mut partial.lays {
            if lay.ratio == ratio_map(&sizes, &c.ratio) {
                lay.marker_length_mm = c.length;
                lay.result = c.result.clone();
                lay.efficiency = c.result.as_ref().map_or(0.0, |r| r.efficiency);
                lay.fabric_m = opts.pass_mm(c.length) * f64::from(lay.passes) / 1000.0;
            }
        }
        partial.total_fabric_m = partial.lays.iter().map(|l| l.fabric_m).sum();
        partial.objective_m = partial.total_fabric_m + opts.lay_cost_m * partial.lays.len() as f64;
        progress(&partial)?;
    }
    let solution = optimizer::solve(&measured, &required, &upper, order.max_passes(), opts);
    let mut out = assemble(
        order,
        opts,
        &sizes,
        &measured,
        &solution.actions,
        false,
        warnings,
    );
    // Preserve original feasible ply actions if a bounded integer re-search
    // misses them. Re-price their updated physical markers too.
    let original: Vec<_> = incumbent
        .lays
        .iter()
        .map(|lay| {
            let ratio: Vec<_> = sizes
                .iter()
                .map(|s| lay.ratio.get(s).copied().unwrap_or(0))
                .collect();
            measured
                .iter()
                .position(|c| c.ratio == ratio)
                .map(|i| (i, lay.passes))
                .ok_or_else(|| anyhow::anyhow!("Missing incumbent ratio"))
        })
        .collect::<Result<_>>()?;
    let retained = assemble(
        order,
        opts,
        &sizes,
        &measured,
        &original,
        false,
        out.warnings.clone(),
    );
    if retained.complete && (!out.complete || retained.objective_m < out.objective_m) {
        out = retained;
    }
    out.runtime_s = started.elapsed().as_secs_f64();
    out.markers_evaluated = measured.len();
    progress(&out)?;
    Ok(out)
}
