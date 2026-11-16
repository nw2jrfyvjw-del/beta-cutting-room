//! Operator repair of a detected outline and explicit marks, in mm (y up).
//! Every operation validates the result, records which points the operator
//! changed and removes any earlier approval.
use crate::{
    calibration::{Calibration, Radial, sample},
    geometry::{Homography, area, distance, segment_distance, simplify},
    provenance::{self, Stage, normalize, on_outline, snap_to_outline},
    quick::QuickPiece,
};
use anyhow::{Context, Result, bail, ensure};
use beta_marker_core::{Mark, MarkKind, Pt};
use image::{GrayImage, Luma};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

/// One edit. Indexes refer to the outline (points) or `marks` (marks).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
pub enum EditOp {
    /// Move one outline point.
    Move {
        index: usize,
        to: Pt,
    },
    /// Add a point on the nearest outline segment.
    Insert {
        at: Pt,
    },
    /// Remove one outline point (at least three remain).
    Delete {
        index: usize,
    },
    /// Smooth the points from `from` to `to`, going forward around the outline.
    Smooth {
        from: usize,
        to: usize,
    },
    /// Replace the points between `from` and `to` with one straight line.
    Straighten {
        from: usize,
        to: usize,
    },
    /// Move points from `from` to `to` onto the strongest paper edge in the
    /// source photo (needs the photo). `from == to` snaps one point.
    Snap {
        from: usize,
        to: usize,
        #[serde(default = "default_reach")]
        reach_mm: f64,
    },
    /// Notch on the outline at the nearest outline point.
    AddNotch {
        at: Pt,
    },
    /// Drill hole inside the piece.
    AddDrill {
        at: Pt,
    },
    /// Move a notch (stays on the outline) or a drill hole (stays inside).
    MoveMark {
        index: usize,
        to: Pt,
    },
    DeleteMark {
        index: usize,
    },
    /// Grain line between two points inside or on the piece.
    SetGrain {
        a: Pt,
        b: Pt,
    },
    /// Cut-on-fold line between two points on the outline.
    SetFold {
        a: Pt,
        b: Pt,
    },
    ClearFold,
    /// Tape check between two outline points (see `provenance::measure`).
    AddCheck {
        a: Pt,
        b: Pt,
        measured_mm: f64,
        #[serde(default)]
        at: Option<String>,
    },
    DeleteCheck {
        index: usize,
    },
}
fn default_reach() -> f64 {
    5.
}
impl EditOp {
    fn label(&self) -> String {
        match self {
            Self::Move { index, .. } => format!("move point {}", index + 1),
            Self::Insert { .. } => "add point".into(),
            Self::Delete { index } => format!("delete point {}", index + 1),
            Self::Smooth { from, to } => format!("smooth {}-{}", from + 1, to + 1),
            Self::Straighten { from, to } => format!("straighten {}-{}", from + 1, to + 1),
            Self::Snap { from, to, .. } => format!("snap {}-{}", from + 1, to + 1),
            Self::AddNotch { .. } => "add notch".into(),
            Self::AddDrill { .. } => "add drill hole".into(),
            Self::MoveMark { index, .. } => format!("move mark {}", index + 1),
            Self::DeleteMark { index } => format!("delete mark {}", index + 1),
            Self::SetGrain { .. } => "set grain".into(),
            Self::SetFold { .. } => "set fold".into(),
            Self::ClearFold => "clear fold".into(),
            Self::AddCheck { .. } => "tape check".into(),
            Self::DeleteCheck { index } => format!("delete check {}", index + 1),
        }
    }
}

