//! Where a digitized piece came from, what the operator changed, which tape
//! checks it passed, and whether that geometry is approved for a marker.
//!
//! Three geometry states are kept apart:
//! - **detected**: read from the photo and not changed;
//! - **corrected**: at least one point, mark, grain or fold line was set or
//!   moved by the operator;
//! - **approved**: the gate passed and the exact geometry was stamped. Any
//!   later change of outline, marks, grain, fold or size removes the approval.
use crate::{
    geometry::{distance, segment_distance},
    quick::QuickPiece,
    reference::{Reason, SheetKind, Verdict},
};
use anyhow::{Result, ensure};
use beta_marker_core::{Piece, Pt};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    #[default]
    Detected,
    Corrected,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GeometryStatus {
    #[default]
    Detected,
    Corrected,
    Approved,
}
/// Link to the source photo and its scale. The photo itself is not stored.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SourceLink {
    pub photo_id: String,
    /// File name as chosen by the operator (set by the app).
    pub photo_name: Option<String>,
    /// FNV-1a 64-bit hash of the photo file, to recognise it when re-attached.
    pub photo_hash: String,
    pub source_size: [u32; 2],
    /// `a4-sheet` (any paper sheet) or `beta-target`.
    pub method: String,
    pub sheet: SheetKind,
    /// Reference corners in original photo pixels.
    pub reference_corners: Vec<Pt>,
    pub corners_corrected: bool,
    /// Original photo pixels to mm (y up). Not valid alone in BETA target mode.
    pub image_to_mm: Vec<f64>,
    pub mm_per_px: f64,
    pub expected_error_mm: f64,
    pub tilt_deg: f64,
    pub verdict: Verdict,
    pub reasons: Vec<Reason>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    Length,
    Width,
}
/// A tape-measure comparison between two points on the outline.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasureCheck {
    pub endpoints: [Pt; 2],
    pub measured_mm: f64,
    pub digital_mm: f64,
    /// Digital minus measured, mm.
    pub error_mm: f64,
    pub axis: Axis,
    /// Direction in the photo's mm frame, degrees from +x, 0..180.
    pub angle_deg: f64,
    /// Outline hash when measured. A changed outline makes the check stale.
    pub outline: String,
    #[serde(default)]
    pub at: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    /// Geometry hash (outline, marks, grain, fold, size) when approved.
    pub geometry: String,
    pub tolerance_mm: f64,
    #[serde(default)]
    pub at: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Provenance {
    pub source: Option<SourceLink>,
    pub status: GeometryStatus,
    /// One stage per outline point.
    pub points: Vec<Stage>,
    /// One stage per mark.
    pub marks: Vec<Stage>,
    pub grain: Option<Stage>,
    pub fold: Option<Stage>,
    pub checks: Vec<MeasureCheck>,
    pub approval: Option<Approval>,
    /// Number of operator edits, and the last few, newest last.
    pub edits: u32,
    pub history: Vec<String>,
}

/// FNV-1a 64-bit. Not cryptographic: it recognises the same file or geometry.
pub fn fnv64(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}
fn push_pt(out: &mut Vec<u8>, p: Pt) {
    for v in p {
        out.extend_from_slice(&((v * 1000.).round() as i64).to_le_bytes());
    }
}
/// Hash of the outline alone (used to tell when a tape check is stale).
pub fn outline_hash(piece: &Piece) -> String {
    let mut b = Vec::with_capacity(piece.outline.len() * 16);
    for &p in &piece.outline {
        push_pt(&mut b, p);
    }
    fnv64(&b)
}
/// Hash of everything an approval covers: outline, marks, grain, fold, size.
pub fn geometry_hash(piece: &Piece) -> String {
    let mut b = Vec::new();
    b.extend_from_slice(piece.size.as_deref().unwrap_or("").as_bytes());
    b.push(0);
    for &p in &piece.outline {
        push_pt(&mut b, p);
    }
    b.push(1);
    for m in &piece.marks {
        b.extend_from_slice(format!("{:?}", m.kind).as_bytes());
        for &p in &m.points {
            push_pt(&mut b, p);
        }
        b.push(2);
    }
    for line in [piece.grain, piece.fold_line].into_iter() {
        b.push(3);
        if let Some([a, c]) = line {
            push_pt(&mut b, a);
            push_pt(&mut b, c);
        }
    }
    fnv64(&b)
}

