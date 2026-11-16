//! Native wall-time portfolios over the unchanged packing algorithms.
use crate::{ConstructionOrder, Instant, NestOptions, NestProgress, SearchTuning};
use anyhow::{Result, ensure};
use beta_marker_core::{Job, MarkerResult, SearchMetadata};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    ops::Deref,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum QualityPreset {
    #[default]
    Quick,
    Production,
    Overnight,
}
impl QualityPreset {
    pub fn seconds(self) -> f64 {
        match self {
            Self::Quick => 30.,
            Self::Production => 120.,
            Self::Overnight => 900.,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Production => "production",
            Self::Overnight => "overnight",
        }
    }
}
impl std::str::FromStr for QualityPreset {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s {
            "quick" => Ok(Self::Quick),
            "production" => Ok(Self::Production),
            "overnight" => Ok(Self::Overnight),
            _ => Err("Use quick, production or overnight".into()),
        }
    }
}

/// The native HTTP options accept the same additive preset/cores fields as WASM.
/// Existing Rust NestOptions callers keep the legacy engine and explicit runs.
#[derive(Clone, Debug, Serialize)]
pub struct ProductionOptions {
    #[serde(flatten)]
    pub nest: NestOptions,
    pub cores: Option<usize>,
    pub preset: QualityPreset,
    /// Measurement override of the CPU allocation; `None` uses the default plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portfolio: Option<PortfolioPlan>,
}
impl Default for ProductionOptions {
    fn default() -> Self {
        Self {
            nest: NestOptions {
                time_limit_s: 30.,
                ..Default::default()
            },
            cores: None,
            preset: QualityPreset::Quick,
            portfolio: None,
        }
    }
}
impl Deref for ProductionOptions {
    type Target = NestOptions;
    fn deref(&self) -> &Self::Target {
        &self.nest
    }
}
impl<'de> Deserialize<'de> for ProductionOptions {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        use serde::de::Error;
        let mut value = serde_json::Value::deserialize(deserializer)?;
        let preset = value
            .get("preset")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(D::Error::custom)?
            .unwrap_or_default();
        let cores = value
            .get("cores")
            .cloned()
            .map(serde_json::from_value::<Option<usize>>)
            .transpose()
            .map_err(D::Error::custom)?
            .flatten();
        let preset: QualityPreset = preset;
        let object = value
            .as_object_mut()
            .ok_or_else(|| D::Error::custom("Search options must be an object"))?;
        let portfolio = object
            .remove("portfolio")
            .filter(|v| !v.is_null())
            .map(serde_json::from_value)
            .transpose()
            .map_err(D::Error::custom)?;
        object
            .entry("time_limit_s")
            .or_insert_with(|| serde_json::json!(preset.seconds()));
        let nest = serde_json::from_value(value).map_err(D::Error::custom)?;
        Ok(Self {
            nest,
            cores,
            preset,
            portfolio,
        })
    }
}

pub fn default_cores() -> usize {
    available_cores().saturating_sub(1).max(1)
}
fn available_cores() -> usize {
    num_cpus::get_physical()
        .max(1)
        .min(std::thread::available_parallelism().map_or(1, usize::from))
}
impl ProductionOptions {
    /// The explicit plan, or [`PortfolioPlan::recommended`].
    pub fn plan(&self) -> PortfolioPlan {
        self.portfolio
            .clone()
            .unwrap_or_else(PortfolioPlan::recommended)
    }
    pub fn metadata(&self) -> Result<SearchMetadata> {
        ensure!(
            self.time_limit_s.is_finite() && (0.001..=86400.).contains(&self.time_limit_s),
            "Time limit must be between 0.001 and 86400 seconds"
        );
        ensure!(
            self.cores.is_none_or(|n| (1..=256).contains(&n)),
            "Cores must be between 1 and 256"
        );
        let cores = self
            .cores
            .unwrap_or_else(default_cores)
            .min(available_cores());
        Ok(SearchMetadata {
            preset: self.preset.name().into(),
            time_limit_s: self.time_limit_s,
            cores,
        })
    }
}

/// Core engine adapter for hosts without additional matching rules.
pub fn tuned(
    job: &Job,
    options: &NestOptions,
    tuning: &SearchTuning,
    progress: &mut dyn FnMut(NestProgress),
) -> Result<MarkerResult> {
    crate::tuning::nest_with_tuning_and_progress(job, options, tuning, progress)
}

