//! Offline data fix (fix12, C12-07): rewrite the piece labels of the checked sample markers
//! with the current label wording ("Back | size L | cut 1 | main fabric"). Layouts, outlines and
//! every number stay as they are, so each marker still passes the independent validator.
//! Run from the marker workspace: `cargo run -p beta-marker-jobdb --example relabel_sample`.
use anyhow::{Context, Result};
use serde_json::Value;
fn main() -> Result<()> {
    for name in ["0-shell", "0-rib", "1-shell", "1-rib"] {
        let path = format!("crates/beta-marker-jobdb/sample/{name}.json");
        let mut v: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        let mut changed = 0;
        for piece in v["job"]["pieces"]
            .as_array_mut()
            .context("sample job has no pieces")?
        {
            let label = beta_pattern_core::evaluate::piece_label_text(
                piece["name"].as_str().unwrap_or(""),
                piece["size"].as_str().unwrap_or(""),
                piece["quantity"].as_u64().unwrap_or(1) as u32,
                piece["mirror_quantity"].as_u64().unwrap_or(0) as u32,
                piece["material"].as_str(),
                None,
            );
            let prefix = format!("{} | size ", piece["name"].as_str().unwrap_or(""));
            for mark in piece["marks"].as_array_mut().into_iter().flatten() {
                if mark["kind"] == "text"
                    && mark["text"]
                        .as_str()
                        .is_some_and(|t| t.starts_with(&prefix))
                    && mark["text"] != Value::String(label.clone())
                {
                    mark["text"] = Value::String(label.clone());
                    changed += 1;
                }
            }
        }
        let job: beta_marker_core::Job = serde_json::from_value(v["job"].clone())?;
        let result: beta_marker_core::MarkerResult = serde_json::from_value(v["result"].clone())?;
        let report = beta_marker_core::validate(&job, &result);
        anyhow::ensure!(report.ok, "{name}: {:?}", report.errors);
        std::fs::write(&path, serde_json::to_vec(&v)?)?;
        println!("{name}: {changed} labels rewritten, validator ok");
    }
    Ok(())
}
