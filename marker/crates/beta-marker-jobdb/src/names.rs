//! Human names for planned lays and markers (fix12, C12-02).
//!
//! A cut plan used to name its lays `plan-<uuid>:lay:0` and its markers `plan-<uuid>-1`.
//! These names reached the order screen, the floor, the lay sheet and every bundle ticket.
//! Now a new lay gets the next factory lay number (`L-012`) and a new marker a name from the
//! default marker naming rule (`pique-S1-M2-L2-XL2-XXL1-175cm`). The UUID stays inside the plan id.
//! [`migrate`] renames lays and markers that were saved with the old names.
use crate::*;
use anyhow::Result;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeMap;

const SIZES: [&str; 12] = [
    "XXXS", "XXS", "XS", "S", "M", "L", "XL", "XXL", "XXXL", "3XL", "4XL", "5XL",
];

/// Garment size order: XS, S, M, L, XL, XXL..., then numbers, then text.
pub fn by_size(a: &str, b: &str) -> Ordering {
    let rank = |s: &str| SIZES.iter().position(|x| x.eq_ignore_ascii_case(s.trim()));
    match (rank(a), rank(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
            (Ok(x), Ok(y)) => x.total_cmp(&y),
            _ => a.cmp(b),
        },
    }
}

/// Short fabric code for names and files: "Single jersey 180 GSM, 100% cotton" -> "single-jersey".
pub fn fabric_code(name: &str) -> String {
    let first = name.split(',').next().unwrap_or(name);
    let words: Vec<&str> = first.split_whitespace().collect();
    let weight = |w: &str| {
        let w = w.to_ascii_lowercase();
        w.starts_with("gsm") || w.starts_with("g/m") || w == "oz" || w.starts_with("oz/")
    };
    let mut keep = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let lower = w.to_ascii_lowercase();
        let number = w.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '/');
        let is_number = !number.is_empty() && number.parse::<f64>().is_ok();
        if is_number
            && (lower.ends_with("gsm")
                || lower.ends_with("oz")
                || words.get(i + 1).is_some_and(|n| weight(n)))
        {
            break;
        }
        keep.push(*w);
    }
    let joined = keep.join(" ");
    let text = if keep.is_empty() { first } else { &joined }.to_lowercase();
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "fabric".into() } else { out }
}

/// "S1-M2-L2-XL2-XXL1-3XL1": the size ratio in size order. fix13a (C13-15): a dash between
/// sizes, so "XXL1-3XL1" never reads as "XXL 13".
pub fn ratio_text(ratio: &Ratio) -> String {
    let mut sizes: Vec<(&String, &u32)> = ratio.iter().filter(|(_, n)| **n > 0).collect();
    sizes.sort_by(|a, b| by_size(a.0, b.0));
    sizes
        .iter()
        .map(|(s, n)| format!("{}{n}", s.replace(|c: char| !c.is_ascii_alphanumeric(), "")))
        .collect::<Vec<_>>()
        .join("-")
}

/// "175cm", "152.4cm".
pub fn width_text(width_mm: f64) -> String {
    let cm = (width_mm / 10.0 * 10.0).round() / 10.0;
    if (cm - cm.round()).abs() < 1e-9 {
        format!("{}cm", cm.round() as i64)
    } else {
        format!("{cm:.1}cm")
    }
}

/// The default marker naming rule `{fabric}-{ratio}-{width}` (the same rule the marker save
/// dialog starts with).
pub fn marker_name(fabric_name: &str, ratio: &Ratio, width_mm: f64) -> String {
    format!(
        "{}-{}-{}",
        fabric_code(fabric_name),
        ratio_text(ratio),
        width_text(width_mm)
    )
}

/// Next version of a marker name in one order and fabric group.
pub fn next_marker_version(p: &Project, order_id: &str, group: &str, name: &str) -> u32 {
    p.records
        .values()
        .filter_map(|r| match &r.entity {
            Entity::Marker {
                name: n,
                marker_order_id,
                version,
                ..
            } if n == name => match p.records.get(marker_order_id).map(|m| &m.entity) {
                Some(Entity::MarkerOrder {
                    order_id: o,
                    fabric_group_id: g,
                    ..
                }) if o == order_id && g == group => Some(*version),
                _ => None,
            },
            _ => None,
        })
        .max()
        .unwrap_or(0)
        + 1
}

