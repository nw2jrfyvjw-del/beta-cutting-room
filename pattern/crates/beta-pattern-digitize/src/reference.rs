//! Reference sheets that give a phone photo its scale, and plain-language checks
//! of how far that reference can be trusted (curl, blur, shadow, camera angle).
//!
//! Coordinates: image pixels run down. The sheet frame is mm, y up, with the
//! origin at the first selected corner and the sheet extending to negative y.
use crate::{
    calibration::{Radial, sample},
    geometry::{Homography, distance},
};
use beta_marker_core::Pt;
use image::GrayImage;
use serde::{Deserialize, Serialize};

/// Paper or printed rectangle of known size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SheetKind {
    /// ISO A4 paper, 210 x 297 mm.
    #[default]
    A4,
    /// ISO A3 paper, 297 x 420 mm.
    A3,
    /// US Letter paper, 215.9 x 279.4 mm.
    Letter,
    /// The printed BETA calibration sheet. Its white window inside the black
    /// frame is the reference, not the paper edge.
    BetaSheet,
}
/// Printed BETA calibration sheet (portrait A4). All values in mm.
pub mod beta_sheet {
    /// Paper size the sheet is printed on.
    pub const PAPER: [f64; 2] = [210., 297.];
    /// Outer edge of the black frame, from the paper's top-left corner.
    pub const FRAME_ORIGIN: [f64; 2] = [10., 10.];
    /// Outer size of the black frame.
    pub const FRAME: [f64; 2] = [190., 277.];
    /// Width of the black band.
    pub const BAND: f64 = 12.;
    /// The white window inside the frame: this is the measured reference.
    pub const WINDOW: [f64; 2] = [FRAME[0] - 2. * BAND, FRAME[1] - 2. * BAND];
}
impl SheetKind {
    /// Short and long side in mm.
    pub fn size_mm(self) -> [f64; 2] {
        match self {
            Self::A4 => [210., 297.],
            Self::A3 => [297., 420.],
            Self::Letter => [215.9, 279.4],
            Self::BetaSheet => beta_sheet::WINDOW,
        }
    }
    /// Short/long ratio.
    pub fn ratio(self) -> f64 {
        let [s, l] = self.size_mm();
        s / l
    }
    /// Plain name for messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4 sheet",
            Self::A3 => "A3 sheet",
            Self::Letter => "Letter sheet",
            Self::BetaSheet => "BETA calibration sheet",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    #[default]
    Ok,
    Warn,
    Reject,
}
/// One plain reason, with the measured value that caused it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reason {
    pub code: String,
    pub level: Verdict,
    pub message: String,
    pub value: f64,
}
/// Limits used for the verdict. Calibrated on the synthetic set in ACCURACY.md;
/// real phones may need different limits.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub tilt_warn_deg: f64,
    pub tilt_reject_deg: f64,
    pub curl_warn_mm: f64,
    pub curl_reject_mm: f64,
    /// 10-90 % edge width in processed pixels (2000-pixel photo).
    pub blur_warn_px: f64,
    pub blur_reject_px: f64,
    pub shade_warn: f64,
    pub shade_reject: f64,
    /// How far the sheet is from a flat rectangle of its size (fraction).
    pub shape_warn: f64,
    pub shape_reject: f64,
    /// Coarsest useful photo detail, mm per processed pixel.
    pub detail_warn_mm: f64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            tilt_warn_deg: 20.,
            tilt_reject_deg: 35.,
            curl_warn_mm: 0.35,
            curl_reject_mm: 1.5,
            blur_warn_px: 3.5,
            blur_reject_px: 6.,
            shade_warn: 0.8,
            shade_reject: 0.6,
            shape_warn: 0.015,
            shape_reject: 0.035,
            detail_warn_mm: 1.2,
        }
    }
}
/// How far the reference in this photo can be trusted.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceCheck {
    pub sheet: SheetKind,
    pub verdict: Verdict,
    pub reasons: Vec<Reason>,
    /// Angle between the camera axis and the paper's perpendicular.
    pub tilt_deg: f64,
    /// True when the focal length came from the photo, false when a typical
    /// phone value was assumed.
    pub focal_from_photo: bool,
    /// Largest deviation of a sheet edge from a straight line, in mm.
    pub edge_deviation_mm: f64,
    /// 10-90 % edge width at the sheet edge, in mm.
    pub edge_width_mm: f64,
    /// The same in processed pixels. Large values mean blur.
    #[serde(default)]
    pub edge_width_px: f64,
    /// Departure of the sheet from a flat rectangle of its size (fraction).
    #[serde(default)]
    pub shape_error: f64,
    /// Radial lens term found from the straight sheet edges (0 = none used).
    #[serde(default)]
    pub lens_k1: f64,
    /// Dark/bright brightness ratio inside the sheet (1 = even light).
    pub shade_ratio: f64,
    /// Corners were moved to the measured sheet edges.
    pub corners_refined: bool,
    /// The operator selected or corrected the corners.
    pub corrected: bool,
}
impl ReferenceCheck {
    pub fn add(&mut self, code: &str, level: Verdict, value: f64, message: String) {
        self.verdict = self.verdict.max(level);
        self.reasons.push(Reason {
            code: code.into(),
            level,
            message,
            value,
        });
    }
}

