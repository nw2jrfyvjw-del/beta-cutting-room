//! Realistic synthetic phone photos of paper patterns, for accuracy evidence.
//!
//! A pinhole camera (tilt, turn, height, focal length, radial lens terms)
//! looks at a dark cloth floor. Pattern pieces lie flat on the floor; the
//! reference sheet is a mesh that can curl up from one edge. Paper and cloth
//! have texture; light has a gradient, vignetting and soft shadows; the
//! sensor adds shot and read noise, blur and JPEG compression.
//!
//! This is synthetic data. It does not replace real factory photos.
#![allow(clippy::needless_range_loop)]
//!
//! Floor coordinates: mm, x right, y away from the photographer (y up in a
//! top view), z up. The reference sheet is portrait: its short side runs
//! along x before the camera turns.
use crate::reference::{SheetKind, beta_sheet};
use anyhow::{Result, ensure};
use beta_marker_core::Pt;
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};

type P3 = [f64; 3];
fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Deterministic xorshift random numbers.
#[derive(Debug, Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1).wrapping_mul(0x9e3779b97f4a7c15) | 1)
    }
    pub fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn gauss(&mut self) -> f64 {
        let u = self.uniform().max(1e-12);
        let v = self.uniform();
        (-2. * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}
/// Smooth value noise in 0..1 from a lattice hash.
fn hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (y as u64).wrapping_mul(0xc2b2ae3d27d4eb4f)
        ^ seed.wrapping_mul(0x165667b19e3779f9);
    h ^= h >> 29;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 32;
    (h >> 11) as f64 / (1u64 << 53) as f64
}
fn value_noise(x: f64, y: f64, seed: u64) -> f64 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (sx, sy) = (fx * fx * (3. - 2. * fx), fy * fy * (3. - 2. * fy));
    let (ix, iy) = (x0 as i64, y0 as i64);
    let a = hash(ix, iy, seed);
    let b = hash(ix + 1, iy, seed);
    let c = hash(ix, iy + 1, seed);
    let d = hash(ix + 1, iy + 1, seed);
    (a * (1. - sx) + b * sx) * (1. - sy) + (c * (1. - sx) + d * sx) * sy
}

/// Phone camera: pinhole with radial distortion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Camera {
    pub size: [u32; 2],
    /// Focal length in pixels.
    pub focal: f64,
    /// Floor point on the optical axis.
    pub aim: Pt,
    /// Camera to aim point, mm.
    pub distance: f64,
    /// Angle of the optical axis from straight down, degrees.
    pub tilt_deg: f64,
    /// Direction the camera leans towards, degrees about the vertical.
    pub turn_deg: f64,
    /// Rotation of the phone about its own axis, degrees.
    pub roll_deg: f64,
    pub k1: f64,
    pub k2: f64,
}
struct Basis {
    origin: P3,
    right: P3,
    down: P3,
    forward: P3,
}
impl Camera {
    fn basis(&self) -> Basis {
        let (st, ct) = self.tilt_deg.to_radians().sin_cos();
        let (sy, cy) = self.turn_deg.to_radians().sin_cos();
        let (sr, cr) = self.roll_deg.to_radians().sin_cos();
        // Straight down: right = +x, image down = -y, forward = -z.
        let rot_x = |v: P3| [v[0], v[1] * ct - v[2] * st, v[1] * st + v[2] * ct];
        let rot_z = |v: P3| [v[0] * cy - v[1] * sy, v[0] * sy + v[1] * cy, v[2]];
        let r0 = [cr, -sr, 0.];
        let d0 = [-sr, -cr, 0.];
        let right = rot_z(rot_x(r0));
        let down = rot_z(rot_x(d0));
        let forward = rot_z(rot_x([0., 0., -1.]));
        let origin = [
            self.aim[0] - forward[0] * self.distance,
            self.aim[1] - forward[1] * self.distance,
            -forward[2] * self.distance,
        ];
        Basis {
            origin,
            right,
            down,
            forward,
        }
    }
    fn centre(&self) -> Pt {
        [self.size[0] as f64 / 2., self.size[1] as f64 / 2.]
    }
    fn half(&self) -> f64 {
        self.size[0].max(self.size[1]) as f64 / 2.
    }
    fn distort(&self, p: Pt) -> Pt {
        let c = self.centre();
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let r2 = (dx * dx + dy * dy) / (self.half() * self.half());
        let f = 1. + self.k1 * r2 + self.k2 * r2 * r2;
        [c[0] + dx * f, c[1] + dy * f]
    }
    fn undistort(&self, p: Pt) -> Pt {
        let c = self.centre();
        let mut q = p;
        for _ in 0..8 {
            let (dx, dy) = (q[0] - c[0], q[1] - c[1]);
            let r2 = (dx * dx + dy * dy) / (self.half() * self.half());
            let f = 1. + self.k1 * r2 + self.k2 * r2 * r2;
            q = [c[0] + (p[0] - c[0]) / f, c[1] + (p[1] - c[1]) / f];
        }
        q
    }
    /// Floor/3-D point to photo pixel (pixel centres at +0.5).
    pub fn project(&self, p: P3) -> Option<Pt> {
        let b = self.basis();
        let v = sub(p, b.origin);
        let z = dot(v, b.forward);
        if z <= 1. {
            return None;
        }
        let c = self.centre();
        Some(self.distort([
            c[0] + self.focal * dot(v, b.right) / z,
            c[1] + self.focal * dot(v, b.down) / z,
        ]))
    }
}
/// Pixel to floor point for a whole image at once (fast path).
struct Rays {
    cam: Camera,
    basis: Basis,
}
impl Rays {
    fn floor(&self, px: Pt) -> Option<Pt> {
        let q = self.cam.undistort(px);
        let c = self.cam.centre();
        let b = &self.basis;
        let (u, w) = (
            (q[0] - c[0]) / self.cam.focal,
            (q[1] - c[1]) / self.cam.focal,
        );
        let d = [
            b.right[0] * u + b.down[0] * w + b.forward[0],
            b.right[1] * u + b.down[1] * w + b.forward[1],
            b.right[2] * u + b.down[2] * w + b.forward[2],
        ];
        if d[2] >= -1e-9 {
            return None;
        }
        let t = -b.origin[2] / d[2];
        Some([b.origin[0] + t * d[0], b.origin[1] + t * d[1]])
    }
}

