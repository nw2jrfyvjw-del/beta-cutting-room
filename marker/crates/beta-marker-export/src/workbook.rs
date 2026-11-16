//! Excel cutting reports. No planner dependency: optional lay data is a table.
use crate::{ExportOptions, scene};
use beta_marker_core::{Job, MarkerResult, MatchAxes, Nap, ShadeAxis};
use rust_xlsxwriter::{Color, Format, Workbook};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Optional cut-plan worksheet, independent of the planner's evolving types.
/// Cells are literal text, never formulas. Callers choose the columns and units.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CutPlanTable {
    /// Column labels, for example lay, size ratio, plies, length (mm), fabric (m).
    pub headers: Vec<String>,
    /// Rows must have exactly the same number of cells as the headers.
    pub rows: Vec<Vec<String>>,
}
pub(super) fn garments(job: &Job) -> u64 {
    match &job.order {
        Some(order) => order.sizes.values().map(|&n| u64::from(n)).sum(),
        None => job
            .pieces
            .iter()
            .filter(|p| p.quantity > 0 || p.mirror_quantity > 0)
            .map(|p| p.size.as_deref())
            .collect::<BTreeSet<_>>()
            .len() as u64,
    }
}
pub(super) fn summary(job: &Job, result: &MarkerResult) -> Vec<(String, String)> {
    let effective = beta_marker_core::rules::effective_job(job);
    let m = beta_marker_core::compute_metrics(&effective, &result.placements);
    let pieces: BTreeMap<_, _> = effective
        .pieces
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();
    let count = garments(job);
    vec![
        ("Job".into(), scene::single_line(&job.name)),
        ("Width (mm)".into(), format!("{:.3}", job.fabric.width)),
        ("Length (mm)".into(), format!("{:.3}", m.length)),
        (
            "Efficiency (%)".into(),
            format!("{:.2}", m.efficiency * 100.),
        ),
        ("Garments".into(), count.to_string()),
        (
            "Consumption per garment (m)".into(),
            if count > 0 {
                format!(
                    "{:.6}",
                    beta_marker_core::rules::marker_pass_length_mm(job, m.length)
                        / 1000.
                        / count as f64
                )
            } else {
                "Unavailable".into()
            },
        ),
        ("Layout".into(), format!("{:?}", job.fabric.layout)),
        (
            "Nap".into(),
            match job.fabric.nap {
                Nap::None => "Either direction",
                Nap::OneWay => "One way",
                Nap::OneWayPerBundle => "One way per bundle",
            }
            .into(),
        ),
        // C14-78: piece names people know, each once (not internal ids per size).
        ("Allow flip".into(), {
            let mut seen = BTreeMap::<String, &str>::new();
            for p in &job.pieces {
                let name = scene::single_line(if p.name.trim().is_empty() {
                    &p.id
                } else {
                    &p.name
                });
                let allowed = if beta_marker_core::rules::flip_allowed(job, p) {
                    "Yes"
                } else {
                    "No"
                };
                seen.entry(name).or_insert(allowed);
            }
            seen.into_iter()
                .map(|(n, a)| format!("{n}: {a}"))
                .collect::<Vec<_>>()
                .join("; ")
        }),
        ("Piece gap (mm)".into(), job.spacing.piece_gap.to_string()),
        ("Edge gap (mm)".into(), job.spacing.edge_gap.to_string()),
        ("Tilt (deg)".into(), job.fabric.tilt_deg.to_string()),
        (
            "Shade bands".into(),
            job.fabric
                .shade
                .map(|s| {
                    format!(
                        "{}: {} mm bands",
                        if s.axis == ShadeAxis::Length {
                            "Along length"
                        } else {
                            "Across width"
                        },
                        s.band_mm
                    )
                })
                .unwrap_or_else(|| "None".into()),
        ),
        (
            "Repeat".into(),
            job.fabric
                .repeat
                .map(|r| {
                    format!(
                        "X period: {}; Y period: {}; origin: ({}, {}) mm; tolerance: {} mm",
                        r.period_x
                            .map(|v| format!("{v} mm"))
                            .unwrap_or_else(|| "none".into()),
                        r.period_y
                            .map(|v| format!("{v} mm"))
                            .unwrap_or_else(|| "none".into()),
                        r.offset_x,
                        r.offset_y,
                        if r.tolerance_mm == 0.0 {
                            1.0
                        } else {
                            r.tolerance_mm
                        }
                    )
                })
                .unwrap_or_else(|| "None".into()),
        ),
        (
            "Shrinkage (%)".into(),
            format!(
                "Length {}, width {}",
                job.fabric.shrinkage.length_pct, job.fabric.shrinkage.width_pct
            ),
        ),
        (
            "Match rules".into(),
            if job.match_rules.is_empty() {
                "None".into()
            } else {
                job.match_rules
                    .iter()
                    .map(|r| {
                        format!(
                            "{}/{} matches {} on {}; offset ({}, {}) mm",
                            r.a.piece_id,
                            r.a.point_id,
                            r.b.as_ref()
                                .map(|b| format!("{}/{}", b.piece_id, b.point_id))
                                .unwrap_or_else(|| "fabric repeat".into()),
                            match r.axes {
                                MatchAxes::X => "X",
                                MatchAxes::Y => "Y",
                                MatchAxes::Both => "X and Y",
                            },
                            r.offset[0],
                            r.offset[1]
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            },
        ),
        ("Defects".into(), job.fabric.defects.len().to_string()),
        (
            "Block placements".into(),
            result
                .placements
                .iter()
                .filter(|pl| {
                    pieces
                        .get(pl.piece_id.as_str())
                        .is_some_and(|p| p.block_margin.is_some())
                })
                .count()
                .to_string(),
        ),
    ]
}
/// fix15a (C15-10): the fabric facts the costing sheet needs (the order's fabric group).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkerCosting {
    /// Fabric name, for the sheet.
    #[serde(default)]
    pub fabric: String,
    /// Grams per square metre.
    pub gsm: f64,
    /// Price per metre or per kilogram (`price_unit`), in `currency`.
    pub price: f64,
    /// `per_m` or `per_kg`.
    pub price_unit: String,
    /// Currency name or symbol, for example "INR".
    #[serde(default)]
    pub currency: String,
}
/// Rows of the costing sheet: (label, number or text, unit). Planned use from the marker:
/// metres = length / garments; area and mass use the marker width times the fabric layers of
/// the lay (2 for folded and tube), like the cutting-room production report.
pub fn costing_rows(
    job: &Job,
    result: &MarkerResult,
    costing: Option<&MarkerCosting>,
) -> anyhow::Result<Vec<(String, CostCell, String)>> {
    let effective = beta_marker_core::rules::effective_job(job);
    let m = beta_marker_core::compute_metrics(&effective, &result.placements);
    let count = garments(job);
    let length_m = beta_marker_core::rules::marker_pass_length_mm(job, m.length) / 1000.0;
    let per = if count > 0 {
        length_m / count as f64
    } else {
        0.0
    };
    let layers: f64 = if job.fabric.layout == beta_marker_core::Layout::Open {
        1.0
    } else {
        2.0
    };
    let n = |v: f64| CostCell::Number(v);
    let t = |v: &str| CostCell::Text(v.to_string());
    let mut rows = vec![
        (
            "Garments in the marker".to_string(),
            n(count as f64),
            "garments".to_string(),
        ),
        ("Marker length".into(), n(m.length / 1000.0), "m".into()),
        ("Length per pass".into(), n(length_m), "m".into()),
        ("Consumption per garment".into(), n(per), "m".into()),
        ("Consumption per dozen".into(), n(per * 12.0), "m".into()),
        ("Marker width".into(), n(job.fabric.width), "mm".into()),
        (
            "Fabric layers per pass".into(),
            n(layers),
            if layers > 1.0 {
                "folded or tube: two layers".into()
            } else {
                "open".into()
            },
        ),
    ];
    let area = per * job.fabric.width / 1000.0 * layers;
    rows.push(("Fabric area per garment".into(), n(area), "m²".into()));
    let Some(c) = costing else {
        rows.push((
            "Fabric weight and cost".into(),
            t("Not in this file: export the marker from its order (the order's fabric has GSM and price), or give --gsm and --price on the command line."),
            String::new(),
        ));
        return Ok(rows);
    };
    // fix16a (C16-07, C16-16): a GSM or price nobody typed is 0 and prints as "not set", never as
    // a weight or a cost of 0.
    anyhow::ensure!(
        c.gsm.is_finite() && c.gsm >= 0.0,
        "The fabric GSM must be 0 (not set) or more."
    );
    anyhow::ensure!(
        c.price.is_finite() && c.price >= 0.0,
        "The fabric price must be 0 (not set) or more."
    );
    let per_kg = match c.price_unit.as_str() {
        "per_kg" => true,
        "per_m" => false,
        other => anyhow::bail!("Price unit {other}: use per_m or per_kg."),
    };
    let money = if c.currency.trim().is_empty() {
        "currency".to_string()
    } else {
        c.currency.trim().to_string()
    };
    if !c.fabric.trim().is_empty() {
        rows.insert(
            0,
            (
                "Fabric".into(),
                t(scene::single_line(&c.fabric).as_str()),
                String::new(),
            ),
        );
    }
    let where_to = "type it on the order's fabric group (order screen, Fabric groups, Edit fabric)";
    let gsm_set = c.gsm > 0.0;
    let price_set = c.price > 0.0;
    let kg = area * c.gsm / 1000.0;
    if gsm_set {
        rows.push(("GSM".into(), n(c.gsm), "g/m²".into()));
        rows.push(("Weight per garment".into(), n(kg), "kg".into()));
        rows.push(("Weight per dozen".into(), n(kg * 12.0), "kg".into()));
    } else {
        rows.push((
            "GSM".into(),
            t(&format!("Not set: {where_to}")),
            String::new(),
        ));
        rows.push(("Weight per garment".into(), t("GSM not set"), String::new()));
        rows.push(("Weight per dozen".into(), t("GSM not set"), String::new()));
    }
    let unit = format!("{money} per {}", if per_kg { "kg" } else { "m" });
    if price_set {
        rows.push(("Fabric price".into(), n(c.price), unit));
    } else {
        rows.push((
            "Fabric price".into(),
            t(&format!("Not set: {where_to}")),
            String::new(),
        ));
    }
    let cost = if per_kg { c.price * kg } else { c.price * per };
    let why_not = if !price_set {
        Some("Price not set")
    } else if per_kg && !gsm_set {
        Some("GSM not set (the price is per kg)")
    } else {
        None
    };
    match why_not {
        None => {
            rows.push(("Fabric cost per garment".into(), n(cost), money.clone()));
            rows.push(("Fabric cost per dozen".into(), n(cost * 12.0), money));
        }
        Some(why) => {
            rows.push(("Fabric cost per garment".into(), t(why), String::new()));
            rows.push(("Fabric cost per dozen".into(), t(why), String::new()));
        }
    }
    rows.push((
        "Note".into(),
        t("Planned use of this marker only: end allowance, splices and roll ends are not included. Cut plan › Compare fabric widths and order cost includes them for the whole order."),
        String::new(),
    ));
    Ok(rows)
}
/// One value of the costing sheet.
#[derive(Debug, Clone, PartialEq)]
pub enum CostCell {
    Number(f64),
    Text(String),
}
/// Build a workbook: marker summary, pieces by size/bundle, and an optional
/// generic cut-plan table. Metrics are recomputed from effective cut geometry.
pub fn to_xlsx(
    job: &Job,
    result: &MarkerResult,
    cut_plan: Option<&CutPlanTable>,
) -> anyhow::Result<Vec<u8>> {
    to_xlsx_costed(job, result, cut_plan, None)
}
/// fix15a (C15-10): the workbook with its costing sheet (consumption per garment and per dozen;
/// with the fabric's GSM and price also weight and cost).
pub fn to_xlsx_costed(
    job: &Job,
    result: &MarkerResult,
    cut_plan: Option<&CutPlanTable>,
    costing: Option<&MarkerCosting>,
) -> anyhow::Result<Vec<u8>> {
    let cost_rows = costing_rows(job, result, costing)?;
    // Apply the same finite/known-piece checks as vector output before writing.
    scene::build_without_guides(job, result, &ExportOptions::default())?;
    let mut book = Workbook::new();
    let heading = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0x16324f))
        .set_font_color(Color::White);
    let wrap = Format::new().set_text_wrap();
    let sheet = book.add_worksheet();
    sheet.set_name("Marker summary")?;
    sheet.set_column_width(0, 32)?;
    sheet.set_column_width(1, 80)?;
    sheet.write_string_with_format(0, 0, "Marker summary", &heading)?;
    for (i, (key, value)) in summary(job, result).iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write_string(row, 0, key)?;
        if (1..=5).contains(&i)
            && let Ok(number) = value.parse::<f64>()
        {
            sheet.write_number(row, 1, number)?;
        } else {
            sheet.write_string_with_format(row, 1, value, &wrap)?;
        }
    }
    let sheet = book.add_worksheet();
    sheet.set_name("Pieces")?;
    let headers = [
        "Size",
        "Bundle",
        "Piece",
        "Piece ID",
        "Placements",
        "Normal copies",
        "Mirrored copies",
        "Block margin (mm)",
    ];
    for (col, h) in headers.iter().enumerate() {
        sheet.write_string_with_format(0, col as u16, *h, &heading)?;
        sheet.set_column_width(col as u16, 22)?;
    }
    sheet.set_freeze_panes(1, 0)?;
    let pieces: BTreeMap<_, _> = job.pieces.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut counts = BTreeMap::<(Option<&str>, Option<u32>, &str), (u64, u64, u64)>::new();
    for pl in &result.placements {
        if let Some(p) = pieces.get(pl.piece_id.as_str()) {
            let mut assigned = BTreeMap::<Option<u32>, (u64, u64)>::new();
            for (bundle, mirrored) in
                beta_marker_core::rules::layer_assignments(job.fabric.layout, pl)
            {
                let entry = assigned.entry(bundle).or_default();
                entry.0 += u64::from(!mirrored);
                entry.1 += u64::from(mirrored);
            }
            for (bundle, (normal, mirror)) in assigned {
                let entry = counts
                    .entry((p.size.as_deref(), bundle, p.id.as_str()))
                    .or_default();
                entry.0 += 1;
                entry.1 += normal;
                entry.2 += mirror;
            }
        }
    }
    for (i, ((size, bundle, id), (placements, normal, mirror))) in counts.iter().enumerate() {
        let row = u32::try_from(i + 1)?;
        let p = pieces[id];
        sheet.write_string(row, 0, size.unwrap_or("unsized"))?;
        // fix15a (C15-17): bundles count from 1, as in the marker report and on tickets.
        if let Some(b) = bundle {
            sheet.write_number(row, 1, f64::from(*b) + 1.0)?;
        } else {
            sheet.write_string(row, 1, "Unassigned")?;
        }
        sheet.write_string(row, 2, &p.name)?;
        sheet.write_string(row, 3, *id)?;
        sheet.write_number(row, 4, *placements as f64)?;
        sheet.write_number(row, 5, *normal as f64)?;
        sheet.write_number(row, 6, *mirror as f64)?;
        if let Some(m) = p.block_margin {
            sheet.write_number(row, 7, m)?;
        }
    }
    let sheet = book.add_worksheet();
    sheet.set_name("Costing")?;
    sheet.set_column_width(0, 30)?;
    sheet.set_column_width(1, 18)?;
    sheet.set_column_width(2, 60)?;
    for (col, h) in ["Costing per garment", "Value", "Unit"].iter().enumerate() {
        sheet.write_string_with_format(0, col as u16, *h, &heading)?;
    }
    for (i, (label, value, unit)) in cost_rows.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write_string(row, 0, label)?;
        match value {
            CostCell::Number(v) => {
                sheet.write_number(row, 1, *v)?;
            }
            CostCell::Text(v) => {
                sheet.write_string_with_format(row, 1, v, &wrap)?;
            }
        }
        sheet.write_string(row, 2, unit)?;
    }
    if let Some(table) = cut_plan {
        anyhow::ensure!(
            !table.headers.is_empty()
                && table.headers.len() <= 16_384
                && table.rows.len() < 1_048_576,
            "Cut plan table exceeds worksheet limits or has no columns."
        );
        let sheet = book.add_worksheet();
        sheet.set_name("Cut plan")?;
        for (col, h) in table.headers.iter().enumerate() {
            sheet.write_string_with_format(0, col as u16, h, &heading)?;
            sheet.set_column_width(col as u16, 24)?;
        }
        for (i, row) in table.rows.iter().enumerate() {
            anyhow::ensure!(
                row.len() == table.headers.len(),
                "Cut plan row {} has the wrong number of cells.",
                i + 1
            );
            for (col, cell) in row.iter().enumerate() {
                sheet.write_string(i as u32 + 1, col as u16, cell)?;
            }
        }
        sheet.set_freeze_panes(1, 0)?;
    }
    Ok(book.save_to_buffer()?)
}