/// A fitted sheet side: unit normal pointing out of the sheet and offset.
#[derive(Debug, Clone, Copy, Default)]
pub struct SideFit {
    pub normal: Pt,
    pub offset: f64,
    pub points: usize,
    /// Largest robust deviation from the fitted line, in pixels.
    pub deviation_px: f64,
    /// Median 10-90 % edge width, in pixels.
    pub width_px: f64,
}
/// Measured sheet edges and refined corners in image pixels.
#[derive(Debug, Clone)]
pub struct Refined {
    pub corners: [Pt; 4],
    pub sides: [SideFit; 4],
    /// Inlier edge points per side: (position along the side 0..1, pixel).
    pub points: Vec<Vec<(f64, Pt)>>,
}

fn fit_line(points: &[Pt]) -> Option<(Pt, f64, Pt)> {
    if points.len() < 2 {
        return None;
    }
    let n = points.len() as f64;
    let c = [
        points.iter().map(|p| p[0]).sum::<f64>() / n,
        points.iter().map(|p| p[1]).sum::<f64>() / n,
    ];
    let (mut xx, mut yy, mut xy) = (0., 0., 0.);
    for p in points {
        xx += (p[0] - c[0]).powi(2);
        yy += (p[1] - c[1]).powi(2);
        xy += (p[0] - c[0]) * (p[1] - c[1]);
    }
    let angle = 0.5 * (2. * xy).atan2(xx - yy);
    let normal = [-angle.sin(), angle.cos()];
    Some((normal, normal[0] * c[0] + normal[1] * c[1], c))
}
/// Least-squares `r = a + b t + c t^2`. Returns `[a, b, c]`.
#[allow(clippy::needless_range_loop)]
fn fit_quadratic(points: &[(f64, f64)]) -> [f64; 3] {
    let mut m = [[0.; 4]; 3];
    for &(t, r) in points {
        let v = [1., t, t * t];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += v[i] * v[j];
            }
            m[i][3] += v[i] * r;
        }
    }
    // Gaussian elimination with partial pivoting.
    for c in 0..3 {
        let p = (c..3)
            .max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))
            .unwrap();
        m.swap(c, p);
        if m[c][c].abs() < 1e-12 {
            return [0.; 3];
        }
        for r in 0..3 {
            if r != c {
                let f = m[r][c] / m[c][c];
                for k in c..4 {
                    m[r][k] -= f * m[c][k];
                }
            }
        }
    }
    [m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]]
}
fn intersect(a: (Pt, f64), b: (Pt, f64)) -> Option<Pt> {
    let det = a.0[0] * b.0[1] - a.0[1] * b.0[0];
    if det.abs() < 1e-6 {
        return None;
    }
    Some([
        (a.1 * b.0[1] - a.0[1] * b.1) / det,
        (a.0[0] * b.1 - a.1 * b.0[0]) / det,
    ])
}

/// Strongest bright-to-dark step along `normal` (outward) near `p`, with its
/// 10-90 % width. Returns the signed offset in pixels.
fn edge_along(image: &GrayImage, p: Pt, normal: Pt, reach: f64) -> Option<(f64, f64)> {
    let step = 0.5;
    let n = (2. * reach / step).round() as usize + 1;
    let mut v = Vec::with_capacity(n);
    for k in 0..n {
        let s = -reach + k as f64 * step;
        v.push(sample(image, [p[0] + s * normal[0], p[1] + s * normal[1]])?);
    }
    let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
    if hi - lo < 20. {
        return None;
    }
    // Central difference; outward means bright inside becomes dark outside.
    let d = |k: usize| v[k + 1] - v[k - 1];
    let strongest = (1..n - 1).map(d).fold(0., f64::min);
    // A one-pixel step of a blurred edge (sigma up to ~8 px) is still >= 4 %.
    if -strongest < 0.04 * (hi - lo) {
        return None;
    }
    // The nearest strong falling step wins, so a printed frame's inner edge
    // is not mistaken for the paper's outer edge further out.
    let centre = (n - 1) / 2;
    let mut best: usize = 0;
    for k in 1..n - 1 {
        let prev = if k >= 2 { d(k - 1) } else { 0. };
        let local_min = d(k) <= prev.min(0.) && (k + 2 >= n || d(k) <= d(k + 1));
        if d(k) <= 0.6 * strongest
            && local_min
            && (best == 0 || k.abs_diff(centre) < best.abs_diff(centre))
        {
            best = k;
        }
    }
    if best == 0 {
        return None;
    }
    let mut offset = 0.;
    if best >= 2 && best + 2 < n {
        let (a, b, c) = (d(best - 1), d(best), d(best + 1));
        let den = a - 2. * b + c;
        if den.abs() > 1e-9 {
            offset = (0.5 * (a - c) / den).clamp(-0.5, 0.5);
        }
    }
    let s = -reach + (best as f64 + offset) * step;
    // Width: walk inward to 90 % and outward to 10 % of the local step.
    let level = |f: f64| lo + f * (hi - lo);
    let mut inner = best;
    while inner > 0 && v[inner] < level(0.9) {
        inner -= 1;
    }
    let mut outer = best;
    while outer + 1 < n && v[outer] > level(0.1) {
        outer += 1;
    }
    let width = (outer as f64 - inner as f64) * step;
    Some((s, width))
}

