//! Render the synthetic phone-photo test set for paper-pattern digitizing.
//!
//! cargo run --release -p beta-pattern-digitize --example sim_generate -- \
//!   ../marker/testdata/open/freesewing/bella-M.job.json OUT_DIR [--small]
//!
//! Writes `<case>.jpg` and `<case>.truth.json` per scene, and `index.json`.
//! Synthetic only: real-photo accuracy still needs real factory photos.
use anyhow::Result;
use beta_marker_core::{Job, Pt};
use beta_pattern_digitize::{
    geometry::{area, contains},
    photo_sim::{self, Camera, Curl, Light, Sensor, Shadow, SimPiece, SimScene},
    reference::SheetKind,
};
use std::path::Path;

struct Case {
    name: &'static str,
    tilt: f64,
    turn: f64,
    k1: f64,
    k2: f64,
    curl: Option<Curl>,
    shadow_on: Option<&'static str>,
    blur: f32,
    noisy: bool,
    brown: bool,
}
const fn case(name: &'static str, tilt: f64, turn: f64) -> Case {
    Case {
        name,
        tilt,
        turn,
        k1: 0.008,
        k2: 0.,
        curl: None,
        shadow_on: None,
        blur: 0.7,
        noisy: false,
        brown: false,
    }
}
fn cases() -> Vec<Case> {
    vec![
        case("overhead", 3., 40.),
        case("tilt10", 10., 120.),
        case("tilt20", 20., 200.),
        case("tilt30", 30., 300.),
        case("tilt40", 40., 60.),
        Case {
            k1: 0.03,
            k2: 0.005,
            ..case("lens", 8., 150.)
        },
        Case {
            shadow_on: Some("piece"),
            ..case("shadow-piece", 6., 250.)
        },
        Case {
            shadow_on: Some("sheet"),
            ..case("shadow-sheet", 6., 250.)
        },
        Case {
            curl: Some(Curl {
                edge: 1,
                lift_mm: 3.,
                width_mm: 40.,
            }),
            ..case("curl-small", 5., 80.)
        },
        Case {
            curl: Some(Curl {
                edge: 2,
                lift_mm: 10.,
                width_mm: 50.,
            }),
            ..case("curl-large", 5., 80.)
        },
        Case {
            blur: 2.,
            ..case("blur", 5., 20.)
        },
        Case {
            blur: 4.5,
            ..case("blur-strong", 5., 20.)
        },
        Case {
            noisy: true,
            ..case("dim-noisy-jpeg", 7., 330.)
        },
        Case {
            brown: true,
            ..case("brown-paper", 6., 220.)
        },
    ]
}

