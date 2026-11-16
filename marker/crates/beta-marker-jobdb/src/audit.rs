//! What a change did, field by field (C14-20), and which parts of the project it touched (the
//! server's conflict check, C14-61). Both work on any two versions of a project, so every
//! command on every transport is covered without per-command code.
use crate::*;
use serde_json::Value;
use std::collections::BTreeSet;

/// At most this many changes are kept per audit entry; the last one says how many were left out.
/// The admin's audit screen says so (C15-19).
pub const MAX_CHANGES: usize = 200;
/// Old and new values longer than this are shortened.
const MAX_TEXT: usize = 80;
/// Values nested deeper than this are reported as "changed" (a whole pattern, a marker result).
const MAX_DEPTH: usize = 4;

/// Readable changes between two versions of a project: new, removed and changed records, and
/// changes in the floor and stock ledgers.
pub fn changes(before: &Project, after: &Project) -> Vec<Change> {
    let mut out = Vec::new();
    // fix15a (C15-04): records shared by both versions were not touched (pointer check).
    for (id, a) in after.records.changed_since(&before.records) {
        match (before.records.get(id), a) {
            (None, Some(a)) => out.push(change(id, "new record", "", &describe(a))),
            (Some(b), Some(a)) => record_changes(id, b, a, &mut out),
            (Some(b), None) => out.push(change(id, "removed", &describe(b), "")),
            (None, None) => {}
        }
    }
    let ledger = |p: &Project| -> [(&'static str, Value); 4] {
        [
            (
                "floor",
                serde_json::to_value(&p.floor).unwrap_or(Value::Null),
            ),
            (
                "stock",
                serde_json::to_value(&p.stock).unwrap_or(Value::Null),
            ),
            (
                "floor links",
                serde_json::to_value(&p.floor_links).unwrap_or(Value::Null),
            ),
            ("imports", import_ids(p)),
        ]
    };
    for ((name, b), (_, a)) in ledger(before).into_iter().zip(ledger(after)) {
        if b != a {
            let mut found = Vec::new();
            diff(&b, &a, "", 1, &mut found);
            out.extend(
                found
                    .into_iter()
                    .map(|(field, old, new)| change(name, &field, &old, &new)),
            );
        }
    }
    if out.len() > MAX_CHANGES {
        let left = out.len() - (MAX_CHANGES - 1);
        out.truncate(MAX_CHANGES - 1);
        out.push(change("", &format!("and {left} more changes"), "", ""));
    }
    out
}

/// Put a command's changes on its audit entries (C15-19). A command that writes several entries
/// (cancel an order and its open lays) gets each record's changes on the entry that names the
/// record; the rest go on the first entry.
pub fn attach(entries: &mut [History], changes: Vec<Change>) {
    match entries.len() {
        0 => {}
        1 => entries[0].changes = changes,
        n => {
            let mut lists: Vec<Vec<Change>> = vec![Vec::new(); n];
            for c in changes {
                let at = entries
                    .iter()
                    .position(|h| !c.record.is_empty() && names(&h.action, &c.record))
                    .unwrap_or(0);
                lists[at].push(c);
            }
            for (h, list) in entries.iter_mut().zip(lists) {
                h.changes = list;
            }
        }
    }
}
/// An audit action names a record as `put:<id>` or `<id>:<what happened>`.
fn names(action: &str, record: &str) -> bool {
    action.split(':').take(2).any(|part| part == record)
}

/// Parts of the project that differ: `records/<id>` for records and `<ledger>/<part>/<item>`
/// for floor and stock items. Two writes conflict only when they touch the same key.
pub fn touched(before: &Project, after: &Project) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    // fix15a (C15-04): records shared by both versions were not touched (pointer check).
    for (id, a) in after.records.changed_since(&before.records) {
        let differs = match (before.records.get(id), a) {
            (Some(b), Some(a)) => bytes(&b.entity) != bytes(&a.entity) || b.status != a.status,
            _ => true,
        };
        if differs {
            keys.insert(format!("records/{id}"));
        }
    }
    let parts = |p: &Project| -> [(&'static str, Value); 6] {
        [
            (
                "floor",
                serde_json::to_value(&p.floor).unwrap_or(Value::Null),
            ),
            (
                "stock",
                serde_json::to_value(&p.stock).unwrap_or(Value::Null),
            ),
            (
                "floor_links",
                serde_json::to_value(&p.floor_links).unwrap_or(Value::Null),
            ),
            (
                "pattern_basis",
                serde_json::to_value(&p.pattern_basis).unwrap_or(Value::Null),
            ),
            (
                "stale",
                serde_json::to_value(&p.stale).unwrap_or(Value::Null),
            ),
            ("imports", import_ids(p)),
        ]
    };
    for ((name, b), (_, a)) in parts(before).into_iter().zip(parts(after)) {
        if b != a {
            key_paths(&b, &a, name, 0, &mut keys);
        }
    }
    if before.name != after.name {
        keys.insert("name".into());
    }
    keys
}

/// Records a command names (an order id, a lay id, a roll id ...). A write that names a record
/// another user changed since the writer loaded it conflicts, even if it does not change it.
pub fn mentioned(command: &Value, p: &Project) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    walk_strings(command, &mut |s| {
        if p.records.contains_key(s) {
            out.insert(format!("records/{s}"));
        }
    });
    out
}

