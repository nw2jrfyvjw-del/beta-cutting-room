//! Text in BETA's PDF files (C14-29).
//!
//! Latin text prints with the standard Helvetica font and WinAnsiEncoding. The standard PDF
//! fonts cannot show other scripts (Devanagari, Tamil, Arabic, Hebrew, Chinese, ...), so a
//! word in such a script is drawn from a picture of that word ("text image"). The app makes
//! the pictures with the computer's own fonts, which already show the names on screen; the
//! browser also does the shaping and right-to-left order. Rust only places them.
//!
//! The pictures for one export are given for the current thread with [`begin`]. A writer
//! that meets a word without a picture prints its Unicode code points ("U+0928 U+0940"),
//! never "?", and records the word; [`end`] returns those words so the caller can make the
//! pictures and export again, or warn before printing.
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

/// A 1-bit picture of one run of text, made at `em` pixels per font size.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TextImage {
    /// The text the picture shows.
    pub text: String,
    /// Picture size in pixels.
    pub width: u32,
    pub height: u32,
    /// Pixels from the top edge to the text baseline.
    pub ascent: f64,
    /// Pixels from the left edge to the text start.
    #[serde(default)]
    pub left: f64,
    /// Font size in pixels used for the picture.
    pub em: f64,
    /// Advance width of the text in pixels (where the next text starts).
    pub advance: f64,
    /// Rows of `ceil(width / 8)` bytes, most significant bit first; 1 = ink. Base64.
    pub bits: String,
}

#[derive(Debug, Clone)]
struct Image {
    width: u32,
    height: u32,
    ascent: f64,
    left: f64,
    em: f64,
    advance: f64,
    bits: Vec<u8>,
}

#[derive(Default)]
struct Session {
    images: BTreeMap<String, Image>,
    needed: BTreeSet<String>,
}

thread_local! {
    static SESSION: RefCell<Session> = RefCell::new(Session::default());
}

/// Start an export on this thread with these text pictures. Bad pictures are refused.
pub fn begin(images: &[TextImage]) -> Result<(), String> {
    let mut map = BTreeMap::new();
    for image in images {
        let bits = base64(&image.bits)
            .ok_or_else(|| format!("Text picture for {:?} is not base64.", image.text))?;
        let row = image.width.div_ceil(8) as usize;
        if image.width == 0
            || image.height == 0
            || image.width > 8192
            || image.height > 2048
            || bits.len() != row * image.height as usize
            || !(image.em.is_finite() && image.em > 0.0)
            || !image.advance.is_finite()
            || !image.ascent.is_finite()
            || !image.left.is_finite()
        {
            return Err(format!(
                "Text picture for {:?} has a wrong size.",
                image.text
            ));
        }
        map.insert(
            image.text.clone(),
            Image {
                width: image.width,
                height: image.height,
                ascent: image.ascent,
                left: image.left,
                em: image.em,
                advance: image.advance.max(0.0),
                bits,
            },
        );
    }
    SESSION.with(|s| {
        *s.borrow_mut() = Session {
            images: map,
            needed: BTreeSet::new(),
        }
    });
    Ok(())
}

/// `begin` from the JSON list the app sends (`[]` or empty text: no pictures).
pub fn begin_json(json: &str) -> Result<(), String> {
    let list: Vec<TextImage> = if json.trim().is_empty() {
        vec![]
    } else {
        serde_json::from_str(json).map_err(|e| format!("Text pictures: {e}"))?
    };
    begin(&list)
}

/// End the export: the text runs that had no picture (sorted, each once). Pictures are dropped.
pub fn end() -> Vec<String> {
    SESSION.with(|s| {
        std::mem::take(&mut *s.borrow_mut())
            .needed
            .into_iter()
            .collect()
    })
}

/// Run `f` with these pictures; return its result and the runs that still had no picture.
pub fn with_images<T>(
    images: &[TextImage],
    f: impl FnOnce() -> T,
) -> Result<(T, Vec<String>), String> {
    begin(images)?;
    let out = f();
    Ok((out, end()))
}