/// Edge of the reference sheet that lifts (0 = near short edge, 1 = right
/// long edge, 2 = far short edge, 3 = left long edge).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Curl {
    pub edge: usize,
    /// Height of the lifted edge above the floor, mm.
    pub lift_mm: f64,
    /// Width of the curled band, mm.
    pub width_mm: f64,
}
/// Soft shadow: polygon on the floor, brightness factor inside, edge width.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shadow {
    pub polygon: Vec<Pt>,
    pub factor: f64,
    pub penumbra_mm: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Light {
    /// Brightness change per metre along `direction` (fraction).
    pub gradient: f64,
    pub direction_deg: f64,
    /// Corner darkening of the lens (fraction at the image corner).
    pub vignette: f64,
    pub shadows: Vec<Shadow>,
    /// Overall exposure (1 = paper near 235 grey).
    pub exposure: f64,
}
impl Default for Light {
    fn default() -> Self {
        Self {
            gradient: 0.15,
            direction_deg: 30.,
            vignette: 0.12,
            shadows: Vec::new(),
            exposure: 1.,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sensor {
    /// Shot noise scale (grey levels at full white).
    pub shot: f64,
    /// Read noise, grey levels.
    pub read: f64,
    /// Gaussian blur sigma in photo pixels (focus, hand shake).
    pub blur_px: f32,
    pub jpeg_quality: u8,
}
impl Default for Sensor {
    fn default() -> Self {
        Self {
            shot: 2.5,
            read: 1.5,
            blur_px: 0.7,
            jpeg_quality: 88,
        }
    }
}
/// A piece drawn on the floor, with its truth landmarks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimPiece {
    pub id: String,
    /// Cut outline on the floor, mm (includes V notches).
    pub outline: Vec<Pt>,
    /// V-notch mouth centres on the outline.
    pub notches: Vec<Pt>,
    pub drills: Vec<Pt>,
    pub grain: [Pt; 2],
    /// Paper colour (RGB).
    pub colour: [f64; 3],
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimScene {
    pub name: String,
    pub sheet: SheetKind,
    /// Lower-left corner of the reference paper on the floor.
    pub sheet_origin: Pt,
    pub curl: Option<Curl>,
    pub pieces: Vec<SimPiece>,
    pub camera: Camera,
    pub light: Light,
    pub sensor: Sensor,
    /// Cloth colour (RGB).
    pub floor: [f64; 3],
    pub seed: u64,
}
/// What a scorer needs to know about a rendered scene.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Truth {
    pub name: String,
    pub sheet: SheetKind,
    /// Reference rectangle corners on the floor (window for the BETA
    /// sheet), counter-clockwise from lower-left, before any curl.
    pub reference_floor: [Pt; 4],
    /// The same corners in photo pixels, as photographed (with curl).
    pub reference_px: [Pt; 4],
    pub pieces: Vec<SimPiece>,
    pub camera: Camera,
    pub curl: Option<Curl>,
    pub shadows_on_sheet: bool,
    pub blur_px: f32,
    pub jpeg_quality: u8,
}

/// Paper size of the sheet (BETA sheet prints on A4).
fn paper_size(kind: SheetKind) -> [f64; 2] {
    match kind {
        SheetKind::BetaSheet => beta_sheet::PAPER,
        k => k.size_mm(),
    }
}
/// Reference rectangle inside the paper: `[x0, y0, w, h]` in paper mm (y up).
fn reference_rect(kind: SheetKind) -> [f64; 4] {
    match kind {
        SheetKind::BetaSheet => {
            let ph = beta_sheet::PAPER[1];
            let x0 = beta_sheet::FRAME_ORIGIN[0] + beta_sheet::BAND;
            let top = beta_sheet::FRAME_ORIGIN[1] + beta_sheet::BAND;
            let [w, h] = beta_sheet::WINDOW;
            [x0, ph - top - h, w, h]
        }
        k => {
            let [w, h] = k.size_mm();
            [0., 0., w, h]
        }
    }
}

/// Coverage-antialiased polygon fill into an RGB(A) float texture.
struct Texture {
    w: usize,
    h: usize,
    ppm: f64,
    /// Floor mm of texel (0,0)'s top-left corner (x, y_top).
    origin: Pt,
    rgb: Vec<[f32; 3]>,
    alpha: Vec<f32>,
}
impl Texture {
    fn new(
        width_mm: f64,
        height_mm: f64,
        ppm: f64,
        origin: Pt,
        fill: impl Fn(f64, f64) -> [f64; 3],
    ) -> Self {
        let w = (width_mm * ppm).ceil() as usize;
        let h = (height_mm * ppm).ceil() as usize;
        let mut rgb = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let x = origin[0] + (i as f64 + 0.5) / ppm;
                let y = origin[1] - (j as f64 + 0.5) / ppm;
                let c = fill(x, y);
                rgb.push([c[0] as f32, c[1] as f32, c[2] as f32]);
            }
        }
        Self {
            w,
            h,
            ppm,
            origin,
            rgb,
            alpha: vec![0.; w * h],
        }
    }
    /// Fill `poly` (floor mm) with `colour(x, y)`, blending by coverage.
    fn fill(&mut self, poly: &[Pt], colour: impl Fn(f64, f64) -> [f64; 3]) {
        let sub = 4;
        let to_tex = |p: Pt| {
            [
                (p[0] - self.origin[0]) * self.ppm,
                (self.origin[1] - p[1]) * self.ppm,
            ]
        };
        let q: Vec<Pt> = poly.iter().map(|&p| to_tex(p)).collect();
        let ymin = q
            .iter()
            .map(|p| p[1])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.) as usize;
        let ymax = (q
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as usize)
            .min(self.h);
        let mut cover = vec![0f32; self.w];
        for j in ymin..ymax {
            cover.iter_mut().for_each(|c| *c = 0.);
            let (mut lo, mut hi) = (self.w, 0);
            for s in 0..sub {
                let y = j as f64 + (s as f64 + 0.5) / sub as f64;
                let mut xs = Vec::new();
                for k in 0..q.len() {
                    let (a, b) = (q[k], q[(k + 1) % q.len()]);
                    if (a[1] > y) != (b[1] > y) {
                        xs.push(a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]));
                    }
                }
                xs.sort_by(f64::total_cmp);
                for pair in xs.chunks(2) {
                    if pair.len() < 2 {
                        continue;
                    }
                    let (x0, x1) = (pair[0].max(0.), pair[1].min(self.w as f64));
                    if x1 <= x0 {
                        continue;
                    }
                    let (i0, i1) = (x0.floor() as usize, (x1.ceil() as usize).min(self.w));
                    lo = lo.min(i0);
                    hi = hi.max(i1);
                    for i in i0..i1 {
                        let c = (x1.min(i as f64 + 1.) - x0.max(i as f64)).max(0.);
                        cover[i] += c as f32 / sub as f32;
                    }
                }
            }
            for i in lo..hi.min(self.w) {
                let a = cover[i].min(1.);
                if a <= 0. {
                    continue;
                }
                let x = self.origin[0] + (i as f64 + 0.5) / self.ppm;
                let y = self.origin[1] - (j as f64 + 0.5) / self.ppm;
                let c = colour(x, y);
                let t = &mut self.rgb[j * self.w + i];
                for k in 0..3 {
                    t[k] = t[k] * (1. - a) + c[k] as f32 * a;
                }
                let al = &mut self.alpha[j * self.w + i];
                *al = *al + a * (1. - *al);
            }
        }
    }
    fn line(&mut self, a: Pt, b: Pt, width: f64, colour: [f64; 3]) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]).max(1e-9);
        let n = [-d[1] / l * width / 2., d[0] / l * width / 2.];
        self.fill(
            &[
                [a[0] + n[0], a[1] + n[1]],
                [b[0] + n[0], b[1] + n[1]],
                [b[0] - n[0], b[1] - n[1]],
                [a[0] - n[0], a[1] - n[1]],
            ],
            |_, _| colour,
        );
    }
    fn disc(&mut self, c: Pt, r: f64, colour: [f64; 3]) {
        let poly: Vec<Pt> = (0..32)
            .map(|k| {
                let t = k as f64 / 32. * std::f64::consts::TAU;
                [c[0] + r * t.cos(), c[1] + r * t.sin()]
            })
            .collect();
        self.fill(&poly, |_, _| colour);
    }
    fn sample(&self, x: f64, y: f64) -> Option<([f64; 3], f64)> {
        let u = (x - self.origin[0]) * self.ppm - 0.5;
        let v = (self.origin[1] - y) * self.ppm - 0.5;
        if u < 0. || v < 0. || u > (self.w - 1) as f64 || v > (self.h - 1) as f64 {
            return None;
        }
        let (i, j) = (u.floor() as usize, v.floor() as usize);
        let (i1, j1) = ((i + 1).min(self.w - 1), (j + 1).min(self.h - 1));
        let (fx, fy) = (u - i as f64, v - j as f64);
        let w = [
            (1. - fx) * (1. - fy),
            fx * (1. - fy),
            (1. - fx) * fy,
            fx * fy,
        ];
        let idx = [
            j * self.w + i,
            j * self.w + i1,
            j1 * self.w + i,
            j1 * self.w + i1,
        ];
        let mut c = [0.; 3];
        let mut a = 0.;
        for k in 0..4 {
            for ch in 0..3 {
                c[ch] += w[k] * self.rgb[idx[k]][ch] as f64;
            }
            a += w[k] * self.alpha[idx[k]] as f64;
        }
        Some((c, a))
    }
}