/// How mm on the piece map to pixels of the processed photo.
#[derive(Debug, Clone)]
pub enum Mapping {
    /// Paper reference: plane homography, mm (y up) to undistorted processed
    /// pixels, then the radial lens term.
    Plane {
        mm_to_px: Homography,
        radial: Radial,
    },
    /// BETA target: board calibration with lens term; board mm run down.
    Target { cal: Calibration, height_mm: f64 },
}
/// The processed photo kept for snapping and piece views.
#[derive(Debug, Clone)]
pub struct PhotoView {
    pub image: GrayImage,
    pub mapping: Mapping,
}
impl PhotoView {
    pub fn to_px(&self, p: Pt) -> Option<Pt> {
        match &self.mapping {
            Mapping::Plane { mm_to_px, radial } => mm_to_px.map(p).map(|q| radial.distort(q)),
            Mapping::Target { cal, height_mm } => cal.project([p[0], height_mm - p[1]]),
        }
    }
    /// Pixels per mm near `p` (for search steps).
    fn px_per_mm(&self, p: Pt) -> Option<f64> {
        let a = self.to_px(p)?;
        let b = self.to_px([p[0] + 1., p[1]])?;
        let c = self.to_px([p[0], p[1] + 1.])?;
        Some((distance(a, b) + distance(a, c)) / 2.)
    }
    fn value(&self, p: Pt) -> Option<f64> {
        sample(&self.image, self.to_px(p)?)
    }
    /// Rectified grey view of the piece's area, as JPEG.
    pub fn crop(&self, outline: &[Pt], pad_mm: f64, max_px: u32) -> Result<Crop> {
        ensure!(outline.len() >= 3, "Piece has no outline");
        ensure!(
            (64..=1600).contains(&max_px),
            "View size must be 64..1600 pixels"
        );
        ensure!(
            pad_mm.is_finite() && (0. ..=200.).contains(&pad_mm),
            "Margin must be 0..200 mm"
        );
        let b = beta_marker_core::geometry::bbox(outline).context("Piece has no outline")?;
        let bbox = [b[0] - pad_mm, b[1] - pad_mm, b[2] + pad_mm, b[3] + pad_mm];
        let (w_mm, h_mm) = (bbox[2] - bbox[0], bbox[3] - bbox[1]);
        let mm_per_px = (w_mm.max(h_mm) / max_px as f64).max(0.25);
        let width = (w_mm / mm_per_px).ceil().max(1.) as u32;
        let height = (h_mm / mm_per_px).ceil().max(1.) as u32;
        let img = GrayImage::from_fn(width, height, |x, y| {
            let p = [
                bbox[0] + (x as f64 + 0.5) * mm_per_px,
                bbox[3] - (y as f64 + 0.5) * mm_per_px,
            ];
            Luma([self.value(p).map_or(0, |v| v.round().clamp(0., 255.) as u8)])
        });
        let mut bytes = Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 78).encode_image(&img)?;
        Ok(Crop {
            jpeg: bytes.into_inner(),
            bbox,
            mm_per_px,
            width,
            height,
        })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crop {
    pub jpeg: Vec<u8>,
    /// `[min x, min y, max x, max y]` in mm, y up. Image row 0 is max y.
    pub bbox: [f64; 4],
    pub mm_per_px: f64,
    pub width: u32,
    pub height: u32,
}

/// Indexes from `from` to `to` going forward (wrapping), inclusive.
fn span(n: usize, from: usize, to: usize) -> Vec<usize> {
    let mut out = vec![from];
    let mut i = from;
    while i != to {
        i = (i + 1) % n;
        out.push(i);
    }
    out
}
/// Points along the path, every `step` mm (endpoints included).
fn resample_path(points: &[Pt], step: f64) -> Vec<Pt> {
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let d = distance(w[0], w[1]);
        let n = (d / step).ceil().max(1.) as usize;
        for k in 1..=n {
            let t = k as f64 / n as f64;
            out.push([
                w[0][0] + t * (w[1][0] - w[0][0]),
                w[0][1] + t * (w[1][1] - w[0][1]),
            ]);
        }
    }
    out
}
fn open_simplify(points: &[Pt], tol: f64) -> Vec<Pt> {
    fn rec(p: &[Pt], tol: f64, out: &mut Vec<Pt>) {
        if p.len() < 3 {
            return;
        }
        let (a, b) = (p[0], p[p.len() - 1]);
        let (k, d) = p[1..p.len() - 1]
            .iter()
            .enumerate()
            .map(|(i, &q)| (i + 1, segment_distance(q, a, b)))
            .fold((0, -1.), |m, x| if x.1 > m.1 { x } else { m });
        if d > tol {
            rec(&p[..=k], tol, out);
            out.push(p[k]);
            rec(&p[k..], tol, out);
        }
    }
    let mut out = vec![points[0]];
    rec(points, tol, &mut out);
    out.push(points[points.len() - 1]);
    out
}
/// Replace the points strictly between `from` and `to` (forward) by `inner`.
fn replace_between(p: &mut QuickPiece, from: usize, to: usize, inner: Vec<Pt>, stage: Stage) {
    let n = p.piece.outline.len();
    let keep: Vec<usize> = span(n, to, from); // to .. from, forward: the untouched part
    let mut outline = Vec::with_capacity(keep.len() + inner.len());
    let mut stages = Vec::with_capacity(keep.len() + inner.len());
    for &i in &keep {
        outline.push(p.piece.outline[i]);
        stages.push(p.provenance.points[i]);
    }
    for q in inner {
        outline.push(q);
        stages.push(stage);
    }
    p.piece.outline = outline;
    p.provenance.points = stages;
}
fn outward(outline: &[Pt], i: usize) -> Pt {
    let n = outline.len();
    let a = outline[(i + n - 1) % n];
    let b = outline[(i + 1) % n];
    let t = [b[0] - a[0], b[1] - a[1]];
    let l = t[0].hypot(t[1]).max(1e-12);
    let s = area(outline).signum();
    // Counter-clockwise (positive area): outside is to the right of travel.
    [s * t[1] / l, -s * t[0] / l]
}
fn orient(p: Pt, q: Pt, r: Pt) -> f64 {
    (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
}
fn within(p: Pt, q: Pt, r: Pt) -> bool {
    q[0] >= p[0].min(r[0])
        && q[0] <= p[0].max(r[0])
        && q[1] >= p[1].min(r[1])
        && q[1] <= p[1].max(r[1])
}
/// Segments touch or cross (collinear overlaps included).
fn segments_meet(a: Pt, b: Pt, c: Pt, d: Pt, eps: f64) -> bool {
    let (d1, d2, d3, d4) = (
        orient(c, d, a),
        orient(c, d, b),
        orient(a, b, c),
        orient(a, b, d),
    );
    if ((d1 > eps && d2 < -eps) || (d1 < -eps && d2 > eps))
        && ((d3 > eps && d4 < -eps) || (d3 < -eps && d4 > eps))
    {
        return true;
    }
    (d1.abs() <= eps && within(c, a, d))
        || (d2.abs() <= eps && within(c, b, d))
        || (d3.abs() <= eps && within(a, c, b))
        || (d4.abs() <= eps && within(a, d, b))
}
/// True when no two non-adjacent edges touch or cross, no edge has zero
/// length and no point folds an edge straight back on itself.
pub fn simple_polygon(p: &[Pt]) -> bool {
    let n = p.len();
    if n < 3 {
        return false;
    }
    let boxes: Vec<[f64; 4]> = (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            ]
        })
        .collect();
    for i in 0..n {
        let (a, b, c) = (p[i], p[(i + 1) % n], p[(i + 2) % n]);
        if distance(a, b) < 1e-6 {
            return false;
        }
        // A spike: the next edge runs back along this one.
        let u = [b[0] - a[0], b[1] - a[1]];
        let v = [c[0] - b[0], c[1] - b[1]];
        let cross = u[0] * v[1] - u[1] * v[0];
        let dot = u[0] * v[0] + u[1] * v[1];
        if cross.abs() <= 1e-9 * (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-12) && dot < 0. {
            return false;
        }
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (s, t) = (boxes[i], boxes[j]);
            if s[2] < t[0] || t[2] < s[0] || s[3] < t[1] || t[3] < s[1] {
                continue;
            }
            let scale = (s[2] - s[0] + s[3] - s[1]) * (t[2] - t[0] + t[3] - t[1]);
            if segments_meet(
                p[i],
                p[(i + 1) % n],
                p[j],
                p[(j + 1) % n],
                1e-12 * scale.max(1e-9),
            ) {
                return false;
            }
        }
    }
    true
}
/// Strongest bright-to-dark step along the outward normal at `p`, in mm.
fn edge_offset(view: &PhotoView, p: Pt, normal: Pt, reach_mm: f64) -> Option<f64> {
    let ppm = view.px_per_mm(p)?;
    let step = (0.5 / ppm).clamp(0.05, 0.5);
    let n = (2. * reach_mm / step).round() as usize + 1;
    let v: Option<Vec<f64>> = (0..n)
        .map(|k| {
            let s = -reach_mm + k as f64 * step;
            view.value([p[0] + s * normal[0], p[1] + s * normal[1]])
        })
        .collect();
    let v = v?;
    let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
    if hi - lo < 20. {
        return None;
    }
    let d = |k: usize| v[k + 1] - v[k - 1];
    // Among strong falling steps, take the one nearest the current point.
    let strongest = (1..n - 1).map(d).fold(0., f64::min);
    if -strongest < 0.1 * (hi - lo) {
        return None;
    }
    let mut best: Option<(usize, f64)> = None;
    for k in 1..n - 1 {
        if d(k) <= 0.6 * strongest
            && (k + 1 >= n - 1 || d(k) <= d(k + 1))
            && d(k) <= (if k >= 2 { d(k - 1) } else { 0. }).min(0.)
        {
            let s = (-reach_mm + k as f64 * step).abs();
            if best.is_none_or(|b| s < b.1) {
                best = Some((k, s));
            }
        }
    }
    let (k, _) = best?;
    let mut offset = 0.;
    if k >= 2 && k + 2 < n {
        let (a, b, c) = (d(k - 1), d(k), d(k + 1));
        let den = a - 2. * b + c;
        if den.abs() > 1e-9 {
            offset = (0.5 * (a - c) / den).clamp(-0.5, 0.5);
        }
    }
    Some(-reach_mm + (k as f64 + offset) * step)
}

