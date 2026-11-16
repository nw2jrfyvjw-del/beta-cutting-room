//! Round 1.0: BETA blocks survive DXF export and import with their geometry,
//! marks and seam allowance, compared in millimetres for every size.
use beta_marker_core::{MarkKind, Piece, Pt};
use beta_marker_dxf::roundtrip::{allowance, compare_pieces, path_distance, point_to_path};
use beta_marker_dxf::{
    ExportOptions, ImportOptions, Units, export_aama_with, import_dxf, roundtrip_check,
};
use beta_pattern_core::{blocks, evaluate, exchange};

/// Curves are already sampled in the pattern; the DXF writes 8 decimals.
const MM: f64 = 0.001;

fn marks(p: &Piece, kind: MarkKind) -> Vec<Vec<Pt>> {
    p.marks
        .iter()
        .filter(|m| {
            m.kind == kind
                && m.text.as_deref() != Some("sew line")
                && !m.text.as_deref().unwrap_or("").starts_with("fold line")
        })
        .map(|m| m.points.clone())
        .collect()
}
/// Worst distance between matched marks; counts must be equal.
fn matched(a: &[Vec<Pt>], b: &[Vec<Pt>]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mut used = vec![false; b.len()];
    let mut worst: f64 = 0.;
    for x in a {
        let (j, d) = b
            .iter()
            .enumerate()
            .filter(|(j, _)| !used[*j])
            .map(|(j, y)| (j, path_distance(x, y, false)))
            .min_by(|p, q| p.1.total_cmp(&q.1))
            .unwrap();
        used[j] = true;
        worst = worst.max(d);
    }
    worst
}

#[test]
fn beta_blocks_round_trip_geometry_marks_and_seam_allowance() {
    let chart = blocks::size_chart("indian_adult").unwrap();
    let kinds = [
        blocks::BlockKind::TShirt,
        blocks::BlockKind::Shirt,
        blocks::BlockKind::Trouser,
        blocks::BlockKind::Polo,
        blocks::BlockKind::Kurta,
    ];
    let mut checked = 0;
    for kind in kinds {
        let doc = blocks::create(&blocks::Create {
            name: Some(format!("{kind:?}")),
            block: Some(kind),
            chart: Some(chart.clone()),
            ..Default::default()
        })
        .unwrap();
        let dxf = exchange::export_dxf(&doc, &doc.sizes, 0.1).unwrap();
        let report = import_dxf(dxf.as_bytes(), &ImportOptions::default()).unwrap();
        assert_eq!(report.units, Units::Mm);
        assert!(
            report.unsupported.is_empty(),
            "{kind:?}: {:?}",
            report.unsupported
        );
        for size in &doc.sizes {
            for g in evaluate::grade(&doc, size, 0.1).unwrap() {
                if g.piece.quantity == 0 && g.piece.mirror_quantity == 0 {
                    continue;
                }
                let tag = format!("{kind:?} {} {size}", g.piece.id);
                let p = report
                    .pieces
                    .iter()
                    .find(|p| p.id == g.piece.id)
                    .unwrap_or_else(|| panic!("{tag} missing"));
                let d = path_distance(&g.piece.outline, &p.outline, true);
                assert!(d <= MM, "{tag}: cut line {d} mm");
                assert_eq!(p.grain.is_some(), g.piece.grain.is_some(), "{tag}: grain");
                if let (Some(a), Some(b)) = (g.piece.grain, p.grain) {
                    assert!(path_distance(&a, &b, false) <= MM, "{tag}: grain");
                }
                for k in [MarkKind::Notch, MarkKind::Drill, MarkKind::Line] {
                    let w = matched(&marks(&g.piece, k), &marks(p, k));
                    assert!(w <= MM, "{tag}: {k:?} marks {w} mm");
                }
                assert_eq!(
                    (p.quantity, p.mirror_quantity),
                    (g.piece.quantity, g.piece.mirror_quantity),
                    "{tag}"
                );
                assert_eq!(
                    p.fold_line.is_some(),
                    g.piece.fold_line.is_some(),
                    "{tag}: fold line"
                );
                // Seam allowance: distance from the imported sew line to the imported cut line
                // equals the distance from the graded stitch line to the graded cut line.
                if g.seam.len() >= 3
                    && (beta_marker_core::geometry::area(&g.seam)
                        - beta_marker_core::geometry::area(&g.piece.outline))
                    .abs()
                        > 1.0
                {
                    let want: Vec<f64> = g
                        .seam
                        .iter()
                        .map(|q| point_to_path(*q, &g.piece.outline, true))
                        .collect();
                    let [lo, hi] = allowance(p).unwrap_or_else(|| panic!("{tag}: sew line lost"));
                    let (wlo, whi) = (
                        want.iter().copied().fold(f64::INFINITY, f64::min),
                        want.iter().copied().fold(0., f64::max),
                    );
                    assert!(
                        (lo - wlo).abs() <= MM && (hi - whi).abs() <= MM,
                        "{tag}: allowance {lo}-{hi} vs {wlo}-{whi}"
                    );
                    assert!(hi > 1.0, "{tag}: a real allowance");
                }
                checked += 1;
            }
        }
        // Second generation: export the import in inches and in mm; nothing moves.
        let rt = roundtrip_check(dxf.as_bytes(), &ImportOptions::default(), None, MM).unwrap();
        assert!(
            rt.ok,
            "{kind:?}: {:?}",
            rt.pieces
                .iter()
                .flat_map(|p| p.problems.clone())
                .collect::<Vec<_>>()
        );
        let inch = export_aama_with(
            &report.pieces,
            &ExportOptions {
                units: Units::Inch,
                astm: true,
            },
        )
        .unwrap();
        let back = import_dxf(inch.as_bytes(), &ImportOptions::default()).unwrap();
        assert_eq!((back.units, back.dialect.as_str()), (Units::Inch, "astm"));
        for p in &report.pieces {
            let q = back.pieces.iter().find(|q| q.id == p.id).unwrap();
            let c = compare_pieces(p, q, MM);
            assert!(c.ok, "{kind:?} via inch: {:?}", c.problems);
        }
    }
    assert!(checked > 100, "{checked} graded pieces checked");
}
