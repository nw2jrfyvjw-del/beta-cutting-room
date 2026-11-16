//! Write the CC BY 4.0 round-trip regression fixtures in `testdata/dxf/roundtrip/`.
//!
//! Every shape is drafted here from simple formulas by Project BETA. The writer
//! below is independent of the crate's own exporter, so the tests check the
//! reader against geometry it did not write. `expected.json` stores the source
//! geometry in millimetres, computed before any DXF text is written.
//!
//! Run from `marker/`: `cargo run -p beta-marker-dxf --example make_roundtrip_fixtures`
use anyhow::Result;
use beta_marker_core::Pt;
use serde_json::{Value, json};
use std::{fmt::Write, path::PathBuf};

const ALLOWANCE: f64 = 10.0;

fn cubic(a: Pt, b: Pt, c: Pt, d: Pt, steps: usize) -> Vec<Pt> {
    (1..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let u = 1.0 - t;
            [
                u * u * u * a[0] + 3. * u * u * t * b[0] + 3. * u * t * t * c[0] + t * t * t * d[0],
                u * u * u * a[1] + 3. * u * u * t * b[1] + 3. * u * t * t * c[1] + t * t * t * d[1],
            ]
        })
        .collect()
}
/// Outward miter offset of a counter-clockwise polygon. Exact on straight edges.
fn offset(seam: &[Pt], d: f64) -> Vec<Pt> {
    let n = seam.len();
    let normal = |i: usize| {
        let (a, b) = (seam[i], seam[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        [dy / l, -dx / l]
    };
    (0..n)
        .map(|i| {
            let (p, q) = (normal((i + n - 1) % n), normal(i));
            let k = d / (1.0 + p[0] * q[0] + p[1] * q[1]);
            [
                seam[i][0] + k * (p[0] + q[0]),
                seam[i][1] + k * (p[1] + q[1]),
            ]
        })
        .collect()
}
fn round(p: Pt) -> Pt {
    [(p[0] * 1e6).round() / 1e6, (p[1] * 1e6).round() / 1e6]
}
fn rounded(v: &[Pt]) -> Vec<Pt> {
    v.iter().map(|p| round(*p)).collect()
}
/// A 6 mm slit notch at a cut-line vertex, pointing into the piece.
fn notch(cut: &[Pt], i: usize) -> Vec<Pt> {
    let n = cut.len();
    let (a, b) = (cut[(i + n - 1) % n], cut[(i + 1) % n]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy);
    let inward = [-dy / l, dx / l];
    vec![
        cut[i],
        [cut[i][0] + 6. * inward[0], cut[i][1] + 6. * inward[1]],
    ]
}
fn closed(v: &[Pt]) -> Vec<Pt> {
    let mut out = v.to_vec();
    out.push(v[0]);
    out
}

struct Piece {
    name: &'static str,
    size: &'static str,
    quantity: u32,
    /// Expected copies after import with default pairing.
    copies: (u32, u32),
    material: &'static str,
    cut: Vec<Pt>,
    sew: Option<Vec<Pt>>,
    grain: [Pt; 2],
    notches: Vec<Vec<Pt>>,
    drills: Vec<Pt>,
    drill_circles: Vec<Pt>,
    /// (layer, points); closed shapes repeat their first point.
    lines: Vec<(i32, Vec<Pt>)>,
    texts: Vec<String>,
    fold: Option<[Pt; 2]>,
    /// Rule anchors: (outline index, rule id).
    anchors: Vec<(usize, &'static str)>,
}

fn front() -> Piece {
    let mut seam = vec![[0., 0.], [120., 0.], [240., 0.], [240., 150.], [240., 300.]];
    seam.extend(cubic(
        [240., 300.],
        [205., 320.],
        [185., 370.],
        [180., 420.],
        16,
    ));
    seam.push([80., 440.]);
    seam.extend(cubic([80., 440.], [70., 400.], [30., 380.], [0., 380.], 16));
    let cut = rounded(&offset(&seam, ALLOWANCE));
    let seam = rounded(&seam);
    Piece {
        name: "Front",
        size: "M",
        quantity: 2,
        copies: (1, 1),
        material: "Shell",
        notches: vec![vec![cut[1]], notch(&cut, 3), notch(&cut, 12)],
        drills: vec![[60., 250.], [180., 250.]],
        drill_circles: vec![[120., 200.]],
        lines: vec![
            (8, vec![[100., -10.], [120., 120.], [140., -10.]]),
            (
                11,
                closed(&[[50., 230.], [190., 230.], [190., 330.], [50., 330.]]),
            ),
        ],
        sew: Some(closed(&seam)),
        grain: [[120., 60.], [120., 360.]],
        texts: vec!["Annotation: Face side up".into()],
        cut,
        fold: None,
        anchors: vec![],
    }
}
fn sleeve() -> Piece {
    let mut seam = vec![[60., 0.], [260., 0.], [320., 380.]];
    seam.extend(cubic(
        [320., 380.],
        [290., 470.],
        [220., 520.],
        [160., 520.],
        12,
    ));
    seam.extend(cubic(
        [160., 520.],
        [100., 520.],
        [30., 470.],
        [0., 380.],
        12,
    ));
    let cut = rounded(&offset(&seam, ALLOWANCE));
    let seam = rounded(&seam);
    let apex = cut.iter().position(|p| (p[0] - 160.).abs() < 1e-6).unwrap();
    Piece {
        name: "Sleeve",
        size: "M",
        quantity: 2,
        copies: (2, 0),
        material: "Shell",
        notches: vec![vec![cut[apex]], notch(&cut, 7), notch(&cut, 21)],
        drills: vec![],
        drill_circles: vec![],
        lines: vec![(8, vec![[60., 30.], [260., 30.]])],
        sew: Some(closed(&seam)),
        grain: [[160., 40.], [160., 460.]],
        texts: vec![],
        cut,
        fold: None,
        anchors: vec![],
    }
}
fn pocket() -> Piece {
    let seam = vec![[0., 0.], [140., 0.], [140., 150.], [0., 150.]];
    let cut = rounded(&offset(&seam, ALLOWANCE));
    Piece {
        name: "Pocket",
        size: "M",
        quantity: 1,
        copies: (1, 0),
        material: "Shell",
        notches: vec![vec![[30., 160.]], vec![[110., 160.]]],
        drills: vec![[20., 20.], [120., 20.]],
        drill_circles: vec![],
        lines: vec![(8, vec![[-10., 130.], [150., 130.]])],
        sew: Some(closed(&seam)),
        grain: [[70., 20.], [70., 130.]],
        texts: vec![],
        cut,
        fold: None,
        anchors: vec![],
    }
}
/// Half back on fold: the straight edge on x = 0 is the fold.
fn half_back() -> Piece {
    let mut cut = vec![[0., -10.], [240., -10.], [240., 300.]];
    cut.extend(cubic(
        [240., 300.],
        [215., 330.],
        [195., 380.],
        [190., 430.],
        12,
    ));
    cut.push([90., 450.]);
    cut.extend(cubic([90., 450.], [70., 430.], [30., 425.], [0., 425.], 12));
    Piece {
        name: "Back",
        size: "M",
        quantity: 1,
        copies: (1, 0),
        material: "Shell",
        cut: rounded(&cut),
        sew: None,
        grain: [[100., 50.], [100., 350.]],
        notches: vec![vec![[240., 150.], [234., 150.]]],
        drills: vec![[100., 200.]],
        drill_circles: vec![],
        lines: vec![],
        texts: vec![],
        fold: Some([[0., -10.], [0., 425.]]),
        anchors: vec![],
    }
}
/// Base M panel for grading. Every corner has a rule; the hem midpoint has none.
fn graded_panel() -> Piece {
    Piece {
        name: "Graded panel",
        size: "M",
        quantity: 1,
        copies: (1, 0),
        material: "Shell",
        cut: vec![
            [0., 0.],
            [100., 0.],
            [200., 0.],
            [200., 300.],
            [120., 340.],
            [0., 300.],
        ],
        sew: None,
        grain: [[100., 40.], [100., 260.]],
        notches: vec![],
        drills: vec![],
        drill_circles: vec![],
        lines: vec![],
        texts: vec![],
        fold: None,
        anchors: vec![(0, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5")],
    }
}
const SIZES: [&str; 4] = ["S", "M", "L", "XL"];
/// Cumulative rule movement from M, mm.
fn rules() -> Vec<(&'static str, [Pt; 4])> {
    vec![
        ("1", [[5., 5.], [0., 0.], [-5., -5.], [-10., -10.]]),
        ("2", [[-5., 5.], [0., 0.], [5., -5.], [10., -10.]]),
        ("3", [[-5., -10.], [0., 0.], [5., 10.], [10., 20.]]),
        ("4", [[-2.5, -12.], [0., 0.], [2.5, 12.], [5., 24.]]),
        ("5", [[5., -10.], [0., 0.], [-5., 10.], [-10., 20.]]),
    ]
}
fn graded_outline(size: usize) -> Vec<Pt> {
    let base = graded_panel().cut;
    let r = rules();
    let moved = |i: usize, id: &str| {
        let d = r.iter().find(|x| x.0 == id).unwrap().1[size];
        [base[i][0] + d[0], base[i][1] + d[1]]
    };
    let p0 = moved(0, "1");
    let p2 = moved(2, "2");
    // Unnumbered midpoint: movement interpolated by distance along the outline.
    let t = 0.5;
    let d0 = r[0].1[size];
    let d2 = r[1].1[size];
    let mid = [
        base[1][0] + (1. - t) * d0[0] + t * d2[0],
        base[1][1] + (1. - t) * d0[1] + t * d2[1],
    ];
    vec![p0, mid, p2, moved(3, "3"), moved(4, "4"), moved(5, "5")]
}

struct Dxf {
    out: String,
    scale: f64,
}
impl Dxf {
    fn pair(&mut self, code: i32, value: impl std::fmt::Display) {
        let _ = writeln!(self.out, "{code}\n{value}");
    }
    fn point(&mut self, code: i32, p: Pt) {
        self.pair(code, format_args!("{:.10}", p[0] / self.scale));
        self.pair(code + 10, format_args!("{:.10}", p[1] / self.scale));
    }
    fn text(&mut self, at: Pt, label: &str) {
        self.pair(0, "TEXT");
        self.pair(8, 15);
        self.point(10, at);
        self.pair(40, 3);
        self.pair(1, label);
    }
    fn line(&mut self, layer: i32, a: Pt, b: Pt) {
        self.pair(0, "LINE");
        self.pair(8, layer);
        self.point(10, a);
        self.point(11, b);
    }
    fn poly(&mut self, layer: i32, points: &[Pt], closed: bool) {
        self.pair(0, "POLYLINE");
        self.pair(8, layer);
        self.pair(66, 1);
        self.point(10, [0., 0.]);
        self.pair(70, i32::from(closed));
        for &p in points {
            self.pair(0, "VERTEX");
            self.pair(8, layer);
            self.point(10, p);
        }
        self.pair(0, "SEQEND");
        self.pair(8, layer);
    }
    fn point_entity(&mut self, layer: i32, p: Pt) {
        self.pair(0, "POINT");
        self.pair(8, layer);
        self.point(10, p);
    }
}
#[derive(Clone, Copy)]
struct Options {
    /// Millimetres per drawing unit.
    scale: f64,
    /// $INSUNITS value, or None for no header unit.
    insunits: Option<i32>,
    units_text: Option<&'static str>,
    astm: bool,
    unsupported: bool,
}
fn drawing(pieces: &[Piece], o: Options) -> String {
    let mut d = Dxf {
        out: String::new(),
        scale: o.scale,
    };
    d.pair(
        999,
        if o.astm {
            "Original Project BETA ASTM-style round-trip exercise; CC BY 4.0"
        } else {
            "Original Project BETA AAMA-style round-trip exercise; CC BY 4.0"
        },
    );
    d.pair(0, "SECTION");
    d.pair(2, "HEADER");
    d.pair(9, "$ACADVER");
    d.pair(1, "AC1009");
    if let Some(u) = o.insunits {
        d.pair(9, "$INSUNITS");
        d.pair(70, u);
    }
    d.pair(0, "ENDSEC");
    d.pair(0, "SECTION");
    d.pair(2, "BLOCKS");
    for (i, p) in pieces.iter().enumerate() {
        d.pair(0, "BLOCK");
        d.pair(8, 0);
        d.pair(2, format!("RT_{i}"));
        d.pair(70, 0);
        d.point(10, [0., 0.]);
        d.poly(1, &p.cut, true);
        d.line(7, p.grain[0], p.grain[1]);
        for n in &p.notches {
            if n.len() == 2 {
                d.line(4, n[0], n[1]);
            } else {
                d.point_entity(4, n[0]);
            }
        }
        for &c in &p.drills {
            d.point_entity(13, c);
        }
        for &c in &p.drill_circles {
            d.pair(0, "CIRCLE");
            d.pair(8, 13);
            d.point(10, c);
            d.pair(40, 3. / o.scale);
        }
        for (layer, pts) in &p.lines {
            d.poly(*layer, pts, false);
        }
        if let Some(s) = &p.sew {
            d.poly(14, s, false);
        }
        if let Some([a, b]) = p.fold {
            d.line(6, a, b);
        }
        for (i, id) in &p.anchors {
            d.text(p.cut[*i], &format!("#{id}"));
        }
        for t in &p.texts {
            d.text([p.grain[0][0], p.grain[0][1] + 20.], t);
        }
        d.text([0., 0.], &format!("Piece Name: {}", p.name));
        d.text([0., 0.], &format!("Size: {}", p.size));
        d.text([0., 0.], &format!("Quantity: {}", p.quantity));
        d.text([0., 0.], &format!("Material: {}", p.material));
        if o.unsupported && i == 0 {
            // An ellipse and a hatch inside the piece, and geometry on an unused layer.
            d.pair(0, "ELLIPSE");
            d.pair(8, 8);
            d.point(10, [120., 280.]);
            d.point(11, [30., 0.]);
            d.pair(40, 0.5);
            d.pair(0, "HATCH");
            d.pair(8, 1);
            d.point(10, [0., 0.]);
            d.pair(2, "SOLID");
            d.line(5, [20., 20.], [60., 20.]);
        }
        d.pair(0, "ENDBLK");
        d.pair(8, 0);
    }
    d.pair(0, "ENDSEC");
    d.pair(0, "SECTION");
    d.pair(2, "ENTITIES");
    d.text([0., 0.], "Style Name: RT-TEE");
    if let Some(u) = o.units_text {
        d.text([0., 0.], &format!("Units: {u}"));
    }
    for i in 0..pieces.len() {
        d.pair(0, "INSERT");
        d.pair(8, 0);
        d.pair(2, format!("RT_{i}"));
        d.point(10, [0., 0.]);
    }
    if o.unsupported {
        d.pair(0, "DIMENSION");
        d.pair(8, 9);
        d.point(10, [0., -50.]);
        d.pair(0, "LWPOLYLINE");
        d.pair(8, 1);
        d.pair(90, 2);
        d.pair(70, 0);
        d.point(10, [600., 0.]);
        d.point(10, [700., 0.]);
    }
    d.pair(0, "ENDSEC");
    d.pair(0, "EOF");
    d.out
}
fn expected(p: &Piece) -> Value {
    let mut cut = p.cut.clone();
    let mut drills: Vec<Pt> = p.drills.iter().chain(&p.drill_circles).copied().collect();
    let mut notches = p.notches.clone();
    if let Some([a, b]) = p.fold {
        // Unfold around the fold line x = a.x: reflect the outline and marks.
        assert!((a[0] - b[0]).abs() < 1e-9);
        let x = a[0];
        let mirrored: Vec<Pt> = cut[1..cut.len() - 1]
            .iter()
            .rev()
            .map(|q| [2. * x - q[0], q[1]])
            .collect();
        cut.extend(mirrored);
        drills.extend(
            p.drills
                .iter()
                .map(|q| [2. * x - q[0], q[1]])
                .collect::<Vec<_>>(),
        );
        notches.extend(
            p.notches
                .iter()
                .map(|n| n.iter().map(|q| [2. * x - q[0], q[1]]).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
        );
    }
    json!({
        "name": p.name, "size": p.size, "quantity": p.copies.0, "mirror_quantity": p.copies.1,
        "material": p.material, "outline": cut, "grain": p.grain, "notches": notches, "drills": drills,
        "lines": p.lines.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>(),
        "sew": p.sew, "texts": p.texts, "fold_line": p.fold,
    })
}
fn main() -> Result<()> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/roundtrip");
    std::fs::create_dir_all(&dir)?;
    let set = || vec![front(), sleeve(), pocket()];
    let base = Options {
        scale: 1.,
        insunits: Some(4),
        units_text: Some("METRIC"),
        astm: false,
        unsupported: false,
    };
    let unsupported = json!([
        {"item": "ELLIPSE entity", "layer": "8", "count": 1},
        {"item": "HATCH entity", "layer": "1", "count": 1},
        {"item": "DIMENSION entity", "layer": "9", "count": 1},
        {"item": "LINE in a piece", "layer": "5", "count": 1},
        {"item": "LWPOLYLINE outside any piece", "layer": "1", "count": 1},
    ]);
    // (file name, pieces, options, units, dialect, expected not-imported report)
    type Case<'a> = (&'a str, Vec<Piece>, Options, &'a str, &'a str, Value);
    let cases: Vec<Case> = vec![
        ("rt-mm.dxf", set(), base, "mm", "aama", json!([])),
        (
            "rt-inch.dxf",
            set(),
            Options {
                scale: 25.4,
                insunits: Some(1),
                units_text: Some("ENGLISH"),
                ..base
            },
            "inch",
            "aama",
            json!([]),
        ),
        (
            "rt-cm.dxf",
            set(),
            Options {
                scale: 10.,
                insunits: Some(5),
                units_text: None,
                ..base
            },
            "cm",
            "aama",
            json!([]),
        ),
        (
            "rt-units-text-inch.dxf",
            set(),
            Options {
                scale: 25.4,
                insunits: None,
                units_text: Some("ENGLISH"),
                ..base
            },
            "inch",
            "aama",
            json!([]),
        ),
        (
            "rt-astm-mm.dxf",
            set(),
            Options { astm: true, ..base },
            "mm",
            "astm",
            json!([]),
        ),
        (
            "rt-unsupported-mm.dxf",
            set(),
            Options {
                unsupported: true,
                ..base
            },
            "mm",
            "aama",
            unsupported,
        ),
        (
            "rt-fold-mm.dxf",
            vec![half_back()],
            base,
            "mm",
            "aama",
            json!([]),
        ),
    ];
    let mut manifest = vec![];
    for (file, pieces, o, units, dialect, unsupported) in cases {
        std::fs::write(dir.join(file), drawing(&pieces, o))?;
        manifest.push(json!({
            "file": file, "units": units, "dialect": dialect, "allowance_mm": ALLOWANCE,
            "pieces": pieces.iter().map(expected).collect::<Vec<_>>(), "unsupported": unsupported,
        }));
    }
    // Graded base + rule table.
    std::fs::write(
        dir.join("rt-graded-base-mm.dxf"),
        drawing(&[graded_panel()], base),
    )?;
    let mut rul = String::from(
        "// Original Project BETA round-trip grading exercise, CC BY 4.0\nSIZES: S M L XL\nBASE: M\nUNITS: MM\nMODE: CUMULATIVE\n",
    );
    for (id, d) in rules() {
        let _ = writeln!(
            rul,
            "RULE: {id} {}",
            d.iter()
                .map(|p| format!("{},{}", p[0], p[1]))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    rul.push_str("END\n");
    std::fs::write(dir.join("rt-graded.rul"), &rul)?;
    manifest.push(json!({
        "file": "rt-graded-base-mm.dxf", "rules": "rt-graded.rul", "units": "mm", "dialect": "aama",
        "graded": SIZES.iter().enumerate().map(|(i, s)| json!({"size": s, "outline": graded_outline(i)})).collect::<Vec<_>>(),
        "pieces": [], "unsupported": [],
    }));
    let text = serde_json::to_string_pretty(&json!({"fixtures": manifest}))? + "\n";
    std::fs::write(dir.join("expected.json"), text)?;
    println!("wrote {}", dir.display());
    Ok(())
}