/// The WinAnsiEncoding byte of a character, if Helvetica can show it.
pub fn winansi(c: char) -> Option<u8> {
    let u = c as u32;
    if (0x20..=0x7E).contains(&u) || (0xA0..=0xFF).contains(&u) {
        return Some(u as u8);
    }
    Some(match c {
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        // Look-alikes that WinAnsi lacks.
        '\u{2010}' | '\u{2011}' | '\u{2212}' => b'-',
        '\u{2032}' => b'\'',
        '\u{2033}' => b'"',
        '\u{2009}' | '\u{202F}' | '\u{2007}' => b' ',
        _ => return None,
    })
}

/// True when Helvetica can show every character (control characters count as spaces).
pub fn is_latin(text: &str) -> bool {
    text.chars().all(|c| c.is_control() || winansi(c).is_some())
}

/// Helvetica advance widths (1/1000 em) for WinAnsi bytes 32..=255 (Adobe core font metrics).
const HELVETICA: [u16; 224] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, // 32
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, // 48
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, // 64
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, // 80
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, // 96
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 556, // 112
    556, 556, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 556, 611, 556, // 128
    556, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 556, 500, 667, // 144
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333, // 160
    400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611, // 176
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278, // 192
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611, // 208
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278, // 224
    556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500, // 240
];

/// Width of Latin text in Helvetica ems (characters Helvetica lacks count as 0.6 em).
pub fn helvetica_ems(text: &str) -> f64 {
    text.chars()
        .map(|c| match winansi(if c.is_control() { ' ' } else { c }) {
            Some(b) if b >= 32 => f64::from(HELVETICA[usize::from(b) - 32]) / 1000.0,
            _ => 0.6,
        })
        .sum()
}

/// Width of Latin text in Courier ems (every character is 0.6 em wide). int15 (C15-16): the
/// spec sheet prints its table in Courier.
pub fn courier_ems(text: &str) -> f64 {
    text.chars().count() as f64 * 0.6
}

/// A piece of a line: Latin text for Helvetica, or a run that needs a picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    Latin(String),
    Picture(String),
}

