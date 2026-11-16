//! Offline generator: run from the marker workspace. Never runs when opening the sample.
use anyhow::Result;
use beta_marker_jobdb::{Entity, sample};
use beta_marker_nest::{NestOptions, nest};
fn main() -> Result<()> {
    let factory = sample::factory()?;
    std::fs::create_dir_all("crates/beta-marker-jobdb/sample")?;
    for (index, style) in ["tee", "polo"].iter().enumerate() {
        let Entity::Style { style_file, .. } = &factory.records[*style].entity else {
            unreachable!()
        };
        let mut source = style_file.clone();
        for piece in source["pieces"].as_array_mut().unwrap() {
            if piece["id"] == "neck_rib" || (index == 1 && piece["id"] == "collar") {
                piece["material"] = serde_json::json!("rib");
            }
        }
        let doc = serde_json::from_value(source)?;
        for material in ["shell", "rib"] {
            let settings = serde_json::from_value(
                serde_json::json!({"fabric":{"width":if material=="shell" {1750.} else if index==0 {720.} else {850.}},"spacing":{"piece_gap":5.,"edge_gap":5.},"ratio":if material=="shell" {serde_json::json!({"S":1,"M":1,"L":1,"XL":1,"XXL":1})} else {serde_json::json!({"S":2,"M":2,"L":2,"XL":2,"XXL":2})},"material":material}),
            )?;
            let job = beta_pattern_core::style::to_job(&doc, &settings)?;
            let result = nest(
                &job,
                &NestOptions {
                    time_limit_s: 120.,
                    seed: Some(24117),
                    workers: Some(2),
                    ..Default::default()
                },
            )?;
            let report = beta_marker_core::validate(&job, &result);
            anyhow::ensure!(report.ok, "{:?}", report.errors);
            println!(
                "{index}-{material}: {:.4}% / {:.3}m / {:.2}s",
                result.efficiency * 100.,
                result.length / 1000.,
                result.runtime_s
            );
            std::fs::write(
                format!("crates/beta-marker-jobdb/sample/{index}-{material}.json"),
                serde_json::to_vec(&serde_json::json!({"job":job,"result":result}))?,
            )?;
        }
    }
    Ok(())
}
