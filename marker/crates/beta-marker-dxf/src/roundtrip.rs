//! Round-trip check: import a drawing, export it again in the same units,
//! import the export and compare geometry and marks in millimetres.
//! "The file opens" is not the test: every outline, grain line, notch, drill,
//! internal line and sew line must come back within the tolerance.
use crate::{ExportOptions, GradeTable, ImportOptions, ImportReport, Units};
use anyhow::Result;
use beta_marker_core::{Mark, MarkKind, Piece, Pt};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Result for one piece. Distances are millimetres.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PieceCheck {
    pub id: String,
    pub name: String,
    pub size: Option<String>,
    /// Largest distance between the two cut outlines.
    pub outline_mm: f64,
    /// Grain direction change in degrees; None when a side has no grain line.
    pub grain_deg: Option<f64>,
    /// Largest distance between matched notches, drills, lines and text anchors.
    pub marks_mm: f64,
    /// Mark counts before and after, by kind.
    pub marks: BTreeMap<String, [usize; 2]>,
    /// Smallest and largest distance from the sew line to the cut line, before and after.
    pub allowance_mm: Option<[[f64; 2]; 2]>,
    pub ok: bool,
    pub problems: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundTrip {
    pub tolerance_mm: f64,
    pub units: Units,
    pub dialect: String,
    pub pieces: Vec<PieceCheck>,
    pub max_outline_mm: f64,
    pub max_marks_mm: f64,
    pub ok: bool,
    pub problems: Vec<String>,
    /// The first import, including warnings and unsupported content.
    pub report: ImportReport,
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn to_segment(q: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx * dx + dy * dy;
    let t = if len > 0. {
        (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len).clamp(0., 1.)
    } else {
        0.
    };
    dist(q, [a[0] + t * dx, a[1] + t * dy])
}
fn segments(p: &[Pt], closed: bool) -> Vec<(Pt, Pt)> {
    let n = p.len();
    if n == 1 {
        return vec![(p[0], p[0])];
    }
    let m = if closed { n } else { n - 1 };
    (0..m).map(|i| (p[i], p[(i + 1) % n])).collect()
}
/// Distance from a point to a polyline or polygon.
pub fn point_to_path(q: Pt, p: &[Pt], closed: bool) -> f64 {
    segments(p, closed)
        .iter()
        .map(|(a, b)| to_segment(q, *a, *b))
        .fold(f64::INFINITY, f64::min)
}
/// Two-way largest distance between paths (Hausdorff, sampled at vertices and midpoints).
pub fn path_distance(a: &[Pt], b: &[Pt], closed: bool) -> f64 {
    fn one(a: &[Pt], b: &[Pt], closed: bool) -> f64 {
        let mut worst: f64 = 0.;
        for (p, q) in segments(a, closed) {
            for x in [p, q, [(p[0] + q[0]) / 2., (p[1] + q[1]) / 2.]] {
                worst = worst.max(point_to_path(x, b, closed));
            }
        }
        worst
    }
    if a.is_empty() || b.is_empty() {
        return if a.is_empty() && b.is_empty() {
            0.
        } else {
            f64::INFINITY
        };
    }
    one(a, b, closed).max(one(b, a, closed))
}
fn kind(k: MarkKind) -> &'static str {
    match k {
        MarkKind::Notch => "notch",
        MarkKind::Drill => "drill",
        MarkKind::Line => "line",
        MarkKind::Text => "text",
    }
}
fn is_sew(m: &Mark) -> bool {
    m.kind == MarkKind::Line && crate::export::is_sew_line(m.text.as_deref())
}
/// Smallest and largest distance from sew-line points to the cut outline.
pub fn allowance(p: &Piece) -> Option<[f64; 2]> {
    let sew: Vec<Pt> = p
        .marks
        .iter()
        .filter(|m| is_sew(m))
        .flat_map(|m| m.points.clone())
        .collect();
    if sew.is_empty() {
        return None;
    }
    let d: Vec<f64> = sew
        .iter()
        .map(|q| point_to_path(*q, &p.outline, true))
        .collect();
    Some([
        d.iter().copied().fold(f64::INFINITY, f64::min),
        d.iter().copied().fold(0., f64::max),
    ])
}
/// Match marks of one kind greedily by distance. Returns the worst matched distance.
fn match_marks(a: &[&Mark], b: &[&Mark]) -> f64 {
    let mut used = vec![false; b.len()];
    let mut worst: f64 = 0.;
    for m in a {
        let mut best = (f64::INFINITY, None);
        for (j, n) in b.iter().enumerate() {
            if used[j] || m.text != n.text && m.kind == MarkKind::Text {
                continue;
            }
            let d = path_distance(&m.points, &n.points, false);
            if d < best.0 {
                best = (d, Some(j));
            }
        }
        if let Some(j) = best.1 {
            used[j] = true;
        }
        worst = worst.max(best.0);
    }
    worst
}
/// Compare two imports of the same pieces.
pub fn compare_pieces(a: &Piece, b: &Piece, tolerance: f64) -> PieceCheck {
    let mut problems = vec![];
    let outline = path_distance(&a.outline, &b.outline, true);
    if outline > tolerance {
        problems.push(format!("cut line moved {outline:.3} mm"));
    }
    let grain = match (a.grain, b.grain) {
        (Some([p, q]), Some([r, s])) => {
            let t =
                ((s[1] - r[1]).atan2(s[0] - r[0]) - (q[1] - p[1]).atan2(q[0] - p[0])).to_degrees();
            let t = (t + 540.).rem_euclid(360.) - 180.;
            if t.abs() > 0.01 {
                problems.push(format!("grain turned {t:.3}°"));
            }
            Some(t)
        }
        (None, None) => None,
        _ => {
            problems.push("grain line lost or added".into());
            None
        }
    };
    let mut marks = BTreeMap::new();
    let mut marks_mm: f64 = 0.;
    for k in [
        MarkKind::Notch,
        MarkKind::Drill,
        MarkKind::Line,
        MarkKind::Text,
    ] {
        let x: Vec<&Mark> = a.marks.iter().filter(|m| m.kind == k).collect();
        let y: Vec<&Mark> = b.marks.iter().filter(|m| m.kind == k).collect();
        marks.insert(kind(k).to_string(), [x.len(), y.len()]);
        if x.len() != y.len() {
            problems.push(format!("{} count {} -> {}", kind(k), x.len(), y.len()));
        }
        let d = match_marks(&x, &y).max(match_marks(&y, &x));
        if d.is_finite() {
            marks_mm = marks_mm.max(d);
        } else if !x.is_empty() || !y.is_empty() {
            marks_mm = f64::INFINITY;
        }
    }
    if marks_mm > tolerance {
        problems.push(format!("marks moved {marks_mm:.3} mm"));
    }
    let sew = (
        a.marks.iter().filter(|m| is_sew(m)).count(),
        b.marks.iter().filter(|m| is_sew(m)).count(),
    );
    if sew.0 != sew.1 {
        problems.push(format!("sew lines {} -> {}", sew.0, sew.1));
    }
    let allowance_mm = allowance(a).zip(allowance(b)).map(|(x, y)| [x, y]);
    if let Some([x, y]) = allowance_mm
        && ((x[0] - y[0]).abs() > tolerance || (x[1] - y[1]).abs() > tolerance)
    {
        problems.push(format!(
            "seam allowance {:.2}-{:.2} mm -> {:.2}-{:.2} mm",
            x[0], x[1], y[0], y[1]
        ));
    }
    for (what, same) in [
        ("name", a.name == b.name),
        ("size", a.size == b.size),
        ("material", a.material == b.material),
        (
            "quantity",
            a.quantity == b.quantity && a.mirror_quantity == b.mirror_quantity,
        ),
        (
            "fold line",
            match (a.fold_line, b.fold_line) {
                (Some(x), Some(y)) => dist(x[0], y[0]).max(dist(x[1], y[1])) <= tolerance,
                (None, None) => true,
                _ => false,
            },
        ),
    ] {
        if !same {
            problems.push(format!("{what} changed"));
        }
    }
    PieceCheck {
        id: a.id.clone(),
        name: a.name.clone(),
        size: a.size.clone(),
        outline_mm: outline,
        grain_deg: grain,
        marks_mm,
        marks,
        allowance_mm,
        ok: problems.is_empty(),
        problems,
    }
}
/// Import, export in the source units, import again and compare.
pub fn roundtrip_check(
    bytes: &[u8],
    opts: &ImportOptions,
    table: Option<&GradeTable>,
    tolerance_mm: f64,
) -> Result<RoundTrip> {
    anyhow::ensure!(
        tolerance_mm.is_finite() && tolerance_mm > 0.,
        "Tolerance must be a positive number of millimetres"
    );
    let first = match table {
        Some(t) => crate::import_dxf_with_rules(bytes, opts, t)?,
        None => crate::import_dxf(bytes, opts)?,
    };
    let units = if first.units == Units::Auto {
        Units::Mm
    } else {
        first.units
    };
    let text = crate::export_aama_with(
        &first.pieces,
        &ExportOptions {
            units,
            astm: first.dialect == "astm",
        },
    )?;
    let second = crate::import_dxf(
        text.as_bytes(),
        &ImportOptions {
            units: Units::Auto,
            pairs: opts.pairs,
        },
    )?;
    let mut problems = vec![];
    if second.units != units {
        problems.push(format!("units {:?} came back as {:?}", units, second.units));
    }
    // A generic drawing (no piece blocks) is written back as AAMA piece blocks on purpose.
    if second.dialect != first.dialect && !(first.dialect == "generic" && second.dialect == "aama")
    {
        problems.push(format!(
            "dialect {} came back as {}",
            first.dialect, second.dialect
        ));
    }
    if first.pieces.len() != second.pieces.len() {
        problems.push(format!(
            "{} pieces came back as {}",
            first.pieces.len(),
            second.pieces.len()
        ));
    }
    let after: BTreeMap<&str, &Piece> = second.pieces.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut pieces = vec![];
    for p in &first.pieces {
        match after.get(p.id.as_str()) {
            Some(q) => pieces.push(compare_pieces(p, q, tolerance_mm)),
            None => problems.push(format!("piece {} is missing after export", p.id)),
        }
    }
    let max_outline_mm = pieces.iter().map(|p| p.outline_mm).fold(0., f64::max);
    let max_marks_mm = pieces.iter().map(|p| p.marks_mm).fold(0., f64::max);
    Ok(RoundTrip {
        tolerance_mm,
        units,
        dialect: first.dialect.clone(),
        ok: problems.is_empty() && pieces.iter().all(|p| p.ok),
        pieces,
        max_outline_mm,
        max_marks_mm,
        problems,
        report: first,
    })
}
