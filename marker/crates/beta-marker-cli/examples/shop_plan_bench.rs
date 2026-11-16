//! Shop planning bench (int13): replays the Small shop cloth calculator for every Shop garment,
//! natively, with the same jobs, options and table limit as `apps/web/src/shop/flows.ts`.
//!
//! - 10 garments or fewer: one marker with every garment on one layer; when it is longer than
//!   the table, the cut planner splits the order into markers that fit (one layer each).
//! - More than 10: the cut planner, every marker inside the table, at most `layers` plies.
//!
//! Usage: `cargo run --release -p beta-marker-cli --example shop_plan_bench -- <out.json>
//! [--options <plan-options.json>] [--garments t_shirt,kurta] [--counts 1,7] [--tables 2,3]
//! [--threads 4] [--single-s 5] [--reference]`
//!
//! The options file is merged over the Shop's request options (time per marker 2 s, final 4 s,
//! end allowance 20 mm, 8 candidates, seed 42); everything else is `PlanOptions::default()`.
//! Nesting is time-limited, so two runs can differ by a few centimetres.
use anyhow::{Context, Result};
use beta_marker_core::Job;
use beta_marker_plan::{CUT_ORDER_FORMAT, CutOrder, CutPlan, PlanOptions};
use beta_pattern_core::{blocks, style};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

const WIDTH_MM: f64 = 1524.0; // 60 inch
const END_MM: f64 = 20.0;
const SMALL_ORDER: u32 = 10;
const MAX_GARMENTS_PER_MARKER: u32 = 6;
const GARMENTS: [&str; 7] = [
    "shirt",
    "t_shirt",
    "kurta",
    "trouser",
    "polo",
    "track_pant",
    "a_line_skirt",
];

/// Size mixes a tailor might bring (Indian adult chart S-XXL).
fn quantities(count: u32) -> BTreeMap<String, u32> {
    let mix: &[(&str, u32)] = match count {
        1 => &[("L", 1)],
        3 => &[("M", 1), ("L", 1), ("XL", 1)],
        7 => &[("S", 1), ("M", 2), ("L", 2), ("XL", 1), ("XXL", 1)],
        12 => &[("S", 2), ("M", 3), ("L", 3), ("XL", 2), ("XXL", 2)],
        60 => &[("S", 10), ("M", 15), ("L", 15), ("XL", 10), ("XXL", 10)],
        n => panic!("no size mix for {n} garments"),
    };
    mix.iter().map(|(s, n)| (s.to_string(), *n)).collect()
}
/// Layers the Shop walk chooses for bigger orders.
fn layers(count: u32) -> u32 {
    if count >= 40 { 10 } else { 2 }
}

struct Case {
    garment: &'static str,
    count: u32,
    table_m: u32,
}

fn main_job(garment: &str, ratio: &BTreeMap<String, u32>) -> Result<Job> {
    let create: blocks::Create = serde_json::from_value(json!({
        "name": garment, "block": garment, "chart": blocks::size_chart("indian_adult")?,
    }))?;
    let doc = blocks::create(&create)?;
    let groups = style::fabric_groups(&doc);
    let main = groups.first().context("no fabric")?;
    let mut settings = json!({
        "fabric": { "width": WIDTH_MM },
        "spacing": { "piece_gap": 2, "edge_gap": 5 },
        "ratio": ratio,
    });
    if let Some(m) = &main.material {
        settings["material"] = json!(m);
    }
    style::to_job(&doc, &serde_json::from_value(settings)?)
}

fn nest(job: &Job, seconds: f64) -> Result<beta_marker_core::MarkerResult> {
    let result = beta_marker_match::nest_with_rules(
        job,
        &beta_marker_nest::NestOptions {
            time_limit_s: seconds,
            workers: Some(2),
            seed: Some(42),
            ..Default::default()
        },
    )?;
    let report = beta_marker_core::validate(job, &result);
    anyhow::ensure!(report.ok, "single marker failed validation");
    Ok(beta_marker_core::MarkerResult {
        length: report.length,
        ..result
    })
}

fn plan(
    job: Job,
    qty: &BTreeMap<String, u32>,
    max_plies: u32,
    opts: &PlanOptions,
) -> Result<CutPlan> {
    let order = CutOrder {
        format: CUT_ORDER_FORMAT.into(),
        name: "shop".into(),
        job,
        quantities: qty.clone(),
        max_plies,
        max_garments_per_marker: MAX_GARMENTS_PER_MARKER,
        overcut_pct: 0.0,
    };
    beta_marker_plan::plan(&order, opts)
}

