//! Synthetic quote report. Pass an output folder; no factory data is used.
use anyhow::Result;
use serde_json::json;
fn main() -> Result<()> {
    use beta_marker_api::{KnownMarker, PlanRequest};
    use beta_marker_core::{Job, MarkerResult};
    use beta_marker_cutroom::production;
    use beta_marker_plan::{CutOrder, PlanOptions};
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("output directory"));
    std::fs::create_dir_all(&out)?;
    let job: Job = serde_json::from_slice(&std::fs::read(out.join("job.json"))?)?;
    let result: MarkerResult = serde_json::from_slice(&std::fs::read(out.join("result.json"))?)?;
    let request = PlanRequest {
        order: CutOrder {
            format: beta_marker_plan::CUT_ORDER_FORMAT.into(),
            name: "PO-100".into(),
            job: job.clone(),
            quantities: [("M".into(), 10)].into(),
            max_plies: 10,
            max_garments_per_marker: 1,
            overcut_pct: 0.,
        },
        options: PlanOptions {
            end_allowance_mm: 5.,
            ..Default::default()
        },
        markers: vec![KnownMarker {
            approved: false,
            name: String::new(),
            ratio: [("M".into(), 1)].into(),
            result: result.clone(),
        }],
    };
    let mut engine = |_: &Job, _: &beta_marker_nest::NestOptions| Ok(result.clone());
    let plan = beta_marker_api::plan(&request, &mut engine, |_| Ok(()))?;
    let input: production::ReportInput = serde_json::from_value(
        json!({"meta":{"po":"PO-100","buyer":"Sample buyer","prepared_by":"BETA demo","style":"Demo","colour":"Blue","fabric":"Cotton","date":"2026-10-30"},"job":job,"plan":plan,"gsm":180,"currency":"INR","price_per_m":100,"lay_cost":5,"purchase_wastage_pct":3}),
    )?;
    let pack = beta_marker_api::production_report(&input)?.pack;
    std::fs::write(out.join("costing.pdf"), production::pdf(&pack)?)?;
    std::fs::write(
        out.join("costing.xlsx"),
        beta_marker_export::canonical_xlsx(&production::xlsx(&pack)?)?,
    )?;
    for (name, content) in production::csv_files(&pack) {
        std::fs::write(out.join(name), content)?;
    }
    std::fs::write(
        out.join("costing-input.json"),
        serde_json::to_vec_pretty(&input)?,
    )?;
    Ok(())
}
