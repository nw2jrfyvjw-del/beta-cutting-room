//! fix15a (C15-04, C15-05): what one command changed, so a change is saved and sent as the
//! changed records only, never as the whole job database.
//!
//! The shape is the shared server's (fix15b): `{from, to, records: {<id>: Record | null},
//! parts: {<field>: value | null}, audit: [History appended after audit_from], audit_from}`.
//! `parts` holds whole top-level fields other than records, audit and revision (floor, stock,
//! floor_links, pattern_basis, stale, imports, name, schema_version). The browser store writes
//! a delta to IndexedDB record by record, and the browser's Rust worker applies the server's.
use crate::model::{History, Project, Record};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Delta {
    /// Revision before the change.
    pub from: u64,
    /// Revision after the change.
    pub to: u64,
    /// New or changed records (`Some`) and removed ones (`None`, JSON null).
    #[serde(default)]
    pub records: BTreeMap<String, Option<Record>>,
    /// Changed top-level fields (JSON null: empty or absent).
    #[serde(default)]
    pub parts: Map<String, Value>,
    /// Audit entries from index `audit_from` on (normally the old length: entries appended).
    #[serde(default)]
    pub audit: Vec<History>,
    #[serde(default)]
    pub audit_from: usize,
}

impl Delta {
    /// Nothing changed (a read, or a write that changed nothing).
    pub fn is_empty(&self) -> bool {
        self.from == self.to
            && self.records.is_empty()
            && self.parts.is_empty()
            && self.audit.is_empty()
    }
}

/// The top-level fields carried in `parts`, as JSON (null when empty or absent).
fn parts(p: &Project) -> [(&'static str, Value); 8] {
    fn json<T: Serialize>(v: &T) -> Value {
        serde_json::to_value(v).unwrap_or(Value::Null)
    }
    let empty_null = |v: Value| match &v {
        Value::Object(m) if m.is_empty() => Value::Null,
        Value::Array(a) if a.is_empty() => Value::Null,
        _ => v,
    };
    [
        ("floor", json(&p.floor)),
        ("floor_links", empty_null(json(&p.floor_links))),
        (
            "stock",
            if p.stock.is_empty() {
                Value::Null
            } else {
                json(&p.stock)
            },
        ),
        ("pattern_basis", empty_null(json(&p.pattern_basis))),
        ("stale", empty_null(json(&p.stale))),
        ("imports", empty_null(json(&p.imports))),
        ("name", json(&p.name)),
        ("schema_version", json(&p.schema_version)),
    ]
}

/// The changes from `before` to `after`. Records are compared by pointer first (see
/// [`crate::Records`]), so the cost follows the size of the change, not of the database.
pub fn diff(before: &Project, after: &Project) -> Delta {
    let mut d = Delta {
        from: before.revision,
        to: after.revision,
        ..Delta::default()
    };
    for (id, r) in after.records.changed_since(&before.records) {
        d.records.insert(id.to_string(), r.cloned());
    }
    for ((name, b), (_, a)) in parts(before).into_iter().zip(parts(after)) {
        if b != a {
            d.parts.insert(name.to_string(), a);
        }
    }
    let keep = before.audit.len();
    let prefix_kept = after.audit.len() >= keep
        && (keep == 0
            || serde_json::to_vec(&before.audit[keep - 1]).ok()
                == serde_json::to_vec(&after.audit[keep - 1]).ok());
    if prefix_kept {
        d.audit_from = keep;
        d.audit = after.audit[keep..].to_vec();
    } else {
        d.audit_from = 0;
        d.audit = after.audit.clone();
    }
    d
}

/// Apply a delta made from this project's revision.
pub fn apply(p: &mut Project, d: &Delta) -> Result<()> {
    ensure!(
        p.revision == d.from,
        "These changes were made from revision {}, but this copy is at revision {}. Load the latest copy.",
        d.from,
        p.revision
    );
    ensure!(
        d.audit_from <= p.audit.len(),
        "These changes skip part of the audit log. Load the latest copy."
    );
    for (id, r) in &d.records {
        match r {
            Some(r) => {
                ensure!(&r.id == id, "Changed record {id} has another id");
                p.records.insert(id.clone(), r.clone());
            }
            None => {
                p.records.remove(id);
            }
        }
    }
    for (name, v) in &d.parts {
        let null = v.is_null();
        let v = v.clone();
        match name.as_str() {
            "floor" => p.floor = serde_json::from_value(v).context("floor")?,
            "floor_links" => {
                p.floor_links = if null {
                    BTreeMap::new()
                } else {
                    serde_json::from_value(v)?
                }
            }
            "stock" => {
                p.stock = if null {
                    Default::default()
                } else {
                    serde_json::from_value(v)?
                }
            }
            "pattern_basis" => {
                p.pattern_basis = if null {
                    BTreeMap::new()
                } else {
                    serde_json::from_value(v)?
                }
            }
            "stale" => {
                p.stale = if null {
                    BTreeMap::new()
                } else {
                    serde_json::from_value(v)?
                }
            }
            "imports" => {
                p.imports = if null {
                    Vec::new()
                } else {
                    serde_json::from_value(v)?
                }
            }
            "name" => p.name = serde_json::from_value(v)?,
            "schema_version" => p.schema_version = serde_json::from_value(v)?,
            other => anyhow::bail!("Unknown part {other} in the changes"),
        }
    }
    p.audit.truncate(d.audit_from);
    p.audit.extend(d.audit.iter().cloned());
    p.revision = d.to;
    Ok(())
}
