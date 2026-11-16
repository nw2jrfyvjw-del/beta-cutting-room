//! Pattern revisions. An approved revision is a locked snapshot of a style's
//! pattern, measurements, grading rules and sewn-sample notes. Each marker and
//! cut plan remembers the pattern it was made from. When that pattern changes,
//! the record is marked stale and its approval cannot be reused.
use crate::*;
use anyhow::{Context, Result, bail, ensure};
use beta_marker_core::{MarkKind, Pt};
use beta_pattern_core::{Document, GradedPiece};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Smallest change reported, in millimetres.
const SHOW_MM: f64 = 0.05;

/// Stable 128-bit FNV-1a style hash over canonical JSON (sorted keys).
/// Used to detect changes, not for security.
pub fn hash_value(v: &Value) -> String {
    let mut h = Fnv::new();
    h.value(v);
    h.finish()
}
pub fn hash_bytes(bytes: &[u8]) -> String {
    let mut h = Fnv::new();
    h.feed(bytes);
    h.finish()
}
/// Two 64-bit FNV-1a lanes fed with canonical JSON (sorted keys, length-prefixed
/// strings) without building the text first.
struct Fnv(u64, u64);
impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325, 0x6c62_272e_07bb_0142)
    }
    fn feed(&mut self, bytes: &[u8]) {
        for &x in bytes {
            self.0 = (self.0 ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3);
            self.1 = (self.1 ^ u64::from(x).wrapping_add(0x9e)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    fn text(&mut self, s: &str) {
        self.feed(&(s.len() as u64).to_le_bytes());
        self.feed(s.as_bytes());
    }
    fn value(&mut self, v: &Value) {
        match v {
            Value::Null => self.feed(b"n"),
            Value::Bool(b) => self.feed(if *b { b"t" } else { b"f" }),
            Value::Number(n) => {
                // By value: 1500 and 1500.0 are the same number. JSON written by a
                // browser drops ".0", so the written form must not change the hash.
                self.feed(b"#");
                match n.as_f64() {
                    Some(f) => self.feed(&(if f == 0. { 0. } else { f }).to_bits().to_le_bytes()),
                    None => self.text(&n.to_string()),
                }
            }
            Value::String(s) => {
                self.feed(b"s");
                self.text(s);
            }
            Value::Array(a) => {
                self.feed(b"[");
                self.feed(&(a.len() as u64).to_le_bytes());
                for x in a {
                    self.value(x);
                }
            }
            Value::Object(m) => {
                self.feed(b"{");
                self.feed(&(m.len() as u64).to_le_bytes());
                let mut keys: Vec<_> = m.keys().collect();
                keys.sort();
                for k in keys {
                    self.text(k);
                    self.value(&m[k]);
                }
            }
        }
    }
    fn finish(&self) -> String {
        format!("{:016x}{:016x}", self.0, self.1)
    }
}
/// Hash of the parts of a pattern that change cut pieces: sizes, measurements,
/// formulas, drawing, pieces and grading rules. Names, labels and notes do not count.
pub fn pattern_hash(style_file: &Value) -> String {
    if style_file["format"] == beta_pattern_core::DOC_FORMAT {
        let keys = [
            "sizes",
            "base_size",
            "measurements",
            "variables",
            "drawing",
            "pieces",
            "rules",
        ];
        hash_value(&Value::Object(
            keys.iter()
                .map(|k| {
                    (
                        k.to_string(),
                        style_file.get(*k).cloned().unwrap_or(Value::Null),
                    )
                })
                .collect(),
        ))
    } else {
        hash_value(style_file)
    }
}
fn style<'a>(p: &'a Project, id: &str) -> Result<(&'a str, &'a Value)> {
    match p.records.get(id).map(|r| &r.entity) {
        Some(Entity::Style {
            name, style_file, ..
        }) => Ok((name, style_file)),
        _ => bail!("Choose a style"),
    }
}
/// The style a marker or cut plan depends on, through its order.
pub fn style_of(p: &Project, id: &str) -> Option<String> {
    let order = match &p.records.get(id)?.entity {
        Entity::Marker {
            marker_order_id, ..
        } => match &p.records.get(marker_order_id)?.entity {
            Entity::MarkerOrder { order_id, .. } => order_id,
            _ => return None,
        },
        Entity::CutPlan { order_id, .. } => order_id,
        _ => return None,
    };
    match &p.records.get(order)?.entity {
        Entity::Order { style_id, .. } => Some(style_id.clone()),
        _ => None,
    }
}
/// Revisions of one style, oldest first.
pub fn revisions<'a>(p: &'a Project, style_id: &str) -> Vec<&'a Record> {
    let mut out: Vec<_> = p
        .records
        .values()
        .filter(
            |r| matches!(&r.entity, Entity::PatternRevision { style_id: s, .. } if s == style_id),
        )
        .collect();
    out.sort_by_key(|r| revision_number(r));
    out
}
fn revision_number(r: &Record) -> u32 {
    match &r.entity {
        Entity::PatternRevision { number, .. } => *number,
        _ => 0,
    }
}
fn revision_file(r: &Record) -> &Value {
    match &r.entity {
        Entity::PatternRevision { style_file, .. } => style_file,
        _ => &Value::Null,
    }
}
pub fn latest_approved<'a>(p: &'a Project, style_id: &str) -> Option<&'a Record> {
    revisions(p, style_id)
        .into_iter()
        .rev()
        .find(|r| r.status == "approved")
}
fn kind_name(p: &Project, id: &str) -> &'static str {
    match p.records.get(id).map(|r| &r.entity) {
        Some(Entity::CutPlan { .. }) => "cut plan",
        _ => "marker",
    }
}
/// Remember the pattern for every marker and cut plan that has no basis yet.
/// Records made before round 1.0 get the pattern current at their first write.
pub fn track(p: &mut Project, now: u64) {
    let ids: Vec<String> = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Marker { .. } | Entity::CutPlan { .. }))
        .filter(|r| !p.pattern_basis.contains_key(&r.id))
        .map(|r| r.id.clone())
        .collect();
    // One hash per style per command: style files can be large.
    let mut hashes: BTreeMap<String, String> = BTreeMap::new();
    for id in ids {
        let Some(style_id) = style_of(p, &id) else {
            continue;
        };
        let Ok((_, file)) = style(p, &style_id) else {
            continue;
        };
        let hash = hashes
            .entry(style_id.clone())
            .or_insert_with(|| pattern_hash(file))
            .clone();
        let basis = PatternBasis {
            revision_id: latest_approved(p, &style_id).map(|r| r.id.clone()),
            pattern_hash: hash,
            style_id,
            at: now,
        };
        p.pattern_basis.insert(id, basis);
    }
    let records = &p.records;
    p.pattern_basis.retain(|id, _| records.contains_key(id));
    p.stale.retain(|id, _| records.contains_key(id));
}
/// Which cut pieces a pattern change moved (C13-12). `all` when the change cannot be
/// tied to pieces and sizes (not a BETA pattern, a piece added, a grading error).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Affected {
    pub all: bool,
    /// (pattern piece ID, size) pairs whose cut line, notches, drills or grain changed.
    pub cuts: BTreeSet<(String, String)>,
    /// Pieces changed in every size: removed, or their cut quantity or fabric changed.
    pub pieces: BTreeSet<String>,
    /// Sizes removed from the pattern.
    pub sizes: BTreeSet<String>,
}
impl Affected {
    fn hits(&self, cuts: &BTreeSet<(String, String)>) -> bool {
        self.all
            || cuts.iter().any(|(piece, size)| {
                self.pieces.contains(piece)
                    || self.sizes.contains(size)
                    || self.cuts.contains(&(piece.clone(), size.clone()))
            })
    }
}
/// The cut pieces that differ between two pattern files, from [`compare`].
pub fn affected(old_file: &Value, new_file: &Value) -> Affected {
    let all = Affected {
        all: true,
        ..Default::default()
    };
    let (Ok(da), Ok(db)) = (
        serde_json::from_value::<Document>(old_file.clone()),
        serde_json::from_value::<Document>(new_file.clone()),
    ) else {
        return all;
    };
    let Ok(report) = compare(old_file, new_file) else {
        return all;
    };
    if report["errors"].as_array().is_some_and(|e| !e.is_empty()) {
        return all;
    }
    let mut out = Affected {
        sizes: da
            .sizes
            .iter()
            .filter(|s| !db.sizes.contains(s))
            .cloned()
            .collect(),
        ..Default::default()
    };
    for piece in report["pieces"].as_array().into_iter().flatten() {
        let id = piece["piece"].as_str().unwrap_or_default().to_string();
        match piece["change"].as_str() {
            // A new piece belongs in every marker of its fabric: no old marker has it.
            Some("added") => return all,
            Some("removed") => {
                out.pieces.insert(id);
            }
            _ => {
                for row in piece["sizes"].as_array().into_iter().flatten() {
                    if let Some(size) = row["size"].as_str() {
                        out.cuts.insert((id.clone(), size.to_string()));
                    }
                }
            }
        }
    }
    // Cut quantity, mirrored copies and fabric are not geometry but change every marker
    // that holds the piece.
    for b in &db.pieces {
        if let Some(a) = da.pieces.iter().find(|a| a.id == b.id)
            && (a.quantity, a.mirror_quantity, &a.material)
                != (b.quantity, b.mirror_quantity, &b.material)
        {
            out.pieces.insert(b.id.clone());
        }
    }
    out
}
/// The (pattern piece, size) pairs a marker cuts, from its saved job. `None` when the
/// marker has no job (then any change counts).
fn marker_cuts(p: &Project, id: &str) -> Option<BTreeSet<(String, String)>> {
    let Entity::Marker { result, .. } = &p.records.get(id)?.entity else {
        return None;
    };
    let job: beta_marker_core::Job = serde_json::from_value(result.get("job")?.clone()).ok()?;
    let ratio = job.order.as_ref().map(|o| &o.sizes);
    let cuts: BTreeSet<(String, String)> = job
        .pieces
        .iter()
        .filter_map(|piece| {
            let size = piece.size.as_deref()?;
            if ratio.is_some_and(|r| r.get(size).copied().unwrap_or(0) == 0) {
                return None;
            }
            let source = piece.id.strip_suffix(&format!("-{size}"))?;
            Some((source.to_string(), size.to_string()))
        })
        .collect();
    (!cuts.is_empty()).then_some(cuts)
}
/// A style's pattern changed from `old_file`. Mark stale only the markers that cut a
/// changed piece in a changed size, and the cut plans that use such a marker (C13-12).
/// The other dependents now match the new pattern and keep their approval.
pub fn style_changed(
    p: &mut Project,
    style_id: &str,
    old_file: &Value,
    user: &str,
    now: u64,
) -> Result<usize> {
    let (name, file) = style(p, style_id)?;
    let (name, file) = (name.to_string(), file.clone());
    let hash = pattern_hash(&file);
    let candidates: Vec<String> = p
        .pattern_basis
        .iter()
        .filter(|(id, b)| {
            b.style_id == style_id && b.pattern_hash != hash && !p.stale.contains_key(*id)
        })
        .map(|(id, _)| id.clone())
        .collect();
    if candidates.is_empty() {
        return Ok(0);
    }
    let moved = affected(old_file, &file);
    let marker_hit = |p: &Project, id: &str| -> bool {
        moved.all || p.stale.contains_key(id) || marker_cuts(p, id).is_none_or(|c| moved.hits(&c))
    };
    let mut dependents: Vec<String> = vec![];
    let mut unchanged: Vec<String> = vec![];
    for id in &candidates {
        let hit = match p.records.get(id).map(|r| &r.entity) {
            Some(Entity::Marker { .. }) => marker_hit(p, id),
            Some(Entity::CutPlan { order_id, .. }) => {
                let markers: Vec<&String> = p
                    .records
                    .values()
                    .filter_map(|r| match &r.entity {
                        Entity::Lay {
                            cut_plan_id,
                            marker_id,
                            ..
                        } if cut_plan_id == id => Some(marker_id),
                        _ => None,
                    })
                    .collect();
                if markers.is_empty() {
                    // A plan without lays yet: stale when a changed size is in its order.
                    let sizes: BTreeSet<&str> = match p.records.get(order_id).map(|r| &r.entity) {
                        Some(Entity::Order { quantities, .. }) => {
                            quantities.iter().map(|q| q.size.as_str()).collect()
                        }
                        _ => BTreeSet::new(),
                    };
                    moved.all
                        || !moved.pieces.is_empty()
                        || moved.cuts.iter().any(|(_, s)| sizes.contains(s.as_str()))
                        || moved.sizes.iter().any(|s| sizes.contains(s.as_str()))
                } else {
                    markers.iter().any(|m| marker_hit(p, m))
                }
            }
            _ => true,
        };
        if hit {
            dependents.push(id.clone());
        } else {
            unchanged.push(id.clone());
        }
    }
    // Unchanged pieces: the record matches the new pattern too.
    for id in &unchanged {
        if let Some(b) = p.pattern_basis.get_mut(id) {
            b.pattern_hash = hash.clone();
        }
    }
    if dependents.is_empty() {
        return Ok(0);
    }
    let changes = compare(old_file, &file)
        .ok()
        .and_then(|d| serde_json::from_value::<Vec<String>>(d["summary"].clone()).ok())
        .unwrap_or_default();
    for id in &dependents {
        let kind = kind_name(p, id);
        let from = p.pattern_basis[id]
            .revision_id
            .as_ref()
            .and_then(|r| p.records.get(r))
            .map_or_else(String::new, |r| {
                format!(" (from revision {})", revision_number(r))
            });
        p.stale.insert(
            id.clone(),
            StaleMark {
                style_id: style_id.into(),
                reason: format!(
                    "Pattern {name} changed after this {kind} was made{from}. Make a new {kind} from the current pattern."
                ),
                changes: changes.iter().take(8).cloned().collect(),
                since: now,
                user: user.into(),
            },
        );
        if let Some(r) = p.records.get_mut(id) {
            r.history
                .push(History::new(now, user, "stale:pattern_changed"));
            r.updated_at = r.updated_at.max(now);
        }
        p.audit.push(History::new(now, user, format!("stale:{id}")));
    }
    Ok(dependents.len())
}
/// Statuses of markers, cut plans and lays, taken before a command runs.
pub fn statuses_before(p: &Project) -> BTreeMap<String, String> {
    p.records
        .values()
        .filter(|r| {
            matches!(
                r.entity,
                Entity::Marker { .. } | Entity::CutPlan { .. } | Entity::Lay { .. }
            )
        })
        .map(|r| (r.id.clone(), r.status.clone()))
        .collect()
}
/// A stale record cannot be approved, plotted or cut, and its lays cannot start.
/// A new marker cannot reuse the exact layout of a stale marker.
pub fn check_stale_use(p: &Project, before: &BTreeMap<String, String>) -> Result<()> {
    if p.stale.is_empty() {
        return Ok(());
    }
    // fix14a (C14-39): layout hash -> the stale marker's name, so the refusal names it.
    let stale_layouts: BTreeMap<String, String> = p
        .stale
        .keys()
        .filter_map(|id| match &p.records.get(id)?.entity {
            Entity::Marker { result, name, .. } if !result["result"].is_null() => {
                Some((hash_value(&result["result"]), name.clone()))
            }
            _ => None,
        })
        .collect();
    for r in p.records.values() {
        let old = before.get(&r.id);
        if old == Some(&r.status) {
            continue;
        }
        match &r.entity {
            Entity::Marker { result, .. } => {
                if let Some(s) = p.stale.get(&r.id) {
                    ensure!(
                        !["approved", "plotted", "cut"].contains(&r.status.as_str()),
                        "This marker cannot be approved, plotted or cut. {}",
                        s.reason
                    );
                }
                if old.is_none()
                    && !result["result"].is_null()
                    && let Some(name) = stale_layouts.get(&hash_value(&result["result"]))
                {
                    bail!(
                        "This marker reuses the layout of the stale marker {name}. Nest again from the current pattern, or leave {name} out."
                    );
                }
            }
            Entity::CutPlan { .. } => {
                if let Some(s) = p.stale.get(&r.id) {
                    ensure!(
                        !["approved", "complete"].contains(&r.status.as_str()),
                        "This cut plan cannot be approved. {}",
                        s.reason
                    );
                }
            }
            Entity::Lay {
                marker_id,
                cut_plan_id,
                ..
            } => {
                // fix14a: cancelling a stale lay is not a start.
                let started = old.is_none_or(|s| s == "planned")
                    && r.status != "planned"
                    && r.status != "cancelled";
                // The lay's own marker decides (C13-12): a marker that matches the current
                // pattern can be cut even when another marker of the same plan is stale.
                // A marker with no recorded pattern falls back to its plan.
                let mark = p.stale.get(marker_id).or_else(|| {
                    (!p.pattern_basis.contains_key(marker_id))
                        .then(|| p.stale.get(cut_plan_id))
                        .flatten()
                });
                if started && let Some(s) = mark {
                    bail!("This lay cannot start. {}", s.reason);
                }
            }
            _ => {}
        }
    }
    Ok(())
}
fn check_note(n: &SampleNote) -> Result<()> {
    ensure!(
        crate::engine::is_date(&n.date)
            && !n.by.trim().is_empty()
            && !n.text.trim().is_empty()
            && n.text.len() <= 4000,
        "A sample note needs a date (YYYY-MM-DD), who checked it and the note"
    );
    Ok(())
}
fn bump(p: &mut Project) -> Result<()> {
    p.revision = p.revision.checked_add(1).context("Revision overflow")?;
    Ok(())
}
/// Snapshot the style's current pattern as the next approved revision.
pub fn approve(
    p: &mut Project,
    style_id: &str,
    change_note: &str,
    notes: Vec<SampleNote>,
    user: &str,
    now: u64,
) -> Result<Value> {
    let (_, file) = style(p, style_id)?;
    let file = file.clone();
    ensure!(
        !change_note.trim().is_empty() && change_note.len() <= 2000,
        "Write what changed in this revision"
    );
    for n in &notes {
        check_note(n)?;
    }
    if let Ok(doc) = serde_json::from_value::<Document>(file.clone()) {
        for size in &doc.sizes {
            beta_pattern_core::evaluate::grade(&doc, size, 0.1).with_context(|| {
                format!("Size {size} does not make valid pieces. Fix the pattern before approval")
            })?;
        }
    }
    let hash = pattern_hash(&file);
    let hash_of_new = hash.clone();
    let previous = latest_approved(p, style_id).map(|r| (r.id.clone(), revision_file(r).clone()));
    if let Some((id, old)) = &previous {
        ensure!(
            pattern_hash(old) != hash,
            "The pattern has not changed since {id}. Add sample notes to that revision instead."
        );
    }
    let changes = match &previous {
        Some((_, old)) => serde_json::from_value(compare(old, &file)?["summary"].clone())?,
        None => vec!["First approved revision.".to_string()],
    };
    let number = revisions(p, style_id)
        .last()
        .map_or(0, |r| revision_number(r))
        .checked_add(1)
        .context("Revision number overflow")?;
    let id = format!("{style_id}:rev:{number}");
    ensure!(!p.records.contains_key(&id), "Revision {id} already exists");
    if let Some((old_id, _)) = &previous
        && let Some(r) = p.records.get_mut(old_id)
    {
        r.status = "superseded".into();
        // fix15a (C15-07): a clock behind the record's last change never freezes it.
        let (at, clock) = crate::engine::stamp(r.updated_at, now, user);
        r.updated_at = at;
        r.history.extend(clock);
        r.history
            .push(History::new(at, user, format!("superseded_by:{id}")));
    }
    p.records.insert(
        id.clone(),
        Record {
            id: id.clone(),
            created_at: now,
            updated_at: now,
            user: user.into(),
            status: "approved".into(),
            history: vec![History::new(now, user, "approve_revision")],
            entity: Entity::PatternRevision {
                style_id: style_id.into(),
                number,
                pattern_hash: hash,
                measurements: file.get("measurements").cloned().unwrap_or(json!({})),
                grading_rules: file.get("rules").cloned().unwrap_or(json!({})),
                style_file: file,
                sample_notes: notes,
                change_note: change_note.trim().into(),
                changes: changes.clone(),
            },
        },
    );
    // Markers and plans made from exactly this pattern before any revision now belong to it.
    for b in p.pattern_basis.values_mut() {
        if b.style_id == style_id && b.revision_id.is_none() && b.pattern_hash == hash_of_new {
            b.revision_id = Some(id.clone());
        }
    }
    p.audit
        .push(History::new(now, user, format!("approve_revision:{id}")));
    bump(p)?;
    Ok(json!({"id":id,"number":number,"changes":changes}))
}
pub fn add_note(
    p: &mut Project,
    revision_id: &str,
    note: SampleNote,
    user: &str,
    now: u64,
) -> Result<()> {
    check_note(&note)?;
    let r = p
        .records
        .get_mut(revision_id)
        .context("Choose a pattern revision")?;
    // fix15a (C15-07): a clock behind the record's last change never freezes it.
    let (now, clock) = crate::engine::stamp(r.updated_at, now, user);
    r.history.extend(clock);
    let Entity::PatternRevision { sample_notes, .. } = &mut r.entity else {
        bail!("Choose a pattern revision");
    };
    ensure!(sample_notes.len() < 1000, "Too many sample notes");
    sample_notes.push(note);
    r.updated_at = now;
    r.history.push(History::new(now, user, "sample_note"));
    p.audit.push(History::new(
        now,
        user,
        format!("sample_note:{revision_id}"),
    ));
    bump(p)
}
/// Revisions, working copy and dependent records of one style.
pub fn history(p: &Project, style_id: &str) -> Result<Value> {
    let (name, file) = style(p, style_id)?;
    let hash = pattern_hash(file);
    let revs = revisions(p, style_id);
    let latest = latest_approved(p, style_id);
    let matching = revs.iter().rev().find(
        |r| matches!(&r.entity, Entity::PatternRevision { pattern_hash: h, .. } if *h == hash),
    );
    let mut dependents = vec![];
    for (id, b) in p
        .pattern_basis
        .iter()
        .filter(|(_, b)| b.style_id == style_id)
    {
        let Some(r) = p.records.get(id) else { continue };
        let label = match &r.entity {
            Entity::Marker { name, version, .. } => format!("{name} v{version}"),
            Entity::CutPlan { name, .. } => name.clone(),
            _ => id.clone(),
        };
        dependents.push(json!({
            "id": id, "kind": r.entity.kind(), "name": label, "status": r.status,
            "revision": b.revision_id.as_ref().and_then(|x| p.records.get(x)).map(revision_number),
            "stale": p.stale.get(id),
        }));
    }
    Ok(json!({
        "style": {"id": style_id, "name": name},
        "working": {
            "hash": hash,
            "matches_revision": matching.map(|r| revision_number(r)),
            "changed_since_latest": latest.is_some_and(|r| matching.is_none_or(|m| m.id != r.id)),
            "has_pattern": file["format"] == beta_pattern_core::DOC_FORMAT,
        },
        "revisions": revs.iter().map(|r| {
            let Entity::PatternRevision { number, change_note, changes, sample_notes, measurements, grading_rules, .. } = &r.entity else { unreachable!() };
            json!({"id": r.id, "number": number, "status": r.status, "at": r.created_at, "user": r.user,
                "change_note": change_note, "changes": changes, "sample_notes": sample_notes,
                "measurement_count": measurements.as_object().map_or(0, |m| m.values().map(|v| v.as_object().map_or(0, |x| x.len())).sum::<usize>()),
                "rule_count": grading_rules.as_object().map_or(0, |m| m.len())})
        }).collect::<Vec<_>>(),
        "dependents": dependents,
        "stale_count": p.stale.values().filter(|s| s.style_id == style_id).count(),
    }))
}
/// Compare two revisions (or a revision and the working copy) of one style.
pub fn compare_command(
    p: &Project,
    style_id: &str,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Value> {
    let (_, working) = style(p, style_id)?;
    let file = |id: Option<&str>, default_latest: bool| -> Result<(String, Value)> {
        match id.filter(|s| !s.is_empty()) {
            Some(id) => {
                let r = p.records.get(id).context("Missing revision")?;
                ensure!(
                    matches!(&r.entity, Entity::PatternRevision { style_id: s, .. } if s == style_id),
                    "Choose a revision of this style"
                );
                Ok((
                    format!("Revision {}", revision_number(r)),
                    revision_file(r).clone(),
                ))
            }
            None if default_latest => {
                let r = latest_approved(p, style_id)
                    .context("This style has no approved revision yet")?;
                Ok((
                    format!("Revision {}", revision_number(r)),
                    revision_file(r).clone(),
                ))
            }
            None => Ok(("Working copy".into(), working.clone())),
        }
    };
    let (from_label, a) = file(from, true)?;
    let (to_label, b) = file(to, false)?;
    let mut diff = compare(&a, &b)?;
    diff["from"] = json!(from_label);
    diff["to"] = json!(to_label);
    Ok(diff)
}
struct Metrics {
    name: String,
    outline: Vec<Pt>,
    width: f64,
    length: f64,
    perimeter: f64,
    seam: f64,
    area: f64,
    allowance: Option<f64>,
    notches: usize,
    drills: usize,
    grain: Option<f64>,
}
fn area(p: &[Pt]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        .abs()
        / 2.
}
fn perimeter(p: &[Pt]) -> f64 {
    let n = p.len();
    (0..n).map(|i| dist(p[i], p[(i + 1) % n])).sum()
}
fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn to_segment(q: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx * dx + dy * dy;
    let t = if len > 0. {
        (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len).clamp(0., 1.)
    } else {
        0.
    };
    dist(q, [a[0] + t * dx, a[1] + t * dy])
}
/// Largest distance from any point of one closed outline to the other (both ways).
pub fn outline_shift(a: &[Pt], b: &[Pt]) -> f64 {
    fn one_way(a: &[Pt], b: &[Pt]) -> f64 {
        let n = a.len();
        let mut worst: f64 = 0.;
        for i in 0..n {
            for q in [
                a[i],
                [
                    (a[i][0] + a[(i + 1) % n][0]) / 2.,
                    (a[i][1] + a[(i + 1) % n][1]) / 2.,
                ],
            ] {
                let m = b.len();
                let d = (0..m)
                    .map(|j| to_segment(q, b[j], b[(j + 1) % m]))
                    .fold(f64::INFINITY, f64::min);
                worst = worst.max(d);
            }
        }
        worst
    }
    if a.is_empty() || b.is_empty() {
        return 0.;
    }
    one_way(a, b).max(one_way(b, a))
}
fn metrics(g: &GradedPiece) -> Metrics {
    let o = &g.piece.outline;
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in o {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let (cut_area, cut_perimeter) = (area(o), perimeter(o));
    let allowance = (g.seam.len() >= 3).then(|| {
        let (sa, sp) = (area(&g.seam), perimeter(&g.seam));
        (cut_area - sa) / ((cut_perimeter + sp) / 2.)
    });
    Metrics {
        name: g.piece.name.clone(),
        outline: o.clone(),
        width: x1 - x0,
        length: y1 - y0,
        perimeter: cut_perimeter,
        seam: if g.seam.len() >= 3 {
            perimeter(&g.seam)
        } else {
            0.
        },
        area: cut_area,
        allowance,
        notches: g
            .piece
            .marks
            .iter()
            .filter(|m| m.kind == MarkKind::Notch)
            .count(),
        drills: g
            .piece
            .marks
            .iter()
            .filter(|m| m.kind == MarkKind::Drill)
            .count(),
        grain: g
            .piece
            .grain
            .map(|[a, b]| (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()),
    }
}
fn grade_all(
    doc: &Document,
    errors: &mut Vec<String>,
    label: &str,
) -> BTreeMap<String, BTreeMap<String, Metrics>> {
    let mut out = BTreeMap::new();
    for size in &doc.sizes {
        match beta_pattern_core::evaluate::grade(doc, size, 0.1) {
            Ok(pieces) => {
                out.insert(
                    size.clone(),
                    // Graded piece IDs carry the size; key by the pattern piece ID instead.
                    pieces
                        .iter()
                        .zip(&doc.pieces)
                        .map(|(g, p)| (p.id.clone(), metrics(g)))
                        .collect::<BTreeMap<_, _>>(),
                );
            }
            Err(e) => errors.push(format!("{label}, size {size}: {e:#}")),
        }
    }
    out
}
fn mm(v: f64) -> String {
    format!("{}{:.1} mm", if v >= 0. { "+" } else { "-" }, v.abs())
}
/// What changed between two pattern files, in millimetres.
pub fn compare(a: &Value, b: &Value) -> Result<Value> {
    let hash_equal = pattern_hash(a) == pattern_hash(b);
    let (Ok(da), Ok(db)) = (
        serde_json::from_value::<Document>(a.clone()),
        serde_json::from_value::<Document>(b.clone()),
    ) else {
        return Ok(json!({
            "geometry_changed": !hash_equal, "measurements": [], "rules": [], "pieces": [], "errors": [],
            "max_shift_mm": null,
            "summary": [if hash_equal { "No pattern change." } else { "The style file changed. It is not a BETA pattern, so changes cannot be measured in mm." }],
        }));
    };
    let mut summary = vec![];
    let mut errors = vec![];
    // Sizes.
    let added: Vec<_> = db
        .sizes
        .iter()
        .filter(|s| !da.sizes.contains(s))
        .cloned()
        .collect();
    let removed: Vec<_> = da
        .sizes
        .iter()
        .filter(|s| !db.sizes.contains(s))
        .cloned()
        .collect();
    if !added.is_empty() {
        summary.push(format!("Sizes added: {}.", added.join(", ")));
    }
    if !removed.is_empty() {
        summary.push(format!("Sizes removed: {}.", removed.join(", ")));
    }
    if da.base_size != db.base_size {
        summary.push(format!(
            "Base size changed from {} to {}.",
            da.base_size, db.base_size
        ));
    }
    // Measurements, grouped by name.
    let mut measurements = vec![];
    let mut by_name: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
    let sizes: Vec<_> = db
        .sizes
        .iter()
        .filter(|s| da.sizes.contains(s))
        .cloned()
        .collect();
    for size in &sizes {
        let (ma, mb) = (da.measurements.get(size), db.measurements.get(size));
        let names: BTreeSet<_> = ma
            .into_iter()
            .flat_map(|m| m.keys())
            .chain(mb.into_iter().flat_map(|m| m.keys()))
            .collect();
        for name in names {
            let (x, y) = (
                ma.and_then(|m| m.get(name)).copied(),
                mb.and_then(|m| m.get(name)).copied(),
            );
            if x == y {
                continue;
            }
            let delta = y.unwrap_or(0.) - x.unwrap_or(0.);
            if x.is_some() && y.is_some() && delta.abs() < SHOW_MM {
                continue;
            }
            measurements.push(json!({"size": size, "name": name, "from_mm": x, "to_mm": y, "delta_mm": (x.is_some() && y.is_some()).then_some(delta)}));
            by_name
                .entry(name.clone())
                .or_default()
                .push((size.clone(), delta));
        }
    }
    for (name, rows) in &by_name {
        let first = rows[0].1;
        if rows.iter().all(|r| (r.1 - first).abs() < SHOW_MM) {
            summary.push(format!(
                "Measurement {name}: {} in {} size{}.",
                mm(first),
                rows.len(),
                if rows.len() == 1 { "" } else { "s" }
            ));
        } else {
            summary.push(format!(
                "Measurement {name}: {}.",
                rows.iter()
                    .map(|(s, d)| format!("{s} {}", mm(*d)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    // Grading rules: movement per size.
    let mut rules = vec![];
    let ids: BTreeSet<_> = da.rules.keys().chain(db.rules.keys()).cloned().collect();
    for id in ids {
        match (da.rules.get(&id), db.rules.get(&id)) {
            (Some(_), None) => summary.push(format!("Grading rule {id} removed.")),
            (None, Some(_)) => summary.push(format!("Grading rule {id} added.")),
            (Some(ra), Some(rb)) => {
                let mut worst = (0., String::new());
                for size in &sizes {
                    let (x, y) = (
                        beta_pattern_core::grading::rule_delta(&da, ra, size),
                        beta_pattern_core::grading::rule_delta(&db, rb, size),
                    );
                    if let (Ok(x), Ok(y)) = (x, y) {
                        let shift = dist(x, y);
                        if shift >= SHOW_MM {
                            rules.push(json!({"rule": id, "size": size, "from": x, "to": y, "shift_mm": shift}));
                            if shift > worst.0 {
                                worst = (shift, size.clone());
                            }
                        }
                    }
                }
                if worst.0 > 0. {
                    summary.push(format!(
                        "Grading rule {id}: movement changes up to {:.1} mm (size {}).",
                        worst.0, worst.1
                    ));
                }
            }
            (None, None) => {}
        }
    }
    // Pieces.
    let ga = grade_all(&da, &mut errors, "Before");
    let gb = grade_all(&db, &mut errors, "After");
    let mut pieces = vec![];
    let mut max_shift: f64 = 0.;
    let mut piece_ids: Vec<String> = vec![];
    for m in ga.values().chain(gb.values()) {
        for id in m.keys() {
            if !piece_ids.contains(id) {
                piece_ids.push(id.clone());
            }
        }
    }
    for id in &piece_ids {
        let mut rows = vec![];
        for size in &sizes {
            let (Some(x), Some(y)) = (
                ga.get(size).and_then(|m| m.get(id)),
                gb.get(size).and_then(|m| m.get(id)),
            ) else {
                continue;
            };
            let shift = outline_shift(&x.outline, &y.outline);
            let row = json!({
                "piece": id, "name": y.name, "size": size,
                "shift_mm": shift,
                "width_mm": y.width - x.width, "length_mm": y.length - x.length,
                "cut_perimeter_mm": y.perimeter - x.perimeter, "seam_mm": y.seam - x.seam,
                "area_cm2": (y.area - x.area) / 100.,
                "allowance_mm": x.allowance.zip(y.allowance).map(|(p, q)| q - p),
                "notches": y.notches as i64 - x.notches as i64, "drills": y.drills as i64 - x.drills as i64,
                "grain_deg": x.grain.zip(y.grain).map(|(p, q)| (q - p + 540.).rem_euclid(360.) - 180.),
            });
            let changed = shift >= SHOW_MM
                || row["notches"] != 0
                || row["drills"] != 0
                || row["grain_deg"].as_f64().is_some_and(|g| g.abs() >= 0.1);
            if changed {
                max_shift = max_shift.max(shift);
                rows.push(row);
            }
        }
        let in_a = ga.values().any(|m| m.contains_key(id));
        let in_b = gb.values().any(|m| m.contains_key(id));
        let name = gb
            .values()
            .chain(ga.values())
            .find_map(|m| m.get(id))
            .map_or(id.clone(), |m| m.name.clone());
        if in_a && !in_b {
            summary.push(format!("Piece {name} removed."));
            pieces.push(json!({"piece": id, "name": name, "change": "removed"}));
            continue;
        }
        if !in_a && in_b {
            summary.push(format!("Piece {name} added."));
            pieces.push(json!({"piece": id, "name": name, "change": "added"}));
            continue;
        }
        if rows.is_empty() {
            continue;
        }
        let pick = rows
            .iter()
            .find(|r| r["size"] == db.base_size.as_str())
            .unwrap_or(&rows[0]);
        let worst = rows
            .iter()
            .map(|r| r["shift_mm"].as_f64().unwrap_or(0.))
            .fold(0., f64::max);
        let mut parts = vec![];
        for (key, word) in [
            ("length_mm", "length"),
            ("width_mm", "width"),
            ("seam_mm", "seam length"),
            ("allowance_mm", "seam allowance"),
        ] {
            if let Some(v) = pick[key].as_f64().filter(|v| v.abs() >= SHOW_MM) {
                parts.push(format!("{word} {}", mm(v)));
            }
        }
        for (key, word) in [("notches", "notches"), ("drills", "drill holes")] {
            if let Some(v) = pick[key].as_i64().filter(|v| *v != 0) {
                parts.push(format!("{word} {v:+}"));
            }
        }
        if let Some(g) = pick["grain_deg"].as_f64().filter(|g| g.abs() >= 0.1) {
            parts.push(format!("grain turns {g:+.1}°"));
        }
        parts.push(format!(
            "cut line moves up to {:.1} mm",
            pick["shift_mm"].as_f64().unwrap_or(0.)
        ));
        let other = if worst > pick["shift_mm"].as_f64().unwrap_or(0.) + SHOW_MM {
            format!(" Up to {worst:.1} mm in other sizes.")
        } else {
            String::new()
        };
        summary.push(format!(
            "{name} ({}): {}.{other}",
            pick["size"].as_str().unwrap_or(""),
            parts.join(", ")
        ));
        pieces.push(json!({"piece": id, "name": name, "change": "changed", "sizes": rows}));
    }
    for e in &errors {
        summary.push(format!("Could not check: {e}"));
    }
    if summary.is_empty() {
        summary.push(if hash_equal {
            "No pattern change.".into()
        } else {
            "Pattern formulas changed, but no cut piece moved 0.05 mm or more.".into()
        });
    }
    Ok(json!({
        "geometry_changed": !hash_equal,
        "max_shift_mm": max_shift,
        "measurements": measurements,
        "rules": rules,
        "pieces": pieces,
        "errors": errors,
        "summary": summary,
    }))
}