/// Split a line into Latin text and picture runs. A picture run is one word with non-Latin
/// characters, or several such words in a row with single spaces between them (so an
/// Arabic two-word name keeps its right-to-left order). Spaces, digits and marks between
/// names stay Latin text, so the same name gives the same picture in every line.
pub fn runs(text: &str) -> Vec<Run> {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut out: Vec<Run> = vec![];
    let mut push = |run: Run| match (out.last_mut(), run) {
        (Some(Run::Latin(a)), Run::Latin(b)) => a.push_str(&b),
        (_, run) => out.push(run),
    };
    let words: Vec<&str> = text.split(' ').collect();
    let mut i = 0;
    while i < words.len() {
        if i > 0 {
            push(Run::Latin(" ".into()));
        }
        if is_latin(words[i]) {
            push(Run::Latin(words[i].into()));
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < words.len() && !words[j].is_empty() && !is_latin(words[j]) {
            j += 1;
        }
        push(Run::Picture(words[i..j].join(" ")));
        i = j;
    }
    out
}

/// Code points for a run that has no picture: "U+0928 U+0940".
fn code_points(text: &str) -> String {
    text.chars()
        .map(|c| {
            if winansi(c).is_some() {
                c.to_string()
            } else {
                format!("U+{:04X}", c as u32)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A PDF string body for Latin text: WinAnsi bytes as octal escapes, other characters as
/// their code points (never "?").
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let c = if c.is_control() { ' ' } else { c };
        match winansi(c) {
            Some(b'\\') => out.push_str("\\\\"),
            Some(b'(') => out.push_str("\\("),
            Some(b')') => out.push_str("\\)"),
            Some(b) if (0x20..0x7F).contains(&b) => out.push(b as char),
            Some(b) => {
                let _ = write!(out, "\\{b:03o}");
            }
            None => out.push_str(&escape(&format!("U+{:04X}", c as u32))),
        }
    }
    out
}

/// The pictures one PDF document uses, and the text drawing for its pages.
#[derive(Default)]
pub struct PdfText {
    used: Vec<Image>,
    index: HashMap<String, usize>,
}

impl PdfText {
    pub fn new() -> Self {
        Self::default()
    }

    fn image(&mut self, text: &str) -> Option<usize> {
        if let Some(&i) = self.index.get(text) {
            return Some(i);
        }
        let found = SESSION.with(|s| {
            let mut s = s.borrow_mut();
            let found = s.images.get(text).cloned();
            if found.is_none() {
                s.needed.insert(text.to_string());
            }
            found
        })?;
        self.used.push(found);
        self.index.insert(text.to_string(), self.used.len() - 1);
        Some(self.used.len() - 1)
    }

    /// Width of a line in ems: Latin runs measured by `latin_ems`, pictures by their advance.
    /// Runs without a picture count as their printed code points.
    pub fn width_ems(&mut self, text: &str, latin_ems: impl Fn(&str) -> f64) -> f64 {
        self.width_runs(&runs(text), latin_ems)
    }

    /// `width_ems` for a line already split into runs.
    pub fn width_runs(&mut self, line: &[Run], latin_ems: impl Fn(&str) -> f64) -> f64 {
        line.iter()
            .map(|run| match run {
                Run::Latin(t) => latin_ems(t),
                Run::Picture(t) => match self.image(t) {
                    Some(i) => self.used[i].advance / self.used[i].em,
                    None => latin_ems(&code_points(t)),
                },
            })
            .sum()
    }

    /// True when the line has a run that needs a picture.
    pub fn needs_picture(text: &str) -> bool {
        !is_latin(text)
    }

    /// Draw `text` with its baseline start at (x, y) points: Latin runs as `font` text, other
    /// runs as pictures. The current fill colour paints both.
    pub fn show(&mut self, out: &mut String, font: &str, size: f64, x: f64, y: f64, text: &str) {
        self.show_runs(out, font, size, x, y, &runs(text));
    }

    /// `show` for a line already split into runs (for example a shortened line).
    pub fn show_runs(
        &mut self,
        out: &mut String,
        font: &str,
        size: f64,
        x: f64,
        y: f64,
        line: &[Run],
    ) {
        self.show_runs_with(out, font, size, x, y, line, &helvetica_ems);
    }

    /// `show_runs` for a font other than Helvetica: `latin_ems` gives the width of its Latin
    /// text, so a picture after Latin text starts where that text ends (int15, C15-16:
    /// [`courier_ems`] for the spec sheet).
    #[allow(clippy::too_many_arguments)]
    pub fn show_runs_with(
        &mut self,
        out: &mut String,
        font: &str,
        size: f64,
        x: f64,
        y: f64,
        line: &[Run],
        latin_ems: &dyn Fn(&str) -> f64,
    ) {
        let mut x = x;
        for run in line {
            match run {
                Run::Latin(t) => {
                    if !t.trim().is_empty() {
                        let _ = writeln!(
                            out,
                            "BT {font} {size:.3} Tf {x:.3} {y:.3} Td ({}) Tj ET",
                            escape(t)
                        );
                    }
                    x += latin_ems(t) * size;
                }
                Run::Picture(t) => match self.image(t) {
                    Some(i) => {
                        let im = &self.used[i];
                        let k = size / im.em;
                        let _ = writeln!(
                            out,
                            "q {:.3} 0 0 {:.3} {:.3} {:.3} cm /BTx{i} Do Q",
                            f64::from(im.width) * k,
                            f64::from(im.height) * k,
                            x - im.left * k,
                            y - (f64::from(im.height) - im.ascent) * k
                        );
                        x += im.advance * k;
                    }
                    None => {
                        let shown = code_points(t);
                        let _ = writeln!(
                            out,
                            "BT {font} {size:.3} Tf {x:.3} {y:.3} Td ({}) Tj ET",
                            escape(&shown)
                        );
                        x += latin_ems(&shown) * size;
                    }
                },
            }
        }
    }

    /// Number of pictures this document uses.
    pub fn len(&self) -> usize {
        self.used.len()
    }

    pub fn is_empty(&self) -> bool {
        self.used.is_empty()
    }

    /// `/XObject << /BTx0 n 0 R ... >>` for pictures stored as objects `first`, `first + 1`, …
    /// (empty text when the document uses no picture).
    pub fn xobjects(&self, first: usize) -> String {
        if self.used.is_empty() {
            return String::new();
        }
        let mut out = String::from("/XObject <<");
        for i in 0..self.used.len() {
            let _ = write!(out, " /BTx{i} {} 0 R", first + i);
        }
        out.push_str(" >>");
        out
    }

    /// The picture objects (image masks painted in the fill colour), in `xobjects` order.
    pub fn objects(&self) -> Vec<Vec<u8>> {
        self.used
            .iter()
            .map(|im| {
                let mut o = format!(
                    "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ImageMask true /BitsPerComponent 1 /Decode [1 0] /Interpolate true /Length {} >>\nstream\n",
                    im.width,
                    im.height,
                    im.bits.len()
                )
                .into_bytes();
                o.extend_from_slice(&im.bits);
                o.extend_from_slice(b"\nendstream");
                o
            })
            .collect()
    }
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(text: &str) -> TextImage {
        // 16 x 2 pixels: one ink row, one empty row.
        TextImage {
            text: text.into(),
            width: 16,
            height: 2,
            ascent: 1.5,
            left: 0.0,
            em: 2.0,
            advance: 16.0,
            bits: "//8AAA==".into(),
        }
    }

    #[test]
    fn latin_words_stay_text_and_names_become_pictures() {
        assert_eq!(
            runs("Colour: Navy"),
            vec![Run::Latin("Colour: Navy".into())]
        );
        assert_eq!(
            runs("Colour: नीला"),
            vec![Run::Latin("Colour: ".into()), Run::Picture("नीला".into())]
        );
        // Two Arabic words stay one picture (right-to-left order); marks between names stay text.
        assert_eq!(
            runs("Shade: أزرق داكن / 染缸-3 / A"),
            vec![
                Run::Latin("Shade: ".into()),
                Run::Picture("أزرق داكن".into()),
                Run::Latin(" / ".into()),
                Run::Picture("染缸-3".into()),
                Run::Latin(" / A".into()),
            ]
        );
        assert!(is_latin("Ø é « » – € Œ"));
        assert!(!is_latin("PO-٢٠٢٦"));
    }

    #[test]
    fn no_question_marks_without_pictures_and_words_are_reported() {
        begin(&[]).unwrap();
        let mut t = PdfText::new();
        let mut out = String::new();
        t.show(&mut out, "/F1", 9.0, 10.0, 20.0, "Colour: नीला");
        assert!(!out.contains('?'), "{out}");
        assert!(out.contains("U+0928"), "{out}");
        assert_eq!(end(), vec!["नीला".to_string()]);
        assert!(t.is_empty());
    }

    #[test]
    fn pictures_are_placed_and_embedded_once() {
        let (out, needed) = with_images(&[picture("नीला")], || {
            let mut t = PdfText::new();
            let mut out = String::new();
            t.show(&mut out, "/F1", 10.0, 0.0, 100.0, "नीला and नीला");
            assert_eq!(t.len(), 1);
            assert_eq!(t.xobjects(7), "/XObject << /BTx0 7 0 R >>");
            let objects = t.objects();
            assert!(String::from_utf8_lossy(&objects[0]).contains("/ImageMask true"));
            assert_eq!(
                &objects[0][objects[0].len() - 4 - 10..objects[0].len() - 10],
                &[0xFF, 0xFF, 0, 0]
            );
            // Width 16 px at 2 px per em and 10 pt = 80 pt wide, 10 pt high, baseline 2.5 pt up.
            assert!(t.width_ems("नीला", helvetica_ems) == 8.0);
            out
        })
        .unwrap();
        assert!(needed.is_empty());
        assert!(
            out.contains("q 80.000 0 0 10.000 0.000 97.500 cm /BTx0 Do Q"),
            "{out}"
        );
        assert_eq!(out.matches("/BTx0 Do").count(), 2);
        assert!(out.contains("( and )"), "{out}");
    }

    #[test]
    fn bad_pictures_are_refused() {
        let mut p = picture("x");
        p.height = 3;
        assert!(begin(&[p]).is_err());
        assert!(begin_json("[{").is_err());
        assert!(begin_json("").is_ok());
        assert!(end().is_empty());
    }

    #[test]
    fn escape_uses_winansi_octal() {
        assert_eq!(escape("Ø (a)\\"), "\\330 \\(a\\)\\\\");
        assert_eq!(escape("蓝"), "U+84DD");
        assert!((helvetica_ems("Wi") - (0.944 + 0.222)).abs() < 1e-9);
    }
}