/// Bring the stage lists in line with the geometry and recompute the status.
/// Older files have no stages: their points count as detected. A list of a
/// different, nonzero length is a damaged file.
pub fn normalize(p: &mut QuickPiece) -> Result<()> {
    let n = p.piece.outline.len();
    let pr = &mut p.provenance;
    if pr.points.is_empty() {
        pr.points = vec![Stage::Detected; n];
    }
    ensure!(
        pr.points.len() == n,
        "Saved point history does not match the outline of {}",
        p.piece.id
    );
    let m = p.piece.marks.len();
    if pr.marks.is_empty() {
        pr.marks = vec![Stage::Detected; m];
    }
    ensure!(
        pr.marks.len() == m,
        "Saved mark history does not match the marks of {}",
        p.piece.id
    );
    ensure!(
        pr.checks.len() <= 50,
        "Too many tape checks on {}",
        p.piece.id
    );
    for c in &pr.checks {
        ensure!(
            c.endpoints.iter().flatten().all(|v| v.is_finite())
                && c.measured_mm.is_finite()
                && c.measured_mm > 0.
                && c.measured_mm <= 10000.,
            "Invalid tape check on {}",
            p.piece.id
        );
    }
    if pr.history.len() > 50 {
        let cut = pr.history.len() - 50;
        pr.history.drain(..cut);
    }
    if p.piece.grain.is_none() {
        pr.grain = None;
    }
    if p.piece.fold_line.is_none() {
        pr.fold = None;
    }
    let hash = geometry_hash(&p.piece);
    if pr.approval.as_ref().is_some_and(|a| a.geometry != hash) {
        pr.approval = None;
    }
    pr.status = if pr.approval.is_some() {
        GeometryStatus::Approved
    } else if pr.points.contains(&Stage::Corrected)
        || pr.marks.contains(&Stage::Corrected)
        || pr.grain == Some(Stage::Corrected)
        || pr.fold == Some(Stage::Corrected)
    {
        GeometryStatus::Corrected
    } else {
        GeometryStatus::Detected
    };
    Ok(())
}

/// Nearest point on the closed outline.
pub fn snap_to_outline(outline: &[Pt], p: Pt) -> (Pt, usize, f64) {
    let mut best = (outline[0], 0, f64::INFINITY);
    for i in 0..outline.len() {
        let a = outline[i];
        let b = outline[(i + 1) % outline.len()];
        let d = [b[0] - a[0], b[1] - a[1]];
        let len2 = d[0] * d[0] + d[1] * d[1];
        let t = if len2 > 0. {
            (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0., 1.)
        } else {
            0.
        };
        let q = [a[0] + t * d[0], a[1] + t * d[1]];
        let dist = distance(p, q);
        if dist < best.2 {
            best = (q, i, dist);
        }
    }
    best
}
/// Direction used to name a check: the confirmed grain, else the frame y axis.
fn length_direction(piece: &Piece) -> Pt {
    if let Some([a, b]) = piece.grain {
        let d = distance(a, b);
        if d > 1e-6 {
            return [(b[0] - a[0]) / d, (b[1] - a[1]) / d];
        }
    }
    [0., 1.]
}
/// Compare a tape distance with the outline. Both taps snap to the outline.
pub fn measure(
    piece: &Piece,
    taps: [Pt; 2],
    measured_mm: f64,
    at: Option<String>,
) -> Result<MeasureCheck> {
    ensure!(
        measured_mm.is_finite() && measured_mm > 0. && measured_mm <= 10000.,
        "Enter the tape distance in mm (more than 0, at most 10000)"
    );
    ensure!(
        taps.iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() < 100000.),
        "Choose two points on the piece"
    );
    let a = snap_to_outline(&piece.outline, taps[0]).0;
    let b = snap_to_outline(&piece.outline, taps[1]).0;
    let digital = distance(a, b);
    ensure!(
        digital >= 1.,
        "Choose two different points at least 1 mm apart"
    );
    let dir = [(b[0] - a[0]) / digital, (b[1] - a[1]) / digital];
    let along = length_direction(piece);
    let cos = (dir[0] * along[0] + dir[1] * along[1]).abs();
    let mut angle = dir[1].atan2(dir[0]).to_degrees();
    if angle < 0. {
        angle += 180.;
    }
    if angle >= 180. {
        angle -= 180.;
    }
    Ok(MeasureCheck {
        endpoints: [a, b],
        measured_mm,
        digital_mm: digital,
        error_mm: digital - measured_mm,
        axis: if cos >= std::f64::consts::FRAC_1_SQRT_2 {
            Axis::Length
        } else {
            Axis::Width
        },
        angle_deg: angle,
        outline: outline_hash(piece),
        at,
    })
}