fn validate_outline(p: &QuickPiece, was_simple: bool) -> Result<()> {
    let o = &p.piece.outline;
    ensure!(o.len() >= 3, "A piece needs at least three points");
    ensure!(o.len() <= 5000, "Too many outline points");
    ensure!(
        o.iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() < 100000.),
        "Point outside the working area"
    );
    ensure!(area(o).abs() > 1., "The outline has no area");
    ensure!(
        !was_simple || simple_polygon(o),
        "That change makes the outline cross itself. Undo or move the point back."
    );
    Ok(())
}

/// Apply one edit. `view` is the source photo; only `Snap` needs it.
pub fn apply(piece: &mut QuickPiece, op: &EditOp, view: Option<&PhotoView>) -> Result<()> {
    normalize(piece)?;
    let was_simple = simple_polygon(&piece.piece.outline);
    let mut p = piece.clone();
    let n = p.piece.outline.len();
    let point = |i: usize| -> Result<()> {
        ensure!(i < n, "Point {} does not exist", i + 1);
        Ok(())
    };
    let finite = |q: Pt| -> Result<()> {
        ensure!(
            q.iter().all(|v| v.is_finite() && v.abs() < 100000.),
            "Point outside the working area"
        );
        Ok(())
    };
    match op {
        EditOp::Move { index, to } => {
            point(*index)?;
            finite(*to)?;
            p.piece.outline[*index] = *to;
            p.provenance.points[*index] = Stage::Corrected;
        }
        EditOp::Insert { at } => {
            finite(*at)?;
            let (_, seg, _) = snap_to_outline(&p.piece.outline, *at);
            p.piece.outline.insert(seg + 1, *at);
            p.provenance.points.insert(seg + 1, Stage::Corrected);
        }
        EditOp::Delete { index } => {
            point(*index)?;
            ensure!(n > 3, "A piece needs at least three points");
            p.piece.outline.remove(*index);
            p.provenance.points.remove(*index);
            let k = *index % p.piece.outline.len();
            p.provenance.points[k] = Stage::Corrected;
        }
        EditOp::Smooth { from, to } | EditOp::Straighten { from, to } => {
            point(*from)?;
            point(*to)?;
            ensure!(from != to, "Choose two different points");
            let ids = span(n, *from, *to);
            let path: Vec<Pt> = ids.iter().map(|&i| p.piece.outline[i]).collect();
            let inner = if matches!(op, EditOp::Straighten { .. }) {
                Vec::new()
            } else {
                // Taubin smoothing (no shrinking) of a 2 mm resampling, ends fixed.
                let mut q = resample_path(&path, 2.);
                ensure!(
                    q.len() >= 3,
                    "Choose a longer part of the outline to smooth"
                );
                for _ in 0..50 {
                    for factor in [0.5, -0.53] {
                        let prev = q.clone();
                        for k in 1..q.len() - 1 {
                            for c in 0..2 {
                                let lap = (prev[k - 1][c] + prev[k + 1][c]) / 2. - prev[k][c];
                                q[k][c] = prev[k][c] + factor * lap;
                            }
                        }
                    }
                }
                let s = open_simplify(&q, 0.15);
                s[1..s.len() - 1].to_vec()
            };
            replace_between(&mut p, *from, *to, inner, Stage::Corrected);
            // `replace_between` puts `to` first and `from` just before the new points.
            let len = p.piece.outline.len();
            let from_pos = span(n, *to, *from).len() - 1;
            p.provenance.points[0] = Stage::Corrected;
            p.provenance.points[from_pos % len] = Stage::Corrected;
        }
        EditOp::Snap { from, to, reach_mm } => {
            point(*from)?;
            point(*to)?;
            ensure!(
                reach_mm.is_finite() && (0.5..=30.).contains(reach_mm),
                "Snap distance must be 0.5..30 mm"
            );
            let view = view.context("Open the source photo again to snap to its edges")?;
            if from == to {
                let normal = outward(&p.piece.outline, *from);
                let q = p.piece.outline[*from];
                let s = edge_offset(view, q, normal, *reach_mm)
                    .context("No clear paper edge near this point in the photo")?;
                p.piece.outline[*from] = [q[0] + s * normal[0], q[1] + s * normal[1]];
                p.provenance.points[*from] = Stage::Corrected;
            } else {
                let ids = span(n, *from, *to);
                let path: Vec<Pt> = ids.iter().map(|&i| p.piece.outline[i]).collect();
                let dense = resample_path(&path, 1.5);
                let sign = area(&p.piece.outline).signum();
                let mut moved = Vec::with_capacity(dense.len());
                let mut found = 0;
                for k in 0..dense.len() {
                    let a = dense[k.saturating_sub(1)];
                    let b = dense[(k + 1).min(dense.len() - 1)];
                    let t = [b[0] - a[0], b[1] - a[1]];
                    let l = t[0].hypot(t[1]).max(1e-12);
                    let normal = [sign * t[1] / l, -sign * t[0] / l];
                    let q = dense[k];
                    match edge_offset(view, q, normal, *reach_mm) {
                        Some(s) => {
                            found += 1;
                            moved.push([q[0] + s * normal[0], q[1] + s * normal[1]]);
                        }
                        None => moved.push(q),
                    }
                }
                ensure!(
                    found * 2 >= dense.len(),
                    "The photo has no clear paper edge along most of this part"
                );
                let s = open_simplify(&moved, 0.2);
                let (first, last) = (s[0], s[s.len() - 1]);
                let inner = s[1..s.len() - 1].to_vec();
                p.piece.outline[*from] = first;
                p.piece.outline[*to] = last;
                replace_between(&mut p, *from, *to, inner, Stage::Corrected);
                let len = p.piece.outline.len();
                let from_pos = span(n, *to, *from).len() - 1;
                p.provenance.points[0] = Stage::Corrected;
                p.provenance.points[from_pos % len] = Stage::Corrected;
            }
        }
        EditOp::AddNotch { at } => {
            finite(*at)?;
            let (q, seg, d) = snap_to_outline(&p.piece.outline, *at);
            ensure!(d <= 15., "Tap on the edge of the piece to place a notch");
            let a = p.piece.outline[seg];
            let b = p.piece.outline[(seg + 1) % n];
            let t = [b[0] - a[0], b[1] - a[1]];
            let l = t[0].hypot(t[1]).max(1e-12);
            let s = area(&p.piece.outline).signum();
            let inward = [-s * t[1] / l, s * t[0] / l];
            p.piece.marks.push(Mark {
                kind: MarkKind::Notch,
                points: vec![q, [q[0] + 4. * inward[0], q[1] + 4. * inward[1]]],
                text: Some("Notch set by operator".into()),
            });
            p.provenance.marks.push(Stage::Corrected);
        }
        EditOp::AddDrill { at } => {
            finite(*at)?;
            ensure!(
                crate::geometry::contains(&p.piece.outline, *at),
                "Place a drill hole inside the piece"
            );
            p.piece.marks.push(Mark {
                kind: MarkKind::Drill,
                points: vec![*at],
                text: Some("Drill hole set by operator".into()),
            });
            p.provenance.marks.push(Stage::Corrected);
        }
        EditOp::MoveMark { index, to } => {
            finite(*to)?;
            let m = p
                .piece
                .marks
                .get(*index)
                .context("That mark does not exist")?
                .clone();
            match m.kind {
                MarkKind::Notch => {
                    let (q, _, d) = snap_to_outline(&p.piece.outline, *to);
                    ensure!(d <= 15., "A notch must stay on the edge of the piece");
                    let old = m.points[0];
                    let shift = [q[0] - old[0], q[1] - old[1]];
                    p.piece.marks[*index].points = m
                        .points
                        .iter()
                        .map(|r| [r[0] + shift[0], r[1] + shift[1]])
                        .collect();
                }
                MarkKind::Drill => {
                    ensure!(
                        crate::geometry::contains(&p.piece.outline, *to),
                        "A drill hole must stay inside the piece"
                    );
                    p.piece.marks[*index].points = vec![*to];
                }
                _ => bail!("Only notches and drill holes can be moved here"),
            }
            p.provenance.marks[*index] = Stage::Corrected;
        }
        EditOp::DeleteMark { index } => {
            ensure!(*index < p.piece.marks.len(), "That mark does not exist");
            p.piece.marks.remove(*index);
            p.provenance.marks.remove(*index);
        }
        EditOp::SetGrain { a, b } => {
            finite(*a)?;
            finite(*b)?;
            ensure!(
                distance(*a, *b) >= 20.,
                "Draw a grain line at least 20 mm long"
            );
            for q in [a, b] {
                ensure!(
                    crate::geometry::contains(&p.piece.outline, *q)
                        || on_outline(&p.piece.outline, *q, 1.),
                    "Keep both grain-line ends on or inside the piece"
                );
            }
            p.piece.grain = Some([*a, *b]);
            p.provenance.grain = Some(Stage::Corrected);
        }
        EditOp::SetFold { a, b } => {
            finite(*a)?;
            finite(*b)?;
            let (qa, _, da) = snap_to_outline(&p.piece.outline, *a);
            let (qb, _, db) = snap_to_outline(&p.piece.outline, *b);
            ensure!(
                da <= 15. && db <= 15.,
                "Both fold-line ends must be on the edge of the piece"
            );
            ensure!(
                distance(qa, qb) >= 20.,
                "Choose a fold line at least 20 mm long"
            );
            p.piece.fold_line = Some([qa, qb]);
            p.provenance.fold = Some(Stage::Corrected);
        }
        EditOp::ClearFold => {
            p.piece.fold_line = None;
            p.provenance.fold = None;
        }
        EditOp::AddCheck {
            a,
            b,
            measured_mm,
            at,
        } => {
            ensure!(
                p.provenance.checks.len() < 50,
                "Too many tape checks on one piece"
            );
            let c = provenance::measure(&p.piece, [*a, *b], *measured_mm, at.clone())?;
            p.provenance.checks.push(c);
        }
        EditOp::DeleteCheck { index } => {
            ensure!(
                *index < p.provenance.checks.len(),
                "That check does not exist"
            );
            p.provenance.checks.remove(*index);
        }
    }
    validate_outline(&p, was_simple)?;
    if !matches!(op, EditOp::AddCheck { .. } | EditOp::DeleteCheck { .. }) {
        p.provenance.edits += 1;
        p.provenance.history.push(op.label());
    }
    p.notches = p
        .piece
        .marks
        .iter()
        .filter(|m| m.kind == MarkKind::Notch)
        .cloned()
        .collect();
    p.drills = p
        .piece
        .marks
        .iter()
        .filter(|m| m.kind == MarkKind::Drill)
        .cloned()
        .collect();
    normalize(&mut p)?;
    *piece = p;
    Ok(())
}