/// Measure the four sheet edges in `image` near the approximate quad and
/// return corners at the intersections of the fitted edge lines. The quad is
/// clockwise in image coordinates. Returns `None` when an edge is not found.
pub fn refine(image: &GrayImage, quad: [Pt; 4], reach_px: f64) -> Option<Refined> {
    let centre = [
        quad.iter().map(|p| p[0]).sum::<f64>() / 4.,
        quad.iter().map(|p| p[1]).sum::<f64>() / 4.,
    ];
    let mut sides = [SideFit::default(); 4];
    let mut lines = Vec::new();
    let mut points = Vec::new();
    for i in 0..4 {
        let a = quad[i];
        let b = quad[(i + 1) % 4];
        let len = distance(a, b);
        if len < 20. {
            return None;
        }
        let t = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let mut normal = [t[1], -t[0]];
        let mid = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
        if (mid[0] - centre[0]) * normal[0] + (mid[1] - centre[1]) * normal[1] < 0. {
            normal = [-normal[0], -normal[1]];
        }
        let count = (len / 5.).clamp(16., 80.) as usize;
        let mut found = Vec::new();
        let mut widths = Vec::new();
        for k in 0..count {
            let f = 0.06 + 0.88 * k as f64 / (count - 1) as f64;
            let p = [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])];
            if let Some((s, w)) = edge_along(image, p, normal, reach_px) {
                found.push((f, [p[0] + s * normal[0], p[1] + s * normal[1]]));
                widths.push(w);
            }
        }
        if found.len() < count / 2 || found.len() < 8 {
            return None;
        }
        let (n, off, deviation, inliers) = fit_side(&found, normal)?;
        widths.sort_by(f64::total_cmp);
        sides[i] = SideFit {
            normal: n,
            offset: off,
            points: inliers.len(),
            deviation_px: deviation,
            width_px: widths[widths.len() / 2],
        };
        points.push(inliers);
        lines.push((n, off));
    }
    let mut corners = [[0.; 2]; 4];
    for i in 0..4 {
        corners[i] = intersect(lines[(i + 3) % 4], lines[i])?;
        // A refinement that moves a corner far is a different object.
        if distance(corners[i], quad[i]) > reach_px * 2. {
            return None;
        }
    }
    Some(Refined {
        corners,
        sides,
        points,
    })
}

/// Robust total least squares line of one side, oriented along `outward`,
/// and its deviation from straightness (bow or bent ends) in pixels.
/// Normal, offset, deviation in pixels, inlier points.
type SideLine = (Pt, f64, f64, Vec<(f64, Pt)>);
fn fit_side(found: &[(f64, Pt)], outward: Pt) -> Option<SideLine> {
    let mut keep: Vec<(f64, Pt)> = found.to_vec();
    let pts = |k: &[(f64, Pt)]| k.iter().map(|x| x.1).collect::<Vec<_>>();
    let mut fit = fit_line(&pts(&keep))?;
    for _ in 0..2 {
        let r: Vec<_> = keep
            .iter()
            .map(|(_, p)| (p[0] * fit.0[0] + p[1] * fit.0[1] - fit.1).abs())
            .collect();
        let mut sorted = r.clone();
        sorted.sort_by(f64::total_cmp);
        let limit = (sorted[sorted.len() / 2] * 3.).max(0.75);
        let next: Vec<_> = keep
            .iter()
            .zip(&r)
            .filter(|(_, r)| **r <= limit)
            .map(|(p, _)| *p)
            .collect();
        if next.len() < 6 {
            break;
        }
        keep = next;
        fit = fit_line(&pts(&keep))?;
    }
    let (mut n, mut off, _) = fit;
    if n[0] * outward[0] + n[1] * outward[1] < 0. {
        n = [-n[0], -n[1]];
        off = -off;
    }
    // Bow (sagitta) from a quadratic fit of the residuals along the side,
    // plus the 90th percentile of what is left: curled ends and bowed
    // middles both count, isolated texture hits do not.
    let res: Vec<(f64, f64)> = found
        .iter()
        .map(|(t, p)| (*t, p[0] * n[0] + p[1] * n[1] - off))
        .collect();
    let quad = fit_quadratic(&res);
    let mut dev: Vec<_> = res
        .iter()
        .map(|&(t, r)| (r - (quad[0] + quad[1] * t + quad[2] * t * t)).abs())
        .collect();
    dev.sort_by(f64::total_cmp);
    let sagitta = quad[2].abs() / 4.;
    let deviation = sagitta.max(dev[(dev.len() * 9 / 10).min(dev.len() - 1)]);
    Some((n, off, deviation, keep))
}