/// One line for a record: its kind and the name people use for it.
pub fn describe(r: &Record) -> String {
    match &r.entity {
        Entity::Style { name, .. } => format!("style {name}"),
        Entity::Order { po_number, .. } => format!("order {po_number}"),
        Entity::MarkerOrder { .. } => format!("marker order {}", r.id),
        Entity::Marker { name, version, .. } => format!("marker {name} v{version}"),
        Entity::CutPlan { name, .. } => format!("cut plan {name}"),
        Entity::Lay { plies, colour, .. } => format!("lay {} ({colour}, {plies} plies)", r.id),
        Entity::Roll { roll, colour, .. } => {
            format!("roll {} ({colour}, {:.1} m)", r.id, roll.measured_length_m)
        }
        Entity::Bundle { size, quantity, .. } => {
            format!("bundle {} ({size}, {quantity})", r.id)
        }
        Entity::FloorRecord {
            stage, quantity, ..
        } => format!("floor record {} ({stage}, {quantity})", r.id),
        Entity::PatternRevision { number, .. } => format!("pattern revision {number}"),
    }
}

fn change(record: &str, field: &str, old: &str, new: &str) -> Change {
    Change {
        record: record.into(),
        field: field.into(),
        old: short(old),
        new: short(new),
    }
}

fn bytes<T: serde::Serialize>(v: &T) -> Vec<u8> {
    serde_json::to_vec(v).unwrap_or_default()
}

fn import_ids(p: &Project) -> Value {
    Value::Array(
        p.imports
            .iter()
            .map(|b| serde_json::json!({"id": b.id, "file": b.file_name}))
            .collect(),
    )
}

fn record_changes(id: &str, b: &Record, a: &Record, out: &mut Vec<Change>) {
    if b.status != a.status {
        out.push(change(id, "status", &b.status, &a.status));
    }
    let (eb, ea) = (bytes(&b.entity), bytes(&a.entity));
    if eb == ea {
        return;
    }
    let data = |v: &[u8]| -> Value {
        serde_json::from_slice::<Value>(v)
            .ok()
            .and_then(|v| v.get("data").cloned())
            .unwrap_or(Value::Null)
    };
    let mut found = Vec::new();
    diff(&data(&eb), &data(&ea), "", 1, &mut found);
    out.extend(
        found
            .into_iter()
            .map(|(field, old, new)| change(id, &plain_field(&field), &old, &new)),
    );
}

/// Shorter words for the most common fields: `quantities › Navy S › quantity` is
/// `quantity Navy S`; a roll's own fields lose the `roll ›` prefix.
fn plain_field(field: &str) -> String {
    if let Some(rest) = field.strip_prefix("quantities › ")
        && let Some(key) = rest.strip_suffix(" › quantity")
    {
        return format!("quantity {key}");
    }
    field.strip_prefix("roll › ").unwrap_or(field).to_string()
}

/// Field label: `delivery_date` -> `delivery date`.
fn label(key: &str) -> String {
    key.replace('_', " ")
}

fn join(path: &str, part: &str) -> String {
    if path.is_empty() {
        part.to_string()
    } else {
        format!("{path} › {part}")
    }
}

/// Identity of an array item, so lists are compared item by item: an id, or colour and size.
fn item_key(v: &Value) -> Option<String> {
    let o = v.as_object()?;
    for k in [
        "id",
        "roll_id",
        "lay_id",
        "external_id",
        "bundle_id",
        "defect_id",
    ] {
        if let Some(s) = o.get(k).and_then(Value::as_str) {
            return Some(s.to_string());
        }
    }
    match (
        o.get("colour").and_then(Value::as_str),
        o.get("size").and_then(Value::as_str),
    ) {
        (Some(c), Some(s)) => Some(format!("{c} {s}")),
        _ => None,
    }
}

fn keyed(items: &[Value]) -> Option<Vec<(String, &Value)>> {
    let mut seen = BTreeSet::new();
    items
        .iter()
        .map(|v| {
            let k = item_key(v)?;
            seen.insert(k.clone()).then_some((k, v))
        })
        .collect()
}

/// A value as people read it: numbers without noise, text without quotes, short lists inline.
fn render(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() != 0.0 => {
                let s = format!("{f:.3}");
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
            _ => n.to_string(),
        },
        Value::String(s) => s.clone(),
        Value::Array(items) if items.iter().all(|i| !i.is_object() && !i.is_array()) => {
            items.iter().map(render).collect::<Vec<_>>().join(", ")
        }
        Value::Array(items) => format!("{} items", items.len()),
        Value::Object(o) => {
            // A short summary of an object: its first few plain fields.
            let parts: Vec<String> = o
                .iter()
                .filter(|(_, v)| !v.is_object() && !v.is_array() && !v.is_null())
                .take(4)
                .map(|(k, v)| format!("{} {}", label(k), render(v)))
                .collect();
            if parts.is_empty() {
                "details".into()
            } else {
                parts.join(", ")
            }
        }
    }
}

