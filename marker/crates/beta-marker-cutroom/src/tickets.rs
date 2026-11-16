//! Versioned QR scan payloads and compressed vector PDF labels.
use crate::bundles::{Bundle, PieceKey, Sticker};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, write::ZlibEncoder};
use qrcode::{Color, EcLevel, canvas::MaskPattern};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::io::Write as IoWrite;

/// Public WIP scan contract. Short JSON keys keep labels compact. See README.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanPayload {
    /// Schema version, currently 1.
    pub v: u8,
    /// Style.
    pub s: String,
    /// Order.
    pub o: String,
    /// Size.
    pub z: String,
    /// Colour.
    pub c: String,
    /// Lay identity (bundle numbers alone are not globally unique).
    pub l: String,
    /// Shade group.
    pub h: String,
    /// Part id.
    pub part: String,
    /// Physical handedness shared by this bundle.
    pub m: bool,
    /// Floor bundle number.
    pub b: u32,
    /// Inclusive physical ply range.
    pub p: [u32; 2],
    /// Quantity in the bundle; one for a piece sticker.
    pub q: u32,
    /// Optional physical piece reference on a sticker.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub piece: Option<PieceKey>,
    /// Printed garment number on a piece sticker.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub n: Option<u32>,
}
impl ScanPayload {
    /// Construct a bundle-ticket payload, validating all physical references.
    pub fn bundle(bundle: &Bundle) -> Result<Self> {
        validate_bundle(bundle)?;
        let payload = Self {
            v: 1,
            s: bundle.style.clone(),
            o: bundle.order.clone(),
            z: bundle.size.clone(),
            c: bundle.colour.clone(),
            l: bundle.lay.clone(),
            h: bundle.shade_group.clone(),
            part: bundle.piece_id.clone(),
            m: bundle.stickers[0].piece.mirrored,
            b: bundle.number,
            p: bundle.plies,
            q: bundle.stickers.len() as u32,
            piece: None,
            n: None,
        };
        payload.check()?;
        Ok(payload)
    }
    /// Encode compact UTF-8 JSON after validation.
    pub fn encode(&self) -> Result<String> {
        self.check()?;
        Ok(serde_json::to_string(self)?)
    }
    /// Decode and validate a scanned payload, including the version.
    pub fn decode(text: &str) -> Result<Self> {
        ensure!(text.len() <= 4096, "scan payload exceeds 4096 bytes");
        let value: Self = serde_json::from_str(text)?;
        value.check()?;
        Ok(value)
    }
    fn check(&self) -> Result<()> {
        ensure!(self.v == 1, "unsupported scan payload version");
        ensure!(
            [
                &self.s, &self.o, &self.z, &self.c, &self.l, &self.h, &self.part
            ]
            .iter()
            .all(|s| !s.trim().is_empty() && s.len() <= 256),
            "scan identifiers must contain 1 to 256 bytes"
        );
        ensure!(
            self.b > 0 && self.q > 0 && self.p[0] > 0 && self.p[1] >= self.p[0],
            "invalid bundle quantity or ply range"
        );
        ensure!(
            self.piece.is_some() == self.n.is_some(),
            "piece reference and sticker number must occur together"
        );
        if let Some(piece) = &self.piece {
            ensure!(
                self.q == 1
                    && self.n.is_some_and(|n| n > 0)
                    && piece.piece_id == self.part
                    && piece.mirrored == self.m
                    && self.p == [piece.ply, piece.ply],
                "invalid piece scan reference"
            );
        }
        Ok(())
    }
}