fn place(source: &beta_marker_core::Piece, sheet_right: f64, mid_y: f64, seed: u64) -> SimPiece {
    let b = beta_marker_core::geometry::bbox(&source.outline).unwrap();
    let dx = sheet_right + 70. - b[0];
    let dy = mid_y - (b[1] + b[3]) / 2.;
    let mv = |p: Pt| [p[0] + dx, p[1] + dy];
    let outline: Vec<Pt> = source.outline.iter().map(|&p| mv(p)).collect();
    let (outline, notch) = photo_sim::add_notch(&outline, 4., 3.);
    let grain = source
        .grain
        .map(|[a, b]| [mv(a), mv(b)])
        .unwrap_or_else(|| {
            let c = [(b[0] + b[2]) / 2. + dx, (b[1] + b[3]) / 2. + dy];
            [[c[0], c[1] - 80.], [c[0], c[1] + 80.]]
        });
    // A drill hole: centroid if inside, else a point near the grain middle.
    let n = outline.len() as f64;
    let c = [
        outline.iter().map(|p| p[0]).sum::<f64>() / n,
        outline.iter().map(|p| p[1]).sum::<f64>() / n,
    ];
    let mut drill = [c[0] + 25., c[1] + 15.];
    if !contains(&outline, drill) {
        drill = [
            (grain[0][0] + grain[1][0]) / 2. + 20.,
            (grain[0][1] + grain[1][1]) / 2.,
        ];
    }
    let drills = if contains(&outline, drill) {
        vec![drill]
    } else {
        vec![]
    };
    let _ = seed;
    SimPiece {
        id: source.id.clone(),
        outline,
        notches: vec![notch],
        drills,
        grain,
        colour: [236., 233., 226.],
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let job: Job = serde_json::from_slice(&std::fs::read(&args[1])?)?;
    let out = Path::new(&args[2]);
    let small = args.iter().any(|a| a == "--small");
    std::fs::create_dir_all(out)?;
    let size = if small { [1600, 1200] } else { [4000, 3000] };
    let focal = 0.725 * size[0] as f64; // about a 26 mm (equivalent) phone lens
    let mut index = Vec::new();
    let mut seed = 11_u64;
    let sheets = [
        SheetKind::A4,
        SheetKind::A3,
        SheetKind::Letter,
        SheetKind::BetaSheet,
    ];
    for source in job.pieces.iter().take(3) {
        for sheet in sheets {
            for c in cases() {
                if sheet != SheetKind::A4 && !matches!(c.name, "overhead" | "tilt20") {
                    continue;
                }
                seed += 1;
                let paper = match sheet {
                    SheetKind::BetaSheet => [210., 297.],
                    k => k.size_mm(),
                };
                let origin = [60., 60.];
                let mid_y = origin[1] + paper[1] / 2.;
                let mut piece = place(source, origin[0] + paper[0], mid_y, seed);
                if c.brown {
                    piece.colour = [196., 165., 122.];
                }
                let pb = beta_marker_core::geometry::bbox(&piece.outline).unwrap();
                let lo = [origin[0].min(pb[0]), origin[1].min(pb[1])];
                let hi = [
                    (origin[0] + paper[0]).max(pb[2]),
                    (origin[1] + paper[1]).max(pb[3]),
                ];
                let aim = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.];
                let mut shadows = Vec::new();
                match c.shadow_on {
                    Some("piece") => {
                        // A person's shadow over the lower third of the piece.
                        let y = pb[1] + (pb[3] - pb[1]) * 0.35;
                        shadows.push(Shadow {
                            polygon: vec![
                                [pb[0] - 80., pb[1] - 200.],
                                [pb[2] + 150., pb[1] - 200.],
                                [pb[2] + 150., y - 40.],
                                [pb[0] + 60., y + 10.],
                                [pb[0] - 80., y],
                            ],
                            factor: 0.55,
                            penumbra_mm: 35.,
                        });
                    }
                    Some("sheet") => {
                        // A phone-and-hand shadow across half of the sheet.
                        let x = origin[0] + paper[0] * 0.5;
                        shadows.push(Shadow {
                            polygon: vec![
                                [origin[0] - 100., origin[1] - 100.],
                                [x, origin[1] - 100.],
                                [x + 30., origin[1] + paper[1] + 100.],
                                [origin[0] - 100., origin[1] + paper[1] + 100.],
                            ],
                            factor: 0.5,
                            penumbra_mm: 15.,
                        });
                    }
                    _ => {}
                }
                let mut camera = Camera {
                    size,
                    focal,
                    aim,
                    distance: 500.,
                    tilt_deg: c.tilt,
                    turn_deg: c.turn,
                    roll_deg: (seed % 7) as f64 - 3.,
                    k1: c.k1,
                    k2: c.k2,
                };
                // Move back until the sheet and piece fit with a 6 % margin.
                let corners = [
                    [lo[0] - 25., lo[1] - 25.],
                    [hi[0] + 25., lo[1] - 25.],
                    [hi[0] + 25., hi[1] + 25.],
                    [lo[0] - 25., hi[1] + 25.],
                ];
                loop {
                    let ok = corners.iter().all(|p| {
                        camera.project([p[0], p[1], 0.]).is_some_and(|q| {
                            q[0] > 0.06 * size[0] as f64
                                && q[0] < 0.94 * size[0] as f64
                                && q[1] > 0.06 * size[1] as f64
                                && q[1] < 0.94 * size[1] as f64
                        })
                    });
                    if ok || camera.distance > 4000. {
                        break;
                    }
                    camera.distance += 10.;
                }
                let scene = SimScene {
                    name: format!("{}-{}-{}", source.name, sheet_name(sheet), c.name),
                    sheet,
                    sheet_origin: origin,
                    curl: c.curl,
                    pieces: vec![piece],
                    camera,
                    light: Light {
                        shadows,
                        exposure: if c.noisy { 0.72 } else { 1. },
                        gradient: 0.18,
                        direction_deg: (seed * 37 % 360) as f64,
                        vignette: 0.15,
                    },
                    sensor: Sensor {
                        blur_px: c.blur * if small { 0.4 } else { 1. },
                        shot: if c.noisy { 7. } else { 2.5 },
                        read: if c.noisy { 4. } else { 1.5 },
                        jpeg_quality: if c.noisy { 62 } else { 88 },
                    },
                    floor: [38., 44., 58.],
                    seed,
                };
                let start = std::time::Instant::now();
                let (img, truth) = photo_sim::render(&scene)?;
                let bytes = photo_sim::jpeg(&img, scene.sensor.jpeg_quality)?;
                std::fs::write(out.join(format!("{}.jpg", scene.name)), &bytes)?;
                let mut record = serde_json::to_value(&truth)?;
                record["condition"] = c.name.into();
                record["piece"] = source.name.clone().into();
                record["piece_area_mm2"] = area(&truth.pieces[0].outline).abs().into();
                std::fs::write(
                    out.join(format!("{}.truth.json", scene.name)),
                    serde_json::to_vec_pretty(&record)?,
                )?;
                println!(
                    "{} {:.1} s, camera {:.0} mm",
                    scene.name,
                    start.elapsed().as_secs_f64(),
                    scene.camera.distance
                );
                index.push(scene.name);
            }
        }
    }
    std::fs::write(out.join("index.json"), serde_json::to_vec_pretty(&index)?)?;
    Ok(())
}
fn sheet_name(k: SheetKind) -> &'static str {
    match k {
        SheetKind::A4 => "a4",
        SheetKind::A3 => "a3",
        SheetKind::Letter => "letter",
        SheetKind::BetaSheet => "beta-sheet",
    }
}
