//! Small JSON adapter shared by CLI and WASM. No filesystem or network access.
use crate::{
    floor::{Actuals, FloorState, LayStatus},
    intake::{self, Kind, Mapping},
    sheets,
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Every mutation takes a snapshot and returns a new, validated snapshot.
#[derive(Debug, Deserialize)]
pub struct Request {
    /// Operation name documented in the floor README.
    pub op: String,
    /// Complete accepted floor snapshot.
    #[serde(default)]
    pub state: FloorState,
    /// Operation-specific request or response data.
    #[serde(default)]
    pub data: Value,
}
/// Download bytes are passed to the existing browser/native save adapter.
#[derive(Debug, Serialize)]
pub struct Download {
    /// Suggested download filename; contains no filesystem path.
    pub name: String,
    /// Media type for the exported bytes.
    pub mime: String,
    /// Raw file contents.
    pub bytes: Vec<u8>,
}
/// Successful result. The client saves state only after this response exists.
#[derive(Debug, Serialize)]
pub struct Response {
    /// Complete accepted floor snapshot.
    pub state: FloorState,
    /// Operation-specific request or response data.
    pub data: Value,
    /// Optional exported file returned with a successful operation.
    pub download: Option<Download>,
}
#[derive(Deserialize)]
struct Import {
    kind: Kind,
    format: String,
    bytes: Vec<u8>,
    #[serde(default)]
    mapping: Mapping,
}
#[derive(Deserialize)]
struct Transition {
    id: String,
    status: LayStatus,
    actuals: Option<Actuals>,
    date: String,
    operator: String,
    #[serde(default)]
    note: String,
}
/// C14-69: "L-004-PO-24117-bundle-tickets.pdf". Letters and digits of any script stay; other
/// characters become "-".
fn file_name(lay: &str, order: &str, what: &str) -> String {
    let clean = |s: &str| {
        let mut out = String::new();
        for c in s.chars() {
            if c.is_alphanumeric() || c == '_' {
                out.push(c);
            } else if !out.ends_with('-') {
                out.push('-');
            }
        }
        out.trim_matches('-').chars().take(40).collect::<String>()
    };
    let (lay, order) = (clean(lay), clean(order));
    let mut parts: Vec<String> = vec![];
    if !lay.is_empty() {
        parts.push(lay.clone());
    }
    if !order.is_empty() && !lay.contains(&order) {
        parts.push(order);
    }
    parts.push(what.to_string());
    parts.join("-")
}
/// C14-69: a UTF-8 byte-order mark so Excel opens names in any script correctly.
fn with_bom(bytes: Vec<u8>) -> Vec<u8> {
    let mut out = b"\xEF\xBB\xBF".to_vec();
    out.extend(bytes);
    out
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .with_context(|| format!("{key} is required."))
}

/// Execute a typed operation with independent validation before and after mutation.
pub fn execute(r: Request) -> Result<Response> {
    let mut s = r.state;
    s.validate()?;
    let v = r.data;
    let mut data = Value::Null;
    let mut download = None;
    match r.op.as_str() {
        "validate" => {}
        "sync_register" => {
            let register: beta_marker_roll::RollRegister = serde_json::from_value(v)?;
            register.validate()?;
            for roll in &register.rolls {
                if let Some(old) = s.register.rolls.iter_mut().find(|old| old.id == roll.id) {
                    let reserved = s.lays.iter().any(|l| {
                        l.spread
                            .rolls
                            .iter()
                            .any(|r| r.opened && r.roll_id == roll.id)
                    });
                    anyhow::ensure!(
                        !reserved || old == roll,
                        "Reserved roll {} cannot change. Keep its saved measurements.",
                        roll.id
                    );
                    *old = roll.clone();
                } else {
                    s.register.rolls.push(roll.clone());
                }
            }
        }
        "import" => {
            let i: Import = serde_json::from_value(v)?;
            let p = intake::preview(&i.bytes, &i.format, i.kind, &i.mapping)?;
            let added = s.import(&p)?;
            data = json!({"added":added});
        }
        "template" => {
            let kind: Kind = text(&v, "kind")?.parse()?;
            let format = text(&v, "format")?;
            download = Some(Download {
                name: format!("beta-{}-v1.{format}", text(&v, "kind")?),
                mime: if format == "xlsx" {
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                } else {
                    "text/csv;charset=utf-8"
                }
                .into(),
                bytes: intake::template(kind, format)?,
            });
        }
        "quantities" => {
            let job = serde_json::from_value(v.get("job").context("job is required.")?.clone())?;
            data = json!(s.quantities(
                text(&v, "order")?,
                text(&v, "style")?,
                text(&v, "colour")?,
                &job
            )?);
        }
        "prepare" => {
            s.prepare(serde_json::from_value(v)?)?;
        }
        "advance" => {
            let t: Transition = serde_json::from_value(v)?;
            s.advance(&t.id, t.status, t.actuals, &t.date, &t.operator, &t.note)?;
        }
        "dashboard" => {
            data = json!(s.dashboard(text(&v, "date")?)?);
        }
        "issue" => {
            data = json!({"added":s.issue(text(&v,"payload")?,text(&v,"event_id")?,text(&v,"date")?,text(&v,"line")?,text(&v,"operator")?)?});
        }
        "damage" => {
            let n = v
                .get("bundle")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .context("Bundle number is required.")?;
            s.damage(
                text(&v, "lay")?,
                text(&v, "id")?,
                n,
                serde_json::from_value(v.get("piece").context("Piece is required.")?.clone())?,
                text(&v, "reason")?,
            )?;
        }
        // fix14a (C14-10): a whole lost bundle in one record set; a mistaken record taken back.
        "damage_bundle" => {
            let n = v
                .get("bundle")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .context("Bundle number is required.")?;
            let added =
                s.damage_bundle(text(&v, "lay")?, text(&v, "id")?, n, text(&v, "reason")?)?;
            data = json!({"added": added});
        }
        "void_damage" => {
            anyhow::ensure!(
                text(&v, "reason")?.trim().chars().count() >= 3,
                "Write why the record is taken back (3 characters or more)."
            );
            let reopened = s.void_damage(text(&v, "lay")?, text(&v, "id")?)?;
            data = json!({"reopened": reopened});
        }
        "schedule" => {
            s.schedule(text(&v, "lay")?, text(&v, "batch")?)?;
        }
        "recut_advance" => {
            let l = s
                .lays
                .iter_mut()
                .find(|l| Some(l.id.as_str()) == v.get("lay").and_then(Value::as_str))
                .context("Unknown lay.")?;
            let d = l
                .damage
                .iter_mut()
                .find(|d| Some(d.id.as_str()) == v.get("id").and_then(Value::as_str))
                .context("Unknown damage record.")?;
            d.advance(serde_json::from_value(
                v.get("status").context("status is required.")?.clone(),
            )?)?;
        }
        "export" => {
            let kind = text(&v, "kind")?;
            // C14-29: pictures of names in other scripts, made by the app for this export.
            let pictures: Vec<beta_marker_core::pdf_text::TextImage> = match v.get("text_images") {
                Some(list) if !list.is_null() => serde_json::from_value(list.clone())?,
                _ => vec![],
            };
            beta_marker_core::pdf_text::begin(&pictures).map_err(anyhow::Error::msg)?;
            // C14-66: the style as the job database names it, printed on tickets and stickers.
            let style_label = v.get("style_label").and_then(Value::as_str);
            // C14-65: tickets and stickers on A4 (default) or US Letter.
            let paper = match v.get("paper").and_then(Value::as_str).unwrap_or("a4") {
                "letter" => crate::tickets::TicketPaper::Letter,
                "label100x50" => crate::tickets::TicketPaper::Label100x50,
                _ => crate::tickets::TicketPaper::A4,
            };
            let (name, mime, bytes): (String, &str, Vec<u8>) = match kind {
                "wip" => (
                    "beta-time-wip-v1.csv".into(),
                    "text/csv;charset=utf-8",
                    sheets::wip_csv(&s)?,
                ),
                "consumption" => (
                    "beta-consumption-v1.csv".into(),
                    "text/csv;charset=utf-8",
                    with_bom(sheets::consumption_csv(&s)?),
                ),
                "backup" => (
                    "beta-floor-v1.json".into(),
                    "application/json",
                    serde_json::to_vec_pretty(&s)?,
                ),
                _ => {
                    let l = s
                        .lays
                        .iter()
                        .find(|l| Some(l.id.as_str()) == v.get("lay").and_then(Value::as_str))
                        .context("Choose a saved floor lay.")?;
                    // C14-69: release files name the lay and the order.
                    let named = |what: &str| file_name(&l.id, &l.order, what);
                    match kind {
                        // fix16a (C16-04): the style, marker and fabric names from the job database.
                        "lay_sheet" => (
                            named("lay-sheet.html"),
                            "text/html;charset=utf-8",
                            sheets::lay_html_with(
                                l,
                                &v.get("context")
                                    .filter(|c| c.is_object())
                                    .map(|c| serde_json::from_value(c.clone()))
                                    .transpose()?
                                    .unwrap_or_default(),
                            )?,
                        ),
                        "machine_csv" => (
                            named("spreader-v1.csv"),
                            "text/csv;charset=utf-8",
                            sheets::machine_csv(l)?,
                        ),
                        "machine_json" => (
                            named("spreader-v1.json"),
                            "application/json",
                            serde_json::to_vec_pretty(&sheets::machine(l)?)?,
                        ),
                        "sticker_order" => (
                            named("sticker-order.csv"),
                            "text/csv;charset=utf-8",
                            with_bom(sheets::stickers_csv(l)?),
                        ),
                        "tickets" => (
                            named("bundle-tickets.pdf"),
                            "application/pdf",
                            // fix16a (C16-06): folded and tube tickets say passes and plies.
                            crate::tickets::ticket_pdf_layered(
                                &l.bundles,
                                paper,
                                style_label,
                                sheets::layers(l),
                            )?,
                        ),
                        "stickers" => (
                            named("piece-stickers.pdf"),
                            "application/pdf",
                            crate::tickets::sticker_pdf_layered(
                                &l.bundles,
                                paper,
                                style_label,
                                sheets::layers(l),
                            )?,
                        ),
                        "recuts" => (
                            named("recut-jobs.json"),
                            "application/json",
                            serde_json::to_vec_pretty(&json!({"jobs":l.recuts,"ledger":l.damage}))?,
                        ),
                        _ => bail!("Unknown export kind."),
                    }
                }
            };
            data = json!({ "text_needed": beta_marker_core::pdf_text::end() });
            download = Some(Download {
                name,
                mime: mime.into(),
                bytes,
            });
        }
        _ => bail!("Unknown floor operation."),
    }
    s.validate()?;
    Ok(Response {
        state: s,
        data,
        download,
    })
}