/// Sum of squared distances of undistorted edge points to their side lines.
/// Clipped sum of squared distances of undistorted edge points to their
/// side lines. Lines are refitted without points beyond `clip`, and those
/// points add `clip^2` only, so a kinked (curled) end cannot steer the fit.
fn straightness(points: &[Vec<(f64, Pt)>], radial: &Radial, clip: f64) -> (f64, usize) {
    let mut sum = 0.;
    let mut n = 0;
    for side in points {
        let u: Vec<Pt> = side.iter().map(|(_, p)| radial.undistort(*p)).collect();
        let Some(mut fit) = fit_line(&u) else {
            continue;
        };
        for _ in 0..2 {
            let keep: Vec<Pt> = u
                .iter()
                .copied()
                .filter(|q| (q[0] * fit.0[0] + q[1] * fit.0[1] - fit.1).abs() <= clip)
                .collect();
            if keep.len() < 6 {
                break;
            }
            fit = fit_line(&keep).unwrap_or(fit);
        }
        for q in &u {
            sum += (q[0] * fit.0[0] + q[1] * fit.0[1] - fit.1)
                .powi(2)
                .min(clip * clip);
            n += 1;
        }
    }
    (sum, n)
}

/// Lens found from straight sheet edges (plumb-line method).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LensFit {
    /// Value to use: the best fit, shrunk towards 0 by its uncertainty.
    pub k1: f64,
    /// Best fit before shrinking, and its standard error.
    pub k1_fit: f64,
    pub k1_error: f64,
    /// RMS edge straightness before and after correction, pixels.
    pub rms_before: f64,
    pub rms_after: f64,
}
/// Typical size of uncorrected radial distortion in phone JPEGs (prior).
const LENS_PRIOR: f64 = 0.015;
/// Find the radial term that makes the four sheet edges straightest. Edges
/// near the photo centre carry little information, so the result is shrunk
/// towards zero by its own standard error.
pub fn fit_lens(points: &[Vec<(f64, Pt)>], centre: Pt, scale: f64) -> LensFit {
    // Noise scale from the straight fit, then a clip at 3 sigma (>= 0.5 px).
    let mut r0 = Vec::new();
    for side in points {
        let u: Vec<Pt> = side.iter().map(|x| x.1).collect();
        if let Some((n, off, _)) = fit_line(&u) {
            r0.extend(u.iter().map(|q| (q[0] * n[0] + q[1] * n[1] - off).abs()));
        }
    }
    r0.sort_by(f64::total_cmp);
    let mad = r0.get(r0.len() / 2).copied().unwrap_or(0.5);
    let mut clip = (3. * 1.4826 * mad).max(0.5);
    let mut k1 = 0.;
    let sse = |k: f64, clip: f64| {
        straightness(
            points,
            &Radial {
                k1: k,
                centre,
                scale,
            },
            clip,
        )
        .0
    };
    let n_pts = straightness(
        points,
        &Radial {
            k1: 0.,
            centre,
            scale,
        },
        clip,
    )
    .1;
    let before = sse(0., clip);
    for round in 0..2 {
        let mut best = (0., f64::INFINITY);
        let mut k = -0.08;
        while k <= 0.0801 {
            let c = sse(k, clip);
            if c < best.1 {
                best = (k, c);
            }
            k += 0.0025;
        }
        let (mut lo, mut hi) = (best.0 - 0.0025, best.0 + 0.0025);
        let g = 0.618_033_988_75;
        for _ in 0..30 {
            let a = hi - g * (hi - lo);
            let b = lo + g * (hi - lo);
            if sse(a, clip) < sse(b, clip) {
                hi = b;
            } else {
                lo = a;
            }
        }
        k1 = (lo + hi) / 2.;
        if round == 0 {
            // Tighter clip from the corrected residuals.
            let rms = (sse(k1, clip) / n_pts.max(1) as f64).sqrt();
            clip = (3. * rms).max(0.5);
        }
    }
    let n = n_pts.max(1) as f64;
    let after = sse(k1, clip);
    let sigma2 = (after / n).max(1e-6);
    let h = 0.002;
    let curvature = (sse(k1 + h, clip) + sse(k1 - h, clip) - 2. * after) / (h * h);
    let var = if curvature > 0. {
        2. * sigma2 / curvature
    } else {
        f64::INFINITY
    };
    let shrink = LENS_PRIOR.powi(2) / (LENS_PRIOR.powi(2) + var);
    LensFit {
        k1: k1 * shrink,
        k1_fit: k1,
        k1_error: var.sqrt(),
        rms_before: (before / n).sqrt(),
        rms_after: sigma2.sqrt(),
    }
}
/// Refit the sides and corners after removing lens distortion.
pub fn undistort_sides(r: &Refined, radial: &Radial) -> Option<Refined> {
    let mut sides = r.sides;
    let mut lines = Vec::new();
    let mut points = Vec::new();
    for (i, side) in r.points.iter().enumerate() {
        let u: Vec<(f64, Pt)> = side
            .iter()
            .map(|(t, p)| (*t, radial.undistort(*p)))
            .collect();
        let (n, off, deviation, inliers) = fit_side(&u, r.sides[i].normal)?;
        sides[i].normal = n;
        sides[i].offset = off;
        sides[i].deviation_px = deviation;
        sides[i].points = inliers.len();
        lines.push((n, off));
        points.push(inliers);
    }
    let mut corners = [[0.; 2]; 4];
    for i in 0..4 {
        corners[i] = intersect(lines[(i + 3) % 4], lines[i])?;
    }
    Some(Refined {
        corners,
        sides,
        points,
    })
}