/// How one CPU budget is divided between independent searches.
///
/// Search 0 is the anchor: it uses the base seed and source construction
/// order, like a one-core search, and is never restarted. Other searches use
/// derived seeds and rotate construction orders. All fields are optional in
/// JSON; omitted fields keep [`PortfolioPlan::default`], the plain 0.9
/// allocation without pruning. Options without a plan use
/// [`PortfolioPlan::recommended`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct PortfolioPlan {
    /// Sparrow separator threads of the anchor search.
    pub anchor_threads: usize,
    /// Sparrow separator threads of every other search.
    pub threads: usize,
    /// Upper bound on concurrent searches; 0 uses the whole CPU budget.
    pub max_searches: usize,
    /// Searches started before the first checked marker; 0 starts all at once.
    pub staged_start: usize,
    /// Fractions of the allowance at which lagging searches restart from the
    /// checked incumbent with a fresh seed.
    pub restart_at: Vec<f64>,
    /// A search lags when its best is longer than the incumbent by more than
    /// this fraction (0.0 restarts every non-anchor search that is not the best).
    pub restart_gap: f64,
    /// Vary Sparrow sampling and compression settings across helper searches.
    pub diverse: bool,
    /// Fractions of the allowance at which the weakest helper searches stop
    /// for good, leaving their CPU to the stronger ones.
    pub prune_at: Vec<f64>,
    /// Share of running helper searches kept at each prune point.
    pub prune_keep: f64,
    /// Prune only jobs with at least this many placements (piece copies).
    pub prune_min_pieces: usize,
}

impl Default for PortfolioPlan {
    fn default() -> Self {
        Self {
            anchor_threads: 1,
            threads: 1,
            max_searches: 0,
            staged_start: 0,
            restart_at: Vec::new(),
            restart_gap: 0.0,
            diverse: false,
            prune_at: Vec::new(),
            prune_keep: 0.5,
            prune_min_pieces: 0,
        }
    }
}

impl PortfolioPlan {
    /// Default schedule, chosen from the round 1.0 study
    /// (`bench/results/2026-11-06-nest10-workers.md`): every core starts a
    /// search. On dense jobs (more than 150 placements) the weaker half of
    /// the helper searches stops at 20% and 40% of the allowance, so the
    /// anchor and the best helpers finish on free cores. Smaller jobs keep
    /// every search: their early ranking did not predict the final one.
    pub fn recommended() -> Self {
        Self {
            prune_at: vec![0.2, 0.4],
            prune_keep: 0.5,
            prune_min_pieces: 151,
            ..Self::default()
        }
    }

    fn check(&self) -> Result<()> {
        ensure!(
            (1..=64).contains(&self.anchor_threads) && (1..=64).contains(&self.threads),
            "Separator threads must be between 1 and 64"
        );
        ensure!(
            self.restart_at
                .iter()
                .all(|f| f.is_finite() && *f > 0. && *f < 1.)
                && self.restart_at.windows(2).all(|w| w[0] < w[1]),
            "Restart points must increase strictly between 0 and 1"
        );
        ensure!(
            self.restart_gap.is_finite() && self.restart_gap >= 0.,
            "Restart gap must be finite and not negative"
        );
        ensure!(
            self.prune_at
                .iter()
                .all(|f| f.is_finite() && *f > 0. && *f < 1.)
                && self.prune_at.windows(2).all(|w| w[0] < w[1])
                && self.prune_keep.is_finite()
                && (0.0..=1.0).contains(&self.prune_keep),
            "Prune points must increase strictly between 0 and 1; keep a share from 0 to 1"
        );
        Ok(())
    }

    /// Separator threads for each concurrent search under a CPU budget.
    pub fn layout(&self, cores: usize) -> Vec<usize> {
        let cores = cores.max(1);
        let anchor = self.anchor_threads.clamp(1, cores);
        let mut layout = vec![anchor];
        let mut left = cores - anchor;
        while left >= self.threads && (self.max_searches == 0 || layout.len() < self.max_searches) {
            layout.push(self.threads);
            left -= self.threads;
        }
        layout
    }

