use crate::ExportOptions;
use anyhow::{Context, ensure};
use beta_marker_core::rules::cut_outline;
use beta_marker_core::{
    Job, MarkKind, MarkerResult, Pt,
    geometry::{bbox, place, signed_area, transform_point},
    rules::effective_job,
};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone)]
pub(super) struct Path {
    pub notch_stroke: bool,
    pub points: Vec<Pt>,
    pub closed: bool,
    pub pen: u8,
    pub colour: &'static str,
    pub layer: u8,
    pub fold_edge: Option<[Pt; 2]>,
}
pub(super) struct Text {
    pub point: Pt,
    pub value: String,
    pub footer: bool,
}
pub(super) struct Scene {
    pub length: f64,
    pub canvas_length: f64,
    pub width: f64,
    pub height: f64,
    pub paths: Vec<Path>,
    pub circles: Vec<Pt>,
    pub texts: Vec<Text>,
}
pub(super) fn single_line(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
/// Plain ASCII for plot and PDF text: common typographic marks become their ASCII look-alike
/// (a job name "Shirt · demo" prints "Shirt - demo", not "Shirt ? demo"); other characters
/// become '?'.
pub(super) fn ascii(s: &str) -> String {
    let mut out = String::new();
    for c in single_line(s).chars() {
        match c {
            c if c.is_ascii() => out.push(c),
            '\u{b7}' | '\u{2022}' | '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{2014}'
            | '\u{2212}' => out.push('-'),
            '\u{2018}' | '\u{2019}' | '\u{2032}' => out.push('\''),
            '\u{201c}' | '\u{201d}' | '\u{2033}' => out.push('"'),
            '\u{a0}' | '\u{2009}' | '\u{202f}' => out.push(' '),
            '\u{d7}' => out.push('x'),
            '\u{2026}' => out.push_str("..."),
            '\u{b0}' => out.push_str(" deg"),
            _ => out.push('?'),
        }
    }
    out
}

pub(super) fn build(
    job: &Job,
    result: &MarkerResult,
    opts: &ExportOptions,
) -> anyhow::Result<Scene> {
    build_inner(job, result, opts, true)
}

pub(super) fn build_without_guides(
    job: &Job,
    result: &MarkerResult,
    opts: &ExportOptions,
) -> anyhow::Result<Scene> {
    build_inner(job, result, opts, false)
}

fn build_inner(
    job: &Job,
    result: &MarkerResult,
    opts: &ExportOptions,
    show_guides: bool,
) -> anyhow::Result<Scene> {
    let effective = effective_job(job);
    let job = &effective;
    let m = beta_marker_core::compute_metrics(job, &result.placements);
    ensure!(
        job.fabric.width.is_finite() && job.fabric.width > 0.0 && m.length.is_finite(),
        "Fabric dimensions must be finite and width must be positive."
    );
    let mut scene = Scene {
        length: m.length.max(1.0),
        canvas_length: m.length.max(24.0),
        width: job.fabric.width,
        height: job.fabric.width + 14.0,
        paths: vec![],
        circles: vec![],
        texts: vec![],
    };
    let by_id: HashMap<_, _> = job.pieces.iter().map(|p| (p.id.as_str(), p)).collect();
    let sizes: Vec<_> = job
        .pieces
        .iter()
        .map(|p| p.size.as_deref().unwrap_or(""))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    const PALETTE: [&str; 8] = [
        "#1769aa", "#a12635", "#267044", "#7541a0", "#a45a00", "#007b83", "#9a3e79", "#424242",
    ];
    for pl in &result.placements {
        let p = by_id
            .get(pl.piece_id.as_str())
            .with_context(|| format!("Unknown piece '{}'.", pl.piece_id))?;
        ensure!(
            p.outline.len() >= 3,
            "Piece '{}' has no usable outline.",
            p.id
        );
        ensure!(
            p.block_margin.is_none_or(|v| v.is_finite() && v >= 0.0),
            "Piece '{}' has an invalid block margin.",
            p.id
        );
        let points = cut_outline(p, pl);
        ensure!(
            points.iter().flatten().all(|n| n.is_finite()),
            "Piece '{}' has non-finite coordinates.",
            p.id
        );
        let bounds = bbox(&points).context("Empty outline")?;
        scene.length = scene.length.max(bounds[2]);
        scene.canvas_length = scene.canvas_length.max(scene.length);
        let colour = PALETTE[sizes
            .binary_search(&p.size.as_deref().unwrap_or(""))
            .unwrap_or(0)
            % PALETTE.len()];
        scene.paths.push(Path {
            notch_stroke: false,
            points,
            closed: true,
            pen: 1,
            colour,
            layer: 1,
            fold_edge: if pl.on_fold {
                p.fold_line.map(|line| {
                    let q = place(&line, pl);
                    [q[0], q[1]]
                })
            } else {
                None
            },
        });
        if opts.labels {
            scene.texts.push(Text {
                footer: false,
                point: [bounds[0] + 1.0, (bounds[1] + bounds[3]) / 2.0],
                value: piece_label(job, p, pl),
            });
        }
        if opts.marks {
            for mark in &p.marks {
                ensure!(
                    mark.points.iter().flatten().all(|v| v.is_finite()),
                    "Piece '{}' has non-finite marks.",
                    p.id
                );
                let Some(&anchor) = mark.points.first() else {
                    continue;
                };
                let explicit_notch = mark.kind == MarkKind::Notch
                    && (mark.points.len() >= 3
                        || matches!(mark.text.as_deref(), Some("slit" | "v" | "t" | "castle")));
                if !visible(p, pl, anchor) && mark.kind != MarkKind::Line && !explicit_notch {
                    continue;
                }
                match mark.kind {
                    MarkKind::Drill => {
                        if let Some(edge) = mark.points.get(1) {
                            let radius = (edge[0] - anchor[0]).hypot(edge[1] - anchor[1]);
                            ensure!(
                                radius > 0. && radius.is_finite(),
                                "Drill radius must be positive."
                            );
                            let circle: Vec<_> = (0..64)
                                .map(|i| {
                                    let a = i as f64 * std::f64::consts::TAU / 64.;
                                    [
                                        crate::production::coordinate(anchor[0] + radius * a.cos()),
                                        crate::production::coordinate(anchor[1] + radius * a.sin()),
                                    ]
                                })
                                .collect();
                            scene.paths.push(Path {
                                notch_stroke: false,
                                points: place(&circle, pl),
                                closed: true,
                                pen: 2,
                                colour: "#555555",
                                layer: 13,
                                fold_edge: None,
                            });
                        } else {
                            scene.circles.push(transform_point(
                                anchor,
                                pl.mirrored,
                                pl.rotation_deg,
                                pl.translate,
                            ));
                        }
                    }
                    MarkKind::Text => {
                        if let Some(text) = &mark.text {
                            scene.texts.push(Text {
                                footer: false,
                                point: transform_point(
                                    anchor,
                                    pl.mirrored,
                                    pl.rotation_deg,
                                    pl.translate,
                                ),
                                value: single_line(text),
                            });
                        }
                    }
                    MarkKind::Line => {
                        for segment in clipped_lines(p, pl, &mark.points) {
                            scene.paths.push(Path {
                                notch_stroke: false,
                                points: place(&segment, pl),
                                closed: false,
                                pen: 2,
                                colour: "#555555",
                                layer: 8,
                                fold_edge: None,
                            });
                        }
                    }
                    MarkKind::Notch => {
                        if explicit_notch {
                            for segment in clipped_lines(p, pl, &mark.points) {
                                scene.paths.push(Path {
                                    notch_stroke: true,
                                    points: place(&segment, pl),
                                    closed: false,
                                    pen: 2,
                                    colour: "#555555",
                                    layer: 4,
                                    fold_edge: None,
                                });
                            }
                            continue;
                        }
                        let direction = mark.points.get(1).copied().unwrap_or_else(|| {
                            // The closest outline segment supplies an inward normal for
                            // notches that carry only an anchor.
                            let mut nearest = (f64::INFINITY, [0.0, 1.0]);
                            for i in 0..p.outline.len() {
                                let a = p.outline[i];
                                let b = p.outline[(i + 1) % p.outline.len()];
                                let dx = b[0] - a[0];
                                let dy = b[1] - a[1];
                                let l2 = dx * dx + dy * dy;
                                if l2 == 0.0 {
                                    continue;
                                }
                                let t = (((anchor[0] - a[0]) * dx + (anchor[1] - a[1]) * dy) / l2)
                                    .clamp(0.0, 1.0);
                                let d =
                                    (anchor[0] - a[0] - t * dx).hypot(anchor[1] - a[1] - t * dy);
                                if d < nearest.0 {
                                    let w = signed_area(&p.outline).signum();
                                    nearest = (d, [-dy * w, dx * w]);
                                }
                            }
                            [anchor[0] + nearest.1[0], anchor[1] + nearest.1[1]]
                        });
                        let dx = direction[0] - anchor[0];
                        let dy = direction[1] - anchor[1];
                        let len = dx.hypot(dy);
                        let tip = if len > 0.0 {
                            [anchor[0] + 3.0 * dx / len, anchor[1] + 3.0 * dy / len]
                        } else {
                            [anchor[0], anchor[1] + 3.0]
                        };
                        scene.paths.push(Path {
                            notch_stroke: false,
                            points: place(&[anchor, tip], pl),
                            closed: false,
                            pen: 2,
                            colour: "#555555",
                            layer: 4,
                            fold_edge: None,
                        });
                    }
                }
            }
        }
        if pl.on_fold
            && let Some(line) = p.fold_line
        {
            let fold_points = place(&line, pl);
            let fold_y = (fold_points[0][1] + fold_points[1][1]) / 2.0;
            let label_y = if (fold_y - bounds[1]).abs() <= (fold_y - bounds[3]).abs() {
                fold_y + 3.0
            } else {
                fold_y - 3.0
            };
            let label_x = (fold_points[0][0] + fold_points[1][0]) / 2.0 - 3.0;
            scene.paths.push(Path {
                notch_stroke: false,
                points: fold_points,
                closed: false,
                pen: 3,
                colour: "#007b83",
                layer: 0,
                fold_edge: None,
            });
            scene.texts.push(Text {
                point: [label_x, label_y],
                value: "FOLD".into(),
                footer: false,
            });
        }
        if opts.marks
            && let Some(grain) = p.grain
        {
            for segment in clipped_lines(p, pl, &grain) {
                scene.paths.push(Path {
                    notch_stroke: false,
                    points: place(&segment, pl),
                    closed: false,
                    pen: 2,
                    colour: "#777777",
                    layer: 7,
                    fold_edge: None,
                });
            }
        }
    }
    if show_guides {
        guides(job, &mut scene)?;
        if job
            .meta
            .get("beta_stripe_guides")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            let overlay = beta_marker_core::style::overlay(job, result, &Default::default())
                .map_err(anyhow::Error::msg)?;
            for stripe in overlay.stripes {
                scene.paths.push(Path {
                    notch_stroke: false,
                    points: stripe.points.to_vec(),
                    closed: false,
                    pen: 3,
                    colour: "#64748b",
                    layer: 8,
                    fold_edge: None,
                });
            }
        }
    }
    let length = if result.placements.is_empty() {
        0.0
    } else {
        scene.length
    };
    let efficiency = if length > 0.0 {
        m.piece_area / (job.fabric.width * length)
    } else {
        0.0
    };
    let mut title = format!(
        "{} | Width {:.2} mm | Marker length {:.2} mm | Pass {:.2} mm | Efficiency {:.2}%",
        single_line(&job.name),
        job.fabric.width,
        length,
        beta_marker_core::rules::marker_pass_length_mm(job, length),
        efficiency * 100.0
    );
    if job.meta.contains_key("beta_title") {
        let meta = job.meta.get("beta_title");
        for key in [
            "style", "order", "fabric", "sizes", "plies", "date", "units", "version",
        ] {
            let derived = match key {
                "sizes" => job.order.as_ref().map(|o| sizes_text(&o.sizes)),
                "units" => Some("mm".into()),
                "version" => Some(format!("BETA {}", env!("CARGO_PKG_VERSION"))),
                _ => None,
            };
            let value = derived
                .or_else(|| {
                    meta.and_then(|m| m.get(key)).map(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| v.to_string())
                    })
                })
                .unwrap_or_else(|| match key {
                    "sizes" => job
                        .order
                        .as_ref()
                        .map(|o| sizes_text(&o.sizes))
                        .unwrap_or_else(|| "unspecified".into()),
                    "style" => {
                        let styles: BTreeSet<_> = job
                            .pieces
                            .iter()
                            .filter_map(|p| p.style.as_deref())
                            .collect();
                        if styles.is_empty() {
                            "unspecified".into()
                        } else {
                            styles.into_iter().collect::<Vec<_>>().join(", ")
                        }
                    }
                    "units" => "mm".into(),
                    "version" => format!("BETA {}", env!("CARGO_PKG_VERSION")),
                    _ => "unspecified".into(),
                });
            title.push_str(&format!(" | {} {}", key, single_line(&value)));
        }
        title.push_str(&format!(" | Pieces {}", result.placements.len()));
    } else if let Some(style) = job
        .meta
        .get("beta_style_name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != job.name.trim())
    {
        // fix16a (C16-19): a marker from Make a style names its style in the CLI and the browser
        // alike, as a marker from the job database does (name | style | order).
        title.push_str(&format!(" | style {}", single_line(style)));
    }
    // fix12 (C12-17): the title block stands after the marker end, inside the fabric width, so it
    // is never cut off on paper as wide as the fabric. Lines run along the marker from the top
    // edge down; the drawing becomes longer, never wider.
    const TITLE_GAP: f64 = 10.0;
    const LINE: f64 = 4.5;
    let rows_fit = ((job.fabric.width - 4.0) / LINE).floor().max(1.0) as usize;
    // Short lines keep the block short along the marker (about 0.1 m of paper).
    let mut columns = 32usize;
    let lines = loop {
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in title.split_whitespace() {
            for chunk in word.chars().collect::<Vec<_>>().chunks(columns) {
                if !line.is_empty() && line.chars().count() + 1 + chunk.len() > columns {
                    lines.push(std::mem::take(&mut line));
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.extend(chunk);
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        // A narrow fabric (a rib marker) takes longer lines instead of running out of width.
        if lines.len() <= rows_fit || columns >= 400 {
            break lines;
        }
        columns += 32;
    };
    let block_x = scene.length + TITLE_GAP;
    for (row, value) in lines.iter().enumerate() {
        scene.texts.push(Text {
            footer: true,
            point: [block_x, job.fabric.width - 4.0 - row as f64 * LINE],
            value: value.clone(),
        });
    }
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64;
    scene.canvas_length = scene.canvas_length.max(block_x + longest * 3.0 + 4.0);
    ensure!(
        scene.height.is_finite()
            && scene
                .paths
                .iter()
                .all(|p| p.points.iter().flatten().all(|v| v.is_finite()))
            && scene.circles.iter().flatten().all(|v| v.is_finite())
            && scene
                .texts
                .iter()
                .all(|t| t.point.iter().all(|v| v.is_finite())),
        "Transformed drawing contains non-finite coordinates."
    );
    Ok(scene)
}

/// Bundle numbers as the cutting room counts them: 1, 2, 3 (C11-16). Empty when unassigned.
pub(crate) fn bundle_numbers(pl: &beta_marker_core::Placement) -> String {
    beta_marker_core::rules::placement_bundles(pl)
        .iter()
        .map(|b| (u64::from(*b) + 1).to_string())
        .collect::<Vec<_>>()
        .join("+")
}

/// The operator's piece label: style | size | piece | bundle N (1-based), and "mirrored".
/// A copy number is shown only when the marker has no bundle numbers.
pub(crate) fn piece_label(
    job: &Job,
    p: &beta_marker_core::Piece,
    pl: &beta_marker_core::Placement,
) -> String {
    let bundles = bundle_numbers(pl);
    let which = if bundles.is_empty() {
        format!("copy {}", u64::from(pl.copy) + 1)
    } else {
        format!("bundle {bundles}")
    };
    format!(
        "{} | {} | {} | {which}{}",
        single_line(p.style.as_deref().unwrap_or(&job.name)),
        single_line(p.size.as_deref().unwrap_or("unsized")),
        single_line(&p.name),
        if pl.mirrored { " | mirrored" } else { "" }
    )
}

fn guides(job: &Job, scene: &mut Scene) -> anyhow::Result<()> {
    use beta_marker_core::ShadeAxis;
    let mut line = |points, colour| {
        scene.paths.push(Path {
            notch_stroke: false,
            points,
            closed: false,
            pen: 3,
            colour,
            layer: 0,
            fold_edge: None,
        })
    };
    for defect in &job.fabric.defects {
        ensure!(
            defect.polygon.iter().flatten().all(|v| v.is_finite()),
            "Defect coordinates must be finite."
        );
        if defect.polygon.len() < 3 {
            continue;
        }
        let mut border = defect.polygon.clone();
        border.push(border[0]);
        line(border, "#b3261e");
        if let Some([x, y, max_x, max_y]) = bbox(&defect.polygon) {
            // Clip diagonal hatching to an arbitrary simple polygon using edge intersections.
            let count = ((max_x - x + max_y - y) / 5.0).ceil();
            ensure!(
                count <= 100_000.0,
                "Defect hatching would exceed 100,000 lines."
            );
            for i in 0..=count as usize {
                let c = x - max_y + i as f64 * 5.0;
                let mut hits = Vec::new();
                for (&a, &b) in defect
                    .polygon
                    .iter()
                    .zip(defect.polygon.iter().cycle().skip(1))
                    .take(defect.polygon.len())
                {
                    let (sa, sb) = (a[0] - a[1] - c, b[0] - b[1] - c);
                    if (sa >= 0.0) != (sb >= 0.0) {
                        let t = sa / (sa - sb);
                        hits.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
                    }
                }
                hits.sort_by(|a, b| a[0].total_cmp(&b[0]));
                for pair in hits.as_chunks::<2>().0 {
                    line(pair.to_vec(), "#b3261e");
                }
            }
        }
    }
    let mut grid = |axis: usize, period: f64, offset: f64, colour| -> anyhow::Result<()> {
        ensure!(
            period.is_finite() && period > 0.0 && offset.is_finite(),
            "Guide spacing must be finite and positive."
        );
        let extent = if axis == 0 { scene.length } else { scene.width };
        let start = offset.rem_euclid(period);
        if start > extent {
            return Ok(());
        }
        let count = ((extent - start) / period).floor().max(0.0);
        ensure!(
            count <= 100_000.0,
            "Repeat/shade grid would exceed 100,000 lines."
        );
        for i in 0..=count as usize {
            let v = start + i as f64 * period;
            line(
                if axis == 0 {
                    vec![[v, 0.0], [v, scene.width]]
                } else {
                    vec![[0.0, v], [scene.length, v]]
                },
                colour,
            );
        }
        Ok(())
    };
    if let Some(repeat) = job.fabric.repeat {
        if let Some(p) = repeat.period_x {
            grid(0, p, repeat.offset_x, "#dddddd")?;
        }
        if let Some(p) = repeat.period_y {
            grid(1, p, repeat.offset_y, "#dddddd")?;
        }
    }
    if let Some(shade) = job.fabric.shade {
        grid(
            if shade.axis == ShadeAxis::Length {
                0
            } else {
                1
            },
            shade.band_mm,
            0.0,
            "#b08738",
        )?;
    }
    Ok(())
}

fn side(piece: &beta_marker_core::Piece, point: Pt) -> f64 {
    piece
        .fold_line
        .map(|[a, b]| (b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0]))
        .unwrap_or(0.)
}
fn visible(piece: &beta_marker_core::Piece, pl: &beta_marker_core::Placement, point: Pt) -> bool {
    !pl.on_fold || side(piece, point) >= -1e-9
}
fn clipped_lines(
    piece: &beta_marker_core::Piece,
    pl: &beta_marker_core::Placement,
    points: &[Pt],
) -> Vec<Vec<Pt>> {
    if !pl.on_fold {
        return vec![points.to_vec()];
    }
    let mut segments = Vec::new();
    for pair in points.windows(2) {
        let (mut a, mut b) = (pair[0], pair[1]);
        let (sa, sb) = (side(piece, a), side(piece, b));
        if sa < 0. && sb < 0. {
            continue;
        }
        if (sa >= 0.) != (sb >= 0.) {
            let t = sa / (sa - sb);
            let hit = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
            if sa < 0. {
                a = hit;
            } else {
                b = hit;
            }
        }
        segments.push(vec![a, b]);
    }
    segments
}

/// "S:1 M:2 L:1 XL:1 3XL:1": sizes in garment order, not alphabetical (C13-21).
pub(crate) fn sizes_text(sizes: &std::collections::BTreeMap<String, u32>) -> String {
    let mut list: Vec<(&String, &u32)> = sizes.iter().collect();
    list.sort_by(|a, b| {
        let (x, y) = (
            beta_marker_core::rules::size_order_key(a.0),
            beta_marker_core::rules::size_order_key(b.0),
        );
        x.0.cmp(&y.0)
            .then(x.1.total_cmp(&y.1))
            .then_with(|| x.2.cmp(&y.2))
    });
    list.iter()
        .map(|(s, n)| format!("{s}:{n}"))
        .collect::<Vec<_>>()
        .join(" ")
}