fn paper_texture(x: f64, y: f64, base: [f64; 3], seed: u64) -> [f64; 3] {
    let fibre = value_noise(x * 2.5, y * 2.5, seed) - 0.5;
    let blotch = value_noise(x / 25., y / 25., seed + 7) - 0.5;
    let v = 1. + 0.025 * fibre + 0.02 * blotch;
    base.map(|c| c * v)
}
fn cloth_texture(x: f64, y: f64, base: [f64; 3], seed: u64) -> [f64; 3] {
    let weave = (x * 2.2).sin() * (y * 2.2).cos();
    let slub = value_noise(x / 3., y / 9., seed) - 0.5;
    let fold = value_noise(x / 120., y / 120., seed + 3) - 0.5;
    let v = 1. + 0.10 * weave + 0.12 * slub + 0.25 * fold;
    base.map(|c| c * v)
}
fn signed_distance(poly: &[Pt], p: Pt) -> f64 {
    let d = crate::geometry::outline_distance(p, poly);
    if crate::geometry::contains(poly, p) {
        -d
    } else {
        d
    }
}

/// Floor position of a sheet-paper point (paper mm, y up), before curl.
fn sheet_floor(scene: &SimScene, u: f64, v: f64) -> Pt {
    [scene.sheet_origin[0] + u, scene.sheet_origin[1] + v]
}
/// 3-D position of a paper point with curl. The curled band keeps its arc
/// length: points move inwards as they rise.
fn sheet_point(scene: &SimScene, u: f64, v: f64) -> P3 {
    let [pw, ph] = paper_size(scene.sheet);
    let Some(c) = scene.curl else {
        let p = sheet_floor(scene, u, v);
        return [p[0], p[1], 0.];
    };
    // Distance from the lifting edge, and inward direction (paper mm).
    let (d, inward): (f64, Pt) = match c.edge % 4 {
        0 => (v, [0., 1.]),
        1 => (pw - u, [-1., 0.]),
        2 => (ph - v, [0., -1.]),
        _ => (u, [1., 0.]),
    };
    if d >= c.width_mm {
        let p = sheet_floor(scene, u, v);
        return [p[0], p[1], 0.];
    }
    // Profile z(s) = lift * (1 - s/w)^2 for horizontal s from the band's
    // inner end; integrate arc length from the flat part outwards.
    let w = c.width_mm;
    // Arc length from the band's inner end to this paper point.
    let target = w - d;
    let z_at = |t: f64| c.lift_mm * (t / w).powi(2);
    let n = 2000;
    let dx = w / n as f64;
    let (mut x, mut z, mut arc) = (0., 0., 0.);
    for _ in 0..n {
        let (nx, nz) = (x + dx, z_at(x + dx));
        let seg = (dx * dx + (nz - z) * (nz - z)).sqrt();
        if arc + seg >= target {
            let f = (target - arc) / seg;
            x += dx * f;
            z += (nz - z) * f;
            break;
        }
        arc += seg;
        x = nx;
        z = nz;
    }
    // Paper distance d maps to horizontal distance (w - x) from the edge line.
    let shift = (w - x) - d;
    let (du, dv) = (inward[0] * shift, inward[1] * shift);
    let p = sheet_floor(scene, u + du, v + dv);
    [p[0], p[1], z]
}