/// Simplify a closed outline (helper for tests and callers that build outlines).
pub fn tidy(outline: &[Pt], tol: f64) -> Vec<Pt> {
    simplify(outline, tol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::fit_homography;
    use crate::provenance::GeometryStatus;
    use beta_marker_core::Piece;

    fn piece() -> QuickPiece {
        let mut p = QuickPiece::new(
            Piece {
                id: "p".into(),
                name: "Panel".into(),
                size: Some("M".into()),
                outline: vec![
                    [0., 0.],
                    [100., 0.],
                    [100., 50.],
                    [100., 100.],
                    [50., 100.],
                    [0., 100.],
                ],
                quantity: 1,
                ..Default::default()
            },
            "photo",
            1.,
        );
        normalize(&mut p).unwrap();
        p
    }
    /// Photo where 1 mm = 4 px, paper (bright) covers x 0..100, y 0..100 mm.
    fn view() -> PhotoView {
        let mm_to_px = fit_homography(&[
            ([0., 0.], [40., 440.]),
            ([100., 0.], [440., 440.]),
            ([100., 100.], [440., 40.]),
            ([0., 100.], [40., 40.]),
        ])
        .unwrap();
        let image = GrayImage::from_fn(480, 480, |x, y| {
            let inside = (40..440).contains(&x) && (40..440).contains(&y);
            Luma([if inside { 230 } else { 35 }])
        });
        PhotoView {
            image: image::imageops::blur(&image, 0.8),
            mapping: Mapping::Plane {
                mm_to_px,
                radial: Radial {
                    k1: 0.,
                    centre: [240., 240.],
                    scale: 240.,
                },
            },
        }
    }

    #[test]
    fn move_insert_delete_record_corrections() {
        let mut p = piece();
        apply(
            &mut p,
            &EditOp::Move {
                index: 2,
                to: [104., 50.],
            },
            None,
        )
        .unwrap();
        assert_eq!(p.piece.outline[2], [104., 50.]);
        assert_eq!(p.provenance.points[2], Stage::Corrected);
        assert_eq!(p.provenance.status, GeometryStatus::Corrected);
        apply(&mut p, &EditOp::Insert { at: [50., -1.] }, None).unwrap();
        assert_eq!(p.piece.outline[1], [50., -1.]);
        assert_eq!(p.piece.outline.len(), 7);
        apply(&mut p, &EditOp::Delete { index: 1 }, None).unwrap();
        assert_eq!(p.piece.outline.len(), 6);
        assert_eq!(p.provenance.points.len(), 6);
        assert_eq!(p.provenance.history.last().unwrap(), "delete point 2");
        // A crossing outline is refused and leaves the piece unchanged.
        let before = p.piece.outline.clone();
        assert!(
            apply(
                &mut p,
                &EditOp::Move {
                    index: 0,
                    to: [100., 120.]
                },
                None
            )
            .is_err()
        );
        assert_eq!(p.piece.outline, before);
        let mut tri = piece();
        tri.piece.outline.truncate(3);
        tri.provenance.points.truncate(3);
        assert!(apply(&mut tri, &EditOp::Delete { index: 0 }, None).is_err());
    }

    #[test]
    fn straighten_and_smooth_replace_only_the_chosen_part() {
        let mut p = piece();
        // Make a dent, then straighten 1..3 removes point 2.
        apply(
            &mut p,
            &EditOp::Move {
                index: 2,
                to: [96., 50.],
            },
            None,
        )
        .unwrap();
        apply(&mut p, &EditOp::Straighten { from: 1, to: 3 }, None).unwrap();
        assert!(!p.piece.outline.contains(&[96., 50.]));
        assert_eq!(p.piece.outline.len(), 5);
        assert!(p.piece.outline.contains(&[100., 0.]) && p.piece.outline.contains(&[100., 100.]));
        // Smooth a 10 mm zigzag between two corners: result stays close to the line.
        let mut outline = vec![[0., 0.], [100., 0.]];
        for k in 1..20 {
            outline.push([if k % 2 == 0 { 101.5 } else { 98.5 }, k as f64 * 5.]);
        }
        outline.extend([[100., 100.], [0., 100.]]);
        let mut z = piece();
        z.piece.outline = outline;
        z.provenance.points.clear();
        // Ends stay fixed, so judge the middle of the span.
        let dev = |o: &[Pt]| {
            o.iter()
                .filter(|q| q[1] > 10. && q[1] < 90.)
                .map(|q| (q[0] - 100.).abs())
                .fold(0., f64::max)
        };
        let before = dev(&z.piece.outline);
        apply(&mut z, &EditOp::Smooth { from: 1, to: 21 }, None).unwrap();
        let after = dev(&z.piece.outline);
        assert!(
            after < before * 0.3,
            "{after} vs {before} {:?}",
            z.piece.outline
        );
        assert!(z.piece.outline.len() < 23, "{}", z.piece.outline.len());
        assert!(z.piece.outline.contains(&[0., 0.]) && z.piece.outline.contains(&[0., 100.]));
    }

    #[test]
    fn snap_moves_points_to_the_photo_edge() {
        let v = view();
        let mut p = piece();
        apply(
            &mut p,
            &EditOp::Move {
                index: 2,
                to: [96.5, 50.],
            },
            None,
        )
        .unwrap();
        apply(
            &mut p,
            &EditOp::Snap {
                from: 2,
                to: 2,
                reach_mm: 6.,
            },
            Some(&v),
        )
        .unwrap();
        assert!(
            (p.piece.outline[2][0] - 100.).abs() < 0.3,
            "{:?}",
            p.piece.outline[2]
        );
        // Range snap re-traces a wrong side.
        let mut q = piece();
        apply(
            &mut q,
            &EditOp::Move {
                index: 2,
                to: [97., 50.],
            },
            None,
        )
        .unwrap();
        apply(
            &mut q,
            &EditOp::Snap {
                from: 1,
                to: 3,
                reach_mm: 5.,
            },
            Some(&v),
        )
        .unwrap();
        let worst = q
            .piece
            .outline
            .iter()
            .filter(|r| r[0] > 50. && r[1] > 5. && r[1] < 95.)
            .map(|r| (r[0] - 100.).abs())
            .fold(0., f64::max);
        assert!(worst < 0.35, "{:?}", q.piece.outline);
        assert!(
            apply(
                &mut q,
                &EditOp::Snap {
                    from: 1,
                    to: 1,
                    reach_mm: 5.
                },
                None
            )
            .is_err()
        );
        let crop = v.crop(&q.piece.outline, 5., 200).unwrap();
        assert_eq!(&crop.jpeg[..2], &[0xff, 0xd8]);
        assert!(crop.width <= 200 && crop.height <= 200 && crop.mm_per_px > 0.5);
    }

    #[test]
    fn marks_grain_fold_and_checks() {
        let mut p = piece();
        apply(&mut p, &EditOp::AddNotch { at: [50., 102.] }, None).unwrap();
        let m = &p.piece.marks[0];
        assert_eq!(m.kind, MarkKind::Notch);
        assert_eq!(m.points[0], [50., 100.]);
        assert!(m.points[1][1] < 100.);
        assert!(apply(&mut p, &EditOp::AddDrill { at: [150., 50.] }, None).is_err());
        apply(&mut p, &EditOp::AddDrill { at: [30., 40.] }, None).unwrap();
        assert_eq!(p.drills.len(), 1);
        apply(
            &mut p,
            &EditOp::MoveMark {
                index: 1,
                to: [35., 45.],
            },
            None,
        )
        .unwrap();
        assert_eq!(p.piece.marks[1].points, vec![[35., 45.]]);
        apply(
            &mut p,
            &EditOp::MoveMark {
                index: 0,
                to: [101., 30.],
            },
            None,
        )
        .unwrap();
        assert_eq!(p.piece.marks[0].points[0], [100., 30.]);
        apply(&mut p, &EditOp::DeleteMark { index: 0 }, None).unwrap();
        assert_eq!(p.provenance.marks.len(), 1);
        apply(
            &mut p,
            &EditOp::SetGrain {
                a: [50., 10.],
                b: [50., 90.],
            },
            None,
        )
        .unwrap();
        assert!(
            apply(
                &mut p,
                &EditOp::SetGrain {
                    a: [50., 10.],
                    b: [50., 15.]
                },
                None
            )
            .is_err()
        );
        apply(
            &mut p,
            &EditOp::SetFold {
                a: [0., 1.],
                b: [0.5, 99.],
            },
            None,
        )
        .unwrap();
        assert_eq!(p.piece.fold_line, Some([[0., 1.], [0., 99.]]));
        assert!(
            apply(
                &mut p,
                &EditOp::SetFold {
                    a: [50., 50.],
                    b: [0., 99.]
                },
                None
            )
            .is_err()
        );
        let edits = p.provenance.edits;
        apply(
            &mut p,
            &EditOp::AddCheck {
                a: [0., 0.],
                b: [0., 100.],
                measured_mm: 100.4,
                at: None,
            },
            None,
        )
        .unwrap();
        assert_eq!(p.provenance.edits, edits);
        assert!((p.provenance.checks[0].error_mm + 0.4).abs() < 1e-9);
        apply(&mut p, &EditOp::DeleteCheck { index: 0 }, None).unwrap();
        apply(&mut p, &EditOp::ClearFold, None).unwrap();
        assert!(p.piece.fold_line.is_none() && p.provenance.fold.is_none());
        let json: EditOp = serde_json::from_str(r#"{"op":"snap","from":1,"to":3}"#).unwrap();
        assert!(matches!(json, EditOp::Snap { reach_mm, .. } if reach_mm == 5.));
        assert!(serde_json::from_str::<EditOp>(r#"{"op":"move","index":1}"#).is_err());
    }

    #[test]
    fn simple_polygon_detects_crossings() {
        assert!(simple_polygon(&[
            [0., 0.],
            [10., 0.],
            [10., 10.],
            [0., 10.]
        ]));
        assert!(!simple_polygon(&[
            [0., 0.],
            [10., 10.],
            [10., 0.],
            [0., 10.]
        ]));
        assert!(!simple_polygon(&[[0., 0.], [0., 0.], [10., 0.], [0., 10.]]));
        assert_eq!(
            tidy(&[[0., 0.], [5., 0.], [10., 0.], [10., 10.], [0., 10.]], 0.1).len(),
            4
        );
    }
}
