//! Print the DXF/RUL round-trip results table (Markdown) for every shareable fixture.
//!
//! `cargo run -p beta-marker-dxf --example roundtrip_report`
//! Columns: "vs drafted" compares the first import with the geometry the generator drew
//! (round-trip fixtures only); "round trip" compares the first import with an export
//! of it read back in the same units. All distances are millimetres.
use anyhow::Result;
use beta_marker_core::{MarkKind, Pt};
use beta_marker_dxf::roundtrip::path_distance;
use beta_marker_dxf::{GradeTable, ImportOptions, roundtrip_check};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn pts(v: &Value) -> Vec<Pt> {
    serde_json::from_value(v.clone()).unwrap_or_default()
}
fn row(dir: &Path, file: &str, rules: Option<&str>, expected: Option<&Value>) -> Result<String> {
    let bytes = std::fs::read(dir.join(file))?;
    let table = rules
        .map(|r| GradeTable::parse(&std::fs::read(dir.join(r)).unwrap()))
        .transpose()?;
    let rt = roundtrip_check(&bytes, &ImportOptions::default(), table.as_ref(), 0.001)?;
    let r = &rt.report;
    let count = |k: MarkKind, sew: bool| {
        r.pieces
            .iter()
            .flat_map(|p| &p.marks)
            .filter(|m| m.kind == k && (m.text.as_deref() == Some("sew line")) == sew)
            .count()
    };
    let mut drafted = String::from("—");
    if let Some(e) = expected {
        let mut worst: f64 = 0.;
        if let Some(pieces) = e["pieces"].as_array().filter(|a| !a.is_empty()) {
            for x in pieces {
                let p = r.pieces.iter().find(|p| {
                    p.name == x["name"].as_str().unwrap_or("")
                        && p.size.as_deref() == x["size"].as_str()
                });
                worst = worst.max(p.map_or(f64::INFINITY, |p| {
                    path_distance(&pts(&x["outline"]), &p.outline, true)
                }));
            }
        }
        if let Some(sizes) = e["graded"].as_array() {
            for g in sizes {
                let p = r
                    .pieces
                    .iter()
                    .find(|p| p.size.as_deref() == g["size"].as_str());
                worst = worst.max(p.map_or(f64::INFINITY, |p| {
                    path_distance(&pts(&g["outline"]), &p.outline, true)
                }));
            }
        }
        drafted = format!("{worst:.1e}");
    }
    let unsupported: usize = r.unsupported.iter().map(|u| u.count).sum();
    let allowance = rt
        .pieces
        .iter()
        .filter_map(|p| p.allowance_mm)
        .map(|[a, b]| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
    Ok(format!(
        "| {file}{} | {:?} | {} | {} | {} | {} | {} | {} | {} | {drafted} | {:.1e} | {:.1e} | {} | {} | {} |",
        rules.map(|r| format!(" + {r}")).unwrap_or_default(),
        rt.units,
        rt.dialect,
        r.pieces.len(),
        r.pieces.iter().filter(|p| p.grain.is_some()).count(),
        count(MarkKind::Notch, false),
        count(MarkKind::Drill, false),
        count(MarkKind::Line, false),
        count(MarkKind::Line, true),
        rt.max_outline_mm,
        rt.max_marks_mm,
        allowance.map_or("—".into(), |a| format!("{a:.1e}")),
        if unsupported == 0 {
            "0".to_string()
        } else {
            format!(
                "{unsupported} ({})",
                r.unsupported
                    .iter()
                    .map(|u| u.item.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        },
        if rt.ok {
            "pass".to_string()
        } else {
            let mut p: Vec<String> = rt.problems.clone();
            p.extend(rt.pieces.iter().flat_map(|x| x.problems.clone()));
            p.dedup();
            format!("FAIL: {}", p.join("; "))
        }
    ))
}
fn main() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf");
    println!(
        "| File | Units | Dialect | Pieces | With grain | Notches | Drills | Internal lines | Sew lines | Cut line vs drafted (mm) | Cut line round trip (mm) | Marks round trip (mm) | Allowance change (mm) | Not imported | Result |"
    );
    println!("|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|");
    let rt = root.join("roundtrip");
    let manifest: Value = serde_json::from_slice(&std::fs::read(rt.join("expected.json"))?)?;
    for case in manifest["fixtures"].as_array().unwrap() {
        println!(
            "{}",
            row(
                &rt,
                case["file"].as_str().unwrap(),
                case["rules"].as_str(),
                Some(case)
            )?
        );
    }
    for file in [
        "shirt-aama-mm.dxf",
        "trouser-aama-inch.dxf",
        "tee-astm-mm.dxf",
        "generic-polylines.dxf",
    ] {
        println!("{}", row(&root, file, None, None)?);
    }
    println!(
        "{}",
        row(
            &root,
            "grade-base-mm.dxf",
            Some("grade-cumulative.rul"),
            None
        )?
    );
    let seamly = root.join("seamly");
    let mut files: Vec<_> = std::fs::read_dir(&seamly)?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".dxf"))
        .collect();
    files.sort();
    for f in files {
        println!(
            "{}",
            row(&seamly, &f, None, None)?.replacen(&format!("| {f}"), &format!("| seamly/{f}"), 1)
        );
    }
    Ok(())
}
