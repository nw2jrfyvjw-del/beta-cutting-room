//! A4 overview and sticker sheets. All page sizes are explicit millimetres.
use crate::{ExportOptions, pdf, scene};
use anyhow::ensure;
use beta_marker_core::{Job, MarkerResult};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fmt::Write};
const PT: f64 = 72.0 / 25.4;
/// A4 sticker grid. Defaults fill a 3 x 8 sheet with 10 mm outer margins and
/// 2 mm gutters. Match these dimensions to the stock used by the factory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LabelOptions {
    /// Labels across an A4 portrait sheet.
    pub columns: u32,
    /// Labels down the sheet.
    pub rows: u32,
    /// Outer paper margin in mm.
    pub margin_mm: f64,
    /// Horizontal and vertical gutter in mm.
    pub gap_mm: f64,
}
impl Default for LabelOptions {
    fn default() -> Self {
        Self {
            columns: 3,
            rows: 8,
            margin_mm: 10.,
            gap_mm: 2.,
        }
    }
}
fn text(out: &mut String, x: f64, y: f64, width: f64, value: &str, font: f64) -> std::fmt::Result {
    // C14-29: names in other scripts are pictures; the font shrinks so the line fits.
    let size = font.min(width * PT / pdf::width_ems(value).max(0.6));
    pdf::show(out, size, x * PT, y * PT, value);
    Ok(())
}
/// Make one sticker per placement (copy and bundle numbers are zero-based).
/// This labels physical placements, not every layer cut under that placement.
pub fn to_labels_pdf(
    job: &Job,
    result: &MarkerResult,
    opts: &LabelOptions,
) -> anyhow::Result<Vec<u8>> {
    scene::build_without_guides(job, result, &ExportOptions::default())?;
    ensure!(
        opts.rows > 0 && opts.columns > 0 && opts.rows <= 100 && opts.columns <= 100,
        "Label rows and columns must be between 1 and 100."
    );
    ensure!(
        opts.margin_mm.is_finite()
            && opts.margin_mm >= 0.
            && opts.gap_mm.is_finite()
            && opts.gap_mm >= 0.,
        "Label margins and gutters must be finite and non-negative."
    );
    let w = (210. - 2. * opts.margin_mm - f64::from(opts.columns - 1) * opts.gap_mm)
        / f64::from(opts.columns);
    let h = (297. - 2. * opts.margin_mm - f64::from(opts.rows - 1) * opts.gap_mm)
        / f64::from(opts.rows);
    ensure!(w >= 30. && h >= 20., "Labels must be at least 30 x 20 mm.");
    let per_page = opts.rows as usize * opts.columns as usize;
    let pieces: HashMap<_, _> = job.pieces.iter().map(|p| (p.id.as_str(), p)).collect();
    pdf::new_doc();
    let mut contents = Vec::new();
    for chunk in result.placements.chunks(per_page) {
        let mut out = String::from("0 0 0 RG 0.25 w\n");
        for (i, pl) in chunk.iter().enumerate() {
            let p = pieces[pl.piece_id.as_str()];
            let x = opts.margin_mm + (i % opts.columns as usize) as f64 * (w + opts.gap_mm);
            let y =
                297. - opts.margin_mm - (i / opts.columns as usize + 1) as f64 * (h + opts.gap_mm)
                    + opts.gap_mm;
            writeln!(out, "{} {} {} {} re S", x * PT, y * PT, w * PT, h * PT)?;
            let lines = [
                format!("Style: {}", p.style.as_deref().unwrap_or(&job.name)),
                format!("Size: {}", p.size.as_deref().unwrap_or("unsized")),
                format!("Bundle: {}", {
                    let b = scene::bundle_numbers(pl);
                    if b.is_empty() {
                        "not assigned".into()
                    } else {
                        b
                    }
                }),
                format!("Piece: {}", p.name),
                format!(
                    "Copy: {}{}",
                    u64::from(pl.copy) + 1,
                    if pl.mirrored { " (mirrored)" } else { "" }
                ),
            ];
            let capacity = ((w - 4.) * PT / (7.5 * 0.6)).floor() as usize;
            let wrapped: Vec<String> = lines
                .iter()
                .flat_map(|line| {
                    let line = scene::single_line(line);
                    // A line with a name in another script stays one line (it shrinks to fit).
                    if !beta_marker_core::pdf_text::is_latin(&line) {
                        return vec![line];
                    }
                    line.chars()
                        .collect::<Vec<_>>()
                        .chunks(capacity.max(1))
                        .map(|chunk| chunk.iter().collect::<String>())
                        .collect::<Vec<_>>()
                })
                .collect();
            ensure!(
                wrapped.len() as f64 * 3.2 <= h - 4.,
                "Label text does not fit at a readable size. Use fewer rows or columns for larger labels."
            );
            for (row, line) in wrapped.iter().enumerate() {
                text(
                    &mut out,
                    x + 2.,
                    y + h - 4. - row as f64 * 3.2,
                    w - 4.,
                    line,
                    7.5,
                )?;
            }
        }
        contents.push(out);
    }
    if contents.is_empty() {
        let mut out = String::new();
        text(&mut out, 10., 280., 190., "No placements to label.", 12.)?;
        contents.push(out);
    }
    pdf::paper_pages(&contents, 210., 297.)
}
/// The facts of a mini-marker report, rounded for reading (C14-78).
fn mini_rows(job: &Job, result: &MarkerResult) -> Vec<(String, String)> {
    let effective = beta_marker_core::rules::effective_job(job);
    let m = beta_marker_core::compute_metrics(&effective, &result.placements);
    let mut rows: Vec<(String, String)> = vec![];
    let title = job.meta.get("beta_title");
    for (key, label) in [
        ("style", "Style"),
        ("order", "Order"),
        ("fabric", "Fabric"),
        ("plies", "Plies"),
    ] {
        if let Some(v) = title.and_then(|t| t.get(key)) {
            let v = v
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v.to_string());
            if !v.trim().is_empty() && v != "null" {
                rows.push((label.into(), scene::single_line(&v)));
            }
        }
    }
    let garments: u32 = job.order.as_ref().map_or(0, |o| o.sizes.values().sum());
    if let Some(o) = &job.order {
        let mut sizes: Vec<(&String, &u32)> = o.sizes.iter().filter(|(_, n)| **n > 0).collect();
        sizes.sort_by(|a, b| {
            let (x, y) = (
                beta_marker_core::rules::size_order_key(a.0),
                beta_marker_core::rules::size_order_key(b.0),
            );
            x.0.cmp(&y.0)
                .then(x.1.total_cmp(&y.1))
                .then_with(|| x.2.cmp(&y.2))
        });
        rows.push((
            "Sizes".into(),
            sizes
                .iter()
                .map(|(s, n)| format!("{s} x {n}"))
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    rows.push((
        "Fabric width".into(),
        format!("{:.1} cm", job.fabric.width / 10.),
    ));
    let pass = beta_marker_core::rules::marker_pass_length_mm(job, m.length);
    rows.push(("Marker length".into(), format!("{:.3} m", m.length / 1000.)));
    rows.push(("Length per pass".into(), format!("{:.3} m", pass / 1000.)));
    rows.push(("Efficiency".into(), format!("{:.1} %", m.efficiency * 100.)));
    if garments > 0 {
        rows.push(("Garments".into(), garments.to_string()));
        rows.push((
            "Fabric per garment".into(),
            format!("{:.3} m", pass / 1000. / f64::from(garments)),
        ));
    }
    rows.push((
        "Lay".into(),
        format!("{:?}", job.fabric.layout).replace("Open", "Open, face up"),
    ));
    rows.push((
        "Gaps".into(),
        format!(
            "{} mm between pieces, {} mm at the edges",
            job.spacing.piece_gap, job.spacing.edge_gap
        ),
    ));
    rows
}
/// Make a single A4 overview. The drawing is scaled to fit; this PDF is not a
/// cutting pattern. A summary table states recomputed dimensions and consumption.
pub fn to_mini_marker_pdf(job: &Job, result: &MarkerResult) -> anyhow::Result<Vec<u8>> {
    pdf::new_doc();
    let mut scene = scene::build(
        job,
        result,
        &ExportOptions {
            labels: false,
            ..Default::default()
        },
    )?;
    scene.texts.retain(|t| !t.footer);
    let mut out = String::from("0 0 0 RG 0.4 w\n");
    // C14-78: a one-page marker report: title, the order facts of the plot title block, rounded values.
    text(
        &mut out,
        10.,
        282.,
        190.,
        &format!("Marker report: {}", scene::single_line(&job.name)),
        16.,
    )?;
    text(
        &mut out,
        10.,
        276.,
        190.,
        "Overview only, not to scale. Print full size from Plot and print.",
        9.,
    )?;
    let summary = mini_rows(job, result);
    for (row, (key, value)) in summary.iter().take(12).enumerate() {
        let y = 268. - row as f64 * 6.;
        text(&mut out, 10., y, 67., key, 9.)?;
        text(&mut out, 80., y, 120., value, 9.)?;
        writeln!(
            out,
            "{} {} m {} {} l S",
            10. * PT,
            (y - 2.) * PT,
            200. * PT,
            (y - 2.) * PT
        )?;
    }
    let scale = (190. / scene.length).min(165. / scene.width);
    let x = 10.;
    let y = 22. + (165. - scene.width * scale) / 2.;
    writeln!(
        out,
        "q\n{} {} {} {} re W n\n{scale} 0 0 {scale} {} {} cm\n{}\nQ",
        10. * PT,
        22. * PT,
        190. * PT,
        165. * PT,
        x * PT,
        y * PT,
        pdf::scene_content(&scene)?
    )?;
    text(
        &mut out,
        10.,
        14.,
        190.,
        &format!(
            "Scale 1:{:.2}. Print labels and full-size patterns separately.",
            1. / scale
        ),
        9.,
    )?;
    text(
        &mut out,
        10.,
        9.,
        190.,
        "Hatched: defects | Light grid: repeat | Band lines: shade | FOLD: do not cut fold",
        8.,
    )?;
    pdf::paper_pages(&[out], 210., 297.)
}
