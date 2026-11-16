use super::*;
use beta_marker_core::*;
use std::collections::BTreeMap;

fn fixture() -> (Job, MarkerResult) {
    let p = Piece {
        id: "square".into(),
        name: "Front <&> (test)".into(),
        style: None,
        size: Some("M".into()),
        material: None,
        outline: vec![[0., 0.], [100., 0.], [100., 100.], [0., 100.]],
        grain: None,
        quantity: 1,
        mirror_quantity: 0,
        rotation: RotationRule::Flip180,
        buffer: 0.,
        marks: vec![
            Mark {
                kind: MarkKind::Notch,
                points: vec![[50., 0.], [50., 1.]],
                text: None,
            },
            Mark {
                kind: MarkKind::Drill,
                points: vec![[50., 50.]],
                text: None,
            },
            Mark {
                kind: MarkKind::Line,
                points: vec![[10., 10.], [20., 20.]],
                text: None,
            },
            Mark {
                kind: MarkKind::Text,
                points: vec![[20., 30.]],
                text: Some("Fold; do not cut\u{3}".into()),
            },
        ],
        ..Default::default()
    };
    let j = Job {
        match_rules: Vec::new(),
        format: JOB_FORMAT.into(),
        name: "Calibration & test".into(),
        fabric: Fabric {
            width: 100.,
            max_length: None,
            nap: Nap::None,
            allow_flip: false,
            tilt_deg: 0.,
            ..Default::default()
        },
        spacing: Spacing::default(),
        pieces: vec![p],
        order: Some(Order {
            sizes: BTreeMap::from([("M".into(), 2)]),
        }),
        meta: BTreeMap::from([(
            "beta_style_lay".into(),
            serde_json::json!({"face":"up","plies":2,"end_allowance_mm":0.0}),
        )]),
    };
    let r = MarkerResult {
        search: None,
        format: RESULT_FORMAT.into(),
        job_name: j.name.clone(),
        width: 999.,
        length: 999.,
        piece_area: 1.,
        efficiency: 0.,
        useful_piece_area: 0.,
        useful_yield: 0.,
        surplus_copies: 0,
        engine: "handmade".into(),
        seed: None,
        runtime_s: 0.,
        warnings: vec![],
        placements: vec![Placement {
            piece_id: "square".into(),
            copy: 0,
            mirrored: false,
            rotation_deg: 0.,
            translate: [0., 0.],
            locked: false,
            ..Default::default()
        }],
    };
    (j, r)
}

#[test]
fn shaped_notches_keep_all_vertices_and_explicit_slit_depth() {
    let (mut job, result) = fixture();
    job.pieces[0].marks = vec![
        Mark {
            kind: MarkKind::Notch,
            points: vec![[49., 0.], [50., 5.], [51., 0.]],
            text: Some("v".into()),
        },
        Mark {
            kind: MarkKind::Notch,
            points: vec![[60., 0.], [60., 5.]],
            text: Some("slit".into()),
        },
    ];
    let s = scene::build(
        &job,
        &result,
        &ExportOptions {
            labels: false,
            ..Default::default()
        },
    )
    .unwrap();
    let marks: Vec<_> = s.paths.iter().filter(|p| p.layer == 4).collect();
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].points, job.pieces[0].marks[0].points);
    assert_eq!(marks[1].points, job.pieces[0].marks[1].points);
}