/// The agreed factory rule for allowing a marker.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GatePolicy {
    /// Largest allowed |digital - tape| per check, mm (0.2..10).
    pub tolerance_mm: f64,
    /// Shortest useful check distance, mm.
    pub min_span_mm: f64,
    /// Smallest angle between the length and width checks of a photo.
    pub min_angle_deg: f64,
}
impl Default for GatePolicy {
    fn default() -> Self {
        Self {
            tolerance_mm: 2.,
            min_span_mm: 50.,
            min_angle_deg: 60.,
        }
    }
}
impl GatePolicy {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.tolerance_mm.is_finite() && (0.2..=10.).contains(&self.tolerance_mm),
            "Agreed tolerance must be 0.2..10 mm"
        );
        ensure!(
            self.min_span_mm.is_finite() && (10. ..=1000.).contains(&self.min_span_mm),
            "Shortest check must be 10..1000 mm"
        );
        ensure!(
            self.min_angle_deg.is_finite() && (30. ..=90.).contains(&self.min_angle_deg),
            "Check angle must be 30..90 degrees"
        );
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckView {
    pub piece_id: String,
    pub index: usize,
    pub axis: Axis,
    pub angle_deg: f64,
    pub measured_mm: f64,
    pub digital_mm: f64,
    pub error_mm: f64,
    pub pass: bool,
    /// Outline changed after this check; it no longer counts.
    pub stale: bool,
    /// Shorter than the policy's shortest useful distance.
    pub short: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoGate {
    pub photo_id: String,
    pub verdict: Verdict,
    pub length: Option<CheckView>,
    pub width: Option<CheckView>,
    pub checks: Vec<CheckView>,
    pub ok: bool,
    pub reasons: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceGate {
    pub piece_id: String,
    pub photo_id: String,
    pub status: GeometryStatus,
    pub ok: bool,
    pub reasons: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub allowed: bool,
    pub tolerance_mm: f64,
    pub photos: Vec<PhotoGate>,
    pub pieces: Vec<PieceGate>,
    pub reasons: Vec<String>,
}
fn angle_between(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 180.;
    d.min(180. - d)
}

/// Decide whether these accepted pieces may go into a marker.
///
/// Per photo: one passing check along the length and one across the width,
/// at least `min_angle_deg` apart, each at least `min_span_mm` long, and no
/// failing current check; the reference must not be rejected. Per piece: an
/// outline the operator corrected needs one passing check of its own.
pub fn gate(pieces: &[QuickPiece], policy: &GatePolicy) -> Result<Gate> {
    policy.validate()?;
    let mut by_photo: BTreeMap<&str, Vec<&QuickPiece>> = BTreeMap::new();
    for p in pieces {
        by_photo.entry(p.photo_id.as_str()).or_default().push(p);
    }
    let view = |p: &QuickPiece, i: usize, c: &MeasureCheck| CheckView {
        piece_id: p.piece.id.clone(),
        index: i,
        axis: c.axis,
        angle_deg: c.angle_deg,
        measured_mm: c.measured_mm,
        digital_mm: c.digital_mm,
        error_mm: c.error_mm,
        pass: c.error_mm.abs() <= policy.tolerance_mm,
        stale: c.outline != outline_hash(&p.piece),
        short: c.measured_mm.min(c.digital_mm) < policy.min_span_mm,
    };
    let mut photos = Vec::new();
    for (photo, group) in &by_photo {
        let checks: Vec<_> = group
            .iter()
            .flat_map(|p| {
                p.provenance
                    .checks
                    .iter()
                    .enumerate()
                    .map(move |(i, c)| view(p, i, c))
            })
            .collect();
        let current: Vec<_> = checks.iter().filter(|c| !c.stale).collect();
        let usable = |axis: Axis| {
            current
                .iter()
                .filter(|c| c.axis == axis && c.pass && !c.short)
                .max_by(|a, b| a.measured_mm.total_cmp(&b.measured_mm))
                .map(|c| (*c).clone())
        };
        let length = usable(Axis::Length);
        let mut width = usable(Axis::Width);
        let mut reasons = Vec::new();
        let verdict = group
            .iter()
            .filter_map(|p| p.provenance.source.as_ref().map(|s| s.verdict))
            .max()
            .unwrap_or_default();
        if verdict == Verdict::Reject {
            let why: Vec<_> = group
                .iter()
                .filter_map(|p| p.provenance.source.as_ref())
                .flat_map(|s| s.reasons.iter().filter(|r| r.level == Verdict::Reject))
                .map(|r| r.message.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            reasons.push(format!(
                "The reference in this photo is not good enough. {} Retake the photo or correct the sheet corners.",
                why.join(" ")
            ));
        }
        for c in current.iter().filter(|c| !c.pass) {
            reasons.push(format!(
                "A {} check is off by {:+.1} mm (limit {:.1} mm). Measure again, or correct the outline or sheet corners.",
                if c.axis == Axis::Length { "length" } else { "width" },
                c.error_mm,
                policy.tolerance_mm
            ));
        }
        if let (Some(l), Some(w)) = (&length, &width)
            && angle_between(l.angle_deg, w.angle_deg) < policy.min_angle_deg
        {
            reasons.push(format!(
                "The length and width checks point almost the same way. Measure the width across the length (at least {:.0} degrees apart).",
                policy.min_angle_deg
            ));
            width = None;
        }
        if length.is_none() {
            reasons.push(format!(
                "Measure one length (along the grain) of at least {:.0} mm with a tape and compare.",
                policy.min_span_mm
            ));
        }
        if width.is_none() {
            reasons.push(format!(
                "Measure one width (across the grain) of at least {:.0} mm with a tape and compare.",
                policy.min_span_mm
            ));
        }
        photos.push(PhotoGate {
            photo_id: (*photo).to_string(),
            verdict,
            ok: reasons.is_empty(),
            length,
            width,
            checks,
            reasons,
        });
    }
    let mut piece_gates = Vec::new();
    for p in pieces {
        let mut q = p.clone();
        normalize(&mut q)?;
        let mut reasons = Vec::new();
        if q.provenance.points.contains(&Stage::Corrected) {
            let own = q.provenance.checks.iter().any(|c| {
                c.outline == outline_hash(&q.piece) && c.error_mm.abs() <= policy.tolerance_mm
            });
            if !own {
                reasons.push(
                    "The outline was corrected by hand. Check one distance on this piece with a tape."
                        .to_string(),
                );
            }
        }
        if q.piece.grain.is_none() {
            reasons.push("Confirm the grain line.".to_string());
        }
        piece_gates.push(PieceGate {
            piece_id: q.piece.id.clone(),
            photo_id: q.photo_id.clone(),
            status: q.provenance.status,
            ok: reasons.is_empty(),
            reasons,
        });
    }
    let mut reasons = Vec::new();
    if pieces.is_empty() {
        reasons.push("Accept at least one piece.".to_string());
    }
    let bad_photos = photos.iter().filter(|p| !p.ok).count();
    if bad_photos > 0 {
        reasons.push(format!("{bad_photos} photo(s) still need checks."));
    }
    let bad_pieces = piece_gates.iter().filter(|p| !p.ok).count();
    if bad_pieces > 0 {
        reasons.push(format!("{bad_pieces} piece(s) still need attention."));
    }
    Ok(Gate {
        allowed: reasons.is_empty(),
        tolerance_mm: policy.tolerance_mm,
        photos,
        pieces: piece_gates,
        reasons,
    })
}

/// Stamp approval on every piece when the gate passes.
pub fn approve(pieces: &mut [QuickPiece], policy: &GatePolicy, at: Option<String>) -> Result<Gate> {
    let g = gate(pieces, policy)?;
    ensure!(g.allowed, "Not ready for a marker: {}", g.reasons.join(" "));
    for p in pieces.iter_mut() {
        normalize(p)?;
        p.provenance.approval = Some(Approval {
            geometry: geometry_hash(&p.piece),
            tolerance_mm: policy.tolerance_mm,
            at: at.clone(),
        });
        p.provenance.status = GeometryStatus::Approved;
    }
    Ok(g)
}

/// A mark or line endpoint within `tol` of the outline.
pub fn on_outline(outline: &[Pt], p: Pt, tol: f64) -> bool {
    (0..outline.len())
        .any(|i| segment_distance(p, outline[i], outline[(i + 1) % outline.len()]) <= tol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::Reason;

    fn panel(id: &str, photo: &str) -> QuickPiece {
        let mut p = QuickPiece::new(
            Piece {
                id: id.into(),
                name: "Panel".into(),
                size: Some("M".into()),
                outline: vec![[0., 0.], [200., 0.], [200., 400.], [0., 400.]],
                grain: Some([[100., 50.], [100., 350.]]),
                quantity: 1,
                ..Default::default()
            },
            photo,
            1.,
        );
        normalize(&mut p).unwrap();
        p
    }
    fn check(p: &mut QuickPiece, a: Pt, b: Pt, tape: f64) {
        let c = measure(&p.piece, [a, b], tape, None).unwrap();
        p.provenance.checks.push(c);
    }

    #[test]
    fn hashes_follow_geometry_not_names() {
        let a = panel("a", "p");
        let mut b = a.clone();
        b.piece.name = "Other".into();
        assert_eq!(geometry_hash(&a.piece), geometry_hash(&b.piece));
        b.piece.outline[1][0] += 0.01;
        assert_ne!(geometry_hash(&a.piece), geometry_hash(&b.piece));
        assert_ne!(outline_hash(&a.piece), outline_hash(&b.piece));
        let mut c = a.clone();
        c.piece.size = Some("L".into());
        assert_ne!(geometry_hash(&a.piece), geometry_hash(&c.piece));
        assert_eq!(outline_hash(&a.piece), outline_hash(&c.piece));
        assert_eq!(fnv64(b""), "cbf29ce484222325");
    }

    #[test]
    fn measure_snaps_and_names_axes_from_grain() {
        let p = panel("a", "p");
        let c = measure(&p.piece, [[50., -3.], [52., 404.]], 400.5, Some("t".into())).unwrap();
        assert_eq!(c.axis, Axis::Length);
        assert!((c.endpoints[0][1]).abs() < 1e-9 && (c.endpoints[1][1] - 400.).abs() < 1e-9);
        assert!((c.error_mm - (c.digital_mm - 400.5)).abs() < 1e-12);
        let w = measure(&p.piece, [[-1., 200.], [201., 200.]], 200., None).unwrap();
        assert_eq!(w.axis, Axis::Width);
        assert!(w.angle_deg.abs() < 1e-9 || (w.angle_deg - 180.).abs() < 1e-9);
        assert!(measure(&p.piece, [[0., 0.], [0., 0.]], 10., None).is_err());
        assert!(measure(&p.piece, [[0., 0.], [0., 100.]], -1., None).is_err());
    }

    #[test]
    fn gate_needs_two_axes_within_tolerance_per_photo() {
        let mut p = panel("a", "p1");
        let policy = GatePolicy::default();
        let g = gate(std::slice::from_ref(&p), &policy).unwrap();
        assert!(!g.allowed);
        assert_eq!(g.photos[0].reasons.len(), 2);
        check(&mut p, [0., 0.], [0., 400.], 399.);
        let g = gate(std::slice::from_ref(&p), &policy).unwrap();
        assert!(!g.allowed && g.photos[0].length.is_some() && g.photos[0].width.is_none());
        // A failing width check blocks and reports its error in mm.
        check(&mut p, [0., 200.], [200., 200.], 196.5);
        let g = gate(std::slice::from_ref(&p), &policy).unwrap();
        assert!(!g.allowed);
        assert!(
            g.photos[0].reasons[0].contains("+3.5 mm"),
            "{:?}",
            g.photos[0].reasons
        );
        p.provenance.checks.pop();
        check(&mut p, [0., 200.], [200., 200.], 201.);
        let g = gate(std::slice::from_ref(&p), &policy).unwrap();
        assert!(g.allowed, "{:?}", g.reasons);
        assert!((g.photos[0].width.as_ref().unwrap().error_mm + 1.).abs() < 1e-9);
        // A second photo is checked on its own.
        let other = panel("b", "p2");
        let g = gate(&[p.clone(), other], &policy).unwrap();
        assert!(!g.allowed && g.photos[0].ok && !g.photos[1].ok);
    }

    #[test]
    fn short_or_parallel_checks_do_not_count() {
        let mut p = panel("a", "p");
        p.piece.grain = None;
        check(&mut p, [0., 0.], [0., 400.], 400.);
        check(&mut p, [0., 0.], [30., 0.], 30.);
        let g = gate(std::slice::from_ref(&p), &GatePolicy::default()).unwrap();
        assert!(g.photos[0].width.is_none() && g.photos[0].checks[1].short);
        assert!(g.pieces[0].reasons.iter().any(|r| r.contains("grain")));
    }

    #[test]
    fn corrected_outline_needs_own_check_and_stale_checks_drop_out() {
        let mut a = panel("a", "p");
        check(&mut a, [0., 0.], [0., 400.], 400.);
        check(&mut a, [0., 200.], [200., 200.], 200.);
        let mut b = panel("b", "p");
        b.piece.outline[2] = [210., 400.];
        b.provenance.points[2] = Stage::Corrected;
        let policy = GatePolicy::default();
        let g = gate(&[a.clone(), b.clone()], &policy).unwrap();
        assert!(g.photos[0].ok && !g.pieces[1].ok);
        assert_eq!(g.pieces[1].status, GeometryStatus::Corrected);
        check(&mut b, [0., 0.], [0., 400.], 400.);
        assert!(gate(&[a.clone(), b.clone()], &policy).unwrap().allowed);
        // Editing piece a after measuring makes its checks stale.
        a.piece.outline[1] = [205., 0.];
        let g = gate(&[a, b], &policy).unwrap();
        assert!(
            !g.allowed
                && g.photos[0]
                    .checks
                    .iter()
                    .all(|c| c.stale || c.piece_id == "b")
        );
    }

    #[test]
    fn rejected_reference_blocks_with_its_reason() {
        let mut p = panel("a", "p");
        check(&mut p, [0., 0.], [0., 400.], 400.);
        check(&mut p, [0., 200.], [200., 200.], 200.);
        p.provenance.source = Some(SourceLink {
            verdict: Verdict::Reject,
            reasons: vec![Reason {
                code: "tilt".into(),
                level: Verdict::Reject,
                message: "The phone is tilted about 40 degrees.".into(),
                value: 40.,
            }],
            ..Default::default()
        });
        let g = gate(std::slice::from_ref(&p), &GatePolicy::default()).unwrap();
        assert!(!g.allowed && g.photos[0].reasons[0].contains("tilted about 40"));
    }

    #[test]
    fn approval_survives_save_and_drops_after_a_change() {
        let mut p = panel("a", "p");
        check(&mut p, [0., 0.], [0., 400.], 400.);
        check(&mut p, [0., 200.], [200., 200.], 200.);
        let mut pieces = vec![p];
        approve(
            &mut pieces,
            &GatePolicy::default(),
            Some("2026-11-06".into()),
        )
        .unwrap();
        assert_eq!(pieces[0].provenance.status, GeometryStatus::Approved);
        let saved = serde_json::to_string(&pieces).unwrap();
        let mut back: Vec<QuickPiece> = serde_json::from_str(&saved).unwrap();
        normalize(&mut back[0]).unwrap();
        assert_eq!(back[0].provenance.status, GeometryStatus::Approved);
        assert_eq!(back[0].piece.grain, pieces[0].piece.grain);
        back[0].piece.marks.push(beta_marker_core::Mark {
            kind: beta_marker_core::MarkKind::Drill,
            points: vec![[50., 50.]],
            text: None,
        });
        back[0].provenance.marks.push(Stage::Corrected);
        normalize(&mut back[0]).unwrap();
        assert_eq!(back[0].provenance.status, GeometryStatus::Corrected);
        assert!(back[0].provenance.approval.is_none());
        let mut bad = back[0].clone();
        bad.provenance.points.pop();
        assert!(normalize(&mut bad).is_err());
        assert!(approve(&mut [panel("x", "q")], &GatePolicy::default(), None).is_err());
        assert!(
            GatePolicy {
                tolerance_mm: 0.1,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
}