    fn tuning(&self, index: usize, generation: usize) -> SearchTuning {
        let mut tuning = SearchTuning {
            construction_order: match index % 3 {
                1 => ConstructionOrder::Reverse,
                2 => ConstructionOrder::Shuffle,
                _ => ConstructionOrder::Input,
            },
            ..Default::default()
        };
        if self.diverse && index > 0 {
            match (index + generation) % 4 {
                1 => tuning.compression_share = 0.35,
                2 => tuning.pool_stddev = 0.5,
                3 => {
                    tuning.container_samples = 80;
                    tuning.focused_samples = 40;
                }
                _ => {}
            }
        }
        tuning
    }
}

/// Coordinator record for benchmarks. Times are seconds since entry.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PortfolioTrace {
    /// Separator threads of each search.
    pub layout: Vec<usize>,
    pub events: Vec<TraceEvent>,
    /// Candidates checked by the coordinator and the time spent checking.
    pub validations: usize,
    pub validation_s: f64,
    pub first_valid_s: Option<f64>,
    pub restarts: usize,
    pub late_starts: usize,
    pub pruned: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct TraceEvent {
    pub search: usize,
    pub generation: usize,
    pub seconds: f64,
    pub length: Option<f64>,
    /// start, improve, done, failed, restart or prune.
    pub kind: &'static str,
}

