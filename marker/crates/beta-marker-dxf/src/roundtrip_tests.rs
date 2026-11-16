//! Round-trip regression fixtures: compare actual geometry and marks in mm.
use crate::roundtrip::{allowance, path_distance, roundtrip_check};
use crate::*;
use beta_marker_core::{MarkKind, Piece, Pt};
use serde_json::Value;

/// Reading our own fixture text must reproduce the drafted geometry this closely.
const READ_MM: f64 = 0.001;
/// Export then import must reproduce the first import this closely.
const ROUND_MM: f64 = 0.001;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../testdata/dxf/roundtrip/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}
fn manifest() -> Value {
    serde_json::from_slice(&fixture("expected.json")).unwrap()
}
fn pts(v: &Value) -> Vec<Pt> {
    serde_json::from_value(v.clone()).unwrap()
}
fn find<'a>(pieces: &'a [Piece], name: &str, size: &str) -> &'a Piece {
    pieces
        .iter()
        .find(|p| p.name == name && p.size.as_deref() == Some(size))
        .unwrap_or_else(|| panic!("missing piece {name} {size}"))
}
/// Worst distance between expected and imported marks of one kind, matched greedily.
fn marks_match(expected: &[Vec<Pt>], got: &[Vec<Pt>]) -> f64 {
    assert_eq!(expected.len(), got.len(), "mark count");
    let mut used = vec![false; got.len()];
    let mut worst: f64 = 0.;
    for e in expected {
        let (j, d) = got
            .iter()
            .enumerate()
            .filter(|(j, _)| !used[*j])
            .map(|(j, g)| (j, path_distance(e, g, false)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        used[j] = true;
        worst = worst.max(d);
    }
    worst
}
fn of(p: &Piece, kind: MarkKind, sew: Option<bool>) -> Vec<Vec<Pt>> {
    p.marks
        .iter()
        .filter(|m| m.kind == kind)
        .filter(|m| sew.is_none_or(|s| s == (m.text.as_deref() == Some("sew line"))))
        .map(|m| m.points.clone())
        .collect()
}
/// Check every expected piece: outline, grain, notches, drills, lines, sew line, texts.
fn check_pieces(file: &str, report: &ImportReport, case: &Value) {
    let expect = case["pieces"].as_array().unwrap();
    assert_eq!(report.pieces.len(), expect.len(), "{file}: piece count");
    for e in expect {
        let p = find(
            &report.pieces,
            e["name"].as_str().unwrap(),
            e["size"].as_str().unwrap(),
        );
        let tag = format!("{file} {}", p.name);
        let outline = path_distance(&pts(&e["outline"]), &p.outline, true);
        assert!(outline <= READ_MM, "{tag}: outline off by {outline} mm");
        let [a, b] = p.grain.expect("grain");
        let g = pts(&e["grain"]);
        assert!(
            path_distance(&g, &[a, b], false) <= READ_MM && (a[1] - g[0][1]).abs() <= READ_MM,
            "{tag}: grain"
        );
        let notches: Vec<Vec<Pt>> = serde_json::from_value(e["notches"].clone()).unwrap();
        assert!(
            marks_match(&notches, &of(p, MarkKind::Notch, None)) <= READ_MM,
            "{tag}: notches"
        );
        let drills: Vec<Vec<Pt>> = pts(&e["drills"]).into_iter().map(|d| vec![d]).collect();
        assert!(
            marks_match(&drills, &of(p, MarkKind::Drill, None)) <= READ_MM,
            "{tag}: drills"
        );
        let lines: Vec<Vec<Pt>> = serde_json::from_value(e["lines"].clone()).unwrap();
        assert!(
            marks_match(&lines, &of(p, MarkKind::Line, Some(false))) <= READ_MM,
            "{tag}: internal lines"
        );
        if e["sew"].is_array() {
            let sew = vec![pts(&e["sew"])];
            assert!(
                marks_match(&sew, &of(p, MarkKind::Line, Some(true))) <= READ_MM,
                "{tag}: sew line"
            );
            let [lo, hi] = allowance(p).unwrap();
            assert!(
                (lo - 10.).abs() <= 0.01 && hi >= 10. - 0.01,
                "{tag}: seam allowance {lo}..{hi} mm"
            );
        }
        let texts: Vec<String> = p
            .marks
            .iter()
            .filter(|m| m.kind == MarkKind::Text)
            .filter_map(|m| m.text.clone())
            .collect();
        let want: Vec<String> = serde_json::from_value(e["texts"].clone()).unwrap();
        assert_eq!(texts, want, "{tag}: texts");
        assert_eq!(
            (p.quantity, p.mirror_quantity),
            (
                e["quantity"].as_u64().unwrap() as u32,
                e["mirror_quantity"].as_u64().unwrap() as u32
            ),
            "{tag}: copies"
        );
        assert_eq!(
            p.material.as_deref(),
            e["material"].as_str(),
            "{tag}: material"
        );
        let fold: Option<[Pt; 2]> = serde_json::from_value(e["fold_line"].clone()).unwrap();
        assert_eq!(p.fold_line.is_some(), fold.is_some(), "{tag}: fold line");
    }
}

#[test]
fn roundtrip_fixtures_read_exact_geometry_and_marks() {
    let m = manifest();
    for case in m["fixtures"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["rules"].is_null())
    {
        let file = case["file"].as_str().unwrap();
        let report = import_dxf(&fixture(file), &ImportOptions::default()).unwrap();
        let units = match case["units"].as_str().unwrap() {
            "inch" => Units::Inch,
            "cm" => Units::Cm,
            _ => Units::Mm,
        };
        assert_eq!(report.units, units, "{file}: units");
        assert_eq!(
            report.dialect,
            case["dialect"].as_str().unwrap(),
            "{file}: dialect"
        );
        check_pieces(file, &report, case);
        let got: Vec<(String, String, usize)> = report
            .unsupported
            .iter()
            .map(|u| (u.item.clone(), u.layer.clone(), u.count))
            .collect();
        let mut want: Vec<(String, String, usize)> = case["unsupported"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| {
                (
                    u["item"].as_str().unwrap().into(),
                    u["layer"].as_str().unwrap().into(),
                    u["count"].as_u64().unwrap() as usize,
                )
            })
            .collect();
        let mut sorted = got.clone();
        sorted.sort();
        want.sort();
        assert_eq!(sorted, want, "{file}: unsupported report");
        assert!(report.unsupported.iter().all(|u| !u.result.is_empty()));
    }
}

#[test]
fn roundtrip_fixtures_survive_export_and_import_in_every_unit() {
    let m = manifest();
    for case in m["fixtures"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["rules"].is_null())
    {
        let file = case["file"].as_str().unwrap();
        let rt =
            roundtrip_check(&fixture(file), &ImportOptions::default(), None, ROUND_MM).unwrap();
        assert!(
            rt.ok,
            "{file}: {:?} {:?}",
            rt.problems,
            rt.pieces
                .iter()
                .flat_map(|p| p.problems.clone())
                .collect::<Vec<_>>()
        );
        // Cross units: write inches and centimetres, read back, compare with the first import.
        for units in [Units::Inch, Units::Cm, Units::Mm] {
            let text =
                export_aama_with(&rt.report.pieces, &ExportOptions { units, astm: false }).unwrap();
            let back = import_dxf(text.as_bytes(), &ImportOptions::default()).unwrap();
            assert_eq!(back.units, units, "{file}: export units {units:?}");
            for p in &rt.report.pieces {
                let q = back.pieces.iter().find(|q| q.id == p.id).unwrap();
                let c = crate::roundtrip::compare_pieces(p, q, ROUND_MM);
                assert!(c.ok, "{file} via {units:?}: {:?}", c.problems);
            }
        }
    }
}

#[test]
fn roundtrip_graded_base_and_rule_table() {
    let m = manifest();
    let case = m["fixtures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| !c["rules"].is_null())
        .unwrap();
    let file = case["file"].as_str().unwrap();
    let table = GradeTable::parse(&fixture(case["rules"].as_str().unwrap())).unwrap();
    let report = import_dxf_with_rules(&fixture(file), &ImportOptions::default(), &table).unwrap();
    assert_eq!(report.sizes, ["S", "M", "L", "XL"]);
    for g in case["graded"].as_array().unwrap() {
        let size = g["size"].as_str().unwrap();
        let p = find(&report.pieces, "Graded panel", size);
        let d = path_distance(&pts(&g["outline"]), &p.outline, true);
        assert!(d <= READ_MM, "graded {size}: outline off by {d} mm");
        let [a, b] = p.grain.unwrap();
        assert!(
            (a[0] - b[0]).abs() < 1e-9,
            "graded {size}: grain direction kept"
        );
    }
    // Graded sizes survive export and import as separate size blocks.
    let rt = roundtrip_check(
        &fixture(file),
        &ImportOptions::default(),
        Some(&table),
        ROUND_MM,
    )
    .unwrap();
    assert!(
        rt.ok,
        "{:?}",
        rt.pieces
            .iter()
            .flat_map(|p| p.problems.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(rt.pieces.len(), 4);
}

#[test]
fn roundtrip_detects_moved_geometry() {
    // A check that cannot fail proves nothing: move one notch 0.5 mm and expect a problem.
    let report = import_dxf(&fixture("rt-mm.dxf"), &ImportOptions::default()).unwrap();
    let mut moved = report.pieces[0].clone();
    let n = moved
        .marks
        .iter_mut()
        .find(|m| m.kind == MarkKind::Notch)
        .unwrap();
    n.points[0][0] += 0.5;
    let c = crate::roundtrip::compare_pieces(&report.pieces[0], &moved, 0.05);
    assert!(
        !c.ok && c.problems.iter().any(|p| p.contains("marks moved")),
        "{:?}",
        c.problems
    );
    let mut grown = report.pieces[0].clone();
    for p in &mut grown.outline {
        p[1] *= 1.01;
    }
    assert!(!crate::roundtrip::compare_pieces(&report.pieces[0], &grown, 0.05).ok);
}

#[test]
fn existing_fixtures_round_trip_within_a_hundredth_of_a_millimetre() {
    for file in [
        "shirt-aama-mm.dxf",
        "trouser-aama-inch.dxf",
        "tee-astm-mm.dxf",
        "generic-polylines.dxf",
    ] {
        let bytes = std::fs::read(format!(
            "{}/../../testdata/dxf/{file}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let rt = roundtrip_check(&bytes, &ImportOptions::default(), None, 0.01).unwrap();
        let problems: Vec<_> = rt
            .problems
            .iter()
            .cloned()
            .chain(rt.pieces.iter().flat_map(|p| p.problems.clone()))
            .collect();
        // Generic drawings have no piece metadata; the export adds it. Only geometry must match.
        if file.starts_with("generic") {
            assert!(
                rt.max_outline_mm <= 0.01 && rt.max_marks_mm <= 0.01,
                "{file}: {problems:?}"
            );
        } else {
            assert!(rt.ok, "{file}: {problems:?}");
        }
    }
}