/// Write literal, unit-labelled tables without implying that one marker represents
/// an entire order. Worksheet names follow Excel's ordinary naming rules.
pub fn to_tables_xlsx(tables: &[(&str, CutPlanTable)]) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(!tables.is_empty(), "At least one report table is required.");
    let mut book = Workbook::new();
    let heading = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0x16324f))
        .set_font_color(Color::White);
    for (name, table) in tables {
        anyhow::ensure!(
            !table.headers.is_empty()
                && table.headers.len() <= 16_384
                && table.rows.len() < 1_048_576,
            "Report table exceeds worksheet limits."
        );
        let sheet = book.add_worksheet();
        sheet.set_name(*name)?;
        for (c, h) in table.headers.iter().enumerate() {
            sheet.set_column_width(c as u16, 26)?;
            sheet.write_string_with_format(0, c as u16, h, &heading)?;
        }
        for (r, row) in table.rows.iter().enumerate() {
            anyhow::ensure!(
                row.len() == table.headers.len(),
                "Report row has the wrong number of cells."
            );
            for (c, cell) in row.iter().enumerate() {
                sheet.write_string(r as u32 + 1, c as u16, cell)?;
            }
        }
        sheet.set_freeze_panes(1, 0)?;
    }
    Ok(book.save_to_buffer()?)
}