/// Camera tilt from a plane homography mapping sheet mm to image pixels.
/// The principal point is assumed at the image centre. Returns the tilt in
/// degrees and whether the focal length could be solved from the photo.
pub fn camera_tilt(mm_to_px: &Homography, width: u32, height: u32) -> (f64, bool) {
    let p = camera_pose(mm_to_px, width, height);
    (p.tilt_deg, p.focal_from_photo)
}
/// Camera pose summary from a plane homography (sheet mm to pixels).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pose {
    pub tilt_deg: f64,
    pub focal_px: f64,
    pub focal_from_photo: bool,
    /// How far the sheet's two axes are from equal length and a right angle
    /// for this camera (0 = a flat rectangle of the stated size).
    pub shape_error: f64,
}
/// Tilt, focal length and shape consistency of the reference.
pub fn camera_pose(mm_to_px: &Homography, width: u32, height: u32) -> Pose {
    let h = mm_to_px.0;
    let (cx, cy) = (width as f64 / 2., height as f64 / 2.);
    // Shift the image origin to the centre: H' = T H.
    let col = |j: usize| [h[j] - cx * h[6 + j], h[3 + j] - cy * h[6 + j], h[6 + j]];
    let (h1, h2) = (col(0), col(1));
    let long = width.max(height) as f64;
    let a1 = h1[0] * h2[0] + h1[1] * h2[1];
    let b1 = h1[2] * h2[2];
    let a2 = h1[0] * h1[0] + h1[1] * h1[1] - h2[0] * h2[0] - h2[1] * h2[1];
    let b2 = h1[2] * h1[2] - h2[2] * h2[2];
    // Least squares for u = 1/f^2 in a*u + b = 0 (two orthonormality rules).
    let scale = (a1 * a1 + a2 * a2).sqrt();
    let u = -(a1 * b1 + a2 * b2) / (a1 * a1 + a2 * a2).max(1e-300);
    let solved = (scale > 0.)
        && u.is_finite()
        && u > 0.
        && (0.4 * long..=3.0 * long).contains(&(1. / u.sqrt()))
        // Near-frontal views carry no focal information.
        && ((b1 * b1 + b2 * b2).sqrt() * long * long / scale) > 0.02;
    let f = if solved { 1. / u.sqrt() } else { 0.8 * long };
    let r1 = [h1[0] / f, h1[1] / f, h1[2]];
    let r2 = [h2[0] / f, h2[1] / f, h2[2]];
    let norm = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let (n1, n2) = (norm(r1), norm(r2));
    if n1 == 0. || n2 == 0. {
        return Pose {
            tilt_deg: 0.,
            focal_px: f,
            focal_from_photo: false,
            shape_error: 1.,
        };
    }
    let cos = (r1[0] * r2[0] + r1[1] * r2[1] + r1[2] * r2[2]) / (n1 * n2);
    let shape_error = (n1 / n2 - 1.).abs().max(cos.abs());
    let r1 = r1.map(|v| v / n1);
    let r2 = r2.map(|v| v / n2);
    let r3 = [
        r1[1] * r2[2] - r1[2] * r2[1],
        r1[2] * r2[0] - r1[0] * r2[2],
        r1[0] * r2[1] - r1[1] * r2[0],
    ];
    let n3 = norm(r3);
    let tilt_deg = if n3 == 0. {
        0.
    } else {
        (r3[2].abs() / n3).clamp(0., 1.).acos().to_degrees()
    };
    Pose {
        tilt_deg,
        focal_px: f,
        focal_from_photo: solved,
        shape_error,
    }
}

/// Brightness evenness inside the sheet: 15th / 85th percentile of a grid of
/// samples inset 15 % from the edges. `px_of` maps sheet fractions to pixels.
pub fn shade_ratio(image: &GrayImage, px_of: impl Fn(f64, f64) -> Option<Pt>) -> f64 {
    let mut v = Vec::new();
    for j in 0..14 {
        for i in 0..10 {
            let u = 0.15 + 0.7 * i as f64 / 9.;
            let w = 0.15 + 0.7 * j as f64 / 13.;
            if let Some(p) = px_of(u, w)
                && let Some(s) = sample(image, p)
            {
                v.push(s);
            }
        }
    }
    if v.len() < 20 {
        return 1.;
    }
    v.sort_by(f64::total_cmp);
    let low = v[v.len() * 15 / 100];
    let high = v[v.len() * 85 / 100].max(1.);
    (low / high).clamp(0., 1.)
}