fn run(case: &Case, opts: &PlanOptions, single_s: f64, reference: bool) -> Result<Value> {
    let started = Instant::now();
    let qty = quantities(case.count);
    let total: u32 = qty.values().sum();
    let big = total > SMALL_ORDER;
    let each: BTreeMap<String, u32> = qty.keys().map(|s| (s.clone(), 1)).collect();
    let limit = (f64::from(case.table_m) * 1000.0 - 2.0 * END_MM).max(300.0);
    let mut out = json!({
        "garment": case.garment, "count": total, "table_m": case.table_m,
        "layers": if big { layers(total) } else { 1 },
    });
    // Reference: one marker with every garment and no table limit (small orders only).
    if reference && total <= 12 {
        let one = nest(&main_job(case.garment, &qty)?, single_s)?;
        out["one_marker_m"] = json!((one.length + 2.0 * END_MM) / 1000.0);
    }
    let plan_out = |p: CutPlan| -> Value {
        let mut markers: Vec<String> = p.lays.iter().map(|l| format!("{:?}", l.ratio)).collect();
        markers.sort();
        markers.dedup();
        json!({
            "fabric_m": p.total_fabric_m, "lays": p.lays.len(), "markers": markers.len(),
            "complete": p.complete, "shortfall": p.shortfall, "evaluated": p.markers_evaluated, "notes": if std::env::var("SHOP_BENCH_NOTES").is_ok() { json!(p.warnings) } else { json!(null) },
            "lay_list": p.lays.iter().map(|l| json!({"ratio": l.ratio, "passes": l.passes, "length_mm": l.marker_length_mm.round()})).collect::<Vec<_>>(),
        })
    };
    let result = if big {
        let mut job = main_job(case.garment, &each)?;
        job.fabric.max_length = Some(limit);
        let mut v = plan_out(plan(job, &qty, layers(total), opts)?);
        v["path"] = json!("planner");
        v
    } else {
        let job = main_job(case.garment, &qty)?;
        let one = nest(&job, single_s)?;
        if one.length <= limit {
            json!({"fabric_m": (one.length + 2.0 * END_MM) / 1000.0, "lays": 1, "markers": 1, "complete": true, "path": "one marker",
                "lay_list": [{"ratio": qty, "passes": 1, "length_mm": one.length.round()}]})
        } else {
            let mut job = main_job(case.garment, &each)?;
            job.fabric.max_length = Some(limit);
            let mut v = plan_out(plan(job, &qty, 1, opts)?);
            v["path"] = json!("split by planner");
            v["single_marker_m"] = json!((one.length + 2.0 * END_MM) / 1000.0);
            v
        }
    };
    for (k, v) in result.as_object().unwrap() {
        out[k] = v.clone();
    }
    out["seconds"] = json!(started.elapsed().as_secs_f64().round());
    Ok(out)
}

fn list<T: std::str::FromStr>(args: &[String], flag: &str) -> Option<Vec<T>> {
    let i = args.iter().position(|a| a == flag)?;
    Some(
        args.get(i + 1)?
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .collect(),
    )
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_path = args
        .first()
        .context("usage: shop_plan_bench <out.json> [flags]")?
        .clone();
    let mut request = json!({"time_per_marker_s": 2, "final_time_s": 4, "end_allowance_mm": END_MM, "max_candidates": 8, "seed": 42});
    if let Some(i) = args.iter().position(|a| a == "--options") {
        let extra: Value = serde_json::from_str(&std::fs::read_to_string(&args[i + 1])?)?;
        for (k, v) in extra.as_object().context("options must be an object")? {
            request[k] = v.clone();
        }
    }
    let opts: PlanOptions = serde_json::from_value(request.clone())?;
    let garments: Vec<String> = list(&args, "--garments")
        .unwrap_or_else(|| GARMENTS.iter().map(|s| s.to_string()).collect());
    let counts: Vec<u32> = list(&args, "--counts").unwrap_or_else(|| vec![1, 3, 7, 12, 60]);
    let tables: Vec<u32> = list(&args, "--tables").unwrap_or_else(|| vec![2, 3, 6]);
    let threads: usize = list(&args, "--threads")
        .and_then(|v| v.first().copied())
        .unwrap_or(4);
    let single_s: f64 = list(&args, "--single-s")
        .and_then(|v| v.first().copied())
        .unwrap_or(5.0);
    let reference = args.iter().any(|a| a == "--reference");
    let mut cases = vec![];
    for g in &garments {
        let garment = GARMENTS
            .iter()
            .find(|x| *x == g)
            .context("unknown garment")?;
        for &count in &counts {
            for &table_m in &tables {
                cases.push(Case {
                    garment,
                    count,
                    table_m,
                });
            }
        }
    }
    let queue = Mutex::new(cases.into_iter().enumerate().collect::<Vec<_>>());
    let results = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let Some((i, case)) = queue.lock().unwrap().pop() else { break };
                    let row = run(&case, &opts, single_s, reference).unwrap_or_else(|e| {
                        json!({"garment": case.garment, "count": case.count, "table_m": case.table_m, "error": format!("{e:#}")})
                    });
                    eprintln!("{}", row);
                    results.lock().unwrap().push((i, row));
                }
            });
        }
    });
    let mut rows = results.into_inner().unwrap();
    rows.sort_by_key(|(i, _)| *i);
    let rows: Vec<Value> = rows.into_iter().map(|(_, r)| r).collect();
    std::fs::write(
        &out_path,
        serde_json::to_string_pretty(&json!({"options": request, "rows": rows}))?,
    )?;
    println!("wrote {} rows to {out_path}", rows.len());
    Ok(())
}
