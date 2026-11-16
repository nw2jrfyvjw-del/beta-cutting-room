//! Human lay sheets and generic, versioned interchange files; no machine driver.
use crate::{
    floor::{FloorLay, FloorState},
    intake::csv_table,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Generic forward-only spreading instruction. All coordinates use metres.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineRow {
    /// One-based physical execution order.
    pub sequence: usize,
    /// Stable lay identity.
    pub lay: String,
    /// Factory cutting-table identifier.
    pub table: String,
    /// One-based spread pass within the lay.
    pub ply: u32,
    /// Source received roll identity.
    pub roll: String,
    /// Receiving lot identity.
    pub lot: String,
    /// Dye batch identity within the receiving lot.
    pub dye_lot: String,
    /// Inventory shade identity, never a geometric shade band.
    pub shade: String,
    /// Measured starting offset on the received roll, in metres.
    pub roll_start_m: f64,
    /// Start from the table head before marker allowance, in metres.
    pub table_start_m: f64,
    /// Consumed segment length including overlap, in metres.
    pub length_m: f64,
    /// Marker head allowance per spread pass, in millimetres.
    pub head_allowance_mm: f64,
    /// Marker tail allowance per spread pass, in millimetres.
    pub tail_allowance_mm: f64,
    /// Extra physical cloth at a join, in metres.
    pub splice_overlap_m: f64,
    /// Forward spreading only in version 1.
    pub direction: String,
    /// Face up in version 1.
    pub face: String,
}
/// Versioned envelope deliberately identifies this as an exchange, not controller code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineFile {
    /// Versioned format identifier or requested file encoding.
    pub format: String,
    /// Operator note or explicit format limitation.
    pub note: String,
    /// Source data rows or emitted instruction sequence.
    pub rows: Vec<MachineRow>,
    /// fix16a (C16-03): what the spreader must keep for this fabric (stripes, nap). Absent in
    /// files made before; plain fabric says `nap: none` and no repeat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fabric: Option<FabricInstruction>,
}
/// fix16a (C16-03): fabric facts for spreading, in millimetres.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FabricInstruction {
    /// Stripe or check repeat along the table, if any. Every pass is a whole number of repeats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stripe_repeat_mm: Option<f64>,
    /// Where a stripe must lie, from the table head, on every ply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_stripe_from_table_head_mm: Option<f64>,
    /// Repeat across the width, if any (checks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stripe_repeat_across_mm: Option<f64>,
    /// `none`, `one_way` (every ply the same way) or `one_way_per_garment`.
    pub nap: String,
    /// The match pairs of the marker, in words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub match_pairs: Vec<String>,
}
/// The fabric facts of a floor lay for the spreader files.
pub fn fabric_instruction(l: &FloorLay) -> FabricInstruction {
    let along = crate::floor::stripe_repeat_mm(&l.job);
    let r = l.job.fabric.repeat;
    FabricInstruction {
        stripe_repeat_mm: along,
        first_stripe_from_table_head_mm: along
            .zip(r)
            .map(|(p, r)| ((l.end_allowance_mm + r.offset_x.rem_euclid(p)) * 10.0).round() / 10.0),
        stripe_repeat_across_mm: r
            .and_then(|r| r.period_y)
            .filter(|p| p.is_finite() && *p > 0.0),
        nap: match l.job.fabric.nap {
            beta_marker_core::Nap::None => "none",
            beta_marker_core::Nap::OneWay => "one_way",
            beta_marker_core::Nap::OneWayPerBundle => "one_way_per_garment",
        }
        .into(),
        match_pairs: match_pairs_text(&l.job),
    }
}
/// Produce instructions only from a complete, independently audited floor lay.
pub fn machine(l: &FloorLay) -> Result<MachineFile> {
    beta_marker_roll::validate_plan(&l.stock, &l.spread)?;
    anyhow::ensure!(l.spread.complete, "Incomplete spread cannot be released.");
    anyhow::ensure!(
        l.actuals
            .as_ref()
            .is_none_or(|a| a.plies == l.spread.lays[0].allocated_plies),
        "The actual lay was shorter. Its old spreading release is retained for audit but cannot be re-exported as a machine instruction."
    );
    let spread = &l.spread.lays[0];
    let mut rows = vec![];
    for (i, s) in spread.segments.iter().enumerate() {
        let r = l
            .stock
            .rolls
            .iter()
            .find(|r| r.id == s.roll_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown roll."))?;
        let overlap = spread
            .splices
            .iter()
            .find(|j| {
                j.ply == s.ply
                    && j.to_roll == s.roll_id
                    && (j.marker_position_m - s.marker_start_m).abs() < 1e-8
            })
            .map_or(0.0, |j| j.overlap_m);
        rows.push(MachineRow {
            sequence: i + 1,
            lay: l.id.clone(),
            table: l.table.clone(),
            ply: s.ply,
            roll: r.id.clone(),
            lot: r.lot.clone(),
            dye_lot: r.dye_lot.clone(),
            shade: r.shade_group.clone(),
            roll_start_m: s.roll_start_m,
            table_start_m: s.marker_start_m,
            length_m: s.length_m,
            head_allowance_mm: l.end_allowance_mm,
            tail_allowance_mm: l.end_allowance_mm,
            splice_overlap_m: overlap,
            direction: "forward".into(),
            face: "up".into(),
        });
    }
    Ok(MachineFile {format:"beta-marker.spreader/v1".into(),note:"Generic exchange only. A factory-approved adapter and dry run are required for a machine. No speed, tension or controller commands are supplied.".into(),rows,fabric:Some(fabric_instruction(l))})
}
/// CSV representation of the same generic rows, with explicit schema and units.
pub fn machine_csv(l: &FloorLay) -> Result<Vec<u8>> {
    let file = machine(l)?;
    csv_table(
        &[
            "schema_version",
            "sequence",
            "lay",
            "table",
            "ply",
            "roll",
            "lot",
            "dye_lot",
            "shade",
            "roll_start_m",
            "table_start_m",
            "length_m",
            "head_allowance_mm",
            "tail_allowance_mm",
            "splice_overlap_m",
            "direction",
            "face",
            "stripe_repeat_mm",
            "stripe_from_table_head_mm",
            "nap",
        ],
        &file
            .rows
            .iter()
            .map(|r| {
                let f = file.fabric.as_ref();
                let mm = |v: Option<f64>| v.map_or(String::new(), |v| format!("{v:.1}"));
                vec![
                    "1".into(),
                    r.sequence.to_string(),
                    r.lay.clone(),
                    r.table.clone(),
                    r.ply.to_string(),
                    r.roll.clone(),
                    r.lot.clone(),
                    r.dye_lot.clone(),
                    r.shade.clone(),
                    // C12-18: metres to the millimetre and millimetres to 0.1 mm, not 4.960466308593752.
                    format!("{:.3}", r.roll_start_m),
                    format!("{:.3}", r.table_start_m),
                    format!("{:.3}", r.length_m),
                    format!("{:.1}", r.head_allowance_mm),
                    format!("{:.1}", r.tail_allowance_mm),
                    format!("{:.3}", r.splice_overlap_m),
                    r.direction.clone(),
                    r.face.clone(),
                    // fix16a (C16-03): every row carries the stripe and nap the spreader keeps.
                    mm(f.and_then(|f| f.stripe_repeat_mm)),
                    mm(f.and_then(|f| f.first_stripe_from_table_head_mm)),
                    f.map_or("none".into(), |f| f.nap.clone()),
                ]
            })
            .collect::<Vec<_>>(),
    )
}
/// Literal HTML escaping for factory-supplied identifiers.
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn table(headers: &[&str], rows: Vec<Vec<String>>) -> String {
    format!(
        "<table><thead><tr>{}</tr></thead><tbody>{}</tbody></table>",
        headers
            .iter()
            .map(|s| format!("<th scope=\"col\">{}</th>", escape(s)))
            .collect::<String>(),
        rows.iter()
            .map(|r| format!(
                "<tr>{}</tr>",
                r.iter()
                    .map(|s| format!("<td>{}</td>", escape(s)))
                    .collect::<String>()
            ))
            .collect::<String>()
    )
}
/// fix16a (C16-04): names the lay sheet prints that the floor lay does not keep: the style, the
/// marker and its version, and the fabric, as the job database knows them. All optional.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SheetContext {
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub marker: String,
    #[serde(default)]
    pub marker_version: Option<u32>,
    #[serde(default)]
    pub fabric: String,
}
/// Layers per pass: 1 open, 2 folded or tube.
pub fn layers(l: &FloorLay) -> u32 {
    if l.job.fabric.layout == beta_marker_core::Layout::Open {
        1
    } else {
        2
    }
}
fn lay_word(l: &FloorLay) -> &'static str {
    match l.job.fabric.layout {
        beta_marker_core::Layout::Open => "open",
        beta_marker_core::Layout::Folded => "folded",
        beta_marker_core::Layout::Tubular => "tube",
    }
}
/// "Front point side hem with Back point side hem" for each match pair of the marker, once.
pub fn match_pairs_text(job: &beta_marker_core::Job) -> Vec<String> {
    let name = |r: &beta_marker_core::PointRef| {
        let piece = job.pieces.iter().find(|p| p.id == r.piece_id);
        let mut n = piece.map_or(r.piece_id.clone(), |p| {
            if p.name.trim().is_empty() {
                p.id.clone()
            } else {
                p.name.trim().to_string()
            }
        });
        // One rule per size: the size is not part of the seam.
        if let Some(size) = piece.and_then(|p| p.size.as_deref()) {
            for cut in [format!(" {size}"), format!("-{size}"), format!("_{size}")] {
                if let Some(base) = n.strip_suffix(cut.as_str()) {
                    n = base.to_string();
                }
            }
        }
        format!("{n} point {}", r.point_id)
    };
    let mut out: Vec<String> = Vec::new();
    for rule in &job.match_rules {
        let text = match &rule.b {
            Some(b) => format!("{} with {}", name(&rule.a), name(b)),
            None => format!("{} on the stripe", name(&rule.a)),
        };
        if !out.contains(&text) {
            out.push(text);
        }
    }
    out
}
/// fix16a (C16-03): what the spreader must do with this fabric: stripes or checks (repeat, where
/// the first stripe sits from the table head, match pairs, every ply on the stripe) and one-way
/// fabric (every ply the same way). Empty for plain fabric.
pub fn fabric_html(l: &FloorLay) -> String {
    let mut out = String::new();
    let f = &l.job.fabric;
    if let Some(r) = f.repeat {
        let along = crate::floor::stripe_repeat_mm(&l.job);
        let across = r.period_y.filter(|p| p.is_finite() && *p > 0.0);
        let kind = if along.is_some() && across.is_some() {
            "Checks"
        } else {
            "Stripes"
        };
        let mut lines = Vec::new();
        if let Some(p) = along {
            let first = r.offset_x.rem_euclid(p);
            lines.push(format!(
                "Repeat along the table: {p:.1} mm. Put a stripe {:.1} mm from the table head (head allowance {:.1} mm + first stripe {first:.1} mm of the marker), and lay every ply so that the same stripe lies on that line.",
                l.end_allowance_mm + first,
                l.end_allowance_mm
            ));
            let plain =
                beta_marker_core::rules::pass_length_mm(None, l.marker.length, l.end_allowance_mm);
            let pass =
                crate::floor::pass_length_m(&l.job, l.marker.length, l.end_allowance_mm) * 1000.0;
            if pass - plain > 0.05 {
                lines.push(format!(
                    "Each pass is {:.3} m: marker {:.3} m + 2 × {:.1} mm allowance = {:.3} m, plus {:.0} mm to the next stripe. The roll positions below keep every pass on the stripe.",
                    pass / 1000.0,
                    l.marker.length / 1000.0,
                    l.end_allowance_mm,
                    plain / 1000.0,
                    pass - plain
                ));
            }
        }
        if let Some(p) = across {
            lines.push(format!(
                "Repeat across the width: {p:.1} mm, first stripe {:.1} mm from the left usable edge. Keep the left edges of all plies on one line.",
                r.offset_y.rem_euclid(p)
            ));
        }
        let pairs = match_pairs_text(&l.job);
        if !pairs.is_empty() {
            lines.push(format!(
                "Matched in the marker: {}. Tolerance {:.1} mm.",
                pairs.join("; "),
                if r.tolerance_mm > 0.0 {
                    r.tolerance_mm
                } else {
                    1.0
                }
            ));
        }
        lines.push(
            "Line up the stripes of each ply with the ply below before you smooth it; use pins or a needle bar. Check the match on the top ply before cutting.".into(),
        );
        out.push_str(&format!(
            "<h2>{kind}: lay every ply on the stripe</h2><ul>{}</ul>",
            lines
                .iter()
                .map(|t| format!("<li>{}</li>", escape(t)))
                .collect::<String>()
        ));
    }
    let nap = match f.nap {
        beta_marker_core::Nap::None => None,
        beta_marker_core::Nap::OneWay => Some(
            "One-way fabric (nap, pile or one-way print): every piece in the marker points the same way. Spread every pass from the table head, face up, with the nap running the same way on every ply. Never turn a roll round; mark the nap direction at the table head.",
        ),
        beta_marker_core::Nap::OneWayPerBundle => Some(
            "One way per garment: the pieces of one garment point the same way. Spread every pass from the table head, face up, with the nap running the same way on every ply. Never turn a roll round.",
        ),
    };
    if let Some(text) = nap {
        out.push_str(&format!(
            "<h2>Nap: every ply the same way</h2><p>{}</p>",
            escape(text)
        ));
    }
    out
}
/// Printable A4 instructions, including physical roll sequence and sticker ordering.
pub fn lay_html(l: &FloorLay) -> Result<Vec<u8>> {
    lay_html_with(l, &SheetContext::default())
}
/// fix16a (C16-03, C16-04, C16-06): the lay sheet with the style, marker and fabric names, the
/// fabric's stripes and nap, and passes and plies said apart on folded and tube lays.
pub fn lay_html_with(l: &FloorLay, ctx: &SheetContext) -> Result<Vec<u8>> {
    let file = machine(l)?;
    let n = layers(l);
    let two = n > 1;
    // C14-79: passes that differ only in where they start on the roll are one row ("passes 1-40"),
    // not one identical row per pass (a 120-pass lay was 7 pages).
    let mut groups: Vec<(usize, usize, &MachineRow)> = vec![];
    for (i, r) in file.rows.iter().enumerate() {
        match groups.last_mut() {
            Some((_, end, first))
                if first.roll == r.roll
                    && first.lot == r.lot
                    && first.dye_lot == r.dye_lot
                    && first.shade == r.shade
                    && (first.table_start_m - r.table_start_m).abs() < 1e-9
                    && (first.length_m - r.length_m).abs() < 1e-9
                    && file.rows[*end].ply + 1 == r.ply =>
            {
                *end = i;
            }
            _ => groups.push((i, i, r)),
        }
    }
    let span = |a: String, b: String| if a == b { a } else { format!("{a}\u{2013}{b}") };
    // fix16a (C16-04): Seq and Table start only when they say something (splices).
    let show_seq = file.rows.iter().any(|r| r.sequence != r.ply as usize);
    let show_table = file.rows.iter().any(|r| r.table_start_m.abs() > 1e-9);
    let rows = groups
        .iter()
        .map(|&(start, end, r)| {
            let last = &file.rows[end];
            let mut row = Vec::new();
            if show_seq {
                row.push(span(r.sequence.to_string(), last.sequence.to_string()));
            }
            row.push(span(r.ply.to_string(), last.ply.to_string()));
            if two {
                row.push(span(
                    (r.ply * 2 - 1).to_string(),
                    (last.ply * 2).to_string(),
                ));
            }
            row.extend([
                (end - start + 1).to_string(),
                r.roll.clone(),
                format!("{} / {} / {}", r.lot, r.dye_lot, r.shade),
                span(
                    format!("{:.3}", r.roll_start_m),
                    format!("{:.3}", last.roll_start_m),
                ),
            ]);
            if show_table {
                row.push(format!("{:.3}", r.table_start_m));
            }
            row.push(format!("{:.3}", r.length_m));
            row
        })
        .collect();
    let mut seq_head: Vec<&str> = Vec::new();
    if show_seq {
        seq_head.push("Seq");
    }
    seq_head.push("Passes");
    if two {
        seq_head.push("Plies");
    }
    seq_head.extend(["Count", "Roll", "Lot / dye / shade", "Roll start m"]);
    if show_table {
        seq_head.push("Table start m");
    }
    seq_head.push("Length m");
    let splices: Vec<Vec<String>> = l.spread.lays[0]
        .splices
        .iter()
        .map(|s| {
            vec![
                s.ply.to_string(),
                s.from_roll.clone(),
                s.to_roll.clone(),
                format!("{:.3}", s.marker_position_m),
                format!("{:.3}", s.overlap_m),
            ]
        })
        .collect();
    // C14-79: no empty "Splices" table when no pass joins two rolls.
    let splice_html = if splices.is_empty() {
        String::new()
    } else {
        format!(
            "<h2>Splices</h2>{}<p>An outgoing segment ends at splice position + overlap. Incoming cloth starts at splice position.</p>",
            table(
                &["Pass", "From roll", "To roll", "Position m", "Overlap m"],
                splices
            )
        )
    };
    // fix13a (C13-04): where the spreader cuts a flaw out before the next pass.
    let skips: Vec<Vec<String>> = l.spread.lays[0]
        .skips
        .iter()
        .map(|s| {
            let flaws = l
                .stock
                .rolls
                .iter()
                .find(|r| r.id == s.roll_id)
                .map(|r| {
                    r.defects
                        .iter()
                        .filter(|d| s.defect_ids.contains(&d.id))
                        .map(|d| {
                            format!(
                                "{} {} at {:.2} m ({} pt)",
                                d.id, d.defect_type, d.along_m, d.points
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default();
            vec![
                s.before_ply.to_string(),
                s.roll_id.clone(),
                flaws,
                format!("{:.3}", s.from_m),
                format!("{:.3}", s.to_m),
                format!("{:.3}", s.lost_m),
            ]
        })
        .collect();
    let skip_html = if skips.is_empty() {
        String::new()
    } else {
        format!(
            "<h2>Cut out flaws</h2><p>Before the pass named below, cut the cloth across at the roll position \"from\", put the piece up to \"to\" aside as waste, then start the pass. These lengths are in the planned cloth.</p>{}",
            table(
                &["Before pass", "Roll", "Flaw", "From m", "To m", "Lost m"],
                skips
            )
        )
    };
    // fix16a (C16-04): one passes column ("Whole passes" only when a pass is joined across rolls).
    let allocations = &l.spread.lays[0].allocations;
    let show_whole = allocations.iter().any(|r| r.full_plies != r.plies);
    let rolls = allocations
        .iter()
        .map(|r| {
            let shade = l
                .stock
                .rolls
                .iter()
                .find(|s| s.id == r.roll_id)
                .map_or(String::new(), |s| {
                    format!("{} / {} / {}", s.lot, s.dye_lot, s.shade_group)
                });
            let mut row = vec![r.roll_id.clone(), shade, r.plies.to_string()];
            if two {
                row.push((r.plies * n).to_string());
            }
            if show_whole {
                row.push(r.full_plies.to_string());
            }
            row.extend([format!("{:.3}", r.used_m), format!("{:.3}", r.end_bit_m)]);
            row
        })
        .collect();
    let mut roll_head = vec!["Roll", "Lot / dye / shade", "Passes"];
    if two {
        roll_head.push("Plies");
    }
    if show_whole {
        roll_head.push("Whole passes");
    }
    roll_head.extend(["Used m", "End bit m"]);
    // Header facts (C16-04).
    let passes = l.spread.lays[0].allocated_plies;
    let style = if !ctx.style.trim().is_empty() {
        ctx.style.trim().to_string()
    } else {
        l.job
            .meta
            .get("beta_style_name")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| l.job.name.clone(), |s| s.trim().to_string())
    };
    let marker = if ctx.marker.trim().is_empty() {
        l.job.name.clone()
    } else {
        match ctx.marker_version {
            Some(v) => format!("{} version {v}", ctx.marker.trim()),
            None => ctx.marker.trim().to_string(),
        }
    };
    let mut sizes: Vec<(String, u32)> = l
        .job
        .order
        .as_ref()
        .map(|o| o.sizes.iter().map(|(s, q)| (s.clone(), *q)).collect())
        .unwrap_or_default();
    sizes.sort_by(|a, b| {
        beta_marker_core::rules::size_order_key(&a.0)
            .partial_cmp(&beta_marker_core::rules::size_order_key(&b.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let ratio = sizes
        .iter()
        .map(|(s, q)| format!("{s}:{q}"))
        .collect::<Vec<_>>()
        .join(" ");
    let per_size = sizes
        .iter()
        .map(|(s, q)| format!("{s} {}", q * passes))
        .collect::<Vec<_>>()
        .join(" · ");
    let total: u32 = sizes.iter().map(|(_, q)| q * passes).sum();
    let plies_text = if two {
        format!(
            "<b>{passes} passes = {} plies</b> (each pass lays the {} fabric doubled: 2 plies)",
            passes * n,
            lay_word(l)
        )
    } else {
        format!("<b>{passes} plies</b> (one ply per pass)")
    };
    let facts = [
        ["Order".to_string(), l.order.clone()],
        ["Style".into(), style],
        ["Marker".into(), marker],
        [
            "Marker length × width".into(),
            format!(
                "{:.3} m × {:.0} mm, {} lay",
                l.marker.length / 1000.0,
                l.job.fabric.width,
                lay_word(l)
            ),
        ],
        [
            "Fabric and colour".into(),
            if ctx.fabric.trim().is_empty() {
                l.colour.clone()
            } else {
                format!("{} · {}", ctx.fabric.trim(), l.colour)
            },
        ],
        ["Size ratio per pass".into(), ratio],
        [
            "Garments".into(),
            if per_size.is_empty() {
                String::new()
            } else {
                format!("{per_size} · total {total}")
            },
        ],
        [
            "Date and table".into(),
            format!("{} · Table {}", l.date, l.table),
        ],
    ];
    let facts_html = format!(
        "<table class=\"facts\"><tbody>{}</tbody></table>",
        facts
            .iter()
            .map(|r| format!(
                "<tr><th scope=\"row\">{}</th><td>{}</td></tr>",
                escape(&r[0]),
                escape(&r[1])
            ))
            .collect::<String>()
    );
    let face = if l.job.fabric.nap == beta_marker_core::Nap::None {
        "Spread forward, face up, with left usable edges aligned."
    } else {
        "Spread forward from the table head, face up, with left usable edges aligned; every ply the same way (see Nap)."
    };
    let numbering = if two {
        format!(
            "Tickets and stickers number passes: pass 21 is plies 41 and 42 of this {} lay. Print tickets and stickers from this saved lay; sort the sticker-order CSV by its sequence (pass, size, garment, part, slot, handedness). Every part of one garment has the same printed number. Keep order + lay + bundle + piece identity together: the printed number alone is not unique.",
            lay_word(l)
        )
    } else {
        "Print tickets and stickers from this saved lay; sort the sticker-order CSV by its sequence (ply, size, garment, part, slot, handedness). Every part of one garment and ply has the same printed number. Keep order + lay + bundle + piece identity together: the printed number alone is not unique.".to_string()
    };
    let actual = if two {
        "Actual passes: ______ (plies: ______)"
    } else {
        "Actual plies: ______"
    };
    let content = format!(
        "<h1>Spreading instructions · {}</h1>{}<p>{}. Allowance at EACH end: {:.1} mm per pass. Planned cloth: {:.3} m, including {:.3} m splice overlap{}.</p><p>{} Follow the sequence below. Check shade, shrinkage and safe zones against the released marker. Keep these instructions with the lay.</p>{}<h2>Roll issue summary</h2>{}<h2>Execution sequence</h2>{}{}{}<p>Roll positions are measured on each roll; every pass starts at the table head, before the marker head allowance.</p><h2>{} numbering and stickers</h2><p>{}</p><p>Spread by: __________ Checked by: __________ {} Date: __________</p><p>Record the issued and returned metres of every roll in Cutting floor › Cut tracking. End bits are reusable returns, not automatically scrap. Register checked remnants under new stock IDs before reuse.</p>",
        escape(&l.id),
        facts_html,
        plies_text,
        l.end_allowance_mm,
        l.spread.total_used_m,
        l.spread.splice_overlap_waste_m,
        if l.spread.defect_skip_waste_m > 0.0 {
            format!(
                " and {:.3} m cut out at flaws",
                l.spread.defect_skip_waste_m
            )
        } else {
            String::new()
        },
        face,
        fabric_html(l),
        table(&roll_head, rolls),
        table(&seq_head, rows),
        skip_html,
        splice_html,
        if two { "Pass" } else { "Ply" },
        escape(&numbering),
        actual
    );
    Ok(format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Lay sheet {}</title><style>body{{font:14px/1.5 system-ui,sans-serif;max-width:1050px;margin:24px auto;padding:16px;color:#172e26}}table{{border-collapse:collapse;width:100%;font-size:12px}}th,td{{padding:6px;border:1px solid #a7b8ae;text-align:left;overflow-wrap:anywhere}}table.facts{{font-size:13px;margin:8px 0 12px}}table.facts th{{width:28%;background:#eef3f0}}thead{{display:table-header-group}}tr{{break-inside:avoid}}h2{{break-after:avoid}}li{{margin:2px 0}}@page{{margin:12mm}}@media print{{body{{margin:0;padding:0}}}}</style>{content}</html>",escape(&l.id)).into_bytes())
}
/// Deterministic ply-first numbering print manifest, preserving exact piece identity.
pub fn stickers_csv(l: &FloorLay) -> Result<Vec<u8>> {
    let mut rows = l
        .bundles
        .iter()
        .flat_map(|b| b.stickers.iter().map(move |s| (b, s)))
        .collect::<Vec<_>>();
    rows.sort_by(|(a, x), (b, y)| {
        (
            x.piece.ply,
            &a.size,
            x.piece.garment,
            &x.piece.piece_id,
            x.piece.slot,
            x.piece.mirrored,
        )
            .cmp(&(
                y.piece.ply,
                &b.size,
                y.piece.garment,
                &y.piece.piece_id,
                y.piece.slot,
                y.piece.mirrored,
            ))
    });
    // fix16a (C16-06): on folded and tube lays the number is a pass of two plies; say so.
    let two = layers(l) > 1;
    let mut head = vec!["sequence", "order", "lay", "bundle"];
    head.extend(if two {
        vec!["pass", "plies"]
    } else {
        vec!["ply"]
    });
    head.extend([
        "size",
        "garment",
        "part",
        "part_id",
        "slot",
        "mirrored",
        "number",
        "last_number",
        "shade",
        "operator_garment_1_based",
    ]);
    csv_table(
        &head,
        &rows
            .iter()
            .enumerate()
            .map(|(i, (b, s))| {
                vec![
                    (i + 1).to_string(),
                    b.order.clone(),
                    b.lay.clone(),
                    b.number.to_string(),
                    s.piece.ply.to_string(),
                ]
                .into_iter()
                .chain(two.then(|| format!("{}-{}", s.piece.ply * 2 - 1, s.piece.ply * 2)))
                .chain([
                    b.size.clone(),
                    s.piece.garment.to_string(),
                    // fix13a (C13-25): the part as people say it ("Back"); the exact ID stays in part_id.
                    crate::tickets::part_name(&s.piece.piece_id, &b.size),
                    s.piece.piece_id.clone(),
                    s.piece.slot.to_string(),
                    s.piece.mirrored.to_string(),
                    s.number.to_string(),
                    s.last_number.to_string(),
                    // "LOT-A1 / LOT-A1/D1 / A", not the JSON list the bundle keeps.
                    serde_json::from_str::<[String; 3]>(&b.shade_group)
                        .map(|[lot, dye, shade]| format!("{lot} / {dye} / {shade}"))
                        .unwrap_or_else(|_| b.shade_group.clone()),
                    (s.piece.garment + 1).to_string(),
                ])
                .collect::<Vec<String>>()
            })
            .collect::<Vec<_>>(),
    )
}
/// BETA Time exchange counts parts, not completed garments or accounting postings.
pub fn wip_csv(s: &FloorState) -> Result<Vec<u8>> {
    csv_table(
        &[
            "schema_version",
            "event_id",
            "date",
            "line",
            "operator",
            "order",
            "style",
            "colour",
            "lay",
            "bundle",
            "size",
            "part",
            "mirrored",
            "shade",
            "first_ply",
            "last_ply",
            "issued_parts",
            "status",
        ],
        &s.issues
            .iter()
            .filter(|i| i.voided_by.is_none())
            .map(|i| {
                let p = &i.payload;
                vec![
                    "1".into(),
                    i.event_id.clone(),
                    i.date.clone(),
                    i.line.clone(),
                    i.operator.clone(),
                    p.o.clone(),
                    p.s.clone(),
                    p.c.clone(),
                    p.l.clone(),
                    p.b.to_string(),
                    p.z.clone(),
                    p.part.clone(),
                    p.m.to_string(),
                    p.h.clone(),
                    p.p[0].to_string(),
                    p.p[1].to_string(),
                    p.q.to_string(),
                    "issued".into(),
                ]
            })
            .collect::<Vec<_>>(),
    )
}
/// Planned-versus-measured roll reconciliation for ERP review.
pub fn consumption_csv(s: &FloorState) -> Result<Vec<u8>> {
    crate::intake::csv_numeric_table(
        &[
            "schema_version",
            "order",
            "lay",
            "date",
            "status",
            "planned_m",
            "actual_used_m",
            "returned_m",
            "variance_m",
            "actual_plies",
        ],
        &s.lays
            .iter()
            .map(|l| {
                let actual = l.actuals.as_ref().map(|a| {
                    a.rolls
                        .iter()
                        .map(|r| r.issued_m - r.returned_m)
                        .sum::<f64>()
                });
                vec![
                    "1".into(),
                    l.order.clone(),
                    l.id.clone(),
                    l.date.clone(),
                    format!("{:?}", l.status).to_lowercase(),
                    l.spread.total_used_m.to_string(),
                    actual.map(|x| x.to_string()).unwrap_or_default(),
                    l.actuals
                        .as_ref()
                        .map(|a| {
                            a.rolls
                                .iter()
                                .map(|r| r.returned_m)
                                .sum::<f64>()
                                .to_string()
                        })
                        .unwrap_or_default(),
                    actual
                        .map(|x| (x - l.spread.total_used_m).to_string())
                        .unwrap_or_default(),
                    l.actuals
                        .as_ref()
                        .map(|a| a.plies.to_string())
                        .unwrap_or_default(),
                ]
            })
            .collect::<Vec<_>>(),
        &[0, 5, 6, 7, 8, 9],
    )
}