fn search_seed(seed: u64, index: usize, generation: usize) -> u64 {
    seed.wrapping_add((index as u64).wrapping_mul(2_654_435_761))
        .wrapping_add((generation as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        & ((1_u64 << 53) - 1)
}

/// All callbacks run on the caller's thread. Every search has its own RNG and
/// Sparrow separator threads, as set by the portfolio plan. Stop is cooperative:
/// construction/current geometry operations and final checks may add overhead.
/// A completed valid incumbent is never discarded on Stop.
pub fn nest_with_engine(
    job: &Job,
    options: &ProductionOptions,
    cancel: &Arc<AtomicBool>,
    progress: impl FnMut(NestProgress),
    engine: impl Fn(
        &Job,
        &NestOptions,
        &SearchTuning,
        &mut dyn FnMut(NestProgress),
    ) -> Result<MarkerResult>
    + Sync,
) -> Result<MarkerResult> {
    nest_with_engine_traced(
        job,
        options,
        cancel,
        progress,
        engine,
        &mut PortfolioTrace::default(),
    )
}

struct Slot {
    generation: usize,
    best: f64,
    stop: Arc<AtomicBool>,
    running: bool,
    restart: bool,
}

enum Event {
    Progress(usize, MarkerResult),
    Done(usize, Result<MarkerResult>),
}

/// [`nest_with_engine`] with a coordinator record for measurements.
pub fn nest_with_engine_traced(
    job: &Job,
    options: &ProductionOptions,
    cancel: &Arc<AtomicBool>,
    mut progress: impl FnMut(NestProgress),
    engine: impl Fn(
        &Job,
        &NestOptions,
        &SearchTuning,
        &mut dyn FnMut(NestProgress),
    ) -> Result<MarkerResult>
    + Sync,
    trace: &mut PortfolioTrace,
) -> Result<MarkerResult> {
    let started = Instant::now();
    let metadata = options.metadata()?;
    let plan = options.plan();
    plan.check()?;
    crate::safety::check_input(job)?;
    ensure!(beta_marker_core::check_job(job).is_empty(), "Invalid job");
    ensure!(
        !cancel.load(Ordering::Relaxed),
        "Search cancelled before a complete marker was available"
    );
    let budget = options.time_limit_s;
    let deadline = started + Duration::try_from_secs_f64(budget)?;
    let seed = options.seed.unwrap_or_else(rand::random);
    let layout = plan.layout(metadata.cores);
    trace.layout = layout.clone();
    let placements = beta_marker_core::demands(job)
        .iter()
        .map(|d| d.count as usize)
        .sum::<usize>();
    let prune_points: &[f64] = if placements >= plan.prune_min_pieces {
        &plan.prune_at
    } else {
        &[]
    };
    let elapsed = || started.elapsed().as_secs_f64();
    // Unbounded: a slow check must never block a search thread.
    let (send, receive) = mpsc::channel::<Event>();
    let mut slots = layout
        .iter()
        .map(|_| Slot {
            generation: 0,
            best: f64::INFINITY,
            stop: Arc::new(AtomicBool::new(false)),
            running: false,
            restart: false,
        })
        .collect::<Vec<_>>();
    let mut best: Option<MarkerResult> = None;
    let mut failures = Vec::new();
    struct CancelOnPanic(Arc<AtomicBool>);
    impl Drop for CancelOnPanic {
        fn drop(&mut self) {
            if std::thread::panicking() {
                self.0.store(true, Ordering::Relaxed);
            }
        }
    }
    std::thread::scope(|scope| {
        let _panic_guard = CancelOnPanic(Arc::clone(cancel));
        let engine = &engine;
        let layout = &layout;
        let plan = &plan;
        let send = &send;
        let start = |index: usize,
                     slots: &mut [Slot],
                     trace: &mut PortfolioTrace,
                     late: bool,
                     warm: Option<MarkerResult>| {
            let slot = &mut slots[index];
            slot.stop = Arc::new(AtomicBool::new(false));
            slot.running = true;
            slot.restart = false;
            let generation = slot.generation;
            let send = send.clone();
            let control = crate::control::Control {
                cancel: Arc::clone(cancel),
                deadline,
                local: Some(Arc::clone(&slot.stop)),
            };
            let mut run = options.nest.clone();
            run.runs = 1;
            run.workers = Some(layout[index]);
            run.seed = Some(search_seed(seed, index, generation));
            if late {
                // Late searches split only the remaining time between phases.
                run.time_limit_s = deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .max(0.001);
            }
            if warm.is_some() {
                run.warm_start = warm;
            }
            let tuning = plan.tuning(index, generation);
            scope.spawn(move || {
                let result = crate::control::with_control(control, || {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        engine(job, &run, &tuning, &mut |mut event| {
                            event.result.seed = run.seed;
                            let _ = send.send(Event::Progress(index, event.result));
                        })
                    }))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Search worker panicked")))
                });
                let result = result.map(|mut result| {
                    result.seed = run.seed;
                    result
                });
                let _ = send.send(Event::Done(index, result));
            });
            trace.events.push(TraceEvent {
                search: index,
                generation,
                seconds: started.elapsed().as_secs_f64(),
                length: None,
                kind: "start",
            });
        };
        let first_wave = match plan.staged_start {
            0 => layout.len(),
            n => n.min(layout.len()),
        };
        let mut running = 0;
        for index in 0..first_wave {
            start(index, &mut slots, trace, false, None);
            running += 1;
        }
        let mut started_count = first_wave;
        let mut checkpoint = 0;
        let mut prune = 0;
        let stopping = || cancel.load(Ordering::Relaxed) || Instant::now() >= deadline;
        loop {
            // Staged searches join after the first checked marker, after a
            // quarter of the allowance, or when every early search has ended.
            if started_count < layout.len()
                && !stopping()
                && (best.is_some() || running == 0 || elapsed() >= budget * 0.25)
            {
                for index in started_count..layout.len() {
                    start(index, &mut slots, trace, true, None);
                    trace.late_starts += 1;
                    running += 1;
                }
                started_count = layout.len();
            }
            if running == 0 {
                break;
            }
            let first = match receive.recv_timeout(Duration::from_millis(200)) {
                Ok(event) => Some(event),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            let mut candidates = Vec::new();
            for event in first.into_iter().chain(receive.try_iter()) {
                let (index, outcome, done) = match event {
                    Event::Progress(index, result) => (index, Ok(result), false),
                    Event::Done(index, result) => (index, result, true),
                };
                let slot = &mut slots[index];
                let (length, kind) = match outcome {
                    Ok(result) => {
                        slot.best = slot.best.min(result.length);
                        let length = result.length;
                        candidates.push(result);
                        (Some(length), if done { "done" } else { "improve" })
                    }
                    Err(error) => {
                        failures.push(error.to_string());
                        (None, "failed")
                    }
                };
                trace.events.push(TraceEvent {
                    search: index,
                    generation: slot.generation,
                    seconds: elapsed(),
                    length,
                    kind,
                });
                if done {
                    slot.running = false;
                    running -= 1;
                }
            }
            // Check only the shortest new candidate; a rejected one falls back
            // to the next shortest.
            candidates.sort_by(|a, b| a.length.total_cmp(&b.length));
            for candidate in candidates {
                if best
                    .as_ref()
                    .is_some_and(|old| old.length <= candidate.length)
                {
                    break;
                }
                let checking = Instant::now();
                let ok = beta_marker_core::validate(job, &candidate).ok;
                trace.validations += 1;
                trace.validation_s += checking.elapsed().as_secs_f64();
                if !ok {
                    failures.push("Independent validation rejected a candidate".into());
                    continue;
                }
                let mut candidate = candidate;
                candidate.search = Some(metadata.clone());
                candidate.runtime_s = elapsed();
                trace.first_valid_s.get_or_insert(candidate.runtime_s);
                best = Some(candidate.clone());
                progress(NestProgress {
                    seconds: candidate.runtime_s,
                    length: candidate.length,
                    result: candidate,
                });
                break;
            }
            // Restart finished lagging searches from the checked incumbent.
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .as_secs_f64();
            for index in 1..slots.len() {
                if !slots[index].restart || slots[index].running {
                    continue;
                }
                slots[index].restart = false;
                if stopping() || remaining < (budget * 0.05).max(1.) || best.is_none() {
                    continue;
                }
                slots[index].generation += 1;
                trace.restarts += 1;
                start(index, &mut slots, trace, true, best.clone());
                running += 1;
            }
            if let (Some(&point), Some(incumbent)) = (plan.restart_at.get(checkpoint), &best)
                && elapsed() >= point * budget
            {
                checkpoint += 1;
                let limit = incumbent.length * (1. + plan.restart_gap);
                for (index, slot) in slots.iter_mut().enumerate().skip(1) {
                    if slot.running && slot.best > limit {
                        slot.stop.store(true, Ordering::Relaxed);
                        slot.restart = true;
                        trace.events.push(TraceEvent {
                            search: index,
                            generation: slot.generation,
                            seconds: elapsed(),
                            length: slot.best.is_finite().then_some(slot.best),
                            kind: "restart",
                        });
                    }
                }
            }
            if let Some(&point) = prune_points.get(prune)
                && elapsed() >= point * budget
            {
                prune += 1;
                let mut helpers = (1..slots.len())
                    .filter(|&i| slots[i].running && !slots[i].restart)
                    .collect::<Vec<_>>();
                helpers.sort_by(|&a, &b| slots[a].best.total_cmp(&slots[b].best));
                let keep = (helpers.len() as f64 * plan.prune_keep).ceil() as usize;
                // Ties with the last kept search carry no ranking information.
                let cut = helpers.get(keep.max(1) - 1).map(|&i| slots[i].best);
                let doomed = helpers
                    .iter()
                    .skip(keep)
                    .copied()
                    .filter(|&i| cut.is_some_and(|cut| slots[i].best > cut))
                    .collect::<Vec<_>>();
                for &index in &doomed {
                    let slot = &mut slots[index];
                    slot.stop.store(true, Ordering::Relaxed);
                    trace.events.push(TraceEvent {
                        search: index,
                        generation: slot.generation,
                        seconds: elapsed(),
                        length: slot.best.is_finite().then_some(slot.best),
                        kind: "prune",
                    });
                }
                trace.pruned += doomed.len();
            }
        }
    });
    let mut result = best.ok_or_else(|| {
        anyhow::anyhow!(
            "No complete valid marker was available: {}",
            failures.join("; ")
        )
    })?;
    result.runtime_s = started.elapsed().as_secs_f64();
    if cancel.load(Ordering::Relaxed) {
        result
            .warnings
            .push("Search stopped; best independently checked marker retained.".into());
    }
    if !failures.is_empty() {
        result.warnings.push(format!(
            "{} portfolio workers did not return a marker; best checked marker retained.",
            failures.len()
        ));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Barrier, Mutex, atomic::AtomicUsize};

    fn fixture() -> (Job, MarkerResult) {
        let job: Job = serde_json::from_value(serde_json::json!({
            "format": beta_marker_core::JOB_FORMAT, "name":"portfolio",
            "fabric":{"width":100},
            "pieces":[{"id":"panel","name":"panel","quantity":2,"outline":[[0,0],[20,0],[20,10],[0,10]]}]
        }))
        .unwrap();
        let placements = (0..2)
            .map(|copy| beta_marker_core::Placement {
                piece_id: "panel".into(),
                copy,
                translate: [0., f64::from(copy) * 20.],
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let m = beta_marker_core::compute_metrics(&job, &placements);
        let result = MarkerResult {
            search: None,
            format: beta_marker_core::RESULT_FORMAT.into(),
            job_name: job.name.clone(),
            width: 100.,
            length: m.length,
            piece_area: m.piece_area,
            efficiency: m.efficiency,
            useful_piece_area: m.useful_piece_area,
            useful_yield: m.useful_yield,
            surplus_copies: m.surplus_copies,
            engine: "test".into(),
            seed: None,
            runtime_s: 0.,
            placements,
            warnings: vec![],
        };
        assert!(beta_marker_core::validate(&job, &result).ok);
        (job, result)
    }

    #[test]
    fn preset_defaults_and_explicit_time_override_match_browser() {
        for (preset, seconds) in [("quick", 30.), ("production", 120.), ("overnight", 900.)] {
            let options: ProductionOptions =
                serde_json::from_value(serde_json::json!({"preset":preset})).unwrap();
            assert_eq!(options.time_limit_s, seconds);
            let options: ProductionOptions = serde_json::from_value(
                serde_json::json!({"preset":preset,"time_limit_s":5,"cores":1}),
            )
            .unwrap();
            assert_eq!(options.metadata().unwrap().time_limit_s, 5.);
            assert_eq!(options.metadata().unwrap().cores, 1);
        }
        assert!(
            serde_json::from_value::<ProductionOptions>(serde_json::json!({"preset":"unknown"}))
                .is_err()
        );
        let options: ProductionOptions =
            serde_json::from_value(serde_json::json!({"cores":0})).unwrap();
        assert!(options.metadata().is_err());
        assert_eq!(default_cores(), available_cores().saturating_sub(1).max(1));
    }

    #[test]
    fn workers_overlap_use_distinct_seeds_and_stop_keeps_checked_result() -> Result<()> {
        let (job, result) = fixture();
        let options = ProductionOptions {
            portfolio: None,
            cores: Some(2),
            nest: NestOptions {
                time_limit_s: 10.,
                seed: Some(7),
                ..Default::default()
            },
            ..Default::default()
        };
        let count = options.metadata()?.cores;
        let barrier = Barrier::new(count);
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let seeds = Mutex::new(Vec::new());
        let cancel = Arc::new(AtomicBool::new(false));
        let saved = nest_with_engine(
            &job,
            &options,
            &cancel,
            |p| {
                assert!(beta_marker_core::validate(&job, &p.result).ok);
                assert_eq!(p.result.search.as_ref().unwrap().cores, count);
                cancel.store(true, Ordering::Relaxed);
            },
            |_, run, _, callback| {
                peak.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                seeds.lock().unwrap().push(run.seed.unwrap());
                barrier.wait();
                callback(NestProgress {
                    seconds: 0.,
                    length: result.length,
                    result: result.clone(),
                });
                while !crate::control::cancelled(None) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                active.fetch_sub(1, Ordering::SeqCst);
                Ok(result.clone())
            },
        )?;
        assert_eq!(peak.load(Ordering::SeqCst), count);
        let mut seeds = seeds.into_inner().unwrap();
        seeds.sort();
        seeds.dedup();
        let mut expected = (0..count)
            .map(|i| 7 + i as u64 * 2_654_435_761)
            .collect::<Vec<_>>();
        expected.sort();
        assert_eq!(seeds, expected);
        assert!(beta_marker_core::validate(&job, &saved).ok);
        assert!(saved.runtime_s < 9.);
        assert!(
            !crate::control::cancelled(None),
            "worker context leaked to coordinator"
        );
        Ok(())
    }

    #[test]
    fn real_sparrow_stop_keeps_sparrow_and_validates() -> Result<()> {
        let (job, _) = fixture();
        let options = ProductionOptions {
            portfolio: None,
            cores: Some(1),
            nest: NestOptions {
                time_limit_s: 30.,
                seed: Some(1),
                ..Default::default()
            },
            ..Default::default()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let saved = nest_with_engine(
            &job,
            &options,
            &cancel,
            |_| cancel.store(true, Ordering::Relaxed),
            tuned,
        )?;
        assert!(beta_marker_core::validate(&job, &saved).ok);
        if std::thread::available_parallelism().is_ok_and(|n| n.get() >= 3) {
            assert!(saved.engine.contains("sparrow"));
        }
        assert!(saved.runtime_s < 25.);
        Ok(())
    }

    /// A valid layout `extra` millimetres longer than the fixture.
    fn longer(result: &MarkerResult, job: &Job, extra: f64) -> MarkerResult {
        let mut longer = result.clone();
        for p in &mut longer.placements {
            p.translate[0] += extra;
        }
        let m = beta_marker_core::compute_metrics(job, &longer.placements);
        longer.length = m.length;
        longer.efficiency = m.efficiency;
        longer.useful_yield = m.useful_yield;
        assert!(beta_marker_core::validate(job, &longer).ok);
        longer
    }

    /// Search index of a generation-0 or later seed for base seed 7.
    fn index_of(seed: u64, count: usize) -> (usize, usize) {
        for generation in 0..4 {
            for index in 0..count {
                if search_seed(7, index, generation) == seed {
                    return (index, generation);
                }
            }
        }
        panic!("unknown seed")
    }

    /// Each search reports `20 + 10 * index` mm, then waits for its stop.
    fn ladder(
        job: &Job,
        result: &MarkerResult,
        count: usize,
        warm: &Mutex<Vec<(usize, usize, Option<f64>)>>,
        run: &NestOptions,
        callback: &mut dyn FnMut(NestProgress),
    ) -> Result<MarkerResult> {
        let (index, generation) = index_of(run.seed.unwrap(), count);
        warm.lock()
            .unwrap()
            .push((index, generation, run.warm_start.as_ref().map(|w| w.length)));
        let mine = if generation > 0 {
            run.warm_start.clone().unwrap()
        } else {
            longer(result, job, 10. * index as f64)
        };
        callback(NestProgress {
            seconds: 0.,
            length: mine.length,
            result: mine.clone(),
        });
        while !crate::control::cancelled(None) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(mine)
    }

    fn plan_options(plan: PortfolioPlan, seconds: f64) -> ProductionOptions {
        ProductionOptions {
            portfolio: Some(plan),
            cores: Some(4),
            nest: NestOptions {
                time_limit_s: seconds,
                seed: Some(7),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn plan_layout_and_json_checks() {
        let plan = PortfolioPlan::default();
        assert_eq!(plan.layout(8), vec![1; 8]);
        assert_eq!(plan.layout(1), vec![1]);
        let deep = PortfolioPlan {
            anchor_threads: 3,
            threads: 2,
            ..Default::default()
        };
        assert_eq!(deep.layout(8), vec![3, 2, 2]);
        assert_eq!(deep.layout(2), vec![2]);
        let capped = PortfolioPlan {
            max_searches: 4,
            ..Default::default()
        };
        assert_eq!(capped.layout(8), vec![1; 4]);
        let options: ProductionOptions = serde_json::from_value(serde_json::json!({
            "cores": 2, "portfolio": {"prune_at": [0.2, 0.4], "prune_keep": 0.5}
        }))
        .unwrap();
        assert_eq!(options.plan().prune_at, vec![0.2, 0.4]);
        assert!(serde_json::to_value(&options).unwrap()["portfolio"].is_object());
        assert!(
            serde_json::from_value::<ProductionOptions>(
                serde_json::json!({"portfolio": {"prune_now": true}})
            )
            .is_err()
        );
        for bad in [
            PortfolioPlan {
                restart_at: vec![0.5, 0.4],
                ..Default::default()
            },
            PortfolioPlan {
                prune_at: vec![1.0],
                ..Default::default()
            },
            PortfolioPlan {
                prune_keep: 1.5,
                ..Default::default()
            },
            PortfolioPlan {
                threads: 0,
                ..Default::default()
            },
        ] {
            assert!(bad.check().is_err());
        }
    }

    #[test]
    fn pruning_stops_the_weakest_helpers_and_keeps_the_anchor() -> Result<()> {
        let (job, result) = fixture();
        let options = plan_options(
            PortfolioPlan {
                prune_at: vec![0.2],
                prune_keep: 0.5,
                ..Default::default()
            },
            1.5,
        );
        let count = options.plan().layout(options.metadata()?.cores).len();
        let warm = Mutex::new(Vec::new());
        let mut trace = PortfolioTrace::default();
        let cancel = Arc::new(AtomicBool::new(false));
        let saved = nest_with_engine_traced(
            &job,
            &options,
            &cancel,
            |_| {},
            |_, run, _, callback| ladder(&job, &result, count, &warm, run, callback),
            &mut trace,
        )?;
        assert_eq!(saved.length, result.length);
        let helpers = count - 1;
        let pruned = helpers - (helpers as f64 * 0.5).ceil() as usize;
        assert_eq!(trace.pruned, pruned);
        let mut stopped = trace
            .events
            .iter()
            .filter(|e| e.kind == "prune")
            .map(|e| e.search)
            .collect::<Vec<_>>();
        stopped.sort();
        assert_eq!(stopped, (count - pruned..count).collect::<Vec<_>>());
        // Pruned searches end early; the anchor runs until the deadline.
        let done = |search| {
            trace
                .events
                .iter()
                .find(|e| e.search == search && e.kind == "done")
                .unwrap()
                .seconds
        };
        for search in stopped {
            assert!(done(search) < 1.2);
        }
        assert!(done(0) >= 1.4);
        assert!(beta_marker_core::validate(&job, &saved).ok);
        Ok(())
    }

    #[test]
    fn restarts_begin_from_the_checked_incumbent() -> Result<()> {
        let (job, result) = fixture();
        let options = plan_options(
            PortfolioPlan {
                restart_at: vec![0.2],
                ..Default::default()
            },
            2.0,
        );
        let count = options.plan().layout(options.metadata()?.cores).len();
        let warm = Mutex::new(Vec::new());
        let mut trace = PortfolioTrace::default();
        let cancel = Arc::new(AtomicBool::new(false));
        let saved = nest_with_engine_traced(
            &job,
            &options,
            &cancel,
            |_| {},
            |_, run, _, callback| ladder(&job, &result, count, &warm, run, callback),
            &mut trace,
        )?;
        assert_eq!(saved.length, result.length);
        assert_eq!(trace.restarts, count - 1);
        let warm = warm.into_inner().unwrap();
        assert!(warm.iter().all(|&(index, generation, start)| {
            (generation == 0 && start.is_none())
                || (index > 0 && generation == 1 && start == Some(result.length))
        }));
        assert_eq!(warm.iter().filter(|w| w.1 == 1).count(), count - 1);
        Ok(())
    }

    #[test]
    fn staged_searches_join_after_the_first_checked_marker() -> Result<()> {
        let (job, result) = fixture();
        let options = plan_options(
            PortfolioPlan {
                staged_start: 1,
                ..Default::default()
            },
            1.0,
        );
        let count = options.plan().layout(options.metadata()?.cores).len();
        let warm = Mutex::new(Vec::new());
        let mut trace = PortfolioTrace::default();
        let cancel = Arc::new(AtomicBool::new(false));
        nest_with_engine_traced(
            &job,
            &options,
            &cancel,
            |_| {},
            |_, run, _, callback| ladder(&job, &result, count, &warm, run, callback),
            &mut trace,
        )?;
        assert_eq!(trace.late_starts, count - 1);
        let first = trace.first_valid_s.unwrap();
        assert!(
            trace
                .events
                .iter()
                .filter(|e| e.kind == "start" && e.search > 0)
                .all(|e| e.seconds >= first)
        );
        Ok(())
    }

    #[test]
    fn small_jobs_and_tied_helpers_are_not_pruned() -> Result<()> {
        let (job, result) = fixture();
        for plan in [
            PortfolioPlan::recommended(),
            PortfolioPlan {
                prune_at: vec![0.2],
                ..Default::default()
            },
        ] {
            let tied = plan.prune_min_pieces == 0;
            let options = plan_options(plan, 1.0);
            let mut trace = PortfolioTrace::default();
            let cancel = Arc::new(AtomicBool::new(false));
            nest_with_engine_traced(
                &job,
                &options,
                &cancel,
                |_| {},
                |_, _, _, callback| {
                    // Every search reports the same length: no ranking information.
                    let mine = if tied {
                        result.clone()
                    } else {
                        longer(&result, &job, 5.)
                    };
                    callback(NestProgress {
                        seconds: 0.,
                        length: mine.length,
                        result: mine.clone(),
                    });
                    while !crate::control::cancelled(None) {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Ok(mine)
                },
                &mut trace,
            )?;
            assert_eq!(trace.pruned, 0);
        }
        assert_eq!(PortfolioPlan::recommended().prune_min_pieces, 151);
        Ok(())
    }
}