fn lay_number(id: &str) -> Option<u32> {
    let rest = id.strip_prefix("L-")?;
    (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        .then(|| rest.parse().ok())
        .flatten()
}

/// The next free factory lay number: one more than any `L-nnn` lay in the job database or
/// on the cutting floor.
pub fn next_lay_number(p: &Project) -> u32 {
    let jobs = p.records.keys().filter_map(|id| lay_number(id));
    let floor = p
        .floor
        .iter()
        .flat_map(|f| f.lays.iter())
        .filter_map(|l| lay_number(&l.id));
    let links = p.floor_links.keys().filter_map(|id| lay_number(id));
    jobs.chain(floor).chain(links).max().unwrap_or(0) + 1
}

/// "L-012".
pub fn lay_id(number: u32) -> String {
    format!("L-{number:03}")
}

/// True for a lay id made by the old cut plan code (`<plan>:lay:<n>`).
fn old_lay_id(id: &str) -> bool {
    id.rsplit_once(":lay:").is_some_and(|(plan, n)| {
        !plan.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Replace every old id inside `s`. An old id ends with digits, so a match must not be
/// followed by another digit (`...:lay:1` is not part of `...:lay:10`).
fn replace_ids(s: &str, map: &[(String, String)]) -> Option<String> {
    if !s.contains(":lay:") {
        return None;
    }
    let mut out = s.to_string();
    let mut changed = false;
    for (old, new) in map {
        let mut from = 0;
        while let Some(at) = out[from..].find(old.as_str()) {
            let start = from + at;
            let end = start + old.len();
            if out[end..].starts_with(|c: char| c.is_ascii_digit()) {
                from = end;
                continue;
            }
            out.replace_range(start..end, new);
            from = start + new.len();
            changed = true;
        }
    }
    changed.then_some(out)
}

fn rewrite(v: &mut Value, map: &[(String, String)]) {
    match v {
        Value::String(s) => {
            if let Some(n) = replace_ids(s, map) {
                *s = n;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rewrite(x, map)),
        Value::Object(o) => {
            let keys: Vec<String> = o.keys().cloned().collect();
            for k in keys {
                let mut value = o.remove(&k).unwrap_or(Value::Null);
                rewrite(&mut value, map);
                let key = replace_ids(&k, map).unwrap_or(k);
                o.insert(key, value);
            }
        }
        _ => {}
    }
}

/// Replace whole lay numbers inside `s` in one pass: "L-001" in "L-001" or "L-001/B2", not in
/// "XL-001" or "L-0012".
fn replace_lay_numbers(s: &str, map: &BTreeMap<&str, &str>) -> Option<String> {
    if !s.contains("L-") {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    let mut changed = false;
    let mut i = 0;
    'scan: while i < s.len() {
        let before_ok = i == 0 || !s[..i].ends_with(|c: char| c.is_ascii_alphanumeric());
        if before_ok && s[i..].starts_with("L-") {
            for (old, new) in map {
                if s[i..].starts_with(old)
                    && !s[i + old.len()..].starts_with(|c: char| c.is_ascii_digit())
                {
                    out.push_str(new);
                    i += old.len();
                    changed = true;
                    continue 'scan;
                }
            }
        }
        let c = s[i..].chars().next().unwrap_or_default();
        out.push(c);
        i += c.len_utf8();
    }
    changed.then_some(out)
}
fn rewrite_lay_numbers(v: &mut Value, map: &BTreeMap<&str, &str>) {
    match v {
        Value::String(s) => {
            if let Some(n) = replace_lay_numbers(s, map) {
                *s = n;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rewrite_lay_numbers(x, map)),
        Value::Object(o) => {
            let keys: Vec<String> = o.keys().cloned().collect();
            for k in keys {
                let mut value = o.remove(&k).unwrap_or(Value::Null);
                rewrite_lay_numbers(&mut value, map);
                let key = replace_lay_numbers(&k, map).unwrap_or(k);
                o.insert(key, value);
            }
        }
        _ => {}
    }
}
/// Give the lays `ids` the lay numbers from `first` on (C13-14: an imported job database
/// whose L-numbers are taken here). Every reference follows (bundles, floor links, the floor
/// ledger, history). Returns the (old, new) pairs.
pub fn renumber_lays(p: &mut Project, ids: &[String], first: u32) -> Result<Vec<(String, String)>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let first = first.max(next_lay_number(p));
    let pairs: Vec<(String, String)> = (first..)
        .zip(ids)
        .map(|(n, id)| (id.clone(), lay_id(n)))
        .collect();
    let map: BTreeMap<&str, &str> = pairs
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let mut value = serde_json::to_value(&*p)?;
    rewrite_lay_numbers(&mut value, &map);
    *p = serde_json::from_value(value)?;
    Ok(pairs)
}

/// Rename lays and markers saved with database-key names: lays to the next `L-nnn` numbers
/// (in the order they were made) and markers to the naming rule. Every reference (bundles,
/// floor links, floor lays, stock ledger, audit) follows. Returns true when anything changed.
pub fn migrate(p: &mut Project, now: u64) -> Result<bool> {
    let mut lays: Vec<(&String, u64)> = p
        .records
        .iter()
        .filter(|(id, r)| matches!(r.entity, Entity::Lay { .. }) && old_lay_id(id))
        .map(|(id, r)| (id, r.created_at))
        .collect();
    let markers: Vec<String> = p
        .records
        .iter()
        .filter(|(id, r)| match &r.entity {
            Entity::Marker { name, .. } => id
                .rsplit_once(":marker:")
                .and_then(|(plan, i)| i.parse::<usize>().ok().map(|i| (plan, i)))
                .is_some_and(|(plan, i)| *name == format!("{plan}-{}", i + 1)),
            _ => false,
        })
        .map(|(id, _)| id.clone())
        .collect();
    if lays.is_empty() && markers.is_empty() {
        return Ok(false);
    }
    // Lays: one plan's lays together, in plan order (lay 0, 1, 2 ...).
    lays.sort_by(|a, b| {
        let (pa, na) = a.0.rsplit_once(":lay:").unwrap_or((a.0, "0"));
        let (pb, nb) = b.0.rsplit_once(":lay:").unwrap_or((b.0, "0"));
        a.1.cmp(&b.1).then_with(|| pa.cmp(pb)).then_with(|| {
            na.parse::<u64>()
                .unwrap_or(0)
                .cmp(&nb.parse::<u64>().unwrap_or(0))
        })
    });
    let mut map: Vec<(String, String)> = (next_lay_number(p)..)
        .zip(&lays)
        .map(|(number, (old, _))| ((*old).clone(), lay_id(number)))
        .collect();
    // Longest first, so a long id is never cut by a shorter one.
    map.sort_by_key(|m| std::cmp::Reverse(m.0.len()));
    let mut names = Vec::new();
    for id in &markers {
        let Some(Entity::Marker {
            marker_order_id, ..
        }) = p.records.get(id).map(|r| &r.entity)
        else {
            continue;
        };
        let Some(Entity::MarkerOrder {
            order_id,
            fabric_group_id,
            size_ratio,
            width_mm,
            ..
        }) = p.records.get(marker_order_id).map(|r| r.entity.clone())
        else {
            continue;
        };
        let fabric = match p.records.get(&order_id).map(|r| &r.entity) {
            Some(Entity::Order { fabric_groups, .. }) => fabric_groups
                .iter()
                .find(|f| f.id == fabric_group_id)
                .map_or(fabric_group_id.clone(), |f| f.name.clone()),
            _ => fabric_group_id.clone(),
        };
        let name = marker_name(&fabric, &size_ratio, width_mm);
        let version = next_marker_version(p, &order_id, &fabric_group_id, &name);
        if let Some(r) = p.records.get_mut(id)
            && let Entity::Marker {
                name: n,
                version: v,
                ..
            } = &mut r.entity
        {
            names.push(format!("{n} -> {name} v{version}"));
            *n = name;
            *v = version;
        }
    }
    if !map.is_empty() {
        let mut value = serde_json::to_value(&*p)?;
        rewrite(&mut value, &map);
        *p = serde_json::from_value(value)?;
    }
    p.revision = p.revision.saturating_add(1);
    p.audit.push(History::new(
        now,
        "beta",
        format!(
            "rename:{} lays to L-numbers, {} markers to the naming rule",
            map.len(),
            names.len()
        ),
    ));
    Ok(true)
}