pub(crate) fn validate_bundle(b: &Bundle) -> Result<()> {
    ensure!(
        !b.stickers.is_empty() && b.stickers.len() <= 1_000_000,
        "bundle needs 1 to one million pieces"
    );
    ensure!(
        b.plies[0] > 0 && b.plies[1] >= b.plies[0],
        "invalid bundle ply range"
    );
    let mut keys = std::collections::BTreeSet::new();
    let mut plies = std::collections::BTreeSet::new();
    let mirrored = b.stickers[0].piece.mirrored;
    for s in &b.stickers {
        ensure!(
            s.piece.piece_id == b.piece_id
                && s.piece.mirrored == mirrored
                && (b.plies[0]..=b.plies[1]).contains(&s.piece.ply)
                && s.number > 0
                && s.number <= s.last_number
                && keys.insert(&s.piece),
            "invalid or duplicate bundle piece"
        );
        plies.insert(s.piece.ply);
    }
    ensure!(
        plies.len() as u64 == u64::from(b.plies[1]) - u64::from(b.plies[0]) + 1,
        "bundle must contain one contiguous ply range"
    );
    Ok(())
}

/// Sheet geometry. Print at 100% scale; disable printer fit-to-page.
#[derive(Debug, Clone, Copy)]
pub enum TicketPaper {
    /// A4 portrait, ten 100 × 50 mm labels, 5 mm left/top margin.
    A4,
    /// One 100 × 50 mm page for a label printer.
    Label100x50,
    /// US Letter portrait, ten 100 × 50 mm labels centred on the sheet (C14-65).
    Letter,
}

/// Make a PDF with one QR ticket per bundle. Empty input is an error.
pub fn ticket_pdf(bundles: &[Bundle], paper: TicketPaper) -> Result<Vec<u8>> {
    ticket_pdf_labelled(bundles, paper, None)
}

/// `ticket_pdf` with the style as people know it ("TS-101 Crew neck tee") printed on the label
/// (C14-66); the QR code keeps the bundle's own style identity, so scans still match.
pub fn ticket_pdf_labelled(
    bundles: &[Bundle],
    paper: TicketPaper,
    style_label: Option<&str>,
) -> Result<Vec<u8>> {
    ticket_pdf_layered(bundles, paper, style_label, 1)
}

/// fix16a (C16-06): `ticket_pdf_labelled` for a lay of `layers` plies per pass (2 for folded and
/// tube): the ticket says "Passes 21-25 (plies 41-50)", so a supervisor who counts 50 plies on a
/// 25-pass tube lay sees nothing missing.
pub fn ticket_pdf_layered(
    bundles: &[Bundle],
    paper: TicketPaper,
    style_label: Option<&str>,
    layers: u32,
) -> Result<Vec<u8>> {
    let labels = bundles
        .iter()
        .map(|b| {
            let payload = ScanPayload::bundle(b)?;
            Ok((payload, lines(b, None, style_label, layers)))
        })
        .collect::<Result<Vec<_>>>()?;
    render(labels, paper)
}

/// Make a numbering sticker with a QR reference for every physical piece.
pub fn sticker_pdf(bundles: &[Bundle], paper: TicketPaper) -> Result<Vec<u8>> {
    sticker_pdf_labelled(bundles, paper, None)
}

/// `sticker_pdf` with the style name printed as people know it (C14-66).
pub fn sticker_pdf_labelled(
    bundles: &[Bundle],
    paper: TicketPaper,
    style_label: Option<&str>,
) -> Result<Vec<u8>> {
    sticker_pdf_layered(bundles, paper, style_label, 1)
}