/// Render the scene. Returns the photo and the truth record.
pub fn render(scene: &SimScene) -> Result<(RgbImage, Truth)> {
    let cam = &scene.camera;
    ensure!(cam.size[0] >= 64 && cam.size[1] >= 64, "Photo too small");
    let [w, h] = cam.size;
    // Floor extent: everything the camera can see, clamped.
    let rays = Rays {
        cam: cam.clone(),
        basis: cam.basis(),
    };
    // The texture covers the pieces; the cloth elsewhere is procedural.
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in scene.pieces.iter().flat_map(|p| p.outline.iter()) {
        for c in 0..2 {
            lo[c] = lo[c].min(p[c] - 5.);
            hi[c] = hi[c].max(p[c] + 5.);
        }
    }
    if !lo[0].is_finite() {
        lo = [0., 0.];
        hi = [1., 1.];
    }
    ensure!(
        hi[0] - lo[0] < 2500. && hi[1] - lo[1] < 2500.,
        "Pieces too large for the simulator"
    );
    let ppm = 6.;
    let floor_seed = scene.seed ^ 0xf100;
    let base = scene.floor;
    let mut tex = Texture::new(
        hi[0] - lo[0] + 2.,
        hi[1] - lo[1] + 2.,
        ppm,
        [lo[0] - 1., hi[1] + 1.],
        |x, y| cloth_texture(x, y, base, floor_seed),
    );
    for (n, p) in scene.pieces.iter().enumerate() {
        let colour = p.colour;
        let seed = scene.seed + 100 + n as u64;
        tex.fill(&p.outline, |x, y| paper_texture(x, y, colour, seed));
        let ink = [62., 60., 66.];
        tex.line(p.grain[0], p.grain[1], 0.7, ink);
        // Small arrow heads at both ends.
        for (a, b) in [(p.grain[0], p.grain[1]), (p.grain[1], p.grain[0])] {
            let d = [a[0] - b[0], a[1] - b[1]];
            let l = d[0].hypot(d[1]).max(1e-9);
            let (ux, uy) = (d[0] / l, d[1] / l);
            for s in [-1., 1.] {
                tex.line(
                    a,
                    [a[0] - 6. * ux + s * 3. * uy, a[1] - 6. * uy - s * 3. * ux],
                    0.7,
                    ink,
                );
            }
        }
        for &c in &p.drills {
            tex.disc(c, 1.4, ink);
        }
    }
    // Sheet texture in paper mm with a 2 mm clear margin (alpha 0).
    let [pw, ph] = paper_size(scene.sheet);
    let margin = 2.;
    let sheet_ppm = 6.;
    let mut sheet = Texture::new(
        pw + 2. * margin,
        ph + 2. * margin,
        sheet_ppm,
        [-margin, ph + margin],
        |_, _| [0.; 3],
    );
    let paper = [238., 236., 230.];
    let sseed = scene.seed + 55;
    sheet.fill(&[[0., 0.], [pw, 0.], [pw, ph], [0., ph]], |x, y| {
        paper_texture(x, y, paper, sseed)
    });
    if scene.sheet == SheetKind::BetaSheet {
        let [fx, top] = beta_sheet::FRAME_ORIGIN;
        let [fw, fh] = beta_sheet::FRAME;
        let b = beta_sheet::BAND;
        let y1 = ph - top;
        let y0 = y1 - fh;
        let black = [28., 28., 30.];
        for r in [
            [fx, y1 - b, fw, b],
            [fx, y0, fw, b],
            [fx, y0, b, fh],
            [fx + fw - b, y0, b, fh],
        ] {
            sheet.fill(
                &[
                    [r[0], r[1]],
                    [r[0] + r[2], r[1]],
                    [r[0] + r[2], r[1] + r[3]],
                    [r[0], r[1] + r[3]],
                ],
                |_, _| black,
            );
        }
        // Check bar inside the window.
        sheet.line(
            [fx + b + 18., y1 - b - 60.],
            [fx + b + 118., y1 - b - 60.],
            0.5,
            black,
        );
    }
    // Lighting at a floor point and photo pixel.
    let light = &scene.light;
    let (gs, gc) = light.direction_deg.to_radians().sin_cos();
    let centre = cam.aim;
    let lit = |f: Pt, px: Pt| {
        let along = ((f[0] - centre[0]) * gc + (f[1] - centre[1]) * gs) / 1000.;
        let mut l = light.exposure * (1. + light.gradient * along);
        let c = cam.centre();
        let r2 = ((px[0] - c[0]).powi(2) + (px[1] - c[1]).powi(2)) / (c[0] * c[0] + c[1] * c[1]);
        l *= 1. - light.vignette * r2;
        for s in &light.shadows {
            let d = signed_distance(&s.polygon, f);
            let t = (0.5 - d / s.penumbra_mm.max(0.1)).clamp(0., 1.);
            let t = t * t * (3. - 2. * t);
            l *= 1. - (1. - s.factor) * t;
        }
        l
    };
    // Floor pass, one ray per pixel.
    let mut buf = vec![[0f32; 3]; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let px = [x as f64 + 0.5, y as f64 + 0.5];
            let c = match rays.floor(px) {
                Some(f) => {
                    let (rgb, _) = tex
                        .sample(f[0], f[1])
                        .unwrap_or((cloth_texture(f[0], f[1], base, floor_seed), 0.));
                    let l = lit(f, px);
                    rgb.map(|v| v * l)
                }
                None => [10.; 3],
            };
            buf[(y * w + x) as usize] = [c[0] as f32, c[1] as f32, c[2] as f32];
        }
    }
    // Sheet mesh pass (2 mm cells), composited by paper coverage.
    let step = 2.;
    let nu = ((pw + 2. * margin) / step).ceil() as usize;
    let nv = ((ph + 2. * margin) / step).ceil() as usize;
    let mut verts = Vec::with_capacity((nu + 1) * (nv + 1));
    for j in 0..=nv {
        for i in 0..=nu {
            let u = -margin + (i as f64 * step).min(pw + 2. * margin);
            let v = -margin + (j as f64 * step).min(ph + 2. * margin);
            let p3 = sheet_point(scene, u, v);
            verts.push((cam.project(p3), [u, v], [p3[0], p3[1]]));
        }
    }
    let idx = |i: usize, j: usize| j * (nu + 1) + i;
    for j in 0..nv {
        for i in 0..nu {
            for tri in [
                [idx(i, j), idx(i + 1, j), idx(i + 1, j + 1)],
                [idx(i, j), idx(i + 1, j + 1), idx(i, j + 1)],
            ] {
                let (Some(a), Some(b), Some(c)) =
                    (verts[tri[0]].0, verts[tri[1]].0, verts[tri[2]].0)
                else {
                    continue;
                };
                let det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                if det.abs() < 1e-9 {
                    continue;
                }
                let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.) as u32;
                let x1 = (a[0].max(b[0]).max(c[0]).ceil() as u32).min(w);
                let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.) as u32;
                let y1 = (a[1].max(b[1]).max(c[1]).ceil() as u32).min(h);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let p = [x as f64 + 0.5, y as f64 + 0.5];
                        let l1 =
                            ((b[0] - p[0]) * (c[1] - p[1]) - (c[0] - p[0]) * (b[1] - p[1])) / det;
                        let l2 =
                            ((c[0] - p[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (c[1] - p[1])) / det;
                        let l3 = 1. - l1 - l2;
                        if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
                            continue;
                        }
                        let uv = |k: usize| verts[tri[k]].1;
                        let fl = |k: usize| verts[tri[k]].2;
                        let u = l1 * uv(0)[0] + l2 * uv(1)[0] + l3 * uv(2)[0];
                        let v = l1 * uv(0)[1] + l2 * uv(1)[1] + l3 * uv(2)[1];
                        let f = [
                            l1 * fl(0)[0] + l2 * fl(1)[0] + l3 * fl(2)[0],
                            l1 * fl(0)[1] + l2 * fl(1)[1] + l3 * fl(2)[1],
                        ];
                        if let Some((rgb, alpha)) = sheet.sample(u, v)
                            && alpha > 0.
                        {
                            let l = lit(f, p);
                            let o = &mut buf[(y * w + x) as usize];
                            for k in 0..3 {
                                o[k] =
                                    o[k] * (1. - alpha as f32) + (rgb[k] * l) as f32 * alpha as f32;
                            }
                        }
                    }
                }
            }
        }
    }
    // Optics blur, then sensor noise and quantisation, then JPEG (by caller).
    let mut img = RgbImage::from_fn(w, h, |x, y| {
        let c = buf[(y * w + x) as usize];
        Rgb(c.map(|v| v.round().clamp(0., 255.) as u8))
    });
    drop(buf);
    if scene.sensor.blur_px > 0. {
        img = image::imageops::blur(&img, scene.sensor.blur_px);
    }
    let mut rng = Rng::new(scene.seed);
    for p in img.pixels_mut() {
        for k in 0..3 {
            let v = p.0[k] as f64;
            let n = scene.sensor.shot * (v / 255.).sqrt() * rng.gauss()
                + scene.sensor.read * rng.gauss();
            p.0[k] = (v + n).round().clamp(0., 255.) as u8;
        }
    }
    // Truth: reference corners on the floor (counter-clockwise from lower
    // left) and as photographed (with curl).
    let r = reference_rect(scene.sheet);
    let corners_paper = [
        [r[0], r[1]],
        [r[0] + r[2], r[1]],
        [r[0] + r[2], r[1] + r[3]],
        [r[0], r[1] + r[3]],
    ];
    let reference_floor = corners_paper.map(|p| sheet_floor(scene, p[0], p[1]));
    let mut reference_px = [[0.; 2]; 4];
    for (k, p) in corners_paper.iter().enumerate() {
        reference_px[k] = cam
            .project(sheet_point(scene, p[0], p[1]))
            .ok_or_else(|| anyhow::anyhow!("Reference corner is behind the camera"))?;
    }
    let sheet_poly: Vec<Pt> = [[0., 0.], [pw, 0.], [pw, ph], [0., ph]]
        .iter()
        .map(|p| sheet_floor(scene, p[0], p[1]))
        .collect();
    let shadows_on_sheet = light.shadows.iter().any(|s| {
        s.polygon
            .iter()
            .any(|&q| crate::geometry::contains(&sheet_poly, q))
            || sheet_poly
                .iter()
                .any(|&q| crate::geometry::contains(&s.polygon, q))
    });
    Ok((
        img,
        Truth {
            name: scene.name.clone(),
            sheet: scene.sheet,
            reference_floor,
            reference_px,
            pieces: scene.pieces.clone(),
            camera: cam.clone(),
            curl: scene.curl,
            shadows_on_sheet,
            blur_px: scene.sensor.blur_px,
            jpeg_quality: scene.sensor.jpeg_quality,
        },
    ))
}