// Small absolute-coordinate HPGL reader. LB consumes its declared terminator,
// so semicolons inside labels cannot be mistaken for plotter commands.
#[derive(Default)]
struct Plot {
    outlines: Vec<Vec<(i32, i32)>>,
    marks: Vec<Vec<(i32, i32)>>,
    labels: Vec<String>,
}
fn read_hpgl(source: &str) -> Plot {
    let mut result = Plot::default();
    let mut rest = source;
    let mut term = '\x03';
    let mut pen = 0;
    let mut current = (0, 0);
    let mut stroke = Vec::new();
    while !rest.trim_start().is_empty() {
        rest = rest.trim_start();
        let command = &rest[..2];
        rest = &rest[2..];
        if command == "LB" {
            let end = rest.find(term).expect("label terminator");
            result.labels.push(rest[..end].into());
            rest = &rest[end + term.len_utf8()..];
            rest = rest.strip_prefix(';').unwrap_or(rest);
            continue;
        }
        let end = rest.find(';').expect("command terminator");
        let args = &rest[..end];
        rest = &rest[end + 1..];
        match command {
            "DT" => term = args.chars().next().expect("DT character"),
            "SP" => pen = args.parse().expect("pen number"),
            "PU" | "PD" => {
                if command == "PU" && !stroke.is_empty() {
                    if pen == 1 {
                        result.outlines.push(std::mem::take(&mut stroke));
                    } else {
                        result.marks.push(std::mem::take(&mut stroke));
                    }
                }
                let values: Vec<i32> = if args.is_empty() {
                    vec![]
                } else {
                    args.split(',')
                        .map(|v| v.parse().expect("integer coordinate"))
                        .collect()
                };
                assert_eq!(values.len() % 2, 0);
                if command == "PD" && stroke.is_empty() {
                    stroke.push(current);
                }
                for xy in values.as_chunks::<2>().0 {
                    current = (xy[0], xy[1]);
                    if command == "PD" {
                        stroke.push(current);
                    }
                }
            }
            _ => {}
        }
    }
    result
}
#[test]
fn hpgl_calibration_closed_outlines_and_marks() {
    let (j, r) = fixture();
    let out = to_hpgl(&j, &r, &ExportOptions::default()).expect("HPGL");
    assert!(out.starts_with("IN;") && out.ends_with("SP0;\n"));
    assert!(out.contains("SI0.20,0.30;") && out.contains("SP2;"));
    let plot = read_hpgl(&out);
    assert_eq!(plot.outlines.len(), 1);
    assert_eq!(
        plot.outlines[0],
        vec![(0, 0), (4000, 0), (4000, 4000), (0, 4000), (0, 0)]
    );
    for outline in plot.outlines {
        assert_eq!(outline.first(), outline.last());
    }
    assert!(
        plot.marks
            .iter()
            .any(|p| p == &vec![(2000, 0), (2000, 120)])
    );
    assert!(plot.labels.iter().any(|s| s.contains("Fold; do not cut")));
    // Operator labels count from 1 (C11-16); no zero-based developer numbers.
    assert!(
        plot.labels
            .iter()
            .any(|s| s.contains("copy 1") || s.contains("bundle 1"))
    );
    assert!(
        !plot
            .labels
            .iter()
            .any(|s| s.contains("copy 0") || s.contains("bundle 0"))
    );
}
#[test]
fn hpgl_rotation_and_mirrored_geometry() {
    let (j, mut r) = fixture();
    let opts = ExportOptions {
        rotate: true,
        ..ExportOptions::default()
    };
    let a = read_hpgl(&to_hpgl(&j, &r, &opts).expect("HPGL"));
    let xs: Vec<_> = a.outlines[0].iter().map(|p| p.0).collect();
    let ys: Vec<_> = a.outlines[0].iter().map(|p| p.1).collect();
    assert_eq!(
        xs.iter().max().expect("x") - xs.iter().min().expect("x"),
        4000
    );
    assert_eq!(
        ys.iter().max().expect("y") - ys.iter().min().expect("y"),
        4000
    );
    assert!(to_hpgl(&j, &r, &opts).expect("HPGL").contains("DI0,1;"));
    r.placements[0].mirrored = true;
    r.placements[0].translate = [100., 0.];
    let a = read_hpgl(&to_hpgl(&j, &r, &ExportOptions::default()).expect("HPGL"));
    assert_eq!(
        a.outlines[0],
        vec![(4000, 0), (0, 0), (0, 4000), (4000, 4000), (4000, 0)]
    );
    assert!(a.labels.iter().any(|s| s.contains("mirrored")));
}
#[test]
fn svg_units_flip_marks_labels_and_escape() {
    let (j, r) = fixture();
    let out = to_svg(&j, &r, &ExportOptions::default()).expect("SVG");
    // The fabric is 100 mm long; the title block stands after the marker end (C12-17).
    assert!(out.contains("<rect width=\"100\" height=\"100\"") && out.contains("scale(1 -1)"));
    assert!(out.contains("<rect") && out.contains("<polygon") && out.contains("<circle"));
    let text = out
        .split('<')
        .filter_map(|s| s.split_once('>').map(|(_, text)| text))
        .collect::<Vec<_>>()
        .join(" ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(out.contains("Front &lt;&amp;&gt;") && text.contains("Efficiency 100.00%"));
    let opts = ExportOptions {
        marks: false,
        labels: false,
        ..ExportOptions::default()
    };
    let out = to_svg(&j, &r, &opts).expect("SVG");
    assert!(!out.contains("<circle") && !out.contains("Front"));
    let out = read_hpgl(&to_hpgl(&j, &r, &opts).expect("HPGL"));
    assert!(out.marks.is_empty());
    assert!(!out.labels.iter().any(|s| s.contains("Front")));
}
fn find(bytes: &[u8], needle: &[u8]) -> usize {
    bytes
        .windows(needle.len())
        .position(|p| p == needle)
        .expect("PDF token")
}
fn check_pdf(bytes: &[u8], pages: usize) {
    assert!(bytes.starts_with(b"%PDF-1.4\n") && bytes.ends_with(b"%%EOF\n"));
    let start = find(bytes, b"startxref\n") + 10;
    let end = bytes[start..]
        .iter()
        .position(|&b| b == b'\n')
        .expect("xref newline")
        + start;
    let offset: usize = std::str::from_utf8(&bytes[start..end])
        .expect("xref offset")
        .parse()
        .expect("integer");
    assert_eq!(&bytes[offset..offset + 5], b"xref\n");
    let xref = std::str::from_utf8(&bytes[offset..]).expect("ASCII xref");
    let mut lines = xref.lines();
    assert_eq!(lines.next(), Some("xref"));
    let count: usize = lines
        .next()
        .expect("xref count")
        .split_whitespace()
        .nth(1)
        .expect("count")
        .parse()
        .expect("integer");
    assert_eq!(lines.next(), Some("0000000000 65535 f "));
    for id in 1..count {
        let line = lines.next().expect("xref entry");
        let pos: usize = line[..10].parse().expect("offset");
        assert!(bytes[pos..].starts_with(format!("{id} 0 obj\n").as_bytes()));
    }
    let text = String::from_utf8_lossy(bytes);
    assert_eq!(text.matches("/Type /Page ").count(), pages);
    assert!(text.contains(&format!("/Count {pages} /Kids")));
    // Check every stream's byte count.
    let mut remaining = bytes;
    while let Some(pos) = remaining.windows(8).position(|w| w == b"/Length ") {
        remaining = &remaining[pos + 8..];
        let n = remaining
            .iter()
            .position(|b| !b.is_ascii_digit())
            .expect("length end");
        let length: usize = std::str::from_utf8(&remaining[..n])
            .expect("length")
            .parse()
            .expect("integer");
        let start = find(remaining, b"stream\n") + 7;
        assert!(remaining[start + length..].starts_with(b"\nendstream"));
        remaining = &remaining[start + length + 10..];
    }
}
#[test]
fn pdf_structure_calibration_and_tiles() {
    let (j, r) = fixture();
    let opts = ExportOptions::default();
    let pdf = to_pdf(&j, &r, &opts).expect("PDF");
    check_pdf(&pdf, 1);
    let text = String::from_utf8_lossy(&pdf);
    let points = 100.0 * 72.0 / 25.4;
    assert!(text.contains(&format!("{points} 0 l")));
    assert!(text.contains(&format!("{points} {points} l")));
    assert!(text.contains("Front <&> \\(test\\)"));
    let opts = ExportOptions {
        pdf_tile_mm: Some(70.),
        ..opts
    };
    let pdf = to_pdf(&j, &r, &opts).expect("tiled PDF");
    // Tiles cover the marker and the title block after it (C12-17).
    let sc = scene::build(&j, &r, &opts).unwrap();
    // Each tile prints its size less two 5 mm margins.
    let (nx, ny) = (
        (sc.canvas_length / 60.).ceil() as usize,
        (sc.height / 60.).ceil() as usize,
    );
    check_pdf(&pdf, nx * ny);
    assert!(
        String::from_utf8_lossy(&pdf)
            .contains(&format!("Page {0}/{0} - column {nx}, row {ny}", nx * ny))
    );
}
#[test]
fn pdf_auto_tiles_both_axes_and_rejects_bad_sizes() {
    let (mut j, mut r) = fixture();
    j.fabric.width = 6000.;
    r.placements[0].translate = [6000., 0.];
    check_pdf(
        &to_pdf(&j, &r, &ExportOptions::default()).expect("large PDF"),
        4,
    );
    for size in [0., -10., 10., f64::NAN, f64::INFINITY] {
        assert!(
            to_pdf(
                &j,
                &r,
                &ExportOptions {
                    pdf_tile_mm: Some(size),
                    ..ExportOptions::default()
                }
            )
            .is_err()
        );
    }
}
#[test]
fn report_recomputes_metrics_and_consumption() {
    let (j, r) = fixture();
    let out = to_report(&j, &r);
    assert!(out.contains("Length: 0.100 m") && out.contains("Efficiency: 100.0%"));
    assert!(out.contains("Size M: 1 pieces") && out.contains("Fabric per garment: 0.050 m"));
}
#[test]
fn unknown_and_non_finite_geometry_are_errors() {
    let (j, mut r) = fixture();
    r.placements[0].piece_id = "unknown".into();
    assert!(to_svg(&j, &r, &ExportOptions::default()).is_err());
    r.placements[0].piece_id = "square".into();
    r.placements[0].translate[0] = f64::NAN;
    assert!(to_pdf(&j, &r, &ExportOptions::default()).is_err());
}

#[test]
fn marks_follow_piece_transform_and_anchor_only_notches_use_the_edge() {
    let (mut j, mut r) = fixture();
    j.pieces[0].marks[0].points.truncate(1);
    r.placements[0].mirrored = true;
    r.placements[0].rotation_deg = 90.;
    r.placements[0].translate = [100., 100.];
    let drawing = scene::build(&j, &r, &ExportOptions::default()).expect("drawing");
    let notch = &drawing.paths[1];
    assert!((notch.points[0][0] - 100.).abs() < 1e-9);
    assert!((notch.points[0][1] - 50.).abs() < 1e-9);
    assert!((notch.points[1][0] - 97.).abs() < 1e-9);
    assert!((notch.points[1][1] - 50.).abs() < 1e-9);
    assert!((drawing.circles[0][0] - 50.).abs() < 1e-9);
    assert!((drawing.circles[0][1] - 50.).abs() < 1e-9);
}

#[test]
fn multiple_sizes_get_distinct_colours_and_every_plot_outline_closes() {
    let (mut j, mut r) = fixture();
    let mut second = j.pieces[0].clone();
    second.id = "square-L".into();
    second.size = Some("L".into());
    j.pieces.push(second);
    let mut placement = r.placements[0].clone();
    placement.piece_id = "square-L".into();
    placement.translate = [100., 0.];
    r.placements.push(placement);
    let opts = ExportOptions::default();
    let drawing = scene::build(&j, &r, &opts).expect("drawing");
    let outlines: Vec<_> = drawing.paths.iter().filter(|p| p.pen == 1).collect();
    assert_ne!(outlines[0].colour, outlines[1].colour);
    let plot = read_hpgl(&to_hpgl(&j, &r, &opts).expect("HPGL"));
    assert_eq!(plot.outlines.len(), 2);
    for outline in plot.outlines {
        assert_eq!(outline.first(), outline.last());
    }
}

#[test]
fn iso_profile_order_winding_and_nearest_corner() {
    let (mut j, mut r) = fixture();
    r.placements[0].mirrored = true;
    r.placements[0].translate = [100., 0.];
    j.pieces[0].grain = Some([[0., 0.], [100., 0.]]);
    j.pieces[0].marks[1].points[0] = [80., 80.];
    let profile:IsoProfile=serde_json::from_str(r#"{"knife_up":"M50","knife_down":"M51","drill":"M52","notch":"M53","cut_feed_mm_min":800,"mark_feed_mm_min":200}"#).expect("profile");
    let out = to_iso(&j, &r, &profile).expect("ISO");
    assert!(out.contains("G21\nG90\n") && out.contains("G01 F800.000"));
    let (marks, cuts) = out.split_once("(OUTLINES)\n").expect("stages");
    assert!(marks.contains("M52") && marks.contains("M53"));
    assert!(!cuts.contains("M52") && !cuts.contains("M53"));
    assert_eq!(cuts.matches("M51").count(), 1); // grain is a guide, not a cut
    let points: Vec<[f64; 2]> = cuts
        .lines()
        .filter(|l| l.starts_with("G00 X") || l.starts_with("G01 X"))
        .map(|l| {
            let mut words = l.split_whitespace().skip(1);
            [
                words.next().expect("X")[1..].parse().expect("x"),
                words.next().expect("Y")[1..].parse().expect("y"),
            ]
        })
        .collect();
    assert_eq!(points.first(), points.last());
    assert!(beta_marker_core::geometry::signed_area(&points) > 0.);
    assert_eq!(points[0], [0., 100.]); // nearest corner after the final drill operation
    assert!(
        to_iso(
            &j,
            &r,
            &IsoProfile {
                cut_feed_mm_min: Some(-1.),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        to_iso(
            &j,
            &r,
            &IsoProfile {
                knife_down: "M03\nG00 X0".into(),
                ..Default::default()
            }
        )
        .is_err()
    );
}
#[test]
fn marker_dxf_round_trips_as_generic_pieces_in_mm() {
    let (mut j, mut r) = fixture();
    let mut p = j.pieces[0].clone();
    p.id = "back".into();
    p.name = "Back".into();
    j.pieces.push(p);
    let mut pl = r.placements[0].clone();
    pl.piece_id = "back".into();
    pl.translate = [120., 0.];
    pl.bundle = Some(2);
    r.placements.push(pl);
    let out = to_dxf(&j, &r, &ExportOptions::default()).expect("DXF");
    // Bundle index 2 is the third bundle (C11-16).
    assert!(out.contains("AC1009") && out.contains("bundle 3"));
    for layer in [1, 4, 13, 8] {
        assert!(out.contains(&format!("8\n{layer}\n")));
    }
    let imported =
        beta_marker_dxf::import_dxf(out.as_bytes(), &Default::default()).expect("reimport");
    assert_eq!(imported.dialect, "generic");
    assert_eq!(imported.pieces.len(), 2);
    for piece in &imported.pieces {
        assert!((beta_marker_core::geometry::area(&piece.outline) - 10_000.).abs() < 0.001);
    }
    let max = imported
        .pieces
        .iter()
        .filter_map(|p| beta_marker_core::geometry::bbox(&p.outline))
        .map(|b| b[2])
        .fold(0., f64::max);
    assert_eq!(max, 220.); // boundary rectangle is not an extra piece
    // C14-60: the report says that a marker DXF keeps outlines only and that labels were left out.
    assert!(
        imported
            .warnings
            .iter()
            .any(|w| w.contains("BETA marker DXF")),
        "{:?}",
        imported.warnings
    );
    assert!(
        imported
            .unsupported
            .iter()
            .any(|u| u.item == "Text labels" && u.count > 0),
        "{:?}",
        imported.unsupported
    );
}
fn unzip(bytes: &[u8], name: &str) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    let mut out = String::new();
    zip.by_name(name)
        .expect("part")
        .read_to_string(&mut out)
        .expect("XML");
    out
}
#[test]
fn xlsx_assigns_layer_copies_to_each_garment_and_excludes_surplus() {
    let (mut j, mut r) = fixture();
    j.fabric.layout = Layout::Folded;
    j.order.as_mut().unwrap().sizes.insert("M".into(), 3);
    j.pieces[0].fold_line = Some([[0., 50.], [100., 50.]]);
    r.placements[0].bundle = Some(0);
    r.placements[0].layer_allocations = vec![
        Some(LayerAllocation {
            bundle: 0,
            mirrored: false,
        }),
        Some(LayerAllocation {
            bundle: 1,
            mirrored: false,
        }),
    ];
    let mut last = r.placements[0].clone();
    last.copy = 1;
    last.bundle = Some(2);
    last.translate = [100., 0.];
    last.layer_allocations = vec![
        Some(LayerAllocation {
            bundle: 2,
            mirrored: false,
        }),
        None,
    ];
    r.placements.push(last);
    let sheet = unzip(&to_xlsx(&j, &r, None).unwrap(), "xl/worksheets/sheet2.xml");
    // fix15a (C15-17): bundles count from 1, as in the marker report and on tickets.
    for (row, bundle) in [(2, 1), (3, 2), (4, 3)] {
        for (column, expected) in [("B", bundle), ("E", 1), ("F", 1), ("G", 0)] {
            let cell = sheet
                .split(&format!("r=\"{column}{row}\""))
                .nth(1)
                .unwrap()
                .split("</c>")
                .next()
                .unwrap();
            assert!(
                cell.contains(&format!("<v>{expected}</v>")),
                "{column}{row}: {cell}"
            );
        }
    }
    assert!(!sheet.contains("r=\"B5\""));
}

#[test]
fn xlsx_has_recomputed_summary_literal_text_and_optional_plan() {
    let (mut j, mut r) = fixture();
    j.pieces[0].name = "=1+1".into();
    r.placements[0].bundle = Some(7);
    let table = CutPlanTable {
        headers: vec!["Lay".into(), "Plies".into()],
        rows: vec![vec!["1".into(), "20".into()]],
    };
    let bytes = to_xlsx(&j, &r, Some(&table)).expect("workbook");
    let workbook = unzip(&bytes, "xl/workbook.xml");
    assert!(
        workbook.contains("Marker summary")
            && workbook.contains("Cut plan")
            && workbook.contains("Pieces")
    );
    let strings = unzip(&bytes, "xl/sharedStrings.xml");
    assert!(strings.contains("Consumption per garment") && strings.contains("=1+1"));
    let summary = unzip(&bytes, "xl/worksheets/sheet1.xml");
    assert!(summary.contains("<v>100</v>") && !summary.contains("<v>999</v>"));
    assert!(summary.contains("<v>0.05</v>"));
    let pieces = unzip(&bytes, "xl/worksheets/sheet2.xml");
    // fix15a (C15-17): internal bundle 7 is bundle 8 for people.
    assert!(pieces.contains("<v>8</v>") && !pieces.contains("<f>"));
    assert!(
        !unzip(
            &to_xlsx(&j, &r, None).expect("two sheets"),
            "xl/workbook.xml"
        )
        .contains("Cut plan")
    );
    assert!(
        to_xlsx(
            &j,
            &r,
            Some(&CutPlanTable {
                headers: vec!["one".into()],
                rows: vec![vec![]]
            })
        )
        .is_err()
    );
}
#[test]
fn a4_labels_paginate_and_mini_marker_is_one_page() {
    let (j, mut r) = fixture();
    r.placements[0].bundle = Some(3);
    r.placements = (0..25)
        .map(|i| {
            let mut pl = r.placements[0].clone();
            pl.copy = i;
            pl
        })
        .collect();
    let bytes = to_labels_pdf(&j, &r, &LabelOptions::default()).expect("labels");
    check_pdf(&bytes, 2);
    let text = String::from_utf8_lossy(&bytes);
    // Bundle and copy numbers count from 1 for the cutting room (C11-16).
    assert!(
        text.contains("Bundle: 4") && text.contains("Copy: 25"),
        "{text}"
    );
    let page = format!(
        "/MediaBox [0 0 {} {}]",
        210. * (72. / 25.4),
        297. * (72. / 25.4)
    );
    assert!(text.contains(&page));
    let mini = to_mini_marker_pdf(&j, &r).expect("mini");
    check_pdf(&mini, 1);
    let text = String::from_utf8_lossy(&mini);
    assert!(text.contains("Marker report") && text.contains("Fabric per garment"));
    // C14-78: rounded values, no internal piece ids.
    assert!(
        !text.contains("Width (mm)")
            && !text.contains("Allow flip")
            && text.contains("(Fabric width) Tj"),
        "{text}"
    );
    assert!(
        to_labels_pdf(
            &j,
            &r,
            &LabelOptions {
                columns: 0,
                ..Default::default()
            }
        )
        .is_err()
    );
}
#[test]
fn drawings_include_blocks_guides_and_fold_halves() {
    let (mut j, mut r) = fixture();
    j.fabric.shrinkage.length_pct = 10.;
    j.pieces[0].block_margin = Some(2.);
    r.placements[0].translate = [2., 2.];
    j.fabric.defects = vec![Zone {
        id: "hole".into(),
        polygon: vec![[150., 10.], [160., 10.], [160., 20.], [150., 20.]],
        note: None,
    }];
    j.fabric.repeat = Some(Repeat {
        period_x: Some(20.),
        ..Default::default()
    });
    j.fabric.shade = Some(ShadeRule {
        axis: ShadeAxis::Length,
        band_mm: 50.,
    });
    let scene = scene::build(&j, &r, &ExportOptions::default()).expect("scene");
    let bounds = beta_marker_core::geometry::bbox(&scene.paths[0].points).expect("block bounds");
    assert!(
        bounds
            .iter()
            .zip([0., 0., 114., 104.])
            .all(|(actual, expected)| (actual - expected).abs() < 1e-8)
    );
    assert!(scene.paths.iter().any(|p| p.colour == "#b3261e"));
    assert!(
        scene.paths.iter().any(|p| p.colour == "#dddddd")
            && scene.paths.iter().any(|p| p.colour == "#b08738")
    );
    assert!(
        to_hpgl(&j, &r, &ExportOptions::default())
            .expect("plot")
            .contains("SP3;")
    );
    j.pieces[0].block_margin = None;
    j.fabric.shrinkage = Default::default();
    j.fabric.layout = Layout::Folded;
    j.pieces[0].fold_line = Some([[100., 50.], [0., 50.]]);
    r.placements[0].on_fold = true;
    r.placements[0].translate = [0., 50.];
    let out = to_svg(&j, &r, &ExportOptions::default()).expect("fold svg");
    assert!(out.contains("FOLD"));
    let scene = scene::build(&j, &r, &ExportOptions::default()).expect("fold scene");
    assert_eq!(
        beta_marker_core::geometry::bbox(&scene.paths[0].points),
        Some([0., 50., 100., 100.])
    );
    let iso = to_iso(&j, &r, &IsoProfile::default()).expect("fold ISO");
    let cuts = iso.split_once("(OUTLINES)\n").expect("cuts").1;
    assert_eq!(cuts.lines().filter(|l| l.starts_with("G01 X")).count(), 3); // leave fold uncut
    j.fabric.layout = Layout::Tubular;
    j.pieces[0].fold_line = Some([[0., 50.], [100., 50.]]);
    r.placements[0].translate = [0., -50.];
    let scene = scene::build(&j, &r, &ExportOptions::default()).expect("bottom fold");
    let label = scene
        .texts
        .iter()
        .find(|t| t.value == "FOLD")
        .expect("fold label");
    assert_eq!(label.point[1], 3.0); // Label follows the bottom fold, not the top cut edge.
}

#[test]
fn iso_keeps_corners_next_to_duplicate_and_collinear_points() {
    let (mut j, r) = fixture();
    j.pieces[0].marks.clear();
    j.pieces[0].outline = vec![
        [0., 0.],
        [0., 0.],
        [50., 0.],
        [100., 0.],
        [100., 100.],
        [0., 100.],
        [0., 0.],
    ];
    let iso = to_iso(&j, &r, &IsoProfile::default()).expect("ISO");
    let cuts = iso.split_once("(OUTLINES)\n").expect("outlines").1;
    assert_eq!(cuts.lines().filter(|l| l.starts_with("G01 X")).count(), 4);
    assert!(cuts.contains("G00 X0.000 Y0.000") && cuts.contains("G01 X100.000 Y0.000"));
}

#[test]
fn cutter_skips_each_fold_segment_on_a_concave_half() {
    let (mut j, mut r) = fixture();
    j.fabric.layout = Layout::Tubular;
    j.pieces[0].marks.clear();
    // Exercise two fold segments on a concave outline. Symmetry of imported
    // patterns is outside the cutter writer; this checks only its stroke splitting.
    j.pieces[0].outline = vec![
        [0., -2.],
        [10., -2.],
        [10., 5.],
        [20., 5.],
        [20., -2.],
        [30., -2.],
        [30., 10.],
        [0., 10.],
    ];
    j.pieces[0].fold_line = Some([[0., 0.], [30., 0.]]);
    r.placements[0].on_fold = true;
    let iso = to_iso(&j, &r, &IsoProfile::default()).expect("concave fold");
    let cuts = iso.split_once("(OUTLINES)\n").expect("outlines").1;
    let mut previous: [f64; 2] = [0., 0.];
    for line in cuts
        .lines()
        .filter(|l| l.starts_with("G00 X") || l.starts_with("G01 X"))
    {
        let words: Vec<_> = line.split_whitespace().collect();
        let point = [
            words[1][1..].parse::<f64>().expect("x"),
            words[2][1..].parse::<f64>().expect("y"),
        ];
        if line.starts_with("G01") {
            assert!(
                !(previous[1].abs() < 0.01 && point[1].abs() < 0.01),
                "cut along fold: {line}"
            );
        }
        previous = point;
    }
}

#[test]
fn iso_visits_the_nearest_outline_before_a_farther_input_placement() {
    let (mut j, mut r) = fixture();
    j.pieces[0].marks.clear();
    let mut far = r.placements[0].clone();
    far.copy = 1;
    far.translate = [200., 0.];
    r.placements.insert(0, far);
    let out = to_iso(&j, &r, &IsoProfile::default()).expect("ISO");
    let cuts = out.split_once("(OUTLINES)\n").expect("outlines").1;
    assert!(
        cuts.find("G00 X0.000 Y0.000").expect("near") < cuts.find("G00 X200.000").expect("far")
    );
}

#[test]
fn unified_export_dispatches_every_format_and_rejects_unknown() {
    let (job, result) = fixture();
    for (format, extension) in [
        ("svg", "svg"),
        ("plt", "plt"),
        ("pdf", "pdf"),
        ("report", "txt"),
        ("iso", "iso"),
        ("dxf", "dxf"),
        ("xlsx", "xlsx"),
        ("labels", "pdf"),
        ("mini", "pdf"),
    ] {
        let (bytes, mime, ext) =
            export(format, &job, &result, &ExportOptions::default()).expect(format);
        assert!(!bytes.is_empty());
        assert!(mime.contains('/'));
        assert_eq!(ext, extension);
    }
    assert!(export("bad", &job, &result, &ExportOptions::default()).is_err());
}

#[test]
fn production_title_preview_and_shaped_marks() {
    let (mut j, r) = fixture();
    j.meta.insert("beta_title".into(),serde_json::json!({"style":"Polo","order":"PO42","fabric":"Cotton","sizes":"M:2 L:1","plies":20,"date":"2026-10-30","units":"mm","version":"0.9"}));
    j.meta.get_mut("beta_title").unwrap()["units"] = serde_json::json!("in");
    let title = scene::build(&j, &r, &Default::default())
        .unwrap()
        .texts
        .into_iter()
        .filter(|t| t.footer)
        .map(|t| t.value)
        .collect::<Vec<_>>()
        .join(" ");
    assert!(title.contains("sizes M:2") && !title.contains("L:1"));
    assert!(
        title.contains("units mm")
            && title.contains(&format!("version BETA {}", env!("CARGO_PKG_VERSION")))
    );
    j.pieces[0].marks.clear();
    for (i, kind) in ["slit", "v", "t", "castle", "u"].iter().enumerate() {
        j.pieces[0]
            .marks
            .push(production::notch(kind, [10. + i as f64 * 15., 0.], [0., 1.], 4., 3.).unwrap());
    }
    j.pieces[0]
        .marks
        .push(production::drill([50., 50.], [2., 3.], 2.).unwrap());
    for f in ["svg", "plt", "dxf", "pdf", "iso"] {
        let bytes = export(f, &j, &r, &Default::default()).unwrap().0;
        assert!(!bytes.is_empty());
        if f != "iso" {
            assert!(String::from_utf8_lossy(&bytes).contains("PO42"));
        }
    }
    let opts = ExportOptions {
        pdf_tile_mm: Some(80.),
        ..Default::default()
    };
    let preview = production::plot_preview(&j, &r, &opts).unwrap();
    let bytes = to_pdf(&j, &r, &opts).unwrap();
    let pdf = String::from_utf8_lossy(&bytes);
    assert_eq!(
        preview.pages.len(),
        pdf.matches("/Type /Page /Parent").count()
    );
    let iso = to_iso(&j, &r, &Default::default()).unwrap();
    assert!(
        iso.split("(OUTLINES)")
            .next()
            .unwrap()
            .matches("G01 X")
            .count()
            > 60
    );
}
#[test]
fn calibrated_plot_and_cutter_contract() {
    let (mut j, mut r) = fixture();
    j.order = None;
    let m = beta_marker_core::compute_metrics(&j, &r.placements);
    r.width = j.fabric.width;
    r.length = m.length;
    r.efficiency = m.efficiency;
    r.piece_area = m.piece_area;
    r.useful_piece_area = m.useful_piece_area;
    r.useful_yield = m.useful_yield;
    r.surplus_copies = m.surplus_copies;
    let profile = plotter::PlotterProfile {
        paper_width_mm: 1000.,
        rotate: false,
        origin_mm: [10., 20.],
        scale_xy: [2., 1.],
        pens: [5, 6, 7],
        ..Default::default()
    };
    let plot = plotter::plotter_hpgl(&j, &r, &Default::default(), &profile).unwrap();
    assert!(plot.contains("SP5;") && plot.contains("SP6;"));
    assert!(plot.contains("PU400,800;"));
    let (cut, report) = cutter::hpgl_cutter(&j, &r).unwrap();
    assert!(!cut.contains("LB"));
    assert!(report.after_mm <= report.before_mm + 1e-9);
}
#[test]
fn cutter_travel_on_four_piece_marker() {
    let (mut j, mut r) = fixture();
    j.order = None;
    j.pieces[0].quantity = 4;
    j.pieces[0].marks.clear();
    j.pieces[0].outline = vec![[0., 0.], [5., 0.], [5., 5.], [0., 5.]];
    r.placements = [0., 100., 10., 90.]
        .iter()
        .enumerate()
        .map(|(copy, x)| Placement {
            piece_id: j.pieces[0].id.clone(),
            copy: copy as u32,
            translate: [*x, 0.],
            ..Default::default()
        })
        .collect();
    let m = compute_metrics(&j, &r.placements);
    r.width = j.fabric.width;
    r.length = m.length;
    r.efficiency = m.efficiency;
    r.piece_area = m.piece_area;
    r.useful_piece_area = m.useful_piece_area;
    r.useful_yield = m.useful_yield;
    r.surplus_copies = m.surplus_copies;
    let (_, travel) = cutter::hpgl_cutter(&j, &r).unwrap();
    assert_eq!(travel.before_mm, 270.);
    assert_eq!(travel.after_mm, 100.);
}

#[test]
fn cutter_report_includes_actual_transition_from_inner_to_outer_paths() {
    let (mut j, mut r) = fixture();
    j.order = None;
    j.pieces[0].marks = vec![
        Mark {
            kind: MarkKind::Line,
            points: vec![[90., 90.], [91., 90.]],
            text: None,
        },
        Mark {
            kind: MarkKind::Line,
            points: vec![[10., 10.], [11., 10.]],
            text: None,
        },
    ];
    let m = compute_metrics(&j, &r.placements);
    r.width = j.fabric.width;
    r.length = m.length;
    r.efficiency = m.efficiency;
    r.piece_area = m.piece_area;
    r.useful_piece_area = m.useful_piece_area;
    r.useful_yield = m.useful_yield;
    r.surplus_copies = m.surplus_copies;
    let (_, travel) = cutter::hpgl_cutter(&j, &r).unwrap();
    let input = 90f64.hypot(90.) + 81f64.hypot(80.) + 11f64.hypot(10.);
    assert!((travel.before_mm - input).abs() < 0.000001);
    assert!(travel.after_mm <= travel.before_mm);
}

#[test]
fn title_block_stays_inside_the_fabric_width_at_the_marker_end() {
    // C12-17: the title was drawn 9 mm outside a 1,524 mm marker. Now every title line is inside
    // the fabric width and after the marker end, in every file.
    let (mut j, r) = fixture();
    j.meta.insert(
        "beta_title".into(),
        serde_json::json!({"style":"Fresh tee","order":"PO-2401","fabric":"Single jersey","plies":40}),
    );
    let scene = scene::build(&j, &r, &Default::default()).unwrap();
    let titles: Vec<_> = scene.texts.iter().filter(|t| t.footer).collect();
    assert!(titles.len() >= 2);
    for t in &titles {
        assert!(
            t.point[1] > 0.0 && t.point[1] < j.fabric.width,
            "{:?}",
            t.point
        );
        assert!(t.point[0] >= scene.length, "{:?}", t.point);
    }
    let all: String = titles
        .iter()
        .map(|t| t.value.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        all.contains("order PO-2401") && all.contains("plies 40"),
        "{all}"
    );
    assert!(scene.canvas_length > scene.length && scene.canvas_length < scene.length + 130.0);
}

#[test]
fn title_block_lists_sizes_in_garment_order() {
    // C13-21: the plot title said "sizes L:1 M:1 S:1 XL:1 XXL:1" (alphabetical).
    let sizes: std::collections::BTreeMap<String, u32> = ["XXL", "S", "3XL", "L", "XL", "M"]
        .iter()
        .map(|s| ((*s).to_string(), 1))
        .collect();
    assert_eq!(scene::sizes_text(&sizes), "S:1 M:1 L:1 XL:1 XXL:1 3XL:1");
    let (mut j, r) = fixture();
    j.meta
        .insert("beta_title".into(), serde_json::json!({"style": "Polo"}));
    j.order = Some(beta_marker_core::Order { sizes });
    let title = scene::build(&j, &r, &Default::default())
        .unwrap()
        .texts
        .into_iter()
        .filter(|t| t.footer)
        .map(|t| t.value)
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        title.contains("sizes S:1 M:1 L:1 XL:1 XXL:1 3XL:1"),
        "{title}"
    );
}
#[test]
fn c14_29_marker_pdfs_draw_names_in_other_scripts_and_never_print_question_marks() {
    use beta_marker_core::pdf_text::{self, TextImage};
    let (mut j, r) = fixture();
    j.name = "कुर्ता".into();
    j.pieces[0].name = "आगे".into();
    j.pieces[0].style = Some("कुर्ता".into());
    let make = |j: &Job| -> Vec<Vec<u8>> {
        vec![
            to_pdf(j, &r, &ExportOptions::default()).expect("pdf"),
            to_labels_pdf(j, &r, &LabelOptions::default()).expect("labels"),
            to_mini_marker_pdf(j, &r).expect("mini"),
        ]
    };
    pdf_text::begin(&[]).unwrap();
    let plain = make(&j);
    let needed = pdf_text::end();
    assert!(needed.contains(&"आगे".to_string()), "{needed:?}");
    assert!(needed.contains(&"कुर्ता".to_string()), "{needed:?}");
    for pdf in &plain {
        let text = String::from_utf8_lossy(pdf);
        assert!(
            !text.contains("(?") && !text.contains("?)"),
            "a ? in the PDF"
        );
    }
    let pictures: Vec<TextImage> = needed
        .iter()
        .map(|t| TextImage {
            text: t.clone(),
            width: 8,
            height: 2,
            ascent: 1.5,
            left: 0.0,
            em: 2.0,
            advance: 8.0,
            bits: "/wA=".into(),
        })
        .collect();
    pdf_text::begin(&pictures).unwrap();
    let drawn = make(&j);
    assert!(pdf_text::end().is_empty());
    for pdf in &drawn {
        let text = String::from_utf8_lossy(pdf);
        assert!(text.contains("/ImageMask true"), "no picture");
        assert!(text.contains("/BTx0 Do"));
        assert!(!text.contains("U+0906"), "code points left");
    }
}

/// fix15a (C15-10): the Excel report has a costing sheet: consumption always, weight and cost
/// when the fabric's GSM and price are given (per kg and per metre), and the text says so when not.
#[test]
fn c15_10_excel_report_costing_sheet() {
    let (j, r) = fixture();
    // 100 mm long marker, 2 garments, 100 mm wide, open: 0.05 m and 0.005 m² per garment.
    let num =
        |rows: &[(String, CostCell, String)], label: &str| match rows.iter().find(|x| x.0 == label)
        {
            Some((_, CostCell::Number(v), _)) => *v,
            other => panic!("{label}: {other:?}"),
        };
    let none = costing_rows(&j, &r, None).unwrap();
    assert!((num(&none, "Consumption per garment") - 0.05).abs() < 1e-9);
    assert!((num(&none, "Consumption per dozen") - 0.6).abs() < 1e-9);
    assert!(none.iter().any(|x| x.0 == "Fabric weight and cost"));
    let kg = MarkerCosting {
        fabric: "Jersey".into(),
        gsm: 200.0,
        price: 300.0,
        price_unit: "per_kg".into(),
        currency: "INR".into(),
    };
    let rows = costing_rows(&j, &r, Some(&kg)).unwrap();
    assert!((num(&rows, "Fabric area per garment") - 0.005).abs() < 1e-12);
    assert!((num(&rows, "Weight per garment") - 0.001).abs() < 1e-12);
    assert!((num(&rows, "Fabric cost per garment") - 0.3).abs() < 1e-9);
    assert!((num(&rows, "Fabric cost per dozen") - 3.6).abs() < 1e-9);
    let m = MarkerCosting {
        price: 50.0,
        price_unit: "per_m".into(),
        ..kg.clone()
    };
    let rows = costing_rows(&j, &r, Some(&m)).unwrap();
    assert!((num(&rows, "Fabric cost per garment") - 2.5).abs() < 1e-9);
    // Folded lays weigh two layers of cloth per metre of marker.
    let mut folded = j.clone();
    folded.fabric.layout = Layout::Folded;
    folded.pieces[0].fold_line = Some([[0., 50.], [100., 50.]]);
    let rows = costing_rows(&folded, &r, Some(&kg)).unwrap();
    assert!((num(&rows, "Fabric layers per pass") - 2.0).abs() < 1e-12);
    // fix16a: a GSM of 0 means "not set" (C16-16); a negative one is refused.
    assert!(
        costing_rows(
            &j,
            &r,
            Some(&MarkerCosting {
                gsm: -1.0,
                ..kg.clone()
            })
        )
        .is_err()
    );
    // The workbook has the sheet, with numbers (not text) and the export route passes it on.
    let options = ExportOptions {
        costing: Some(kg),
        ..Default::default()
    };
    let (bytes, _, _) = export("xlsx", &j, &r, &options).unwrap();
    assert!(unzip(&bytes, "xl/workbook.xml").contains("Costing"));
    let strings = unzip(&bytes, "xl/sharedStrings.xml");
    assert!(strings.contains("Fabric cost per garment") && strings.contains("INR per kg"));
    let sheet = unzip(&bytes, "xl/worksheets/sheet3.xml");
    assert!(
        sheet.contains("<v>0.3</v>")
            || sheet.contains("<v>0.29999999999999999</v>")
            || sheet.contains("<v>0.30000000000000004</v>"),
        "{sheet}"
    );
}

/// fix16a (C16-07, C16-16): a price or GSM nobody typed (0) prints "not set", never a cost of 0.
#[test]
fn c16_07_price_and_gsm_not_set_print_as_not_set() {
    let (j, r) = fixture();
    let text =
        |rows: &[(String, CostCell, String)], label: &str| match rows.iter().find(|x| x.0 == label)
        {
            Some((_, CostCell::Text(v), _)) => v.clone(),
            other => panic!("{label}: {other:?}"),
        };
    let no_price = MarkerCosting {
        fabric: "Single jersey".into(),
        gsm: 160.0,
        price: 0.0,
        price_unit: "per_m".into(),
        currency: "₹".into(),
    };
    let rows = costing_rows(&j, &r, Some(&no_price)).unwrap();
    assert!(text(&rows, "Fabric price").starts_with("Not set"));
    assert_eq!(text(&rows, "Fabric cost per garment"), "Price not set");
    assert_eq!(text(&rows, "Fabric cost per dozen"), "Price not set");
    assert!(
        rows.iter()
            .all(|x| !(x.0.contains("cost") && x.1 == CostCell::Number(0.0))),
        "{rows:?}"
    );
    // GSM not set: no weight; a price per kg cannot give a cost, a price per metre can.
    let no_gsm = MarkerCosting {
        gsm: 0.0,
        price: 300.0,
        price_unit: "per_kg".into(),
        ..no_price.clone()
    };
    let rows = costing_rows(&j, &r, Some(&no_gsm)).unwrap();
    assert!(text(&rows, "GSM").starts_with("Not set"));
    assert_eq!(text(&rows, "Weight per garment"), "GSM not set");
    assert!(text(&rows, "Fabric cost per garment").starts_with("GSM not set"));
    let rows = costing_rows(
        &j,
        &r,
        Some(&MarkerCosting {
            price_unit: "per_m".into(),
            price: 50.0,
            ..no_gsm
        }),
    )
    .unwrap();
    assert!(matches!(
        rows.iter().find(|x| x.0 == "Fabric cost per garment"),
        Some((_, CostCell::Number(v), _)) if (v - 2.5).abs() < 1e-9
    ));
}

#[test]
fn c18_costing_includes_ends_and_whole_repeats() {
    let (mut j, r) = fixture();
    j.meta.insert(
        "beta_style_lay".into(),
        serde_json::json!({"face":"up","plies":2,"end_allowance_mm":20.0}),
    );
    let mut fabric = serde_json::to_value(&j.fabric).unwrap();
    fabric["repeat"] = serde_json::json!({"period_x":37.0});
    j.fabric = serde_json::from_value(fabric).unwrap();
    let c = MarkerCosting {
        fabric: "Stripe".into(),
        gsm: 173.0,
        price: 50.0,
        price_unit: "per_m".into(),
        currency: "INR".into(),
    };
    let rows = costing_rows(&j, &r, Some(&c)).unwrap();
    let number = |name: &str| {
        rows.iter()
            .find_map(|(k, v, _)| match v {
                CostCell::Number(n) if k == name => Some(*n),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(number("Length per pass"), 0.148);
    assert_eq!(number("Consumption per garment"), 0.074);
    assert!((number("Fabric cost per garment") - 3.7).abs() < 1e-9);
}