/// Measurements of one reference, for `verdict`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Measures {
    pub tilt_deg: f64,
    pub focal_from_photo: bool,
    pub shape_error: f64,
    /// Largest edge deviation from straight, processed pixels.
    pub deviation_px: f64,
    /// Median 10-90 % edge width, processed pixels.
    pub width_px: f64,
    pub mm_per_px: f64,
    pub shade: f64,
    pub lens_k1: f64,
    pub edges_found: bool,
    pub edges_expected: bool,
    pub corrected: bool,
}
impl Measures {
    pub fn from_refined(r: Option<&Refined>) -> Self {
        let Some(r) = r else {
            return Self {
                shade: 1.,
                ..Default::default()
            };
        };
        let mut w: Vec<_> = r.sides.iter().map(|s| s.width_px).collect();
        w.sort_by(f64::total_cmp);
        Self {
            deviation_px: r.sides.iter().map(|s| s.deviation_px).fold(0., f64::max),
            width_px: (w[1] + w[2]) / 2.,
            edges_found: true,
            shade: 1.,
            ..Default::default()
        }
    }
}
/// Build the verdict from measurements. Messages say what to do.
pub fn verdict(sheet: SheetKind, name: &str, m: &Measures, limits: &Limits) -> ReferenceCheck {
    let tilt = (m.tilt_deg, m.focal_from_photo);
    let deviation = m.deviation_px * m.mm_per_px;
    let width = m.width_px;
    let shade = m.shade;
    let mut check = ReferenceCheck {
        sheet,
        verdict: Verdict::Ok,
        reasons: Vec::new(),
        tilt_deg: tilt.0,
        focal_from_photo: tilt.1,
        edge_deviation_mm: deviation,
        edge_width_mm: width * m.mm_per_px,
        edge_width_px: width,
        shape_error: m.shape_error,
        lens_k1: m.lens_k1,
        shade_ratio: shade,
        corners_refined: m.edges_found,
        corrected: m.corrected,
    };
    if tilt.0 > limits.tilt_reject_deg {
        check.add("tilt", Verdict::Reject, tilt.0, format!(
            "The phone is tilted about {:.0} degrees. Retake the photo from straight above the paper (less than {:.0} degrees).",
            tilt.0, limits.tilt_warn_deg));
    } else if tilt.0 > limits.tilt_warn_deg {
        check.add("tilt", Verdict::Warn, tilt.0, format!(
            "The phone is tilted about {:.0} degrees. Hold it more nearly straight above the paper for better scale.",
            tilt.0));
    }
    if !m.edges_found && m.edges_expected {
        check.add("edges_not_found", Verdict::Warn, 0., format!(
            "The edges of the {name} are not clear. Check the yellow corners or select them yourself."));
    }
    if deviation > limits.curl_reject_mm {
        check.add("curl", Verdict::Reject, deviation, format!(
            "An edge of the {name} is bent by about {deviation:.1} mm. Flatten curled paper (or use the normal camera lens) and retake."));
    } else if deviation > limits.curl_warn_mm {
        check.add("curl", Verdict::Warn, deviation, format!(
            "An edge of the {name} is bent by about {deviation:.1} mm. Flatten the paper if it is curled."));
    }
    if width > limits.blur_reject_px {
        check.add("blur", Verdict::Reject, width, format!(
            "The photo is blurred (edges about {width:.0} pixels wide). Hold the phone still, tap to focus and retake."));
    } else if width > limits.blur_warn_px {
        check.add("blur", Verdict::Warn, width, format!(
            "The photo is a little blurred (edges about {width:.0} pixels wide). A sharper photo gives better outlines."));
    }
    if m.mm_per_px > limits.detail_warn_mm {
        check.add("low_detail", Verdict::Warn, m.mm_per_px, format!(
            "The photo shows only {:.1} mm per pixel. Move the phone closer, or photograph fewer pieces at a time.", m.mm_per_px));
    }
    if m.shape_error > limits.shape_reject {
        check.add("shape", Verdict::Reject, m.shape_error, format!(
            "The {name} does not look like a flat rectangle of its size (off by about {:.0} %). It may be curled, folded or a different paper size. Flatten it or choose the right sheet.",
            m.shape_error * 100.));
    } else if m.shape_error > limits.shape_warn {
        check.add("shape", Verdict::Warn, m.shape_error, format!(
            "The {name} looks slightly out of shape (about {:.1} %). Check that it is flat and the chosen sheet size is right.",
            m.shape_error * 100.));
    }
    if shade < limits.shade_reject {
        check.add("shadow", Verdict::Reject, shade, format!(
            "A strong shadow lies across the {name}. Move the light or the phone so no shadow falls on the paper."));
    } else if shade < limits.shade_warn {
        check.add(
            "shadow",
            Verdict::Warn,
            shade,
            format!(
                "The light on the {name} is uneven or partly shaded. Check outlines near shadows."
            ),
        );
    }
    check
}

