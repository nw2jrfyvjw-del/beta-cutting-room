//! Reviewed import of historical production from old floor or project backups.
//!
//! Preview maps old purchase orders, styles, fabric groups, lays and bundles to
//! job-database records without changing the project. Commit repeats the same
//! preview, refuses unresolved choices and adds every record in one transaction.
//! The original backup is kept unchanged in `Project::imports`. Records use IDs
//! from the source, so importing the same production twice never adds it twice.
//! A garment is counted only when every part of its kit is present. Physical
//! part quantities are never summed as garments.
use crate::revisions::hash_value;
use crate::*;
use anyhow::{Context, Result, bail, ensure};
use beta_marker_floor::floor::{FloorLay, FloorState, LayStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Reviewer choices. Every key is the text shown in the preview.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Mapping {
    /// Old PO number -> existing order ID, "new" or "skip".
    #[serde(default)]
    pub orders: BTreeMap<String, String>,
    /// Old style text -> existing style ID, "new" or "skip".
    #[serde(default)]
    pub styles: BTreeMap<String, String>,
    /// Old lay or record ID -> "skip", or "add" to keep a suspected duplicate.
    #[serde(default)]
    pub lays: BTreeMap<String, String>,
    /// Fabric facts for new orders that the backup does not contain.
    #[serde(default)]
    pub fabric: Option<NewFabric>,
    /// The reviewer accepts that incomplete or unclear kits stay history only.
    #[serde(default)]
    pub accept_uncounted_kits: bool,
}
/// Fabric for new orders. Width and lay type come from the lays when present.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewFabric {
    #[serde(default)]
    pub name: String,
    pub gsm: f64,
    #[serde(default)]
    pub price: f64,
    #[serde(default = "per_m")]
    pub price_unit: PriceUnit,
    #[serde(default)]
    pub width_mm: Option<f64>,
    #[serde(default)]
    pub lay_type: Option<LayType>,
}
fn per_m() -> PriceUnit {
    PriceUnit::PerM
}
/// One row of the review table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    /// style, order, lay, roll, record or file.
    pub kind: String,
    /// The old value (PO, style text, lay ID).
    pub source: String,
    /// The job-database record it maps to, if any.
    pub target: Option<String>,
    /// add, link, already, skip, review or conflict.
    pub action: String,
    pub message: String,
    /// Allowed choices for review rows.
    #[serde(default)]
    pub choices: Vec<String>,
}
/// Garment kits of one lay and size.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KitRow {
    pub lay: String,
    pub size: String,
    /// Kits with every part present: counted as garments.
    pub complete: u32,
    /// Kits with a missing or damaged part: history only.
    pub incomplete: u32,
    /// Kits whose identity cannot be trusted: history only.
    pub unclear: u32,
    /// Complete kits fully issued to sewing.
    pub issued: u32,
    /// Physical parts in the old bundles. These are not garments.
    pub physical_parts: u32,
    pub notes: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preview {
    /// Pass this to commit. It changes when the project or the choices change.
    pub key: String,
    pub fingerprint: String,
    /// floor_backup or project_backup.
    pub source_kind: String,
    pub file_name: String,
    /// Set when this exact file was imported before; commit then changes nothing.
    pub already_imported: Option<Value>,
    pub can_commit: bool,
    /// Plain reasons the commit is blocked.
    pub blocking: Vec<String>,
    pub items: Vec<Item>,
    pub kits: Vec<KitRow>,
    /// New records by kind, garments counted, physical parts seen.
    pub counts: Value,
    #[serde(skip)]
    records: Vec<Record>,
    #[serde(skip)]
    extra_basis: BTreeMap<String, PatternBasis>,
    #[serde(skip)]
    extra_stale: BTreeMap<String, StaleMark>,
}
fn record(id: String, status: &str, entity: Entity) -> Record {
    crate::sample::record(id, status, entity)
}
fn same(a: &Record, b: &Record) -> bool {
    a.status == b.status
        && a.entity.kind() == b.entity.kind()
        && crate::guard::same_import_entity(&a.entity, &b.entity)
}
struct Builder<'a> {
    p: &'a Project,
    items: Vec<Item>,
    blocking: Vec<String>,
    records: BTreeMap<String, Record>,
    already: BTreeSet<String>,
}
impl Builder<'_> {
    fn item(
        &mut self,
        kind: &str,
        source: &str,
        target: Option<&str>,
        action: &str,
        message: String,
        choices: Vec<String>,
    ) {
        if matches!(action, "review" | "conflict") {
            self.blocking.push(format!("{source}: {message}"));
        }
        self.items.push(Item {
            kind: kind.into(),
            source: source.into(),
            target: target.map(String::from),
            action: action.into(),
            message,
            choices,
        });
    }
    /// Add a record unless the same record is already there. Returns false on conflict.
    fn add(&mut self, r: Record) -> bool {
        if let Some(old) = self.p.records.get(&r.id) {
            if same(old, &r) {
                self.already.insert(r.id.clone());
                return true;
            }
            return false;
        }
        if let Some(old) = self.records.get(&r.id) {
            return same(old, &r);
        }
        self.records.insert(r.id.clone(), r);
        true
    }
    fn has(&self, id: &str) -> bool {
        self.p.records.contains_key(id) || self.records.contains_key(id)
    }
    fn get(&self, id: &str) -> Option<&Record> {
        self.records.get(id).or_else(|| self.p.records.get(id))
    }
}
fn clean(s: &str) -> String {
    s.trim().to_string()
}
fn layout_type(job: &beta_marker_core::Job) -> LayType {
    match job.fabric.layout {
        beta_marker_core::Layout::Open => LayType::Open,
        beta_marker_core::Layout::Folded => LayType::Folded,
        beta_marker_core::Layout::Tubular => LayType::Tube,
    }
}
/// Read a floor backup: a FloorState, or an object holding it under `state` or `floor`.
fn floor_state(source: &Value) -> Option<Result<FloorState>> {
    let v = if source.get("lays").is_some() && source.get("register").is_some() {
        source
    } else {
        source
            .get("state")
            .or_else(|| source.get("floor"))
            .filter(|s| s.get("lays").is_some())?
    };
    Some((|| {
        let s: FloorState =
            serde_json::from_value(v.clone()).context("This floor backup cannot be read")?;
        // fix14b (C14-16): a readable file with one wrong value is not "damaged": say which value.
        s.validate()
            .context("This floor backup has a value BETA cannot use")?;
        Ok(s)
    })())
}
/// fix14b (C14-16): a roll width that BETA 0.8 kept ten times too large. 0.8 asked for the
/// usable width in centimetres and stored it as millimetres; a width typed in millimetres
/// (1550 for 155 cm) became 15500 mm, which 1.0 refuses (no fabric is wider than 5 m).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WidthRepair {
    pub roll: String,
    pub width_mm: f64,
    pub suggested_mm: f64,
}
/// Widths above 5 m whose tenth is a normal width (30 cm to 5 m) are such 0.8 values.
fn tenfold(w: f64) -> Option<f64> {
    (w > 5000.0 && w <= 50_000.0 && w / 10.0 >= 300.0).then(|| (w / 10.0 * 10.0).round() / 10.0)
}
/// Find (and with `apply`, correct) 0.8 widths anywhere in a file: rolls of a floor backup, of
/// a project file's browser entries (stored as JSON text) and of a job database. One entry per
/// roll.
pub fn legacy_widths(v: &mut Value, apply: bool) -> Vec<WidthRepair> {
    /// Returns true when it found such a width below `v`.
    fn walk(v: &mut Value, apply: bool, out: &mut Vec<WidthRepair>) -> bool {
        match v {
            Value::Object(o) => {
                let mut found = false;
                if let Some(w) = o.get("usable_width_mm").and_then(Value::as_f64)
                    && let Some(fixed) = tenfold(w)
                {
                    found = true;
                    let roll = o
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("a roll")
                        .to_string();
                    if !out.iter().any(|r| r.roll == roll) {
                        out.push(WidthRepair {
                            roll,
                            width_mm: w,
                            suggested_mm: fixed,
                        });
                    }
                    if apply {
                        o.insert("usable_width_mm".into(), json!(fixed));
                    }
                }
                for x in o.values_mut() {
                    found |= walk(x, apply, out);
                }
                found
            }
            Value::Array(items) => items
                .iter_mut()
                .fold(false, |found, x| walk(x, apply, out) | found),
            // Browser entries of a project file hold JSON as text.
            Value::String(text)
                if text.contains("usable_width_mm")
                    && (text.starts_with('{') || text.starts_with('[')) =>
            {
                let Ok(mut inner) = serde_json::from_str::<Value>(text) else {
                    return false;
                };
                let found = walk(&mut inner, apply, out);
                if apply
                    && found
                    && let Ok(t) = serde_json::to_string(&inner)
                {
                    *text = t;
                }
                found
            }
            _ => false,
        }
    }
    let mut out = Vec::new();
    walk(v, apply, &mut out);
    out
}