fn short(s: &str) -> String {
    if s.chars().count() <= MAX_TEXT {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(MAX_TEXT - 1).collect::<String>())
    }
}

/// Field-level differences: (field, old, new).
fn diff(b: &Value, a: &Value, path: &str, depth: usize, out: &mut Vec<(String, String, String)>) {
    // fix15a: 2 and 2.0 are no change (a record that went through the browser).
    if crate::engine::same_json(b, a) || out.len() > MAX_CHANGES * 2 {
        return;
    }
    let field = |p: &str| {
        if p.is_empty() {
            "value".to_string()
        } else {
            p.to_string()
        }
    };
    match (b, a) {
        (Value::Object(ob), Value::Object(oa)) if depth <= MAX_DEPTH => {
            let keys: BTreeSet<&String> = ob.keys().chain(oa.keys()).collect();
            for k in keys {
                let (vb, va) = (
                    ob.get(k).unwrap_or(&Value::Null),
                    oa.get(k).unwrap_or(&Value::Null),
                );
                diff(vb, va, &join(path, &label(k)), depth + 1, out);
            }
        }
        (Value::Array(ib), Value::Array(ia)) if depth <= MAX_DEPTH => {
            if let (Some(kb), Some(ka)) = (keyed(ib), keyed(ia)) {
                for (k, va) in &ka {
                    match kb.iter().find(|(x, _)| x == k) {
                        Some((_, vb)) => diff(vb, va, &join(path, k), depth + 1, out),
                        None => out.push((join(path, k), String::new(), render(va))),
                    }
                }
                for (k, vb) in &kb {
                    if !ka.iter().any(|(x, _)| x == k) {
                        out.push((join(path, k), render(vb), "removed".into()));
                    }
                }
            } else {
                let (rb, ra) = (render(b), render(a));
                if rb.chars().count() <= MAX_TEXT && ra.chars().count() <= MAX_TEXT && rb != ra {
                    out.push((field(path), rb, ra));
                } else if ib.len() == ia.len() && ib.len() <= 12 {
                    for (i, (vb, va)) in ib.iter().zip(ia).enumerate() {
                        diff(vb, va, &join(path, &format!("{}", i + 1)), depth + 1, out);
                    }
                } else {
                    out.push((
                        field(path),
                        format!("{} items", ib.len()),
                        format!("{} items", ia.len()),
                    ));
                }
            }
        }
        (Value::Object(_) | Value::Array(_), _) | (_, Value::Object(_) | Value::Array(_))
            if depth > MAX_DEPTH || (b.is_null() != a.is_null()) =>
        {
            if b.is_null() {
                out.push((field(path), String::new(), render(a)));
            } else if a.is_null() {
                out.push((field(path), render(b), String::new()));
            } else {
                out.push((field(path), "changed".into(), "changed".into()));
            }
        }
        _ => out.push((field(path), render(b), render(a))),
    }
}

/// Keys of the parts of a ledger that differ, down to list items (`floor/lays/L-004`).
fn key_paths(b: &Value, a: &Value, path: &str, depth: usize, keys: &mut BTreeSet<String>) {
    if b == a {
        return;
    }
    if depth >= 3 {
        keys.insert(path.to_string());
        return;
    }
    match (b, a) {
        (Value::Object(ob), Value::Object(oa)) => {
            let names: BTreeSet<&String> = ob.keys().chain(oa.keys()).collect();
            for k in names {
                let (vb, va) = (
                    ob.get(k).unwrap_or(&Value::Null),
                    oa.get(k).unwrap_or(&Value::Null),
                );
                key_paths(vb, va, &format!("{path}/{k}"), depth + 1, keys);
            }
        }
        (Value::Array(ib), Value::Array(ia)) => match (keyed(ib), keyed(ia)) {
            (Some(kb), Some(ka)) => {
                let all: BTreeSet<&String> = kb.iter().chain(&ka).map(|(k, _)| k).collect();
                for k in all {
                    let vb = kb.iter().find(|(x, _)| x == k).map(|(_, v)| *v);
                    let va = ka.iter().find(|(x, _)| x == k).map(|(_, v)| *v);
                    if vb != va {
                        keys.insert(format!("{path}/{k}"));
                    }
                }
            }
            _ => {
                keys.insert(path.to_string());
            }
        },
        _ => {
            keys.insert(path.to_string());
        }
    }
}

fn walk_strings(v: &Value, f: &mut impl FnMut(&str)) {
    match v {
        Value::String(s) => f(s),
        Value::Array(items) => items.iter().for_each(|i| walk_strings(i, f)),
        Value::Object(o) => o.values().for_each(|i| walk_strings(i, f)),
        _ => {}
    }
}
