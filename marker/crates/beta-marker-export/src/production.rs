//! Production helpers shared by native and browser callers.
use anyhow::{Result, bail, ensure};
use beta_marker_core::{Job, MarkerResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Render named tokens, then make a portable filename (without an extension).
pub fn marker_name(template: &str, fields: &BTreeMap<String, String>) -> Result<String> {
    ensure!(template.len() <= 1024, "Naming rule is too long.");
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let end = rest[i + 1..]
            .find('}')
            .ok_or_else(|| anyhow::anyhow!("Unclosed naming field."))?
            + i
            + 1;
        let key = &rest[i + 1..end];
        out.push_str(
            fields
                .get(key)
                .ok_or_else(|| anyhow::anyhow!("Unknown naming field: {key}"))?,
        );
        rest = &rest[end + 1..];
    }
    ensure!(!rest.contains('}'), "Unexpected closing brace.");
    out.push_str(rest);
    let clean: String = out
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*{}".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let mut clean = clean;
    while clean.len() > 180 {
        clean.pop();
    }
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    ensure!(!clean.is_empty(), "Marker name is empty.");
    let stem = clean.split('.').next().unwrap().to_ascii_uppercase();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    Ok(if reserved.contains(&stem.as_str()) {
        format!("_{clean}")
    } else {
        clean.into()
    })
}

