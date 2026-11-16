//! Offline ASCII DXF-AAMA / ASTM pattern import and R12 export.
//!
//! Output coordinates are millimetres. See the crate README for sampling,
//! garment conventions, limits, and the opt-in quantity pairing rule.

mod curves;
mod export;
mod grading;
mod hpgl;
mod materials;
mod parser;
mod pattern;
pub mod roundtrip;

use beta_marker_core::Piece;
use serde::{Deserialize, Serialize};

pub use export::{ExportOptions, export_aama, export_aama_with};
pub use grading::{GradeMode, GradeTable, import_dxf_with_rules};
pub use hpgl::{HpglOptions, HpglReport, import_hpgl};
pub use materials::{MaterialKeywords, classify_materials, filter_material, split_materials};
pub use roundtrip::{RoundTrip, roundtrip_check};

/// Source drawing units. Output geometry is always in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    /// Read $INSUNITS / AAMA "UNITS" text; fall back to a size heuristic and warn.
    #[default]
    Auto,
    /// Millimetres.
    Mm,
    /// Centimetres.
    Cm,
    /// Inches (25.4 mm exactly).
    Inch,
}

impl Units {
    fn scale(self) -> f64 {
        match self {
            Self::Inch => 25.4,
            Self::Cm => 10.0,
            Self::Auto | Self::Mm => 1.0,
        }
    }
}

/// Options for importing a drawing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportOptions {
    /// Source unit override.
    #[serde(default)]
    pub units: Units,
    /// Split each positive even Quantity N of an asymmetric piece into N/2
    /// normal and N/2 mirrored (left/right) copies. This is the default, since
    /// AAMA has no standard pair flag; the report records the assumption.
    /// Symmetric pieces keep same-hand copies. False keeps every Quantity N
    /// as same-hand copies.
    #[serde(default = "default_pairs")]
    pub pairs: bool,
}

fn default_pairs() -> bool {
    true
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            units: Units::Auto,
            pairs: true,
        }
    }
}

/// Imported pieces and the assumptions made while reading them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImportReport {
    /// Pieces with usable cut boundaries.
    pub pieces: Vec<Piece>,
    /// Sizes found, in file order.
    pub sizes: Vec<String>,
    /// "aama", "astm" or "generic".
    pub dialect: String,
    /// Units the file was read in.
    pub units: Units,
    /// Recoverable omissions and assumptions.
    pub warnings: Vec<String>,
    /// True when at least one even Quantity was split into left/right copies.
    #[serde(default)]
    pub pairs_assumed: bool,
    /// Drawing content that was not imported, with counts. Show this to the user.
    #[serde(default)]
    pub unsupported: Vec<Unsupported>,
}

/// One kind of drawing content that the importer did not use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsupported {
    /// What was found, for example "ELLIPSE entity" or "LINE on layer 5".
    pub item: String,
    /// Source layer name.
    pub layer: String,
    /// How many times it was found.
    pub count: usize,
    /// What the importer did and what the user can do.
    pub result: String,
}

/// Import a DXF, with an optional .RUL grade rule file in front of it (C11-74).
///
/// Every transport (HTTP `POST /api/import?format=dxf&rules_bytes=N`, the desktop app and
/// WASM) sends one body: the first `rules_bytes` bytes are the RUL file and the rest is
/// the DXF-AAMA/ASTM base-size file. Without `rules_bytes` the whole body is the DXF.
pub fn import_dxf_body(
    body: &[u8],
    opts: &ImportOptions,
    rules_bytes: Option<usize>,
) -> anyhow::Result<ImportReport> {
    let Some(n) = rules_bytes else {
        return import_dxf(body, opts);
    };
    anyhow::ensure!(
        n > 0 && n < body.len(),
        "The grade rule file (.rul) is empty or the DXF file is missing"
    );
    let (rules, dxf) = body.split_at(n);
    let table = GradeTable::parse(rules)
        .map_err(|e| anyhow::anyhow!("The grade rule file (.rul) could not be read: {e:#}"))?;
    import_dxf_with_rules(dxf, opts, &table)
}

/// Parse the `rules_bytes` query value of an import request.
pub fn rules_bytes(value: Option<&str>) -> Result<Option<usize>, String> {
    value
        .map(|v| {
            v.parse::<usize>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| "rules_bytes must be a positive whole number".to_string())
        })
        .transpose()
}

/// One plain sentence for a failed DXF import (C11-46). The technical text stays
/// available as the detail. `size` is the file size in bytes.
pub fn plain_error(error: &anyhow::Error, size: usize) -> String {
    let text = format!("{error:#}");
    let line = text
        .split(" on line ")
        .nth(1)
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
        .filter(|n| !n.is_empty());
    if text.starts_with("The grade rule file") {
        return text;
    }
    if size == 0 || text.contains("is empty") {
        return "This file is empty. Choose a DXF pattern file.".into();
    }
    if text.contains("Binary DXF") {
        return "This is a binary DXF file. In your CAD program, save it as ASCII DXF (DXF-AAMA or ASTM) and open it again.".into();
    }
    if text.contains("ASCII or UTF-8")
        || text.contains("invalid group code on line")
        || text.contains("invalid DXF group code")
    {
        return "This file is not a DXF pattern file. Choose a .dxf file saved from a pattern CAD program.".into();
    }
    if text.contains("requires a SECTION and EOF")
        || text.contains("unmatched group-code line")
        || text.contains("has no ENDSEC")
        || text.contains("has no ENDBLK")
        || text.contains("missing SEQEND")
        || text.contains("entity missing group 0")
    {
        return "This DXF file is cut short or damaged: it does not end properly. Save it again from the CAD program, or copy it again.".into();
    }
    if text.contains("out of range")
        || text.contains("invalid DXF number")
        || text.contains("invalid group")
        || text.contains("invalid integer group")
    {
        return match line {
            Some(n) => format!(
                "This DXF file has a broken number at line {n}. Save it again from the CAD program."
            ),
            None => "This DXF file has a broken number. Save it again from the CAD program.".into(),
        };
    }
    if text.contains("no usable pattern outlines") {
        return "No pattern pieces were found in this DXF file. The details list what was skipped."
            .into();
    }
    if text.contains("exceeds") || text.contains("too many") {
        return "This DXF file is too large or too complex to open here. Split it into smaller files.".into();
    }
    format!("This DXF file could not be opened: {text}")
}

/// Import pattern pieces from DXF bytes. All output coordinates are millimetres.
pub fn import_dxf(bytes: &[u8], opts: &ImportOptions) -> anyhow::Result<ImportReport> {
    pattern::import(parser::read(bytes)?, opts, None)
}

#[cfg(test)]
mod roundtrip_tests;
#[cfg(test)]
mod tests;