/// JPEG bytes of a rendered photo.
pub fn jpeg(img: &RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(30, 100))
        .encode_image(img)?;
    Ok(out.into_inner())
}

/// Insert a V notch (mouth `width`, `depth` inward) in the longest edge.
pub fn add_notch(outline: &[Pt], width: f64, depth: f64) -> (Vec<Pt>, Pt) {
    let n = outline.len();
    let k = (0..n)
        .max_by(|&a, &b| {
            crate::geometry::distance(outline[a], outline[(a + 1) % n])
                .total_cmp(&crate::geometry::distance(outline[b], outline[(b + 1) % n]))
        })
        .unwrap_or(0);
    let (a, b) = (outline[k], outline[(k + 1) % n]);
    let l = crate::geometry::distance(a, b).max(1e-9);
    let t = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    let s = crate::geometry::area(outline).signum();
    let inward = [-s * t[1], s * t[0]];
    let m = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
    let p1 = [m[0] - t[0] * width / 2., m[1] - t[1] * width / 2.];
    let tip = [m[0] + inward[0] * depth, m[1] + inward[1] * depth];
    let p2 = [m[0] + t[0] * width / 2., m[1] + t[1] * width / 2.];
    let mut out = outline[..=k].to_vec();
    out.extend([p1, tip, p2]);
    out.extend_from_slice(&outline[k + 1..]);
    (out, m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(tilt: f64, curl: Option<Curl>) -> SimScene {
        let (outline, notch) = add_notch(
            &[[300., 120.], [460., 120.], [460., 340.], [300., 340.]],
            4.,
            3.,
        );
        SimScene {
            name: "t".into(),
            sheet: SheetKind::A4,
            sheet_origin: [40., 80.],
            curl,
            pieces: vec![SimPiece {
                id: "p".into(),
                outline,
                notches: vec![notch],
                drills: vec![[380., 200.]],
                grain: [[380., 150.], [380., 310.]],
                colour: [236., 233., 226.],
            }],
            camera: Camera {
                size: [640, 480],
                focal: 520.,
                aim: [260., 230.],
                distance: 700.,
                tilt_deg: tilt,
                turn_deg: 20.,
                roll_deg: 3.,
                k1: 0.01,
                k2: 0.,
            },
            light: Light::default(),
            sensor: Sensor::default(),
            floor: [40., 44., 52.],
            seed: 7,
        }
    }

    #[test]
    fn camera_projection_round_trips_through_floor_rays() {
        let s = scene(25., None);
        let rays = Rays {
            cam: s.camera.clone(),
            basis: s.camera.basis(),
        };
        for p in [[100., 100.], [300., 250.], [420., 330.]] {
            let px = s.camera.project([p[0], p[1], 0.]).unwrap();
            let back = rays.floor(px).unwrap();
            assert!(crate::geometry::distance(back, p) < 1e-6, "{back:?} {p:?}");
        }
    }

    #[test]
    fn render_puts_the_sheet_where_the_truth_says() {
        let (img, truth) = render(&scene(15., None)).unwrap();
        assert_eq!(img.dimensions(), (640, 480));
        // Sheet centre is bright paper, a floor point is dark.
        let c = truth
            .reference_px
            .iter()
            .fold([0., 0.], |a, p| [a[0] + p[0] / 4., a[1] + p[1] / 4.]);
        let paper = img.get_pixel(c[0] as u32, c[1] as u32).0[1];
        assert!(paper > 180, "{paper}");
        let floor = img.get_pixel(5, 5).0[1];
        assert!(floor < 110, "{floor}");
        let bytes = jpeg(&img, 85).unwrap();
        assert_eq!(&bytes[..2], &[0xff, 0xd8]);
    }

    #[test]
    fn curl_lifts_the_edge_and_keeps_paper_length() {
        let s = scene(
            0.,
            Some(Curl {
                edge: 1,
                lift_mm: 10.,
                width_mm: 40.,
            }),
        );
        let p = sheet_point(&s, 210., 100.);
        assert!(p[2] > 8. && p[2] < 10., "{p:?}");
        // The lifted edge moves inwards: horizontal span shrinks.
        assert!(p[0] < 40. + 210. - 0.5, "{p:?}");
        let flat = sheet_point(&s, 100., 100.);
        assert_eq!(flat, [140., 180., 0.]);
        let (_, truth) = render(&s).unwrap();
        assert!(truth.curl.is_some());
    }

    #[test]
    fn notch_is_inserted_in_the_longest_edge() {
        let (o, m) = add_notch(&[[0., 0.], [100., 0.], [100., 40.], [0., 40.]], 4., 3.);
        assert_eq!(o.len(), 7);
        // Equal longest edges: the last one (top) gets the notch.
        assert_eq!(m, [50., 40.]);
        assert!(o.contains(&[50., 37.]));
    }
}