/// The part of a backup file that holds production history (C13-14). A project file from
/// File > Save project file holds the job database under `job_database` (or, from before the
/// job database, the floor records under `local["beta-floor-v1"]`); the rest of it is
/// browser work (style drafts, settings) and is not history.
pub fn importable(source: &Value) -> Result<Value> {
    let format = source.get("format").and_then(Value::as_str).unwrap_or("");
    if !format.starts_with("beta-cutting-room.backup/") {
        return Ok(source.clone());
    }
    if let Some(db) = source.get("job_database").filter(|v| v.is_object()) {
        return Ok(db.clone());
    }
    if let Some(text) = source
        .get("local")
        .and_then(|l| l.get("beta-floor-v1"))
        .and_then(Value::as_str)
    {
        return serde_json::from_str(text)
            .context("The floor records in this project file cannot be read");
    }
    bail!(
        "This project file has no job database and no floor records, so it has no production history to import."
    )
}
pub fn preview(p: &Project, source: &Value, mapping: &Mapping, file_name: &str) -> Result<Preview> {
    let inner = importable(source)?;
    let source = &inner;
    let fingerprint = hash_value(source);
    let already_imported = p.imports.iter().find(|b| b.fingerprint == fingerprint).map(|b| {
        json!({"batch": b.id, "at": b.at, "user": b.user, "file_name": b.file_name, "records": b.record_ids.len()})
    });
    let mut b = Builder {
        p,
        items: vec![],
        blocking: vec![],
        records: BTreeMap::new(),
        already: BTreeSet::new(),
    };
    let mut kits = vec![];
    // A job database first: it can also hold a floor ledger, which must not make it look like
    // an old floor backup (C13-14).
    let (kind, extra_basis, extra_stale) = if source.get("records").is_some()
        && source.get("schema_version").is_some()
    {
        let (basis, stale) = project(&mut b, source, mapping)?;
        ("project_backup", basis, stale)
    } else if let Some(state) = floor_state(source) {
        floor(&mut b, &state?, mapping, &mut kits)?;
        ("floor_backup", BTreeMap::new(), BTreeMap::new())
    } else {
        bail!(
            "This file is not a BETA backup. Choose a project file (File > Save project file), a job database (.betajob) or an old floor records backup."
        );
    };
    let uncounted: u32 = kits.iter().map(|k| k.incomplete + k.unclear).sum();
    if uncounted > 0 && !mapping.accept_uncounted_kits {
        b.blocking.push(format!(
            "{uncounted} garment kits are incomplete or unclear. They are kept as history and not counted. Confirm this to import."
        ));
    }
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    for r in b.records.values() {
        *by_kind.entry(r.entity.kind()).or_default() += 1;
    }
    let garments: u32 = kits.iter().map(|k| k.complete).sum();
    let counts = json!({
        "new": by_kind,
        "already": b.already.len(),
        "garments": garments,
        "issued_garments": kits.iter().map(|k| k.issued).sum::<u32>(),
        "uncounted_kits": uncounted,
        "physical_parts": kits.iter().map(|k| k.physical_parts).sum::<u32>(),
    });
    if already_imported.is_some() {
        b.blocking.clear();
    }
    let key = hash_value(&json!({
        "fingerprint": fingerprint, "mapping": mapping, "revision": p.revision,
        "records": b.records.keys().collect::<Vec<_>>(),
    }));
    Ok(Preview {
        key,
        fingerprint,
        source_kind: kind.into(),
        file_name: file_name.into(),
        can_commit: b.blocking.is_empty() && already_imported.is_none() && !b.records.is_empty(),
        already_imported,
        blocking: b.blocking,
        items: b.items,
        kits,
        counts,
        records: b.records.into_values().collect(),
        extra_basis,
        extra_stale,
    })
}
/// Style of each legacy style text: existing ID, new legacy record or unresolved.
fn resolve_style(
    b: &mut Builder,
    text: &str,
    mapping: &Mapping,
    pieces: Option<(Vec<String>, Vec<String>)>,
) -> Option<String> {
    if let Some(choice) = mapping.styles.get(text) {
        match choice.as_str() {
            "skip" => {
                b.item(
                    "style",
                    text,
                    None,
                    "skip",
                    "Skipped. Its orders and lays stay in the original backup only.".into(),
                    vec![],
                );
                return None;
            }
            "new" => {}
            id => {
                if b.p
                    .records
                    .get(id)
                    .is_some_and(|r| r.entity.kind() == "style")
                {
                    b.item(
                        "style",
                        text,
                        Some(id),
                        "link",
                        "Linked to the chosen style.".into(),
                        vec![],
                    );
                    return Some(id.into());
                }
                b.item(
                    "style",
                    text,
                    None,
                    "review",
                    format!("Style {id} does not exist."),
                    vec![],
                );
                return None;
            }
        }
    }
    let lower = text.to_lowercase();
    let candidates: Vec<&Record> =
        b.p.records
            .values()
            .filter(|r| match &r.entity {
                Entity::Style { name, .. } => {
                    let n = name.to_lowercase();
                    r.id == text || n == lower || n.starts_with(&format!("{lower} "))
                }
                _ => false,
            })
            .collect();
    let forced_new = mapping.styles.get(text).is_some_and(|c| c == "new");
    if !forced_new && candidates.len() == 1 {
        let id = candidates[0].id.clone();
        b.item(
            "style",
            text,
            Some(&id),
            "link",
            "Matched an existing style by its number.".into(),
            vec![],
        );
        return Some(id);
    }
    if !forced_new && candidates.len() > 1 {
        b.item(
            "style",
            text,
            None,
            "review",
            "More than one style matches. Choose one.".into(),
            candidates
                .iter()
                .map(|r| r.id.clone())
                .chain(["new".into(), "skip".into()])
                .collect(),
        );
        return None;
    }
    let Some((piece_ids, sizes)) = pieces.filter(|(p, _)| !p.is_empty()) else {
        b.item(
            "style",
            text,
            None,
            "review",
            "No pattern pieces for this style in the backup. Choose an existing style or skip it."
                .into(),
            b.p.records
                .values()
                .filter(|r| r.entity.kind() == "style")
                .map(|r| r.id.clone())
                .chain(["skip".into()])
                .collect(),
        );
        return None;
    };
    let id = format!("legacy-style:{text}");
    let r = record(
        id.clone(),
        "draft",
        Entity::Style {
            name: text.into(),
            style_file: json!({"format":"beta-marker.legacy-style/v1","note":"Made from an old floor backup. Link a real pattern before new production."}),
            piece_ids,
            size_chart: json!({"sizes": sizes}),
        },
    );
    if b.add(r) {
        b.item(
            "style",
            text,
            Some(&id),
            if b.already.contains(&id) {
                "already"
            } else {
                "add"
            },
            "New draft style made from the pieces in the old lays.".into(),
            vec![],
        );
        Some(id)
    } else {
        b.item(
            "style",
            text,
            Some(&id),
            "conflict",
            format!("{id} already exists with different content."),
            vec!["skip".into()],
        );
        None
    }
}
fn floor(b: &mut Builder, s: &FloorState, mapping: &Mapping, kits: &mut Vec<KitRow>) -> Result<()> {
    // Old order lines by PO.
    let mut lines: BTreeMap<String, Vec<&beta_marker_floor::intake::OrderLine>> = BTreeMap::new();
    for l in &s.orders {
        lines.entry(clean(&l.purchase_order)).or_default().push(l);
    }
    // Lays by PO. A lay may carry the PO or an order record ID.
    let mut lays_by_po: BTreeMap<String, Vec<&FloorLay>> = BTreeMap::new();
    for l in &s.lays {
        lays_by_po.entry(clean(&l.order)).or_default().push(l);
    }
    // Styles: from order lines; pieces from the lays of those POs.
    let mut style_texts: BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> = BTreeMap::new();
    for (po, ls) in &lines {
        for l in ls {
            let e = style_texts.entry(clean(&l.style)).or_default();
            e.1.insert(l.size.clone());
            let single_style = ls.iter().all(|x| clean(&x.style) == clean(&l.style));
            if single_style {
                for lay in lays_by_po.get(po).into_iter().flatten() {
                    e.0.extend(lay.job.pieces.iter().map(|p| p.id.clone()));
                }
            }
        }
    }
    let mut styles: BTreeMap<String, Option<String>> = BTreeMap::new();
    for (text, (pieces, sizes)) in &style_texts {
        let id = resolve_style(
            b,
            text,
            mapping,
            Some((
                pieces.iter().cloned().collect(),
                sizes.iter().cloned().collect(),
            )),
        );
        styles.insert(text.clone(), id);
    }
    // Orders: one per PO and style.
    let mut orders: BTreeMap<String, Option<String>> = BTreeMap::new();
    let pos: BTreeSet<String> = lines.keys().chain(lays_by_po.keys()).cloned().collect();
    for po in &pos {
        let order = resolve_order(
            b,
            po,
            lines.get(po).map(Vec::as_slice).unwrap_or(&[]),
            lays_by_po.get(po).map(Vec::as_slice).unwrap_or(&[]),
            &styles,
            mapping,
        )?;
        orders.insert(po.clone(), order);
    }
    // Lays, markers, rolls and garment kits.
    for l in &s.lays {
        let source = format!("{} / {}", l.order, l.id);
        if mapping.lays.get(&l.id).is_some_and(|c| c == "skip") {
            b.item(
                "lay",
                &source,
                None,
                "skip",
                "Skipped. It stays in the original backup only.".into(),
                vec![],
            );
            continue;
        }
        if b.p.floor_links.contains_key(&l.id) {
            b.item(
                "lay",
                &source,
                b.p.floor_links.get(&l.id).map(String::as_str),
                "already",
                "Already in the job database as a linked floor lay.".into(),
                vec![],
            );
            continue;
        }
        let Some(Some(order_id)) = orders.get(&clean(&l.order)) else {
            b.item(
                "lay",
                &source,
                None,
                "skip",
                "Its order is not imported. The lay stays in the original backup.".into(),
                vec![],
            );
            continue;
        };
        lay(b, s, l, order_id, mapping, kits)?;
    }
    // fix14b (C14-59): say which rolls stay behind. Only rolls a lay used are imported (their
    // fabric and colour come from that lay); the others had no fabric or colour in old backups.
    for roll in &s.register.rolls {
        if !b.records.contains_key(&roll.id) && !b.p.records.contains_key(&roll.id) {
            b.item(
                "roll",
                &roll.id,
                None,
                "skip",
                "No lay in this backup used this roll, so its fabric and colour are not known and it is not imported. If it is still in the store, add it on the Rolls screen. It stays in the original file.".into(),
                vec![],
            );
        }
    }
    Ok(())
}
fn resolve_order(
    b: &mut Builder,
    po: &str,
    lines: &[&beta_marker_floor::intake::OrderLine],
    lays: &[&FloorLay],
    styles: &BTreeMap<String, Option<String>>,
    mapping: &Mapping,
) -> Result<Option<String>> {
    let choice = mapping.orders.get(po).map(String::as_str);
    if choice == Some("skip") {
        b.item(
            "order",
            po,
            None,
            "skip",
            "Skipped. Its lays stay in the original backup only.".into(),
            vec![],
        );
        return Ok(None);
    }
    // A lay made in a newer version may already name the order record.
    if lines.is_empty()
        && b.p
            .records
            .get(po)
            .is_some_and(|r| r.entity.kind() == "order")
    {
        b.item(
            "order",
            po,
            Some(po),
            "link",
            "The lays name this existing order.".into(),
            vec![],
        );
        return Ok(Some(po.into()));
    }
    if let Some(id) = choice.filter(|c| *c != "new") {
        if b.p
            .records
            .get(id)
            .is_some_and(|r| r.entity.kind() == "order")
        {
            b.item(
                "order",
                po,
                Some(id),
                "link",
                "Linked to the chosen order.".into(),
                vec![],
            );
            return Ok(Some(id.into()));
        }
        b.item(
            "order",
            po,
            None,
            "review",
            format!("Order {id} does not exist."),
            vec![],
        );
        return Ok(None);
    }
    let style_texts: BTreeSet<String> = lines.iter().map(|l| clean(&l.style)).collect();
    let existing: Vec<&Record> = b
        .p
        .records
        .values()
        .filter(|r| matches!(&r.entity, Entity::Order { po_number, .. } if clean(po_number) == po))
        .filter(|r| !r.id.starts_with("legacy-order:"))
        .collect();
    if choice != Some("new") && !existing.is_empty() {
        let mapped: Vec<_> = style_texts
            .iter()
            .filter_map(|s| styles.get(s).cloned().flatten())
            .collect();
        let fits: Vec<_> = existing
            .iter()
            .filter(|r| matches!(&r.entity, Entity::Order { style_id, .. } if mapped.is_empty() || mapped.contains(style_id)))
            .collect();
        if fits.len() == 1 && style_texts.len() <= 1 {
            let id = fits[0].id.clone();
            b.item(
                "order",
                po,
                Some(&id),
                "link",
                "Matched an existing order with the same PO and style. Its quantities are kept."
                    .into(),
                vec![],
            );
            return Ok(Some(id));
        }
        b.item(
            "order",
            po,
            None,
            "review",
            "An order with this PO already exists. Choose it, make a new order or skip.".into(),
            existing
                .iter()
                .map(|r| r.id.clone())
                .chain(["new".into(), "skip".into()])
                .collect(),
        );
        return Ok(None);
    }
    if lines.is_empty() {
        b.item(
            "order",
            po,
            None,
            "review",
            "The backup has lays for this PO but no order lines. Choose an existing order or skip."
                .into(),
            b.p.records
                .values()
                .filter(|r| r.entity.kind() == "order")
                .map(|r| r.id.clone())
                .chain(["skip".into()])
                .collect(),
        );
        return Ok(None);
    }
    if style_texts.len() != 1 {
        b.item("order", po, None, "review", format!("This PO has lines for {} styles ({}). A lay cannot show which style it cut. Map the PO to one order or skip it.", style_texts.len(), style_texts.iter().cloned().collect::<Vec<_>>().join(", ")), vec!["skip".into()]);
        return Ok(None);
    }
    let style_text = style_texts.iter().next().unwrap();
    let Some(Some(style_id)) = styles.get(style_text) else {
        b.item(
            "order",
            po,
            None,
            "skip",
            format!("Style {style_text} is not imported, so this order is not imported."),
            vec![],
        );
        return Ok(None);
    };
    let mut quantities: Vec<Quantity> = vec![];
    for l in lines {
        if quantities
            .iter()
            .any(|q| q.colour == l.colour && q.size == l.size)
        {
            b.item(
                "order",
                po,
                None,
                "review",
                format!(
                    "Two lines for {} {}. Fix the old order or skip it.",
                    l.colour, l.size
                ),
                vec!["skip".into()],
            );
            return Ok(None);
        }
        quantities.push(Quantity {
            colour: l.colour.clone(),
            size: l.size.clone(),
            quantity: l.quantity,
        });
    }
    // Fabric groups from the lays; facts the backup lacks come from the reviewer.
    let Some(fabric) = mapping
        .fabric
        .as_ref()
        .filter(|f| f.gsm.is_finite() && f.gsm > 0. && f.price.is_finite() && f.price >= 0.)
    else {
        b.item(
            "order",
            po,
            None,
            "review",
            "Enter the fabric GSM and price for new orders. Old floor backups do not store them."
                .into(),
            vec![],
        );
        return Ok(None);
    };
    let mut groups: Vec<FabricGroup> = vec![];
    for lay in lays {
        let (width, kind) = (lay.job.fabric.width, layout_type(&lay.job));
        let roll_width = lay
            .stock
            .rolls
            .iter()
            .map(|r| r.usable_width_mm)
            .fold(width, f64::max);
        if !groups
            .iter()
            .any(|g| g.lay_type == kind && g.width_mm + 1e-6 >= width)
        {
            let n = groups.len();
            groups.push(FabricGroup {
                id: if n == 0 {
                    "main".into()
                } else {
                    format!("main-{}", n + 1)
                },
                name: if fabric.name.trim().is_empty() {
                    "Main fabric (imported)".into()
                } else {
                    fabric.name.clone()
                },
                width_mm: roll_width,
                gsm: fabric.gsm,
                lay_type: kind,
                price: fabric.price,
                price_unit: fabric.price_unit.clone(),
            });
        }
    }
    if groups.is_empty() {
        match (fabric.width_mm, &fabric.lay_type) {
            (Some(w), Some(t)) if w.is_finite() && w > 0. => groups.push(FabricGroup {
                id: "main".into(),
                name: if fabric.name.trim().is_empty() {
                    "Main fabric (imported)".into()
                } else {
                    fabric.name.clone()
                },
                width_mm: w,
                gsm: fabric.gsm,
                lay_type: t.clone(),
                price: fabric.price,
                price_unit: fabric.price_unit.clone(),
            }),
            _ => {
                b.item(
                    "order",
                    po,
                    None,
                    "review",
                    "This order has no lays. Enter the fabric width and lay type for it.".into(),
                    vec!["skip".into()],
                );
                return Ok(None);
            }
        }
    }
    let first = lines[0];
    let mut notes = vec![];
    let due = if crate::engine::is_date(&first.due_date) {
        first.due_date.clone()
    } else if let Some(d) = lays.iter().map(|l| l.date.clone()).max() {
        notes.push(format!(
            "No delivery date in the backup; the last lay date {d} is used."
        ));
        d
    } else {
        b.item(
            "order",
            po,
            None,
            "review",
            "No delivery date and no lays. Fix the old order or skip it.".into(),
            vec!["skip".into()],
        );
        return Ok(None);
    };
    let id = format!("legacy-order:{po}:{style_text}");
    let r = record(
        id.clone(),
        if lays.is_empty() {
            "confirmed"
        } else {
            "in_production"
        },
        Entity::Order {
            po_number: po.into(),
            buyer_ref: (!first.buyer.trim().is_empty()).then(|| first.buyer.clone()),
            delivery_date: due,
            style_id: style_id.clone(),
            quantities,
            fabric_groups: groups,
        },
    );
    if !b.add(r) {
        b.item(
            "order",
            po,
            Some(&id),
            "conflict",
            format!("{id} already exists with different quantities or fabric."),
            vec!["skip".into()],
        );
        return Ok(None);
    }
    let action = if b.already.contains(&id) {
        "already"
    } else {
        "add"
    };
    notes.insert(
        0,
        if action == "already" {
            "Already imported.".into()
        } else {
            "New order from the old order lines.".into()
        },
    );
    b.item("order", po, Some(&id), action, notes.join(" "), vec![]);
    Ok(Some(id))
}
fn lay(
    b: &mut Builder,
    s: &FloorState,
    l: &FloorLay,
    order_id: &str,
    mapping: &Mapping,
    kits: &mut Vec<KitRow>,
) -> Result<()> {
    let source = format!("{} / {}", l.order, l.id);
    // fix14b (C14-59): an old lay keeps its own name (UP08-LAY4) when the project has no other
    // record of that name; otherwise it is `legacy:<order>:<lay>`.
    let own = l.id.trim();
    // Free, or added by an earlier history import (a re-saved backup then maps to the same IDs).
    let usable = |id: &str| {
        (!b.p.records.contains_key(id) && !b.records.contains_key(id))
            || b.p
                .imports
                .iter()
                .any(|batch| batch.record_ids.iter().any(|r| r == id))
    };
    let base =
        if !own.is_empty() && !own.contains(':') && usable(own) && usable(&format!("{own}:marker"))
        {
            own.to_string()
        } else {
            format!("legacy:{}:{}", clean(&l.order), l.id)
        };
    let order = b.get(order_id).context("Missing order")?.clone();
    let Entity::Order {
        quantities,
        fabric_groups,
        ..
    } = &order.entity
    else {
        bail!("Missing order")
    };
    let (width, kind) = (l.job.fabric.width, layout_type(&l.job));
    let Some(group) = fabric_groups
        .iter()
        .filter(|g| g.lay_type == kind && g.width_mm + 1e-6 >= width)
        .min_by(|a, c| a.width_mm.total_cmp(&c.width_mm))
    else {
        b.item("lay", &source, None, "review", format!("Order {order_id} has no {kind:?} fabric group at least {width:.0} mm wide. Skip this lay or fix the order."), vec!["skip".into()]);
        return Ok(());
    };
    let ratio: Ratio = l
        .job
        .order
        .as_ref()
        .map(|o| o.sizes.clone())
        .unwrap_or_default();
    if ratio.is_empty()
        || !ratio.keys().all(|size| {
            quantities
                .iter()
                .any(|q| &q.size == size && q.colour == l.colour)
        })
    {
        b.item("lay", &source, None, "review", format!("Colour {} or a size in this lay is not in order {order_id}. Skip this lay or fix the order.", l.colour), vec!["skip".into()]);
        return Ok(());
    }
    let passes = l.actuals.as_ref().map_or(
        l.spread.lays.first().map_or(0, |x| x.allocated_plies),
        |a| a.plies,
    );
    if passes == 0 {
        b.item(
            "lay",
            &source,
            None,
            "review",
            "No spread passes recorded.".into(),
            vec!["skip".into()],
        );
        return Ok(());
    }
    // Suspected duplicate: an existing lay of the same order and colour with the same layout and passes.
    if mapping.lays.get(&l.id).is_none_or(|c| c != "add") {
        let placements = serde_json::to_value(&l.marker.placements)?;
        let dup = b.p.records.values().find(|r| {
            let Entity::Lay {
                marker_id,
                colour,
                plies,
                ..
            } = &r.entity
            else {
                return false;
            };
            // Lays an earlier history import added are matched by ID above, not as suspects.
            let imported =
                b.p.imports
                    .iter()
                    .any(|batch| batch.record_ids.contains(&r.id));
            if r.id.starts_with("legacy:") || imported || colour != &l.colour {
                return false;
            }
            let Some(Entity::Marker {
                result,
                marker_order_id,
                ..
            }) = b.p.records.get(marker_id).map(|m| &m.entity)
            else {
                return false;
            };
            let Some(Entity::MarkerOrder {
                order_id: o,
                lay_type,
                ..
            }) = b.p.records.get(marker_order_id).map(|m| &m.entity)
            else {
                return false;
            };
            o == order_id
                && *plies / lay_type.layers() == passes
                && result["result"]["placements"] == placements
        });
        if let Some(d) = dup {
            b.item("lay", &source, Some(&d.id), "review", format!("Lay {} in this project has the same marker, colour and passes. It may be the same cloth. Choose skip, or add to keep both.", d.id), vec!["skip".into(), "add".into()]);
            return Ok(());
        }
    }
    // The marker must still pass today's independent checks.
    let result = json!({"job": l.job, "result": l.marker});
    let marker = Entity::Marker {
        name: format!("{} (history)", l.id),
        marker_order_id: format!("{base}:mo"),
        result,
        length_m: l.marker.length / 1000.,
        efficiency: l.marker.efficiency,
        version: 1,
    };
    let report = beta_marker_core::validate(&l.job, &l.marker);
    if !report.ok {
        b.item(
            "lay",
            &source,
            None,
            "review",
            format!(
                "Its marker fails today's checks: {}. Skip this lay.",
                report
                    .errors
                    .iter()
                    .map(|e| e.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            vec!["skip".into()],
        );
        return Ok(());
    }
    let status = match l.status {
        LayStatus::Planned => "spreading",
        LayStatus::Spread => "spread",
        LayStatus::Cut => "cut",
        LayStatus::Bundled => "bundled",
    };
    let mut ok = true;
    let mut new: Vec<Record> = vec![];
    let plan_id = format!("legacy-plan:{order_id}");
    if !b.has(&plan_id) {
        new.push(record(
            plan_id.clone(),
            "complete",
            Entity::CutPlan {
                order_id: order_id.into(),
                name: "Imported history".into(),
                legacy_v2: None,
            },
        ));
    }
    new.push(record(
        format!("{base}:mo"),
        "complete",
        Entity::MarkerOrder {
            order_id: order_id.into(),
            fabric_group_id: group.id.clone(),
            size_ratio: ratio.clone(),
            width_mm: width,
            lay_type: kind.clone(),
            rules: json!({}),
            quality_preset: "imported".into(),
        },
    ));
    new.push(record(format!("{base}:marker"), "approved", marker));
    let mut allocations = vec![];
    for r in l.spread.rolls.iter().filter(|r| r.opened) {
        let Some(roll) = l.stock.rolls.iter().find(|x| x.id == r.roll_id) else {
            b.item(
                "lay",
                &source,
                None,
                "review",
                format!("Roll {} is used but not in the lay's stock.", r.roll_id),
                vec!["skip".into()],
            );
            return Ok(());
        };
        allocations.push(RollUse {
            roll_id: roll.id.clone(),
            length_m: r.used_m,
        });
        let roll_status = if ["cut", "bundled"].contains(&status) {
            "consumed"
        } else {
            "reserved"
        };
        let rr = record(
            roll.id.clone(),
            roll_status,
            Entity::Roll {
                fabric_group_id: group.id.clone(),
                colour: l.colour.clone(),
                roll: roll.clone(),
            },
        );
        if let Some(old) = b.get(&roll.id) {
            let fits = matches!(&old.entity, Entity::Roll { roll: x, fabric_group_id: g, colour: c } if serde_json::to_value(x).ok() == serde_json::to_value(roll).ok() && g == &group.id && c == &l.colour);
            if !fits {
                b.item(
                    "roll",
                    &roll.id,
                    Some(&roll.id),
                    "conflict",
                    format!(
                        "Roll {} already exists with different measurements, fabric or colour.",
                        roll.id
                    ),
                    vec![],
                );
                ok = false;
            }
            continue;
        }
        new.push(rr);
    }
    new.push(record(
        base.clone(),
        status,
        Entity::Lay {
            cut_plan_id: plan_id,
            marker_id: format!("{base}:marker"),
            plies: passes * kind.layers(),
            colour: l.colour.clone(),
            assigned_rolls: allocations,
        },
    ));
    // Garment kits.
    let mut rows = vec![];
    if ["cut", "bundled"].contains(&status) {
        let mut issued: BTreeMap<u32, String> = BTreeMap::new();
        for i in s
            .issues
            .iter()
            .filter(|i| i.voided_by.is_none() && i.payload.l == l.id && i.payload.o == l.order)
        {
            let d = issued.entry(i.payload.b).or_default();
            if i.date > *d {
                *d = i.date.clone();
            }
        }
        for (size, row, counted) in kit_rows(l, &ratio, passes, &issued) {
            for (number, issue_date) in counted {
                let id = format!("{base}:kit:{size}:{number}");
                new.push(record(
                    id.clone(),
                    if issue_date.is_some() {
                        "issued"
                    } else {
                        "created"
                    },
                    Entity::Bundle {
                        lay_id: base.clone(),
                        size: size.clone(),
                        quantity: 1,
                        legacy_bundle: None,
                    },
                ));
                if let Some(date) = issue_date {
                    new.push(record(
                        format!("{id}:issued"),
                        "recorded",
                        Entity::FloorRecord {
                            bundle_id: id,
                            stage: "issued".into(),
                            quantity: 1,
                            date,
                            legacy_record: None,
                        },
                    ));
                }
            }
            rows.push(row);
        }
    }
    let ids: Vec<String> = new.iter().map(|r| r.id.clone()).collect();
    let snapshot = (b.records.clone(), b.already.clone());
    for r in new {
        if !b.add(r) {
            ok = false;
        }
    }
    if !ok {
        (b.records, b.already) = snapshot;
        b.item(
            "lay",
            &source,
            Some(&base),
            "conflict",
            "Some of its records already exist with different content. Skip this lay.".into(),
            vec!["skip".into()],
        );
        return Ok(());
    }
    kits.extend(rows);
    let all_there = ids.iter().all(|id| b.already.contains(id));
    b.item(
        "lay",
        &source,
        Some(&base),
        if all_there { "already" } else { "add" },
        if all_there {
            "Already imported.".into()
        } else {
            format!("{} lay, {} passes, colour {}.", status, passes, l.colour)
        },
        vec![],
    );
    Ok(())
}
/// Count kits per size. A kit is one garment: one size and sticker number with every part.
#[allow(clippy::type_complexity)]
fn kit_rows(
    l: &FloorLay,
    ratio: &Ratio,
    passes: u32,
    issued: &BTreeMap<u32, String>,
) -> Vec<(String, KitRow, Vec<(u32, Option<String>)>)> {
    // (size, number) -> parts as (piece, slot, mirrored, ply) and bundle numbers.
    let mut parts: BTreeMap<(String, u32), Vec<(String, u32, bool, u32)>> = BTreeMap::new();
    let mut bundles: BTreeMap<(String, u32), BTreeSet<u32>> = BTreeMap::new();
    let mut template: BTreeMap<String, BTreeSet<(String, u32, bool)>> = BTreeMap::new();
    let mut physical: BTreeMap<String, u32> = BTreeMap::new();
    for bundle in &l.bundles {
        for st in &bundle.stickers {
            let k = (bundle.size.clone(), st.number);
            parts.entry(k.clone()).or_default().push((
                st.piece.piece_id.clone(),
                st.piece.slot,
                st.piece.mirrored,
                st.piece.ply,
            ));
            bundles.entry(k).or_default().insert(bundle.number);
            template.entry(bundle.size.clone()).or_default().insert((
                st.piece.piece_id.clone(),
                st.piece.slot,
                st.piece.mirrored,
            ));
            *physical.entry(bundle.size.clone()).or_default() += 1;
        }
    }
    let damaged: BTreeSet<(String, u32, bool, u32)> = l
        .damage
        .iter()
        .filter(|d| !matches!(d.status, beta_marker_floor::recuts::RecutStatus::Replaced))
        .map(|d| {
            (
                d.piece.piece_id.clone(),
                d.piece.slot,
                d.piece.mirrored,
                d.piece.ply,
            )
        })
        .collect();
    let mut out = vec![];
    let sizes: BTreeSet<String> = ratio
        .keys()
        .cloned()
        .chain(template.keys().cloned())
        .collect();
    for size in sizes {
        let mut row = KitRow {
            lay: l.id.clone(),
            size: size.clone(),
            complete: 0,
            incomplete: 0,
            unclear: 0,
            issued: 0,
            physical_parts: physical.get(&size).copied().unwrap_or(0),
            notes: vec![],
        };
        let tpl = template.get(&size).cloned().unwrap_or_default();
        // Every piece of this size in the pattern needs at least one part in the bundles.
        let need: BTreeSet<&str> = l
            .job
            .pieces
            .iter()
            .filter(|p| {
                p.size.as_deref().is_none_or(|s| s == size) && p.quantity + p.mirror_quantity > 0
            })
            .map(|p| p.id.as_str())
            .collect();
        let have: BTreeSet<&str> = tpl.iter().map(|t| t.0.as_str()).collect();
        let missing: Vec<&str> = need
            .iter()
            .filter(|p| !have.contains(*p))
            .copied()
            .collect();
        let numbers: Vec<_> = parts.keys().filter(|k| k.0 == size).map(|k| k.1).collect();
        if !ratio.contains_key(&size) {
            row.unclear = numbers.len() as u32;
            row.notes
                .push(format!("Size {size} is not in the lay's size ratio."));
            out.push((size, row, vec![]));
            continue;
        }
        let max = ratio[&size].saturating_mul(passes);
        let mut counted = vec![];
        let mut incomplete_examples = vec![];
        for n in &numbers {
            let ps = &parts[&(size.clone(), *n)];
            let set: BTreeSet<(String, u32, bool)> =
                ps.iter().map(|p| (p.0.clone(), p.1, p.2)).collect();
            if set.len() != ps.len() {
                row.unclear += 1;
                continue;
            }
            let damaged_part = ps.iter().any(|p| damaged.contains(p));
            if !missing.is_empty() || set != tpl || damaged_part {
                row.incomplete += 1;
                if incomplete_examples.len() < 5 {
                    incomplete_examples.push(n.to_string());
                }
                continue;
            }
            let numbers = &bundles[&(size.clone(), *n)];
            let date = numbers
                .iter()
                .all(|x| issued.contains_key(x))
                .then(|| numbers.iter().filter_map(|x| issued.get(x)).max().cloned())
                .flatten();
            counted.push((*n, date));
        }
        if counted.len() as u32 > max {
            row.unclear += counted.len() as u32;
            row.notes.push(format!("{} complete kits but the lay can cut only {max} of size {size}. Kit numbers are unclear.", counted.len()));
            out.push((size, row, vec![]));
            continue;
        }
        if !missing.is_empty() {
            row.notes.push(format!(
                "No bundles for {} in this backup.",
                missing.join(", ")
            ));
        }
        if !incomplete_examples.is_empty() {
            row.notes.push(format!(
                "Kits with a missing or damaged part, for example number {}.",
                incomplete_examples.join(", ")
            ));
        }
        if row.unclear > 0 {
            row.notes.push("Some kit numbers repeat a part.".into());
        }
        row.complete = counted.len() as u32;
        row.issued = counted.iter().filter(|c| c.1.is_some()).count() as u32;
        out.push((size, row, counted));
    }
    out
}
/// Merge an old job-database backup. Records keep their IDs; identical records are skipped.
fn project(
    b: &mut Builder,
    source: &Value,
    mapping: &Mapping,
) -> Result<(BTreeMap<String, PatternBasis>, BTreeMap<String, StaleMark>)> {
    let mut old = crate::open(serde_json::to_string(source)?.as_bytes())
        .context("This job database backup has a value BETA cannot use")?;
    // Another factory's lays use the same L-numbers (L-001 ...). A lay whose number is taken
    // here by different content gets the next free number; its bundles and links follow.
    let taken: Vec<String> = old
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Lay { .. }))
        .filter(|r| {
            b.p.records.get(&r.id).is_some_and(|x| !same(x, r))
                || b.p.floor_links.contains_key(&r.id)
                || b.p
                    .floor
                    .as_ref()
                    .is_some_and(|f| f.lays.iter().any(|l| l.id == r.id))
        })
        .map(|r| r.id.clone())
        .collect();
    let renumbered =
        crate::names::renumber_lays(&mut old, &taken, crate::names::next_lay_number(b.p))?;
    for (from, to) in &renumbered {
        b.item(
            "lay",
            from,
            Some(to),
            "add",
            format!("Lay number {from} is used in this project. The imported lay becomes {to}."),
            vec![],
        );
    }
    let mut basis = BTreeMap::new();
    let mut stale = BTreeMap::new();
    if old.floor.is_some() {
        b.item("file", "floor ledger", None, "skip", "The backup's floor ledger stays in the original copy. Its linked lays use the measured passes.".into(), vec![]);
    }
    // Same PO under another ID is a likely duplicate order.
    let mut skipped: BTreeSet<String> = mapping
        .lays
        .iter()
        .filter(|(_, c)| *c == "skip")
        .map(|(k, _)| k.clone())
        .collect();
    for r in old.records.values() {
        if let Entity::Order { po_number, .. } = &r.entity {
            if b.p.records.contains_key(&r.id)
                || mapping.orders.get(po_number).is_some_and(|c| c == "new")
            {
                continue;
            }
            if mapping.orders.get(po_number).is_some_and(|c| c == "skip") {
                skipped.insert(r.id.clone());
                continue;
            }
            if let Some(other) = b.p.records.values().find(|x| matches!(&x.entity, Entity::Order { po_number: p, .. } if clean(p) == clean(po_number))) {
                b.item("order", po_number, Some(&other.id), "review", format!("Order {} has the same PO as {} in this project. Choose new to keep both, or skip.", r.id, other.id), vec!["new".into(), "skip".into()]);
            }
        }
    }
    // Skipping a record skips everything that depends on it.
    loop {
        let before = skipped.len();
        for r in old.records.values() {
            let parents: Vec<&str> = match &r.entity {
                Entity::Order { style_id, .. } => vec![style_id],
                Entity::MarkerOrder { order_id, .. } | Entity::CutPlan { order_id, .. } => {
                    vec![order_id]
                }
                Entity::Marker {
                    marker_order_id, ..
                } => vec![marker_order_id],
                Entity::Lay {
                    cut_plan_id,
                    marker_id,
                    assigned_rolls,
                    ..
                } => {
                    let mut v = vec![cut_plan_id.as_str(), marker_id.as_str()];
                    v.extend(assigned_rolls.iter().map(|a| a.roll_id.as_str()));
                    v
                }
                Entity::Bundle { lay_id, .. } => vec![lay_id],
                Entity::FloorRecord { bundle_id, .. } => vec![bundle_id],
                Entity::PatternRevision { style_id, .. } => vec![style_id],
                _ => vec![],
            };
            if parents.iter().any(|p| skipped.contains(*p)) {
                skipped.insert(r.id.clone());
            }
        }
        if skipped.len() == before {
            break;
        }
    }
    let mut added = 0;
    for r in old.records.values() {
        if skipped.contains(&r.id) {
            continue;
        }
        let mut r = r.clone();
        // A linked floor lay counts its measured passes, not its plan.
        if let Entity::Lay {
            plies, marker_id, ..
        } = &mut r.entity
            && let Some((floor_id, _)) = old.floor_links.iter().find(|(_, lay)| **lay == r.id)
            && let Some(actual) = old
                .floor
                .as_ref()
                .and_then(|f| f.lays.iter().find(|x| &x.id == floor_id))
                .and_then(|x| x.actuals.as_ref())
            && let Some(Entity::Marker {
                marker_order_id, ..
            }) = old.records.get(marker_id.as_str()).map(|m| &m.entity)
            && let Some(Entity::MarkerOrder { lay_type, .. }) =
                old.records.get(marker_order_id).map(|m| &m.entity)
        {
            *plies = actual.plies * lay_type.layers();
        }
        let id = r.id.clone();
        if b.add(r) {
            if !b.already.contains(&id) {
                added += 1;
                if let Some(x) = old.pattern_basis.get(&id) {
                    basis.insert(id.clone(), x.clone());
                }
                if let Some(x) = old.stale.get(&id) {
                    stale.insert(id.clone(), x.clone());
                }
            }
        } else {
            b.item("record", &id, Some(&id), "conflict", format!("{} {id} already exists with different content. Skip it to keep the current record.", old.records[&id].entity.kind()), vec!["skip".into()]);
        }
    }
    b.item(
        "file",
        "records",
        None,
        "add",
        format!(
            "{added} new records; {} already in this project; {} skipped.",
            b.already.len(),
            skipped.len()
        ),
        vec![],
    );
    Ok((basis, stale))
}
/// Commit a reviewed preview. Nothing changes unless every record validates.
pub fn commit(
    p: &Project,
    source: &Value,
    mapping: &Mapping,
    file_name: &str,
    preview_key: &str,
    user: &str,
    now: u64,
) -> Result<(Project, Value)> {
    commit_with(
        p,
        source,
        mapping,
        file_name,
        preview_key,
        user,
        now,
        |_| Ok(()),
    )
}
/// As `commit`, with the final write as a step. If the write fails, the caller's
/// project is unchanged and the error is returned.
#[allow(clippy::too_many_arguments)]
pub fn commit_with(
    p: &Project,
    source: &Value,
    mapping: &Mapping,
    file_name: &str,
    preview_key: &str,
    user: &str,
    now: u64,
    write: impl FnOnce(&Project) -> Result<()>,
) -> Result<(Project, Value)> {
    ensure!(!user.trim().is_empty(), "Import user is required");
    let preview = preview(p, source, mapping, file_name)?;
    // Keep the production history part of the file (C13-14), not the browser's drafts.
    let source = &importable(source)?;
    if let Some(done) = preview.already_imported {
        return Ok((p.clone(), json!({"already_imported": done, "added": 0})));
    }
    ensure!(
        preview.key == preview_key,
        "The job database or the choices changed after the preview. Check the preview again."
    );
    ensure!(
        preview.blocking.is_empty(),
        "Resolve the review items first: {}",
        preview.blocking.join(" ")
    );
    ensure!(
        !preview.records.is_empty(),
        "Nothing new to import. All records are already in the job database."
    );
    let batch = format!("import-{}", &preview.fingerprint[..16]);
    let keep_history = preview.source_kind == "project_backup";
    let mut next = p.clone();
    let mut ids = vec![];
    for mut r in preview.records {
        let action = History::new(now, user, format!("import:{batch}"));
        if keep_history && r.updated_at <= now {
            r.updated_at = now;
            r.history.push(action);
        } else {
            r.created_at = now;
            r.updated_at = now;
            r.user = user.into();
            r.history = vec![action];
        }
        ensure!(
            !next.records.contains_key(&r.id),
            "Import ID already exists: {}",
            r.id
        );
        ids.push(r.id.clone());
        next.records.insert(r.id.clone(), r);
    }
    // Keep an old record's pattern link only when its revision is in the project too.
    for (id, basis) in preview.extra_basis {
        if basis.revision_id.as_ref().is_none_or(|r| {
            next.records
                .get(r)
                .is_some_and(|r| r.entity.kind() == "pattern_revision")
        }) {
            if let Some(stale) = preview.extra_stale.get(&id) {
                next.stale.insert(id.clone(), stale.clone());
            }
            next.pattern_basis.insert(id, basis);
        }
    }
    next.imports.push(ImportBatch {
        id: batch.clone(),
        fingerprint: preview.fingerprint,
        source_kind: preview.source_kind,
        file_name: file_name.into(),
        at: now,
        user: user.into(),
        record_ids: ids.clone(),
        summary: preview.counts.clone(),
        source: source.clone(),
    });
    next.audit
        .push(History::new(now, user, format!("import_history:{batch}")));
    next.revision = next.revision.checked_add(1).context("Revision overflow")?;
    crate::revisions::track(&mut next, now);
    validate(&next).map_err(|e| anyhow::anyhow!("Import stopped. Nothing was changed. {e:#}"))?;
    write(&next).map_err(|e| {
        anyhow::anyhow!("Import stopped. Nothing was changed. Saving failed: {e:#}")
    })?;
    Ok((
        next,
        json!({"batch": batch, "added": ids.len(), "counts": preview.counts}),
    ))
}
