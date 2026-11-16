//! Quick Marker outputs: fixed physical tiles, a measurement guide and projector JSON.
use crate::{ExportOptions, pdf, scene};
use anyhow::{Context, Result, ensure};
use beta_marker_core::{Job, MarkerResult, Pt};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt::Write};
const PT: f64 = 72. / 25.4;
const MARGIN: f64 = 10.;
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub enum Paper {
    #[default]
    A4,
    A3,
    /// US Letter, 8.5 x 11 inches (C14-65).
    Letter,
}
impl Paper {
    fn dimensions(self) -> Pt {
        match self {
            Self::A4 => [210., 297.],
            Self::A3 => [297., 420.],
            Self::Letter => [215.9, 279.4],
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TiledMarkerOptions {
    pub paper: Paper,
    pub overlap_mm: f64,
    /// fix13a (C13-25): distances in the words on the pages: centimetres (default) or inches.
    pub units: GuideUnits,
}
impl Default for TiledMarkerOptions {
    fn default() -> Self {
        Self {
            paper: Paper::A4,
            overlap_mm: 10.,
            units: GuideUnits::Cm,
        }
    }
}
/// "1.0 cm" or "3/8 inch": a short distance on the tile pages.
fn tile_distance(mm: f64, units: GuideUnits) -> String {
    match units {
        GuideUnits::Cm => format!("{:.1} cm", mm / 10.),
        GuideUnits::Inch => {
            let eighths = (mm / 25.4 * 8.).round() as i64;
            let (whole, rest) = (eighths / 8, eighths % 8);
            let frac = match rest {
                0 => String::new(),
                1 => "1/8".into(),
                2 => "1/4".into(),
                3 => "3/8".into(),
                4 => "1/2".into(),
                5 => "5/8".into(),
                6 => "3/4".into(),
                _ => "7/8".into(),
            };
            match (whole, frac.is_empty()) {
                (0, false) => format!("{frac} inch"),
                (w, true) => format!("{w} inch"),
                (w, false) => format!("{w} {frac} inch"),
            }
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChalkGuideOptions {
    /// Distances in centimetres (default) or inches.
    pub units: GuideUnits,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuideUnits {
    #[default]
    Cm,
    Inch,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectedPiece {
    pub piece_id: String,
    pub name: String,
    pub size: Option<String>,
    pub copy: u32,
    pub outline: Vec<Pt>,
    pub reference_point: Pt,
    pub rotation_deg: f64,
    pub mirrored: bool,
    pub on_fold: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectorLayout {
    pub format: String,
    pub units: String,
    pub length_mm: f64,
    pub width_mm: f64,
    pub calibration_square_mm: f64,
    pub pieces: Vec<ProjectedPiece>,
}
fn validated(job: &Job, result: &MarkerResult) -> Result<Job> {
    ensure!(
        job.pieces.len() <= 10000 && result.placements.len() <= 10000,
        "Too many placements for phone export"
    );
    ensure!(
        job.pieces.iter().map(|p| p.outline.len()).sum::<usize>() <= 500000,
        "Simplify this job before phone export"
    );
    let errors = beta_marker_core::check_job(job);
    ensure!(
        errors.is_empty(),
        "Invalid job: {}",
        serde_json::to_string(&errors)?
    );
    let report = beta_marker_core::validate(job, result);
    ensure!(
        report.ok,
        "Validate this marker before export: {}",
        serde_json::to_string(&report.errors)?
    );
    ensure!(!result.placements.is_empty(), "Place pieces before export");
    Ok(beta_marker_core::rules::effective_job(job))
}
/// Coordinates reflect actual cut geometry, including shrinkage, fold halves and blocks.
pub fn projector_layout(job: &Job, result: &MarkerResult) -> Result<ProjectorLayout> {
    let effective = validated(job, result)?;
    let map: BTreeMap<_, _> = effective
        .pieces
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();
    let mut pieces = Vec::new();
    for pl in &result.placements {
        let p = map
            .get(pl.piece_id.as_str())
            .context("Unknown placed piece")?;
        let outline = beta_marker_core::rules::cut_outline(p, pl);
        let reference_point = *outline.first().context("Empty placed outline")?;
        pieces.push(ProjectedPiece {
            piece_id: p.id.clone(),
            name: p.name.clone(),
            size: p.size.clone(),
            copy: pl.copy,
            outline,
            reference_point,
            rotation_deg: pl.rotation_deg,
            mirrored: pl.mirrored,
            on_fold: pl.on_fold,
        });
    }
    Ok(ProjectorLayout {
        format: "beta-marker.projector/v1".into(),
        units: "mm".into(),
        length_mm: beta_marker_core::compute_metrics(&effective, &result.placements).length,
        width_mm: effective.fabric.width,
        calibration_square_mm: 100.,
        pieces,
    })
}
fn text(out: &mut String, x: f64, y: f64, value: &str, size: f64) -> Result<()> {
    pdf::show(out, size, x * PT, y * PT, value);
    Ok(())
}
fn cross(out: &mut String, x: f64, y: f64) -> Result<()> {
    writeln!(
        out,
        "{} {} m {} {} l S {} {} m {} {} l S",
        (x - 2.) * PT,
        y * PT,
        (x + 2.) * PT,
        y * PT,
        x * PT,
        (y - 2.) * PT,
        x * PT,
        (y + 2.) * PT
    )?;
    Ok(())
}
fn tile_count(extent: f64, usable: f64, overlap: f64) -> usize {
    if extent <= usable {
        1
    } else {
        ((extent - usable) / (usable - overlap)).ceil() as usize + 1
    }
}
/// The pages and the shared marker drawing; both were drawn with `pdf::show` since the
/// last `pdf::new_doc` (C14-29 name pictures).
fn form_pages(contents: &[String], size: Pt, content: &str, bounds: Pt) -> Result<Vec<u8>> {
    let doc = pdf::take_doc();
    let pictures = doc.xobjects(5);
    let names = pictures
        .trim_start_matches("/XObject <<")
        .trim_end_matches(">>")
        .to_string();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /PrintScaling /None >> >>".to_vec(),
        vec![],
        pdf::FONT.to_vec(),
        pdf::stream(
            content,
            &format!(
                "/Type /XObject /Subtype /Form /BBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R >> {pictures} >>",
                bounds[0] * PT,
                bounds[1] * PT
            ),
        ),
    ];
    objects.extend(doc.objects());
    let mut kids = String::new();
    for content in contents {
        let page = objects.len() + 1;
        write!(kids, "{page} 0 R ")?;
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /XObject << /Marker 4 0 R {names} >> /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",size[0]*PT,size[1]*PT,page+1).into_bytes());
        objects.push(pdf::stream(content, ""));
    }
    objects[1] = format!(
        "<< /Type /Pages /Count {} /Kids [{kids}] >>",
        contents.len()
    )
    .into_bytes();
    pdf::finish(objects)
}
/// Full-size A4/A3 tiles. The overview is extra; every tile has the chosen paper size.
pub fn tiled_marker_pdf(
    job: &Job,
    result: &MarkerResult,
    options: &TiledMarkerOptions,
) -> Result<Vec<u8>> {
    pdf::new_doc();
    let effective = validated(job, result)?;
    ensure!(
        options.overlap_mm.is_finite() && (5. ..=30.).contains(&options.overlap_mm),
        "Tile overlap must be 5..30 mm"
    );
    let mut scene = scene::build_without_guides(
        job,
        result,
        &ExportOptions {
            labels: false,
            ..Default::default()
        },
    )?;
    let by_id: BTreeMap<_, _> = effective
        .pieces
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();
    for placement in &result.placements {
        let piece = by_id[placement.piece_id.as_str()];
        let outline = beta_marker_core::rules::cut_outline(piece, placement);
        let b = beta_marker_core::geometry::bbox(&outline).context("Empty placed outline")?;
        scene.texts.push(scene::Text {
            point: [b[0] + 1., (b[1] + b[3]) / 2.],
            footer: false,
            // fix13a (C13-25): "Front, size M, no. 2, face down": plain words, no "| FREE |".
            value: format!(
                "{}{}, no. {}{}{}",
                piece.name,
                piece
                    .size
                    .as_deref()
                    .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("free"))
                    .map(|s| format!(", size {s}"))
                    .unwrap_or_default(),
                u64::from(placement.copy) + 1,
                if placement.mirrored {
                    ", face down"
                } else {
                    ""
                },
                if placement.on_fold {
                    ", on the fold"
                } else {
                    ""
                }
            ),
        });
    }
    let [pw, ph] = options.paper.dimensions();
    let uw = pw - 2. * MARGIN;
    let uh = ph - 2. * MARGIN;
    let overlap = options.overlap_mm;
    let sx = uw - overlap;
    let sy = uh - overlap;
    let nx = tile_count(scene.length, uw, overlap);
    let ny = tile_count(scene.width, uh, overlap);
    ensure!(
        nx.checked_mul(ny).is_some_and(|n| n <= 2000),
        "This marker needs more than 2000 pages. Use A3 or a plotter"
    );
    let mut pages = Vec::with_capacity(nx * ny + 1);
    let mut map = String::from("0 0 0 RG 0 0 0 rg 0.4 w\n");
    text(
        &mut map,
        10.,
        ph - 18.,
        "BETA Shop - full-size pages to tape together",
        15.,
    )?;
    text(
        &mut map,
        10.,
        ph - 28.,
        "Print every page at 100% / actual size. Disable fit to page.",
        10.,
    )?;
    text(
        &mut map,
        10.,
        ph - 36.,
        &format!(
            "{} pages: {} columns x {} rows. Pages overlap by {}.",
            nx * ny,
            nx,
            ny,
            tile_distance(overlap, options.units)
        ),
        10.,
    )?;
    text(
        &mut map,
        10.,
        ph - 44.,
        "Trim one edge of each overlap. Match crosses and outline segments.",
        9.,
    )?;
    text(
        &mut map,
        10.,
        ph - 51.,
        "Columns run along the cloth from the left end. Rows run across from the near edge.",
        9.,
    )?;
    let factor = (uw / scene.length).min((ph - 115.) / scene.width);
    let mx = MARGIN + (uw - scene.length * factor) / 2.;
    let my = 55.;
    writeln!(
        map,
        "q {factor} 0 0 {factor} {} {} cm /Marker Do Q",
        mx * PT,
        my * PT
    )?;
    for row in 0..ny {
        for col in 0..nx {
            let x = mx + col as f64 * sx * factor;
            let y = my + row as f64 * sy * factor;
            let w = (scene.length - col as f64 * sx).min(uw) * factor;
            let h = (scene.width - row as f64 * sy).min(uh) * factor;
            writeln!(
                map,
                "0.6 0.6 0.6 RG {} {} {} {} re S",
                x * PT,
                y * PT,
                w * PT,
                h * PT
            )?;
            text(
                &mut map,
                x + 1.,
                y + 1.,
                &format!("{}", row * nx + col + 1),
                7_f64.min(w * PT / 3.),
            )?;
        }
    }
    text(
        &mut map,
        10.,
        40.,
        match options.units {
            GuideUnits::Cm => "Scale check: this line must measure exactly 10 cm (100 mm).",
            GuideUnits::Inch => {
                "Scale check: this line must measure exactly 100 mm (3 15/16 inch)."
            }
        },
        10.,
    )?;
    writeln!(
        map,
        "0 0 0 RG 0.6 w {} {} m {} {} l S",
        10. * PT,
        31. * PT,
        110. * PT,
        31. * PT
    )?;
    cross(&mut map, 10., 31.)?;
    cross(&mut map, 110., 31.)?;
    text(
        &mut map,
        10.,
        19.,
        "This map is small. Only the numbered pages are full size.",
        9.,
    )?;
    pages.push(map);
    for row in 0..ny {
        for col in 0..nx {
            let x = col as f64 * sx;
            let y = row as f64 * sy;
            let mut out = format!(
                "q {} {} {} {} re W n\n1 0 0 1 {} {} cm\n/Marker Do Q\n0 0 0 RG 0 0 0 rg 0.4 w\n",
                MARGIN * PT,
                MARGIN * PT,
                uw * PT,
                uh * PT,
                (MARGIN - x) * PT,
                (MARGIN - y) * PT
            );
            // Opposite pages print crosses at identical world coordinates in each overlap.
            for cx in [
                if col > 0 {
                    Some(MARGIN + overlap / 2.)
                } else {
                    None
                },
                if col + 1 < nx {
                    Some(MARGIN + uw - overlap / 2.)
                } else {
                    None
                },
            ]
            .into_iter()
            .flatten()
            {
                for cy in [MARGIN + 20., MARGIN + uh - 20.] {
                    cross(&mut out, cx, cy)?;
                }
            }
            for cy in [
                if row > 0 {
                    Some(MARGIN + overlap / 2.)
                } else {
                    None
                },
                if row + 1 < ny {
                    Some(MARGIN + uh - overlap / 2.)
                } else {
                    None
                },
            ]
            .into_iter()
            .flatten()
            {
                for cx in [MARGIN + 20., MARGIN + uw - 20.] {
                    cross(&mut out, cx, cy)?;
                }
            }
            text(
                &mut out,
                10.,
                ph - 6.,
                &format!(
                    "Page {}/{} - column {} row {} - print at 100%",
                    row * nx + col + 1,
                    nx * ny,
                    col + 1,
                    row + 1
                ),
                8.,
            )?;
            text(
                &mut out,
                10.,
                4.,
                &format!(
                    "Starts {} from the left end and {} from the near edge. Pages overlap by {}. Scale check on the map page.",
                    tile_distance(x, options.units),
                    tile_distance(y, options.units),
                    tile_distance(overlap, options.units)
                ),
                7.,
            )?;
            pages.push(out);
        }
    }
    form_pages(
        &pages,
        [pw, ph],
        &pdf::scene_content(&scene)?,
        [scene.length, scene.width],
    )
}
fn clipped_text(
    out: &mut String,
    x: f64,
    y: f64,
    width: f64,
    value: &str,
    size: f64,
) -> Result<()> {
    let value = scene::single_line(value);
    // C14-29: a line with a name in another script shrinks to fit; it is not cut.
    if !beta_marker_core::pdf_text::is_latin(&value) {
        let size = size.min(width * PT / pdf::width_ems(&value).max(0.6));
        return text(out, x, y, &value, size);
    }
    let limit = (width * PT / (size * 0.55)).floor() as usize;
    let value = scene::ascii(&value);
    let display = if value.len() > limit {
        format!(
            "{}...",
            value
                .chars()
                .take(limit.saturating_sub(3))
                .collect::<String>()
        )
    } else {
        value
    };
    text(out, x, y, &display, size)
}
/// Distances on the chalk guide: centimetres rounded to 0.5, or inches rounded to 1/4.
fn guide_distance(mm: f64, units: GuideUnits) -> String {
    match units {
        GuideUnits::Cm => format!("{:.1}", (mm / 10. * 2.).round() / 2.),
        GuideUnits::Inch => {
            let quarters = (mm / 25.4 * 4.).round() as i64;
            let (whole, rest) = (quarters / 4, quarters % 4);
            match rest {
                0 => format!("{whole}"),
                1 => format!("{whole} 1/4"),
                2 => format!("{whole} 1/2"),
                _ => format!("{whole} 3/4"),
            }
        }
    }
}

/// How to turn the paper piece, in words (the picture shows the same turn).
fn turn_words(rotation_deg: f64) -> String {
    let r = rotation_deg.rem_euclid(360.);
    let near = |a: f64| (r - a).abs() < 0.5;
    if near(0.) || near(360.) {
        "No turn".into()
    } else if near(90.) {
        "Quarter turn left".into()
    } else if near(180.) {
        "Half turn".into()
    } else if near(270.) {
        "Quarter turn right".into()
    } else if r > 180. {
        // The short way round: 315 deg left is 45 deg right.
        format!("Turn right {:.0} deg", 360. - r)
    } else {
        format!("Turn left {r:.0} deg")
    }
}

/// A small "L" picture of the paper piece after its turn (and flip), 5 mm across.
fn turn_picture(out: &mut String, centre: Pt, rotation_deg: f64, flip: bool) -> Result<()> {
    let (sin, cos) = rotation_deg.to_radians().sin_cos();
    let point = |p: Pt| {
        let x = if flip { -p[0] } else { p[0] };
        [
            (centre[0] + x * cos - p[1] * sin) * PT,
            (centre[1] + x * sin + p[1] * cos) * PT,
        ]
    };
    let [a, b, c] = [[-1., 2.], [-1., -2.], [1.5, -2.]].map(point);
    writeln!(
        out,
        "q 0.8 w {} {} m {} {} l {} {} l S Q",
        a[0], a[1], b[0], b[1], c[0], c[1]
    )?;
    Ok(())
}

fn dot(out: &mut String, x: f64, y: f64, radius: f64) -> Result<()> {
    // Four Bezier arcs: a filled circle.
    let k = 0.5523 * radius;
    let [x, y, r, k] = [x * PT, y * PT, radius * PT, k * PT];
    writeln!(
        out,
        "{} {y} m {} {} {} {} {x} {} c {} {} {} {} {} {y} c {} {} {} {} {x} {} c {} {} {} {} {} {y} c f",
        x + r,
        x + r,
        y + k,
        x + k,
        y + r,
        y + r,
        x - k,
        y + r,
        x - r,
        y + k,
        x - r,
        x - r,
        y - k,
        x - k,
        y - r,
        y - r,
        x + k,
        y - r,
        x + r,
        y - k,
        x + r
    )?;
    Ok(())
}

/// One-page A4 chalk guide for a tailor (C11-78): a reduced map with each piece's corner
/// dot, then where to put each paper piece, measured from the left end and the near edge
/// of the cloth, with the turn as words and a picture. More than about 28 pieces continue
/// on a second page with the table only.
pub fn chalk_guide_pdf(
    job: &Job,
    result: &MarkerResult,
    options: &ChalkGuideOptions,
) -> Result<Vec<u8>> {
    pdf::new_doc();
    let layout = projector_layout(job, result)?;
    let pass_mm = beta_marker_core::rules::marker_pass_length_mm(job, layout.length_mm);
    // The reduced map shows outlines only: no pattern text or developer labels.
    let mut scene = scene::build_without_guides(
        job,
        result,
        &ExportOptions {
            labels: false,
            marks: false,
            ..Default::default()
        },
    )?;
    // No plot title line on the map: it is in mm and repeats the header in other units.
    scene.texts.retain(|t| !t.footer);
    let mut content = pdf::scene_content(&scene)?;
    let unit = match options.units {
        GuideUnits::Cm => "cm",
        GuideUnits::Inch => "inch",
    };
    const ROW: f64 = 6.2;
    let n = layout.pieces.len();
    // The map shrinks (70 mm down to 35 mm) so that up to 28 rows fit on page one.
    // fix13a (C13-26): a long marker (more than 4 times as long as wide) gets all the room the
    // table leaves on page one (up to 110 mm, drawn in strips); with more than 28 pieces the
    // table goes on to page two anyway, so page one is a large map.
    let long = layout.length_mm > 4. * layout.width_mm;
    let map_h = if long {
        (262. - 30. - 16. - n as f64 * ROW - 0.5).clamp(35., 110.)
    } else {
        (70. - (n.saturating_sub(22) as f64) * ROW).clamp(35., 70.)
    };
    let map_h = if long && n > 28 { 110. } else { map_h };
    let first_rows = (((262. - map_h - 30.) - 16.) / ROW).floor() as usize;
    let later_rows = ((270. - 16.) / ROW).floor() as usize;
    let mut chunks: Vec<std::ops::Range<usize>> = Vec::new();
    chunks.push(0..n.min(first_rows));
    while chunks.last().is_some_and(|r| r.end < n) {
        let start = chunks.last().map_or(0, |r| r.end);
        chunks.push(start..n.min(start + later_rows));
    }
    let count = chunks.len();
    let mut pages = Vec::new();
    for (page, range) in chunks.into_iter().enumerate() {
        let mut out = String::from("0 0 0 RG 0 0 0 rg 0.4 w\n");
        text(&mut out, 10., 285., "BETA Shop - chalk guide", 15.)?;
        text(
            &mut out,
            10.,
            277.,
            &format!(
                "{n} pieces | cloth used {} | cloth width {} {unit} | page {} of {count}",
                match options.units {
                    GuideUnits::Cm => format!("{:.3} m", pass_mm / 1000.),
                    GuideUnits::Inch => format!(
                        "{} inch ({:.2} yd)",
                        guide_distance(pass_mm, options.units),
                        pass_mm / 914.4
                    ),
                },
                guide_distance(layout.width_mm, options.units),
                page + 1
            ),
            9.,
        )?;
        let table_top = if page == 0 {
            // fix13a (C13-26): a long marker is drawn as up to four strips, one under the
            // other, so the map is up to about twice as large and the dots do not touch.
            let (len, wid) = (layout.length_mm, layout.width_mm);
            const GAP: f64 = 6.;
            let mut best = (1_usize, (190. / len).min(map_h / wid));
            for k in 2..=4_usize {
                let f =
                    (190. / (len / k as f64)).min((map_h - (k - 1) as f64 * GAP) / k as f64 / wid);
                // One strip more only when it makes the map clearly larger.
                if f > best.1 * 1.15 {
                    best = (k, f);
                }
            }
            let (bands, factor) = best;
            let band_len = len / bands as f64;
            let band_h = wid * factor;
            let map_w = band_len * factor;
            let map_x = 10. + (190. - map_w) / 2.;
            let total_h = bands as f64 * band_h + (bands - 1) as f64 * GAP;
            let top = 262. - (map_h - total_h) / 2.;
            let band_y: Vec<f64> = (0..bands)
                .map(|b| top - band_h - b as f64 * (band_h + GAP))
                .collect();
            // Outlines about 0.15 mm wide on paper, whatever the map scale (they were hairlines).
            if page == 0 && factor > 0. {
                content = content
                    .replace("0.5 w\n", &format!("{:.4} w\n", 0.45 / factor))
                    .replace("0.25 w\n", &format!("{:.4} w\n", 0.3 / factor));
            }
            let mut taken: Vec<[f64; 4]> = vec![];
            for (b, y) in band_y.iter().enumerate() {
                writeln!(
                    out,
                    "q {} {} {} {} re W n {factor} 0 0 {factor} {} {} cm /Marker Do Q",
                    map_x * PT,
                    y * PT,
                    map_w * PT,
                    band_h * PT,
                    (map_x - b as f64 * band_len * factor) * PT,
                    y * PT
                )?;
                writeln!(
                    out,
                    "{} {} {} {} re S",
                    map_x * PT,
                    y * PT,
                    map_w * PT,
                    band_h * PT
                )?;
                if bands > 1 {
                    let from = guide_distance(b as f64 * band_len, options.units);
                    let to = guide_distance((b + 1) as f64 * band_len, options.units);
                    let words = format!(
                        "Strip {} of {bands}: {from} to {to} {unit} from the left end",
                        b + 1
                    );
                    text(&mut out, map_x, y + band_h + 1.5, &words, 6.)?;
                    taken.push([map_x, y + band_h + 1.0, map_x + 80., y + band_h + 3.8]);
                }
            }
            // C12-21: the edge words and every piece number get their own place on the map:
            // a number goes to the first free spot around its dot, never over another word.
            let map_y = *band_y.last().expect("one strip");
            text(
                &mut out,
                map_x,
                map_y - 4.,
                if bands > 1 {
                    "Near edge of the cloth: the bottom of each strip"
                } else {
                    "Near edge of the cloth"
                },
                7.,
            )?;
            taken.push([map_x, map_y - 4.6, map_x + 62., map_y - 1.8]);
            if bands == 1 {
                text(&mut out, map_x, top + 1.5, "Left end", 7.)?;
                taken.push([map_x, top + 1.0, map_x + 12., top + 4.0]);
            }
            let dots: Vec<[f64; 2]> = layout
                .pieces
                .iter()
                .map(|p| {
                    let b =
                        ((p.reference_point[0] / band_len).floor().max(0.) as usize).min(bands - 1);
                    [
                        map_x + (p.reference_point[0] - b as f64 * band_len) * factor,
                        band_y[b] + p.reference_point[1] * factor,
                    ]
                })
                .collect();
            for [x, y] in &dots {
                dot(&mut out, *x, *y, 0.9)?;
                taken.push([x - 0.9, y - 0.9, x + 0.9, y + 0.9]);
            }
            for (index, [x, y]) in dots.iter().enumerate() {
                let label = (index + 1).to_string();
                let w = label.len() as f64 * 1.25 + 0.3;
                let h = 2.3;
                let free = |b: &[f64; 4], taken: &[[f64; 4]]| {
                    taken
                        .iter()
                        .all(|t| b[2] <= t[0] || b[0] >= t[2] || b[3] <= t[1] || b[1] >= t[3])
                };
                let spots = [
                    (1.2, 0.8),
                    (1.2, -0.8 - h),
                    (-1.2 - w, 0.8),
                    (-1.2 - w, -0.8 - h),
                    (1.4, -h / 2.),
                    (-1.4 - w, -h / 2.),
                    (-w / 2., 1.2),
                    (-w / 2., -1.2 - h),
                    (2.6, 2.2),
                    (-2.6 - w, 2.2),
                    (2.6, -2.2 - h),
                    (-2.6 - w, -2.2 - h),
                ];
                let place = spots
                    .iter()
                    .map(|(dx, dy)| [x + dx, y + dy, x + dx + w, y + dy + h])
                    .find(|b| free(b, &taken))
                    .unwrap_or([x + 1.2, y + 0.8, x + 1.2 + w, y + 0.8 + h]);
                text(&mut out, place[0], place[1] + 0.3, &label, 6.)?;
                taken.push(place);
            }
            let notes = [
                "Lay the cloth flat with the near edge in front of you. Start at the left end.",
                "Each number on the map is one paper piece. Its dot is the corner to mark.",
                "Measure Along from the left end and Across from the near edge. Make a chalk dot.",
                "Put that corner of the paper piece on the dot, turn it as shown, then chalk around it.",
            ];
            for (i, note) in notes.iter().enumerate() {
                text(&mut out, 10., 262. - map_h - 9. - i as f64 * 4.6, note, 8.)?;
            }
            let _ = top;
            262. - map_h - 30.
        } else {
            270.
        };
        let columns = [
            (10., 8., "#"),
            (18., 54., "Paper piece"),
            (72., 16., "Size"),
            (88., 50., "Turn"),
            (138., 18., "Flip over"),
            (156., 22., "Along"),
            (178., 22., "Across"),
        ];
        for (x, _, title) in columns {
            text(&mut out, x, table_top, title, 8.)?;
        }
        text(&mut out, 156., table_top - 3.5, unit, 6.)?;
        text(&mut out, 178., table_top - 3.5, unit, 6.)?;
        let first_y = table_top - 9.;
        for (row, index) in range.enumerate() {
            let p = &layout.pieces[index];
            let y = first_y - row as f64 * ROW;
            writeln!(
                out,
                "0.8 0.8 0.8 RG {} {} m {} {} l S 0 0 0 RG",
                10. * PT,
                (y - 2.4) * PT,
                200. * PT,
                (y - 2.4) * PT
            )?;
            // C12-21: the picture stands before the words, not over the "Q" of "Quarter turn".
            turn_picture(&mut out, [90.5, y + 0.8], p.rotation_deg, p.mirrored)?;
            let vals = [
                (index + 1).to_string(),
                p.name.clone(),
                // fix14a (C14-12): a free-size piece reads "One size", never the code "FREE".
                p.size
                    .clone()
                    .map(|s| {
                        if s.trim().eq_ignore_ascii_case("free") {
                            "One size".to_string()
                        } else {
                            s
                        }
                    })
                    .unwrap_or_default(),
                turn_words(p.rotation_deg),
                if p.mirrored { "Yes" } else { "" }.into(),
                guide_distance(p.reference_point[0], options.units),
                guide_distance(p.reference_point[1], options.units),
            ];
            for ((x, width, title), value) in columns.iter().zip(vals) {
                let shift = if *title == "Turn" { 6. } else { 0. };
                clipped_text(&mut out, *x + shift, y, *width - 1. - shift, &value, 8.)?;
            }
        }
        text(
            &mut out,
            10.,
            8.,
            "The map is small, not full size. Check every piece before cutting.",
            7.,
        )?;
        pages.push(out);
    }
    form_pages(&pages, [210., 297.], &content, [scene.length, scene.width])
}
#[cfg(test)]
mod tests {
    use super::*;
    use beta_marker_core::{Fabric, JOB_FORMAT, Piece, Placement, RESULT_FORMAT};
    fn fixture() -> (Job, MarkerResult) {
        let job = Job {
            format: JOB_FORMAT.into(),
            name: "test".into(),
            fabric: Fabric {
                width: 600.,
                ..Default::default()
            },
            pieces: vec![Piece {
                id: "p".into(),
                name: "Panel".into(),
                size: Some("M".into()),
                outline: vec![[0., 0.], [200., 0.], [200., 300.], [0., 300.]],
                quantity: 1,
                ..Default::default()
            }],
            ..Default::default()
        };
        let result = MarkerResult {
            search: None,
            format: RESULT_FORMAT.into(),
            job_name: "test".into(),
            width: 600.,
            length: 200.,
            piece_area: 60000.,
            efficiency: 0.5,
            useful_piece_area: 60000.,
            useful_yield: 0.5,
            surplus_copies: 0,
            engine: "test".into(),
            seed: None,
            runtime_s: 0.,
            warnings: vec![],
            placements: vec![Placement {
                piece_id: "p".into(),
                ..Default::default()
            }],
        };
        (job, result)
    }
    #[test]
    fn a4_a3_page_counts_physical_scale_and_overlap() {
        let (job, result) = fixture();
        let a4 = tiled_marker_pdf(&job, &result, &TiledMarkerOptions::default()).unwrap();
        let a4 = String::from_utf8_lossy(&a4);
        assert!(a4.contains("/Count 7 "));
        assert_eq!(
            a4.matches(&format!("/MediaBox [0 0 {} {}]", 210. * PT, 297. * PT))
                .count(),
            7
        );
        assert!(a4.contains("PrintScaling /None"));
        assert!(a4.contains("100 mm"));
        assert!(a4.contains(&format!("{} {} l", 200. * PT, 300. * PT)));
        // Same world X=185 mm cross on adjacent columns: page 1 x=195,
        // page 2 x=15 with the form translated by -170 mm (including margin).
        assert!(a4.contains(&format!(
            "{} {} m {} {} l S",
            193. * PT,
            30. * PT,
            197. * PT,
            30. * PT
        )));
        assert!(a4.contains(&format!(
            "{} {} m {} {} l S",
            13. * PT,
            30. * PT,
            17. * PT,
            30. * PT
        )));
        let a3 = tiled_marker_pdf(
            &job,
            &result,
            &TiledMarkerOptions {
                paper: Paper::A3,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(String::from_utf8_lossy(&a3).contains("/Count 3 "));
    }
    #[test]
    fn output_rejects_bad_overlap_missing_pieces_and_nonfinite_input() {
        let (mut job, mut result) = fixture();
        assert!(
            tiled_marker_pdf(
                &job,
                &result,
                &TiledMarkerOptions {
                    overlap_mm: f64::NAN,
                    ..Default::default()
                }
            )
            .is_err()
        );
        result.placements.clear();
        assert!(chalk_guide_pdf(&job, &result, &ChalkGuideOptions::default()).is_err());
        assert!(projector_layout(&job, &result).is_err());
        job.fabric.width = f64::INFINITY;
        assert!(tiled_marker_pdf(&job, &result, &TiledMarkerOptions::default()).is_err());
    }
    #[test]
    fn projector_recomputes_length_and_identifies_actual_reference_vertex() {
        let (job, mut result) = fixture();
        result.length = 999.;
        let p = projector_layout(&job, &result).unwrap();
        assert_eq!(p.length_mm, 200.);
        assert_eq!(p.calibration_square_mm, 100.);
        assert_eq!(p.pieces[0].reference_point, p.pieces[0].outline[0]);
    }
    #[test]
    fn chalk_guide_is_one_plain_page_for_a_tailor() {
        let (mut job, mut result) = fixture();
        // 24 placed pieces, as for a T-shirt marker of 6 garments.
        job.fabric.width = 1120.;
        result.width = 1120.;
        job.pieces[0].outline = vec![[0., 0.], [100., 0.], [100., 80.], [0., 80.]];
        job.pieces[0].quantity = 24;
        result.placements = (0..24)
            .map(|i| Placement {
                piece_id: "p".into(),
                copy: i,
                translate: [f64::from(i / 12) * 120., f64::from(i % 12) * 90.],
                ..Default::default()
            })
            .collect();
        let bytes = chalk_guide_pdf(&job, &result, &ChalkGuideOptions::default()).unwrap();
        let pdf = String::from_utf8_lossy(&bytes);
        assert!(pdf.contains("/Count 1 "), "one page");
        assert!(pdf.contains("BETA Shop - chalk guide"));
        for plain in ["Along", "Across", "left end", "near edge", "No turn"] {
            assert!(pdf.contains(plain), "{plain}");
        }
        for jargon in [
            "Quick Marker",
            "selvedge",
            "Turn deg",
            "vertex",
            "mirrored",
            "fabric shell",
            "X mm",
        ] {
            assert!(!pdf.contains(jargon), "{jargon}");
        }
        // Second row: 9 cm across; distances in cm rounded to 0.5.
        assert!(pdf.contains("(9.0) Tj"));
        assert_eq!(guide_distance(4240.3, GuideUnits::Cm), "424.0");
        assert_eq!(guide_distance(127., GuideUnits::Inch), "5");
        assert_eq!(guide_distance(133.35, GuideUnits::Inch), "5 1/4");
        assert_eq!(turn_words(270.), "Quarter turn right");
        assert_eq!(turn_words(-90.), "Quarter turn right");
        assert_eq!(turn_words(315.), "Turn right 45 deg");
        assert_eq!(turn_words(45.), "Turn left 45 deg");
        assert_eq!(turn_words(45.), "Turn left 45 deg");
        // Many pieces continue on a second page with the table only.
        job.pieces[0].quantity = 60;
        result.placements = (0..60)
            .map(|i| Placement {
                piece_id: "p".into(),
                copy: i,
                translate: [f64::from(i / 12) * 120., f64::from(i % 12) * 90.],
                ..Default::default()
            })
            .collect();
        let bytes = chalk_guide_pdf(&job, &result, &ChalkGuideOptions::default()).unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("/Count 2 "));
    }

    /// int11: an inch guide has no metres or millimetres, and a "·" in the job name does
    /// not print as "?".
    #[test]
    fn inch_chalk_guide_has_no_metric_text() {
        let (mut job, result) = fixture();
        job.name = "Everyday shirt \u{b7} demo".into();
        let inch = ChalkGuideOptions {
            units: GuideUnits::Inch,
        };
        let text = pdf_text(&chalk_guide_pdf(&job, &result, &inch).unwrap());
        assert!(text.contains("cloth used"), "{text}");
        assert!(text.contains(" inch ("), "{text}");
        assert!(text.contains(" yd)"), "{text}");
        for metric in [" mm", " m |", "Width ", "Efficiency", "?"] {
            assert!(!text.contains(metric), "{metric} in {text}");
        }
        let cm = pdf_text(&chalk_guide_pdf(&job, &result, &ChalkGuideOptions::default()).unwrap());
        assert!(cm.contains(" m |"), "{cm}");
        assert!(!cm.contains("Width "), "{cm}");
        assert_eq!(
            scene::ascii("Shirt \u{b7} demo \u{2013} 2\u{d7}"),
            "Shirt - demo - 2x"
        );
    }

    /// Text shown with Tj in the uncompressed streams of a PDF, with \( \) \\ unescaped.
    fn pdf_text(bytes: &[u8]) -> String {
        let raw = String::from_utf8_lossy(bytes);
        let chars: Vec<char> = raw.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '(' {
                let mut text = String::new();
                i += 1;
                while i < chars.len() && chars[i] != ')' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    text.push(chars[i]);
                    i += 1;
                }
                let rest: String = chars[i.min(chars.len())..].iter().take(4).collect();
                if rest.starts_with(") Tj") {
                    out.push_str(&text);
                    out.push('\n');
                }
            }
            i += 1;
        }
        out
    }
    #[test]
    fn c13_26_a_long_marker_is_drawn_in_strips_with_visible_outlines() {
        // fix13a: an 11.9 m kurta marker on 45 inch cloth was a thin strip with hairlines.
        let (mut job, mut result) = fixture();
        job.fabric.width = 1143.;
        result.width = 1143.;
        job.pieces[0].outline = vec![[0., 0.], [900., 0.], [900., 500.], [0., 500.]];
        job.pieces[0].quantity = 26;
        result.placements = (0..26)
            .map(|i| Placement {
                piece_id: "p".into(),
                copy: i,
                translate: [f64::from(i / 2) * 915., f64::from(i % 2) * 560.],
                ..Default::default()
            })
            .collect();
        let bytes = chalk_guide_pdf(&job, &result, &ChalkGuideOptions::default()).unwrap();
        let pdf = String::from_utf8_lossy(&bytes);
        assert!(pdf.contains("/Count 1 "), "one page");
        assert!(
            pdf.contains("Strip 1 of "),
            "the long map is split into strips"
        );
        assert!(pdf.contains("the bottom of each strip"));
        // Outlines are scaled to stay visible, never the 0.5 pt of a full-size page.
        assert!(!pdf.contains("\n0.5 w\n"), "hairline outlines");
        // A short marker stays one map.
        let (job, result) = fixture();
        let short = String::from_utf8_lossy(
            &chalk_guide_pdf(&job, &result, &ChalkGuideOptions::default()).unwrap(),
        )
        .to_string();
        assert!(!short.contains("Strip 1 of "));
    }
    #[test]
    fn c13_25_tile_pages_use_plain_words_and_the_users_units() {
        let (mut job, result) = fixture();
        job.pieces[0].name = "Scanned piece 2".into();
        job.pieces[0].size = Some("FREE".into());
        let cm = String::from_utf8_lossy(
            &tiled_marker_pdf(&job, &result, &TiledMarkerOptions::default()).unwrap(),
        )
        .to_string();
        assert!(cm.contains("BETA Shop - full-size pages to tape together"));
        for jargon in [
            "Quick Marker",
            "| FREE |",
            "copy 1",
            "Origin X",
            "selvedge",
            "PRINT 100%",
        ] {
            assert!(!cm.contains(jargon), "{jargon}");
        }
        assert!(cm.contains("Scanned piece 2, no. 1"));
        assert!(cm.contains("Pages overlap by 1.0 cm"));
        let inch = String::from_utf8_lossy(
            &tiled_marker_pdf(
                &job,
                &result,
                &TiledMarkerOptions {
                    units: GuideUnits::Inch,
                    ..Default::default()
                },
            )
            .unwrap(),
        )
        .to_string();
        assert!(
            inch.contains("Pages overlap by 3/8 inch"),
            "inch user sees inches"
        );
        assert_eq!(tile_distance(25.4 * 2.5, GuideUnits::Inch), "2 1/2 inch");
    }
}