/// Parse decimal or mixed fractional lengths. The explicit suffix overrides unit.
pub fn parse_length(text: &str, unit: &str) -> Result<f64> {
    let text = text.trim();
    let mut value = text;
    let mut unit = unit;
    for suffix in ["mm", "cm", "inch", "in", "\""] {
        if let Some(v) = text.strip_suffix(suffix) {
            value = v.trim();
            unit = suffix;
            break;
        }
    }
    let factor = match unit {
        "mm" => 1.,
        "cm" => 10.,
        "in" | "inch" | "\"" => 25.4,
        _ => bail!("Use mm, cm or in."),
    };
    let negative = value.starts_with('-');
    let value = value
        .strip_prefix('-')
        .or_else(|| value.strip_prefix('+'))
        .unwrap_or(value);
    ensure!(
        !value.starts_with(['-', '+']),
        "Use one sign before the length."
    );
    let parts: Vec<_> = value.split_whitespace().collect();
    ensure!(
        !parts.is_empty() && parts.len() <= 2,
        "Enter a number or mixed fraction."
    );
    let fraction = |s: &str| -> Result<f64> {
        if let Some((a, b)) = s.split_once('/') {
            let a: u32 = a.parse()?;
            let b: u32 = b.parse()?;
            ensure!(b > 0, "Fraction denominator must be positive.");
            Ok(a as f64 / b as f64)
        } else {
            Ok(s.parse()?)
        }
    };
    if parts.len() == 2 {
        ensure!(
            !parts[0].contains('/') && parts[1].contains('/'),
            "Use whole number then fraction."
        );
    }
    let n = parts
        .iter()
        .try_fold(0., |a, s| fraction(s).map(|b| a + b))?
        * factor
        * if negative { -1. } else { 1. };
    ensure!(n.is_finite(), "Length must be finite.");
    Ok(n)
}
/// Round inches to the selected denominator and reduce the displayed fraction.
pub fn format_inches(mm: f64, denominator: u32) -> Result<String> {
    ensure!(
        mm.is_finite() && mm.abs() < 1e12 && [8, 16, 32].contains(&denominator),
        "Use a finite length and denominator 8, 16 or 32."
    );
    let ticks = (mm.abs() / 25.4 * denominator as f64).round() as u64;
    let whole = ticks / denominator as u64;
    let mut n = ticks % denominator as u64;
    let mut d = denominator as u64;
    while n > 0 && n.is_multiple_of(2) {
        n /= 2;
        d /= 2;
    }
    let sign = if mm < 0. && ticks > 0 { "-" } else { "" };
    Ok(if n == 0 {
        format!("{sign}{whole} in")
    } else if whole == 0 {
        format!("{sign}{n}/{d} in")
    } else {
        format!("{sign}{whole} {n}/{d} in")
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlotTile {
    pub column: usize,
    pub row: usize,
    pub x_mm: f64,
    pub y_mm: f64,
    pub paper_width_mm: f64,
    pub paper_length_mm: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlotPreview {
    pub pages: Vec<PlotTile>,
    pub total_paper_length_mm: f64,
}
/// Exact page sizes used by the full-size PDF writer, including 5 mm margins.
pub fn plot_preview(
    job: &Job,
    result: &MarkerResult,
    options: &crate::ExportOptions,
) -> Result<PlotPreview> {
    let s = crate::scene::build(job, result, options)?;
    let requested = options.pdf_tile_mm.unwrap_or(5080.);
    ensure!(
        requested.is_finite() && requested > 10.,
        "Tile must exceed 10 mm."
    );
    let extent = requested.min(5080.) - 10.;
    let nx = (s.canvas_length / extent).ceil().max(1.);
    let ny = (s.height / extent).ceil().max(1.);
    ensure!(nx * ny <= 100_000., "Too many pages.");
    let mut pages = vec![];
    for row in 0..ny as usize {
        for column in 0..nx as usize {
            let x = column as f64 * extent;
            let y = row as f64 * extent;
            pages.push(PlotTile {
                column: column + 1,
                row: row + 1,
                x_mm: x,
                y_mm: y,
                paper_width_mm: (s.canvas_length - x).min(extent) + 10.,
                paper_length_mm: (s.height - y).min(extent) + 10.,
            });
        }
    }
    Ok(PlotPreview {
        total_paper_length_mm: pages.iter().map(|p| p.paper_length_mm).sum(),
        pages,
    })
}

/// Make explicit notch geometry in piece coordinates. Direction points inward.
/// Width/depth are millimetres; U uses a 16-segment semicircle.
pub fn notch(
    kind: &str,
    anchor: [f64; 2],
    direction: [f64; 2],
    depth: f64,
    width: f64,
) -> Result<beta_marker_core::Mark> {
    ensure!(
        anchor.iter().chain(direction.iter()).all(|v| v.is_finite())
            && depth.is_finite()
            && width.is_finite()
            && depth > 0.
            && width > 0.,
        "Notch dimensions must be positive and finite."
    );
    let len = direction[0].hypot(direction[1]);
    ensure!(
        len > 0. && len.is_finite(),
        "Notch direction must be nonzero and finite."
    );
    let u = [direction[0] / len, direction[1] / len];
    let v = [-u[1], u[0]];
    let local = match kind {
        "slit" => vec![[0., 0.], [depth, 0.]],
        "v" => vec![[0., -width / 2.], [depth, 0.], [0., width / 2.]],
        "t" => vec![
            [0., 0.],
            [depth, 0.],
            [depth, -width / 2.],
            [depth, width / 2.],
        ],
        "box" | "castle" => vec![
            [0., -width / 2.],
            [depth, -width / 2.],
            [depth, width / 2.],
            [0., width / 2.],
        ],
        "u" => {
            let r = (width / 2.).min(depth);
            let mut p = vec![[0., -width / 2.]];
            for i in 0..=16 {
                let a = std::f64::consts::PI * i as f64 / 16.;
                p.push([depth - r + r * a.sin(), -width / 2. * a.cos()]);
            }
            p.push([0., width / 2.]);
            p
        }
        _ => bail!("Choose slit, v, t, box, castle or u."),
    };
    let points: Vec<_> = local
        .iter()
        .map(|p| {
            [
                coordinate(anchor[0] + u[0] * p[0] + v[0] * p[1]),
                coordinate(anchor[1] + u[1] * p[0] + v[1] * p[1]),
            ]
        })
        .collect();
    ensure!(
        points.iter().flatten().all(|n| n.is_finite()),
        "Notch coordinates overflow."
    );
    Ok(beta_marker_core::Mark {
        kind: beta_marker_core::MarkKind::Notch,
        points,
        text: Some(if kind == "box" { "castle" } else { kind }.into()),
    })
}
/// The second point carries radius. Legacy one-point drills keep their defaults.
pub fn drill(anchor: [f64; 2], offset: [f64; 2], radius: f64) -> Result<beta_marker_core::Mark> {
    ensure!(
        radius.is_finite()
            && radius > 0.
            && anchor.iter().chain(offset.iter()).all(|v| v.is_finite()),
        "Drill dimensions must be finite and radius positive."
    );
    let p = [anchor[0] + offset[0], anchor[1] + offset[1]];
    ensure!(
        p.iter().all(|v| v.is_finite()) && (p[0] + radius).is_finite(),
        "Drill coordinates overflow."
    );
    Ok(beta_marker_core::Mark {
        kind: beta_marker_core::MarkKind::Drill,
        points: vec![p, [p[0] + radius, p[1]]],
        text: None,
    })
}
/// Decimal display for the same units accepted by the parser.
pub fn format_length(mm: f64, unit: &str, decimals: usize) -> Result<String> {
    ensure!(
        mm.is_finite() && decimals <= 6,
        "Use a finite length and 0 to 6 decimal places."
    );
    let factor = match unit {
        "mm" => 1.,
        "cm" => 10.,
        "in" => 25.4,
        _ => bail!("Use mm, cm or in."),
    };
    Ok(format!("{:.*} {}", decimals, mm / factor, unit))
}

// Snap generated geometry to millionths of a millimetre before formatting.
// Native and WASM libm can otherwise differ in the last bit of a coordinate.
pub(crate) fn coordinate(value: f64) -> f64 {
    let rounded = (value * 1_000_000.).round() / 1_000_000.;
    if rounded == 0. { 0. } else { rounded }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        let f = BTreeMap::from([("style".into(), "A/B".into())]);
        assert_eq!(marker_name("{style}-60", &f).unwrap(), "A_B-60");
        assert!(marker_name("{bad}", &f).is_err());
        assert_eq!(marker_name("CON.txt", &f).unwrap(), "_CON.txt");
    }
    #[test]
    fn fractions() {
        for d in [8, 16, 32] {
            for n in -100..100 {
                let mm = n as f64 / d as f64 * 25.4;
                let s = format_inches(mm, d).unwrap();
                assert!((parse_length(&s, "mm").unwrap() - mm).abs() < 1e-9);
            }
        }
        assert!(parse_length("1/0 in", "mm").is_err());
        assert_eq!(parse_length("2 cm", "in").unwrap(), 20.);
        assert!(parse_length("NaN", "mm").is_err());
        assert!(parse_length("--1 in", "mm").is_err());
        assert_eq!(format_length(25.4, "cm", 2).unwrap(), "2.54 cm");
    }
}