/// A4 PDF of the BETA calibration sheet: a black frame whose inner white
/// window is the measured reference, two 100 mm check bars and short text.
pub fn calibration_sheet_pdf() -> Vec<u8> {
    use beta_sheet::*;
    use std::fmt::Write as _;
    let scale = 72. / 25.4;
    let [pw, ph] = PAPER;
    let mut c = format!("q {scale:.8} 0 0 -{scale:.8} 0 {:.8} cm\n0 g\n", ph * scale);
    let [fx, fy] = FRAME_ORIGIN;
    let [fw, fh] = FRAME;
    // Frame as four filled bands (even-odd is avoided for simple viewers).
    for (x, y, w, h) in [
        (fx, fy, fw, BAND),
        (fx, fy + fh - BAND, fw, BAND),
        (fx, fy, BAND, fh),
        (fx + fw - BAND, fy, BAND, fh),
    ] {
        writeln!(c, "{x:.4} {y:.4} {w:.4} {h:.4} re f").ok();
    }
    // Two 100 mm check bars inside the window, with end ticks every 10 mm.
    let x0 = fx + BAND + 18.;
    for (bx, by, horizontal) in [
        (x0, fy + BAND + 60., true),
        (fx + BAND + 30., fy + BAND + 90., false),
    ] {
        if horizontal {
            writeln!(c, "{bx:.4} {by:.4} 100 0.5 re f").ok();
            for k in 0..=10 {
                let t = if k % 5 == 0 { 6. } else { 3. };
                writeln!(
                    c,
                    "{:.4} {:.4} 0.3 {t:.4} re f",
                    bx + k as f64 * 10. - 0.15,
                    by - t
                )
                .ok();
            }
        } else {
            writeln!(c, "{bx:.4} {by:.4} 0.5 100 re f").ok();
            for k in 0..=10 {
                let t = if k % 5 == 0 { 6. } else { 3. };
                writeln!(
                    c,
                    "{:.4} {:.4} {t:.4} 0.3 re f",
                    bx + 0.5,
                    by + k as f64 * 10. - 0.15
                )
                .ok();
            }
        }
    }
    c.push_str("Q\n");
    // Text, in PDF points with y up.
    let line = |c: &mut String, x: f64, y_mm: f64, size: f64, s: &str| {
        writeln!(
            c,
            "BT /F1 {size} Tf {:.3} {:.3} Td ({s}) Tj ET",
            x * scale,
            (ph - y_mm) * scale
        )
        .ok();
    };
    let tx = fx + BAND + 6.;
    let ty = fy + BAND + 10.;
    line(&mut c, tx, ty, 14., "BETA calibration sheet");
    line(
        &mut c,
        tx,
        ty + 7.,
        9.,
        "Print on A4 at 100% (actual size). Turn off fit-to-page.",
    );
    line(
        &mut c,
        tx,
        ty + 12.,
        9.,
        "Check both bars with a steel ruler: each must be 100 mm (+/- 0.5 mm).",
    );
    line(
        &mut c,
        tx,
        ty + 17.,
        9.,
        "If a bar is wrong, the printer is scaling: fix the setting and print again.",
    );
    line(
        &mut c,
        tx,
        ty + 22.,
        9.,
        "Lay flat on dark cloth beside the pattern pieces. Do not cover the black frame.",
    );
    line(
        &mut c,
        tx,
        ty + 27.,
        9.,
        "The scan measures the white window inside the frame (166 x 253 mm).",
    );
    line(&mut c, x0, fy + BAND + 50., 8., "100 mm");
    line(&mut c, fx + BAND + 40., fy + BAND + 140., 8., "100 mm");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.4} {:.4}] /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R >>",
            pw * scale,
            ph * scale
        ),
        format!("<< /Length {} >>\nstream\n{}endstream", c.len(), c),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, obj).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes(),
    );
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::fit_homography;
    use image::Luma;

    fn sheet_image(blur: f32) -> (GrayImage, [Pt; 4]) {
        let q = [[100.5, 80.5], [310.5, 80.5], [310.5, 377.5], [100.5, 377.5]];
        // Pixel x is inside when its centre x + 0.5 > 100.5, so the edges lie
        // on whole pixel boundaries: x 101..310, y 81..377.
        let mut img = GrayImage::from_fn(480, 460, |x, y| {
            let inside = (x as f64 + 0.5) > q[0][0]
                && (x as f64 + 0.5) < q[1][0]
                && (y as f64 + 0.5) > q[0][1]
                && (y as f64 + 0.5) < q[2][1];
            Luma([if inside { 235 } else { 40 }])
        });
        if blur > 0. {
            img = image::imageops::blur(&img, blur);
        }
        (img, [[101., 81.], [310., 81.], [310., 377.], [101., 377.]])
    }

    #[test]
    fn refine_moves_rough_corners_to_the_edges_and_measures_blur() {
        let (img, truth) = sheet_image(0.);
        let rough = [[104., 77.], [306., 84.], [314., 373.], [97., 381.]];
        let r = refine(&img, rough, 10.).unwrap();
        for (a, b) in r.corners.iter().zip(truth) {
            assert!(distance(*a, b) < 0.6, "{a:?} vs {b:?}");
        }
        assert!(r.sides.iter().all(|s| s.deviation_px < 0.6));
        let sharp = r.sides[0].width_px;
        let (blurred, _) = sheet_image(3.);
        let b = refine(&blurred, rough, 12.).unwrap();
        assert!(
            b.sides[0].width_px > sharp + 3.,
            "{} vs {sharp}",
            b.sides[0].width_px
        );
        for (a, t) in b.corners.iter().zip(truth) {
            assert!(distance(*a, t) < 1., "{a:?}");
        }
    }

    #[test]
    fn bent_edge_is_reported_as_curl() {
        let (mut img, _) = sheet_image(0.);
        // Lift the middle of the bottom edge outward by up to 6 px.
        for x in 100..311 {
            let bulge = 6. * (1. - ((x as f64 - 205.) / 105.).powi(2)).max(0.);
            for y in 377..(377 + bulge.round() as u32) {
                img[(x, y)] = Luma([235]);
            }
        }
        let rough = [[100., 80.], [310., 80.], [310., 377.], [100., 377.]];
        let r = refine(&img, rough, 12.).unwrap();
        assert!(r.sides[2].deviation_px > 4., "{:?}", r.sides[2]);
        let mut m = Measures::from_refined(Some(&r));
        m.mm_per_px = 1.;
        m.tilt_deg = 5.;
        let check = verdict(SheetKind::A4, "A4 sheet", &m, &Limits::default());
        assert_eq!(check.verdict, Verdict::Reject);
        assert!(check.reasons.iter().any(|r| r.code == "curl"));
    }

    #[test]
    fn tilt_is_zero_overhead_and_grows_with_perspective() {
        let mm = [[0., 0.], [210., 0.], [210., -297.], [0., -297.]];
        let front = [[900., 500.], [1110., 500.], [1110., 797.], [900., 797.]];
        let h = fit_homography(&mm.into_iter().zip(front).collect::<Vec<_>>()).unwrap();
        assert!(camera_tilt(&h, 2000, 1500).0 < 1.);
        // Project a sheet through a pinhole camera tilted 30 degrees.
        let f = 1600.;
        let (s, c) = 30_f64.to_radians().sin_cos();
        let project = |p: Pt| {
            let (x, y, z) = (p[0] - 105., (p[1] + 148.5) * c, 900. + (p[1] + 148.5) * s);
            [1000. + f * x / z, 750. - f * y / z]
        };
        let img = mm.map(project);
        let h = fit_homography(&mm.into_iter().zip(img).collect::<Vec<_>>()).unwrap();
        let (tilt, solved) = camera_tilt(&h, 2000, 1500);
        assert!(solved);
        assert!((tilt - 30.).abs() < 1.5, "{tilt}");
        let m = Measures {
            tilt_deg: tilt,
            focal_from_photo: solved,
            mm_per_px: 0.5,
            shade: 1.,
            ..Default::default()
        };
        let check = verdict(SheetKind::A4, "A4 sheet", &m, &Limits::default());
        assert!(camera_pose(&h, 2000, 1500).shape_error < 0.01);
        assert!(
            check
                .reasons
                .iter()
                .any(|r| r.code == "tilt" && r.level == Verdict::Warn)
        );
        let m = Measures {
            tilt_deg: 40.,
            mm_per_px: 0.5,
            shade: 1.,
            ..Default::default()
        };
        let check = verdict(SheetKind::A4, "A4 sheet", &m, &Limits::default());
        assert_eq!(check.verdict, Verdict::Reject);
    }

    #[test]
    fn shadow_and_blur_limits_give_plain_reasons() {
        let (img, q) = sheet_image(0.);
        let px = |u: f64, v: f64| Some([q[0][0] + u * 210., q[0][1] + v * 297.]);
        assert!(shade_ratio(&img, px) > 0.95);
        let mut shaded = img.clone();
        for y in 80..378 {
            for x in 100..200 {
                shaded[(x, y)] = Luma([110]);
            }
        }
        let ratio = shade_ratio(&shaded, px);
        assert!(ratio < 0.6, "{ratio}");
        let m = Measures {
            shade: ratio,
            mm_per_px: 0.5,
            edges_expected: true,
            ..Default::default()
        };
        let check = verdict(
            SheetKind::Letter,
            SheetKind::Letter.label(),
            &m,
            &Limits::default(),
        );
        assert_eq!(check.verdict, Verdict::Reject);
        assert!(check.reasons[1].message.contains("Letter sheet"));
    }

    #[test]
    fn plumb_line_finds_the_lens_term_from_straight_edges() {
        let radial = Radial {
            k1: 0.02,
            centre: [1000., 750.],
            scale: 1000.,
        };
        let rect = [[1100., 200.], [1800., 200.], [1800., 1200.], [1100., 1200.]];
        let mut points = Vec::new();
        for i in 0..4 {
            let (a, b) = (rect[i], rect[(i + 1) % 4]);
            points.push(
                (0..60)
                    .map(|k| {
                        let t = 0.06 + 0.88 * k as f64 / 59.;
                        (
                            t,
                            radial.distort([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]),
                        )
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let fit = fit_lens(&points, radial.centre, radial.scale);
        assert!(
            (fit.k1_fit - 0.02).abs() < 0.001 && fit.k1_error < 0.001,
            "{fit:?}"
        );
        assert!((fit.k1 - 0.02).abs() < 0.001, "{fit:?}");
        assert!(fit.rms_after < 0.05 && fit.rms_before > 0.3, "{fit:?}");
        let side = |n: Pt| SideFit {
            normal: n,
            ..Default::default()
        };
        let sides = [
            side([0., -1.]),
            side([1., 0.]),
            side([0., 1.]),
            side([-1., 0.]),
        ];
        let r = Refined {
            corners: rect,
            sides,
            points,
        };
        let u = undistort_sides(
            &r,
            &Radial {
                k1: fit.k1,
                ..radial
            },
        )
        .unwrap();
        for (a, b) in u.corners.iter().zip(rect) {
            assert!(distance(*a, b) < 0.5, "{a:?} {b:?}");
        }
        assert!(u.sides.iter().all(|s| s.deviation_px < 0.2));
    }

    #[test]
    fn sheet_sizes_and_calibration_pdf() {
        assert_eq!(SheetKind::A3.size_mm(), [297., 420.]);
        assert_eq!(beta_sheet::WINDOW, [166., 253.]);
        assert!((SheetKind::Letter.ratio() - 0.7727).abs() < 1e-3);
        let pdf = calibration_sheet_pdf();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/MediaBox [0 0 595.2756 841.8898]"));
        assert!(text.contains("100 mm") && text.trim_end().ends_with("%%EOF"));
    }
}