/// fix16a (C16-06): `sticker_pdf_labelled` for a lay of `layers` plies per pass.
pub fn sticker_pdf_layered(
    bundles: &[Bundle],
    paper: TicketPaper,
    style_label: Option<&str>,
    layers: u32,
) -> Result<Vec<u8>> {
    let mut labels = Vec::new();
    for b in bundles {
        let payload = ScanPayload::bundle(b)?;
        for s in &b.stickers {
            let mut p = payload.clone();
            p.q = 1;
            p.p = [s.piece.ply, s.piece.ply];
            p.piece = Some(s.piece.clone());
            p.n = Some(s.number);
            labels.push((p, lines(b, Some(s), style_label, layers)));
            ensure!(
                labels.len() <= 100_000,
                "PDF exceeds 100,000 stickers; split the print job"
            );
        }
    }
    render(labels, paper)
}
/// "Plies 1-20" on an open lay; "Passes 21-25 (plies 41-50)" on a folded or tube lay, where a
/// bundle's range counts passes (fix16a, C16-06).
pub fn ply_range(first: u32, last: u32, layers: u32) -> String {
    if layers <= 1 {
        return format!("Plies: {first}-{last}");
    }
    format!(
        "Passes: {first}-{last} (plies {}-{})",
        (first.max(1) - 1) * layers + 1,
        last * layers
    )
}
fn lines(b: &Bundle, s: Option<&Sticker>, style_label: Option<&str>, layers: u32) -> Vec<String> {
    vec![
        s.map_or_else(
            || format!("BUNDLE {}  Qty {}", b.number, b.stickers.len()),
            |s| format!("{}  Bundle {}", s.label(), b.number),
        ),
        format!(
            "Style: {}",
            style_label
                .filter(|l| !l.trim().is_empty())
                .unwrap_or(&b.style)
        ),
        format!("Order: {}", b.order),
        format!("Size: {}  Colour: {}", b.size, b.colour),
        format!(
            "Part: {}{}",
            part_name(&b.piece_id, &b.size),
            if b.stickers[0].piece.mirrored {
                ", mirrored"
            } else {
                ""
            }
        ),
        format!("Lay: {}", b.lay),
        format!(
            "Shade: {}",
            serde_json::from_str::<[String; 3]>(&b.shade_group)
                .map(|[lot, dye, shade]| format!("{lot} / {dye} / {shade}"))
                .unwrap_or_else(|_| b.shade_group.clone())
        ),
        s.map_or_else(
            || ply_range(b.plies[0], b.plies[1], layers),
            |s| {
                // C14-42: garments count from 1 like the sticker numbers; a repeated part of the
                // same garment says which copy it is (the internal "slot" is not printed).
                format!(
                    "{} {}  Garment {}{}{}",
                    if layers > 1 { "Pass" } else { "Ply" },
                    s.piece.ply,
                    s.piece.garment + 1,
                    if s.piece.slot > 0 {
                        format!("  copy {}", s.piece.slot + 1)
                    } else {
                        String::new()
                    },
                    if s.piece.mirrored { "  mirrored" } else { "" }
                )
            },
        ),
    ]
}
/// "back-S" (size S) -> "Back", "neck_rib-M" -> "Neck rib": the part as people say it (C12-18).
pub fn part_name(piece_id: &str, size: &str) -> String {
    let base = piece_id
        .strip_suffix(size)
        .and_then(|s| s.strip_suffix(['-', '_', ' ']))
        .filter(|s| !s.is_empty())
        .unwrap_or(piece_id);
    let words = base.replace(['_', '-'], " ");
    let mut out = String::new();
    for (i, c) in words.trim().chars().enumerate() {
        if i == 0 {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    if out.is_empty() {
        piece_id.to_string()
    } else {
        out
    }
}
// fix13a (C13-03) + C14-29: Latin text prints through WinAnsiEncoding; names in other
// scripts print from text pictures (`beta_marker_core::pdf_text`), never as "?".
use beta_marker_core::pdf_text::{PdfText, Run, runs};
/// Smallest label font, in points. A longer line ends with "…" at this size; the QR code
/// always carries the full text.
const MIN_FONT: f64 = 5.0;
/// fix13a (C13-03): the label line and font that fit the 49 mm text column. Long names
/// shrink to `MIN_FONT`, then end with "…". A long name never stops a print. C14-29: a name
/// drawn as a picture is kept whole or left out whole, never cut in the middle.
fn fit_line(text: &str, max_font: f64, pdf: &mut PdfText) -> (Vec<Run>, f64) {
    let column = 49.0 * PT;
    let mut line = runs(text);
    let font = (column / pdf.width_runs(&line, text_width_ems).max(0.7)).min(max_font);
    if font >= MIN_FONT {
        return (line, font);
    }
    loop {
        match line.last_mut() {
            Some(Run::Latin(t)) => {
                t.pop();
                let trimmed = t.trim_end().len();
                t.truncate(trimmed);
                if t.is_empty() {
                    line.pop();
                }
            }
            Some(Run::Picture(_)) => {
                line.pop();
            }
            None => return (vec![Run::Latin("…".into())], MIN_FONT),
        }
        let mut candidate = line.clone();
        candidate.push(Run::Latin("…".into()));
        if column / pdf.width_runs(&candidate, text_width_ems) >= MIN_FONT {
            return (candidate, MIN_FONT);
        }
    }
}
const PT: f64 = 72.0 / 25.4;
// Conservative upper bounds in Helvetica ems. Wide identifiers must not overflow
// the label just because average Latin character widths are much smaller.
fn text_width_ems(text: &str) -> f64 {
    text.chars()
        .map(|c| match c {
            'W' | '@' | '%' | '…' => 1.0,
            'M' | 'm' => 0.85,
            'w' => 0.80,
            'i' | 'l' | 'I' | '.' | ',' | ':' | ';' | '!' | '\'' | '|' => 0.30,
            ' ' => 0.28,
            '(' | ')' | '[' | ']' | '{' | '}' => 0.35,
            '0'..='9' => 0.56,
            'A'..='Z' => 0.78,
            'a'..='z' => 0.60,
            _ => 0.70,
        })
        .sum::<f64>()
        .max(0.70)
}
/// A QR code as dark/light modules, row by row.
struct Qr {
    width: usize,
    dark: Vec<bool>,
}
impl Qr {
    /// C14-35: the standard mask choice (lowest ISO/IEC 18004 penalty), scored here. The
    /// qrcode crate scores the eight masks in about 3 ms per code, so a 2,400-sticker lay
    /// took half a minute; this takes a small fraction of that and gives a valid code.
    fn new(data: &[u8], level: EcLevel) -> Result<Self> {
        let bits = qrcode::bits::encode_auto(data, level)?;
        let version = bits.version();
        let raw = bits.into_bytes();
        let (codewords, ec) = qrcode::ec::construct_codewords(&raw, version, level)?;
        let mut canvas = qrcode::canvas::Canvas::new(version, level);
        canvas.draw_all_functional_patterns();
        canvas.draw_data(&codewords, &ec);
        let width = usize::try_from(version.width())?;
        let mut best: Option<(u32, Vec<bool>)> = None;
        for mask in [
            MaskPattern::Checkerboard,
            MaskPattern::HorizontalLines,
            MaskPattern::VerticalLines,
            MaskPattern::DiagonalLines,
            MaskPattern::LargeCheckerboard,
            MaskPattern::Fields,
            MaskPattern::Diamonds,
            MaskPattern::Meadow,
        ] {
            let mut c = canvas.clone();
            c.apply_mask(mask);
            let dark: Vec<bool> = c
                .into_colors()
                .into_iter()
                .map(|m| m == Color::Dark)
                .collect();
            let score = qr_penalty(&dark, width);
            if best.as_ref().is_none_or(|(b, _)| score < *b) {
                best = Some((score, dark));
            }
        }
        let (_, dark) = best.context("QR code has no mask")?;
        Ok(Self { width, dark })
    }
    fn dark(&self, col: usize, row: usize) -> bool {
        self.dark[row * self.width + col]
    }
}
/// ISO/IEC 18004 mask penalty: runs of five or more (N1), 2 x 2 blocks (N2), finder-like
/// 1:1:3:1:1 patterns next to four light modules (N3), and dark-module balance (N4).
fn qr_penalty(m: &[bool], w: usize) -> u32 {
    let mut score = 0u32;
    let mut line = vec![false; w];
    for horizontal in [true, false] {
        for i in 0..w {
            for (j, cell) in line.iter_mut().enumerate() {
                *cell = if horizontal {
                    m[i * w + j]
                } else {
                    m[j * w + i]
                };
            }
            let mut run = 1u32;
            for j in 1..w {
                if line[j] == line[j - 1] {
                    run += 1;
                } else {
                    if run >= 5 {
                        score += run - 2;
                    }
                    run = 1;
                }
            }
            if run >= 5 {
                score += run - 2;
            }
            for j in 0..w.saturating_sub(6) {
                if line[j]
                    && !line[j + 1]
                    && line[j + 2]
                    && line[j + 3]
                    && line[j + 4]
                    && !line[j + 5]
                    && line[j + 6]
                {
                    // Outside the code counts as light (the quiet zone).
                    let before = (j.saturating_sub(4)..j).all(|k| !line[k]);
                    let after = (j + 7..(j + 11).min(w)).all(|k| !line[k]);
                    if before || after {
                        score += 40;
                    }
                }
            }
        }
    }
    for y in 0..w - 1 {
        for x in 0..w - 1 {
            let c = m[y * w + x];
            if m[y * w + x + 1] == c && m[(y + 1) * w + x] == c && m[(y + 1) * w + x + 1] == c {
                score += 3;
            }
        }
    }
    let dark = m.iter().filter(|&&d| d).count();
    let percent = (dark * 100 / (w * w)) as i64;
    score + 10 * ((percent - 50).unsigned_abs() as u32 / 5)
}
fn render(labels: Vec<(ScanPayload, Vec<String>)>, paper: TicketPaper) -> Result<Vec<u8>> {
    ensure!(
        !labels.is_empty() && labels.len() <= 100_000,
        "print job needs 1 to 100,000 labels"
    );
    let (width, height, per_page, cols, margin_x, margin_y) = match paper {
        TicketPaper::A4 => (210.0, 297.0, 10, 2, 5.0, 5.0),
        TicketPaper::Label100x50 => (100.0, 50.0, 1, 1, 0.0, 0.0),
        TicketPaper::Letter => (215.9, 279.4, 10, 2, 7.95, 14.7),
    };
    // Object 4 holds the shared page resources: the font, and the name pictures (C14-29),
    // which are known only after every page is drawn.
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        vec![],
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
        vec![],
    ];
    let mut pdf = PdfText::new();
    let mut kids = String::new();
    for page_labels in labels.chunks(per_page) {
        let mut content = String::from("0 g 0 G 0.3 w\n");
        for (index, (payload, lines)) in page_labels.iter().enumerate() {
            let x = margin_x + (index % cols) as f64 * 100.0;
            let y = height - margin_y - (index / cols + 1) as f64 * 50.0;
            writeln!(
                content,
                "{} {} {} {} re S",
                x * PT,
                y * PT,
                100.0 * PT,
                50.0 * PT
            )?;
            let encoded = payload.encode()?;
            // fix13a (C13-03): long names use the lower error correction before the code
            // would print with modules under 0.30 mm.
            let mut qr = Qr::new(encoded.as_bytes(), EcLevel::M)?;
            if 36.0 / ((qr.width + 8) as f64) < 0.30 {
                qr = Qr::new(encoded.as_bytes(), EcLevel::L)?;
            }
            let side = qr.width;
            let module = 36.0 / (side + 8) as f64;
            ensure!(
                module >= 0.30,
                "The style, order, colour and lay names together are too long for a readable QR code on a 100 x 50 mm label ({} characters). Shorten the style or order name.",
                encoded.chars().count()
            );
            // Four white modules on each side are the QR quiet zone. C12-18: one rectangle per
            // run of dark modules in a row and one fill per code keep a 50-ply sticker PDF small.
            // C14-35: one transform per code and whole-module coordinates ("12 30 3 1 re"), not four
            // decimal numbers per run: a 2,400-sticker PDF had 14 million numbers to write and pack.
            writeln!(
                content,
                "q {:.4} 0 0 {:.4} {:.3} {:.3} cm",
                module * PT,
                module * PT,
                (x + 3.0 + 4.0 * module) * PT,
                (y + 7.0 + 3.0 * module) * PT
            )?;
            for row in 0..side {
                let mut col = 0;
                while col < side {
                    if !qr.dark(col, row) {
                        col += 1;
                        continue;
                    }
                    let start = col;
                    while col < side && qr.dark(col, row) {
                        col += 1;
                    }
                    writeln!(content, "{start} {} {} 1 re", side - row, col - start)?;
                }
            }
            content.push_str("f Q\n");
            for (line, text) in lines.iter().enumerate() {
                let (shown, font) = fit_line(text, if line == 0 { 11.0 } else { 9.0 }, &mut pdf);
                pdf.show_runs(
                    &mut content,
                    "/F1",
                    font,
                    (x + 43.0) * PT,
                    (y + 43.0 - line as f64 * 4.8) * PT,
                    &shown,
                );
            }
        }
        let page = objects.len() + 1;
        write!(kids, "{page} 0 R ")?;
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources 4 0 R /Contents {} 0 R >>",width*PT,height*PT,page+1).into_bytes());
        // Compress each independent page stream. Geometry and scan payloads
        // stay vector/exact; large piece-sticker batches remain practical to open.
        // C14-35: level 6 is about twice as fast as the best level and only 0.1 % larger.
        // C14-35: level 6 is about twice as fast as the best level and only 0.1 % larger.
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
        encoder.write_all(content.as_bytes())?;
        let compressed = encoder.finish()?;
        let mut stream = format!(
            "<< /Length {} /Filter /FlateDecode >>\nstream\n",
            compressed.len()
        )
        .into_bytes();
        stream.extend_from_slice(&compressed);
        stream.extend_from_slice(b"\nendstream");
        objects.push(stream);
    }
    objects[1] = format!(
        "<< /Type /Pages /Count {} /Kids [{kids}] >>",
        labels.len().div_ceil(per_page)
    )
    .into_bytes();
    objects[3] = format!(
        "<< /Font << /F1 3 0 R >> {} >>",
        pdf.xobjects(objects.len() + 1)
    )
    .into_bytes();
    objects.extend(pdf.objects());
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![0];
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len());
    for offset in offsets.iter().skip(1) {
        ensure!(
            (*offset as u64) <= 9_999_999_999u64,
            "PDF exceeds xref limit"
        );
        writeln!(tail, "{offset:010} 00000 n ")?;
    }
    write!(
        tail,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        offsets.len()
    )?;
    out.extend_from_slice(tail.as_bytes());
    Ok(out)
}
#[cfg(test)]
mod qr_tests {
    use super::*;
    #[test]
    fn c14_35_fast_mask_choice_matches_the_qrcode_crate() {
        for data in [
            "x".to_string(),
            r#"{"v":1,"s":"TEE","o":"PO-24117","z":"M","c":"Navy","l":"L-004","h":"A","part":"front-M","m":false,"b":17,"p":[1,10],"q":10}"#.to_string(),
            "BETA ".repeat(60),
            "0123456789".repeat(30),
        ] {
            for level in [EcLevel::L, EcLevel::M] {
                let ours = Qr::new(data.as_bytes(), level).expect("ours");
                let theirs = qrcode::QrCode::with_error_correction_level(data.as_bytes(), level).expect("theirs");
                assert_eq!(ours.width, theirs.width());
                let same = (0..ours.width).all(|y| (0..ours.width).all(|x| ours.dark(x, y) == (theirs[(x, y)] == Color::Dark)));
                assert!(same, "different mask for {} chars", data.len());
            }
        }
    }
}
