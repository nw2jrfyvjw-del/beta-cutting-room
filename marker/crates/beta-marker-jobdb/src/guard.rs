//! fix16a (C16-01): the cutting-room rules for every write, whatever command or file made it.
//!
//! The commands that make and move lays (cut plan, floor, stock, corrections) each check their own
//! step. A record write (`put`), an import or a project file could still hold a lay, cut plan,
//! bundle or floor record those commands would refuse. `check_changes` looks at what a write
//! changed, after the command ran, and `check_file` at a whole project file:
//! - a new lay starts as `planned`; it is started, spread and cut step by step;
//! - a cancelled order gets no new lay, cut plan, bundle or floor record, and its lays do not move
//!   on (a cut lay may still be bundled); a complete or archived order gets no new lay or cut plan,
//!   and its planned lays do not start;
//! - a lay that plans more garments than before stays within the order and its approved overcut,
//!   unless a named person accepted the excess (history line `over order accepted: N ...`);
//! - a new bundle starts as `created`.
use crate::*;
use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;

/// How the changes were made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Source {
    /// An ordinary command (put, plan, floor, stock, corrections, record import).
    Command,
    /// The reviewed history import: its lays are past cuts and may arrive already cut.
    History,
    /// A complete project already checked by check_file; retain existing started parents.
    File,
}

/// (order id, PO, order status) of a marker.
fn order_of_marker(p: &Project, marker_id: &str) -> Option<(String, String, String)> {
    let Entity::Marker {
        marker_order_id, ..
    } = &p.records.get(marker_id)?.entity
    else {
        return None;
    };
    let Entity::MarkerOrder { order_id, .. } = &p.records.get(marker_order_id)?.entity else {
        return None;
    };
    order_by_id(p, order_id)
}
fn order_by_id(p: &Project, order_id: &str) -> Option<(String, String, String)> {
    let o = p.records.get(order_id)?;
    let Entity::Order { po_number, .. } = &o.entity else {
        return None;
    };
    Some((order_id.to_string(), po_number.clone(), o.status.clone()))
}
/// (order id, PO, order status) of a lay, cut plan, bundle or floor record.
pub(crate) fn order_of(p: &Project, e: &Entity) -> Option<(String, String, String)> {
    match e {
        Entity::Lay { marker_id, .. } => order_of_marker(p, marker_id),
        Entity::CutPlan { order_id, .. } => order_by_id(p, order_id),
        Entity::Bundle { lay_id, .. } => order_of(p, &p.records.get(lay_id)?.entity),
        Entity::FloorRecord { bundle_id, .. } => order_of(p, &p.records.get(bundle_id)?.entity),
        _ => None,
    }
}
/// Colour and garments per size a lay entity plans (ratio × passes).
fn planned(p: &Project, e: &Entity) -> Option<(String, BTreeMap<String, u64>)> {
    let Entity::Lay {
        marker_id,
        plies,
        colour,
        ..
    } = e
    else {
        return None;
    };
    let Entity::Marker {
        marker_order_id, ..
    } = &p.records.get(marker_id)?.entity
    else {
        return None;
    };
    let Entity::MarkerOrder {
        size_ratio,
        lay_type,
        ..
    } = &p.records.get(marker_order_id)?.entity
    else {
        return None;
    };
    let passes = u64::from(*plies / lay_type.layers());
    Some((
        colour.clone(),
        size_ratio
            .iter()
            .map(|(s, q)| (s.clone(), u64::from(*q) * passes))
            .collect(),
    ))
}
/// True when the lay `new` plans a garment the lay `old` did not: a new lay, more plies, another
/// colour, or a marker with more of a size.
pub(crate) fn plans_more(
    before: &Project,
    old: Option<&Entity>,
    after: &Project,
    new: &Entity,
) -> bool {
    let Some((colour, now)) = planned(after, new) else {
        return false;
    };
    let Some((was_colour, was)) = old.and_then(|o| planned(before, o)) else {
        return true;
    };
    colour != was_colour
        || now
            .iter()
            .any(|(s, n)| *n > was.get(s).copied().unwrap_or(0))
}
fn new_lay_message(id: &str, status: &str) -> String {
    format!(
        "A new lay starts as planned, so {id} cannot be saved as {status}. Start, spread and cut it step by step (order screen, Lays; or the cutting floor): each step checks the order, the marker and the cloth. Cuts made before BETA come in through File, Import history."
    )
}

/// Resolve garment identity from the saved production basis, never an editable group position.
pub(crate) fn main_fabric<'a>(p: &'a Project, order: &str) -> Option<&'a str> {
    p.records.values().find_map(|r| match &r.entity {
        Entity::MarkerOrder {
            order_id, rules, ..
        } if order_id == order => rules
            .get("beta_production_main_fabric")
            .and_then(|v| v.as_str()),
        _ => None,
    })
}
pub(crate) fn main_marker(p: &Project, marker: &str) -> bool {
    let Some(Entity::Marker {
        marker_order_id, ..
    }) = p.records.get(marker).map(|r| &r.entity)
    else {
        return false;
    };
    matches!(p.records.get(marker_order_id).map(|r| &r.entity), Some(Entity::MarkerOrder { fabric_group_id, rules, .. }) if rules.get("beta_production_main_fabric").and_then(|v| v.as_str()) == Some(fabric_group_id.as_str()))
}
fn kit_snapshot(file: &serde_json::Value) -> serde_json::Value {
    match file["pieces"].as_array() {
        Some(pieces) => {
            serde_json::json!({"source_style":file,"pattern_hash":crate::revisions::pattern_hash(file),"pieces":pieces.iter().map(|v| serde_json::json!({
            "id":v["id"], "material":v["material"],
            "quantity":v.get("quantity").unwrap_or(&serde_json::json!(1)),
            "mirror_quantity":v.get("mirror_quantity").unwrap_or(&serde_json::json!(0))
        })).collect::<Vec<_>>()})
        }
        None => {
            serde_json::json!({"job":file["job"],"source_style":file,"pattern_hash":crate::revisions::pattern_hash(file)})
        }
    }
}
/// An unrelated fabric's revision does not invalidate this fabric's saved kit.
fn same_group_kit(
    snapshot: &serde_json::Value,
    file: &serde_json::Value,
    group: &str,
    primary: bool,
) -> bool {
    let current = kit_snapshot(file);
    if crate::engine::same_json(snapshot, &current) {
        return true;
    }
    let Some(pieces) = current["pieces"].as_array() else {
        return false;
    };
    let materials: std::collections::BTreeSet<_> = pieces
        .iter()
        .map(|r| r["material"].as_str().unwrap_or("shell"))
        .collect();
    let material = if materials.contains(group) {
        group
    } else if primary {
        if materials.contains("shell") {
            "shell"
        } else {
            "main"
        }
    } else if group.to_lowercase().contains("rib") {
        "rib"
    } else {
        return false;
    };
    let rows = |v: &serde_json::Value| {
        let mut rows: Vec<_> = v["pieces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["material"].as_str().unwrap_or("shell") == material)
            .cloned()
            .collect();
        rows.sort_by_key(|r| {
            (
                r["id"].as_str().unwrap_or("").to_string(),
                r["size"].as_str().unwrap_or("").to_string(),
            )
        });
        rows
    };
    let expected = rows(&current);
    !expected.is_empty()
        && crate::engine::same_json(
            &serde_json::json!(expected),
            &serde_json::json!(rows(snapshot)),
        )
}
pub(crate) fn capture_production(p: &mut Project) {
    let snapshots: Vec<_> = p.records.values().filter_map(|r| {
        let Entity::MarkerOrder { order_id, rules, .. } = &r.entity else { return None };
        if rules.get("beta_required_kit").is_some() { return None; }
        let Entity::Order { style_id, .. } = &p.records.get(order_id)?.entity else { return None };
        let Entity::Style { style_file, .. } = &p.records.get(style_id)?.entity else { return None };
        let mut r = r.clone();
        if let Entity::MarkerOrder { rules, .. } = &mut r.entity {
            if !rules.is_object() { let legacy = rules.clone(); *rules = serde_json::json!({"beta_legacy_rules":legacy,"beta_legacy_rules_wrapped":true}); }
            rules["beta_required_kit"] = kit_snapshot(style_file);
        }
        Some(r)
    }).collect();
    for r in snapshots {
        p.records.insert(r.id.clone(), r);
    }
    let changes: Vec<_> = p
        .records
        .values()
        .filter_map(|r| {
            let Entity::MarkerOrder {
                order_id, rules, ..
            } = &r.entity
            else {
                return None;
            };
            if rules.get("beta_production_main_fabric").is_some() {
                return None;
            }
            let group = main_fabric(p, order_id)
                .or_else(|| match &p.records.get(order_id)?.entity {
                    // One-time upgrade of a legacy record, before any editable write runs.
                    Entity::Order { fabric_groups, .. } => {
                        fabric_groups.first().map(|g| g.id.as_str())
                    }
                    _ => None,
                })?
                .to_owned();
            let mut r = r.clone();
            if let Entity::MarkerOrder { rules, .. } = &mut r.entity {
                if !rules.is_object() {
                    let legacy = std::mem::replace(rules, serde_json::json!({}));
                    rules["beta_legacy_rules"] = legacy;
                    rules["beta_legacy_rules_wrapped"] = serde_json::json!(true);
                }
                rules["beta_production_main_fabric"] = serde_json::json!(group);
            }
            Some(r)
        })
        .collect();
    for r in changes {
        p.records.insert(r.id.clone(), r);
    }
}
fn check_order_basis(before: &Project, after: &Project, order: &str, group: &str) -> Result<()> {
    if before.records.same(&after.records, order) {
        return Ok(());
    }
    let old = before
        .records
        .get(order)
        .context("Production order is missing. Open the unchanged project backup.")?;
    let new = after.records.get(order).context(
        "A production order cannot be removed. Cancel its remaining balance on the order screen.",
    )?;
    let (
        Entity::Order {
            style_id: a,
            fabric_groups: ga,
            quantities: qa,
            ..
        },
        Entity::Order {
            style_id: b,
            fabric_groups: gb,
            quantities: qb,
            ..
        },
    ) = (&old.entity, &new.entity)
    else {
        bail!("A production order cannot change kind. Create a separate record for the new work.");
    };
    if a != b
        || main_fabric(before, order) != main_fabric(after, order)
        || ga
            .iter()
            .map(|g| &g.id)
            .ne(gb.iter().take(ga.len()).map(|g| &g.id))
    {
        bail!(
            "Production has started. Keep the order style and fabric identities and sequence. Add new fabrics at the end."
        );
    }
    let facts = |g: &FabricGroup| {
        let mut v = serde_json::to_value(g).unwrap();
        v.as_object_mut().unwrap().remove("name");
        v
    };
    if ga.iter().find(|g| g.id == group).map(facts) != gb.iter().find(|g| g.id == group).map(facts)
    {
        bail!(
            "Production has started. Keep the used fabric width, layout, GSM and price. Save a new fabric for future work."
        );
    }
    let mut used_cells = std::collections::BTreeSet::new();
    for r in before.records.values() {
        let Entity::Lay { assigned_rolls, .. } = &r.entity else {
            continue;
        };
        if !crate::corrections::STARTED.contains(&r.status.as_str())
            && !(r.status == "cancelled" && !assigned_rolls.is_empty())
        {
            continue;
        }
        if order_of(before, &r.entity).is_some_and(|(id, _, _)| id == order)
            && let Some((colour, sizes)) = planned(before, &r.entity)
        {
            used_cells.extend(
                sizes
                    .into_iter()
                    .filter(|(_, n)| *n > 0)
                    .map(|(size, _)| (colour.clone(), size)),
            );
        }
    }
    for q in qa
        .iter()
        .filter(|q| used_cells.contains(&(q.colour.clone(), q.size.clone())))
    {
        if !qb.iter().any(|n| n.colour == q.colour && n.size == q.size) {
            bail!("Production has started. Keep its recorded colours and sizes.");
        }
    }
    Ok(())
}

/// A saved basis must name one existing fabric, consistently across an order's production.
pub(crate) fn validate_basis(p: &Project) -> Result<()> {
    let mut bases = BTreeMap::new();
    for r in p.records.values() {
        let Entity::MarkerOrder {
            order_id, rules, ..
        } = &r.entity
        else {
            continue;
        };
        let Some(value) = rules.get("beta_production_main_fabric") else {
            continue;
        };
        let basis = value
            .as_str()
            .context("The saved main fabric is invalid. Open an unchanged project copy.")?;
        let valid = matches!(p.records.get(order_id).map(|o|&o.entity),Some(Entity::Order {fabric_groups,..}) if fabric_groups.iter().any(|g|g.id==basis));
        if !valid {
            bail!(
                "Marker order {} refers to a missing main fabric. Open the unchanged project backup.",
                r.id
            );
        }
        if let Some(previous) = bases.insert(order_id, basis)
            && previous != basis
        {
            bail!(
                "Marker orders of {order_id} disagree about the main fabric. Open an unchanged project copy."
            );
        }
    }
    Ok(())
}

/// Import replay compares source content, excluding only the derived production basis.
pub(crate) fn same_import_entity(a: &Entity, b: &Entity) -> bool {
    fn source(entity: &Entity) -> Entity {
        let mut entity = entity.clone();
        if let Entity::MarkerOrder { rules, .. } = &mut entity
            && rules.is_object()
        {
            if rules
                .get("beta_legacy_rules_wrapped")
                .and_then(|v| v.as_bool())
                == Some(true)
                && let Some(legacy) = rules.get("beta_legacy_rules")
            {
                *rules = legacy.clone();
            } else {
                rules
                    .as_object_mut()
                    .unwrap()
                    .remove("beta_production_main_fabric");
                rules.as_object_mut().unwrap().remove("beta_required_kit");
            }
        }
        entity
    }
    crate::engine::same_entity(&source(a), &source(b))
}

/// Labels may change without changing a started lay's physical production basis.
pub(crate) fn same_production_entity(old: &Entity, new: &Entity) -> bool {
    let mut new = new.clone();
    match (old, &mut new) {
        (Entity::Marker { name: a, .. }, Entity::Marker { name: b, .. })
        | (Entity::CutPlan { name: a, .. }, Entity::CutPlan { name: b, .. }) => *b = a.clone(),
        _ => {}
    }
    crate::engine::same_entity(old, &new)
}

/// Match the marker's complete per-size kit to the style, including mirrored copies.
/// Group ids may be shop-specific; a primary group represents shell, and a rib-named
/// legacy group represents rib. Unknown groups are refused rather than guessed.
pub(crate) fn check_marker_kit(
    p: &Project,
    mo: &str,
    job: &beta_marker_core::Job,
    stored_id: Option<&str>,
) -> Result<()> {
    let Entity::MarkerOrder {
        order_id,
        fabric_group_id,
        size_ratio,
        ..
    } = &p
        .records
        .get(mo)
        .context("Marker order is missing. Reopen the saved order.")?
        .entity
    else {
        return Ok(());
    };
    let Entity::Order {
        style_id,
        fabric_groups,
        ..
    } = &p
        .records
        .get(order_id)
        .context("Production order is missing. Reopen the saved order.")?
        .entity
    else {
        return Ok(());
    };
    let Entity::Style { style_file, .. } = &p
        .records
        .get(style_id)
        .context("Style is missing. Reopen the saved style before approving.")?
        .entity
    else {
        return Ok(());
    };
    let history_kit = matches!(&p.records[mo].entity, Entity::MarkerOrder { rules, .. }
        if rules["beta_required_kit"]["source_style"]["format"] == "beta-marker.legacy-style/v1");
    if style_file["format"] == "beta-marker.legacy-style/v1" || history_kit {
        anyhow::ensure!(
            stored_id.is_some(),
            "This marker order holds reviewed history only. Link the real pattern if needed, then make a new marker order for new production."
        );
        // Only existing records in an audited history import retain the old reviewed
        // garment declaration. New approvals cannot use this compatibility route.
        if stored_id.is_some_and(|id| {
            p.imports.iter().any(|batch| {
                batch.record_ids.iter().any(|r| r == id) && batch.record_ids.iter().any(|r| r == mo)
            })
        }) {
            return Ok(());
        }
    }
    let file = match &p
        .records
        .get(mo)
        .context("Marker order is missing. Reopen the saved order.")?
        .entity
    {
        Entity::MarkerOrder { rules, .. } => rules.get("beta_required_kit").unwrap_or(style_file),
        _ => style_file,
    };
    let Some(pieces) = file["pieces"].as_array() else {
        // Styles made directly from a marker retain a full job as their kit source.
        let source = serde_json::from_value::<beta_marker_core::Job>(file["job"].clone())
            .context("The style has no usable piece kit. Open its pattern and save the style before approving a marker.")?;
        for wanted in &source.pieces {
            ensure_piece(
                job,
                &wanted.id,
                wanted.size.as_deref(),
                wanted.quantity,
                wanted.mirror_quantity,
            )?;
        }
        return Ok(());
    };
    let materials: std::collections::BTreeSet<_> = pieces
        .iter()
        .map(|x| x["material"].as_str().unwrap_or("shell"))
        .collect();
    let material = if materials.contains(fabric_group_id.as_str()) {
        fabric_group_id.as_str()
    } else if fabric_groups
        .first()
        .is_some_and(|g| g.id == *fabric_group_id)
    {
        if materials.contains("shell") {
            "shell"
        } else {
            "main"
        }
    } else if fabric_group_id.to_lowercase().contains("rib") {
        "rib"
    } else {
        bail!("Choose the fabric group matching the style material before approving this marker.");
    };
    let required: Vec<_> = pieces
        .iter()
        .filter(|x| x["material"].as_str().unwrap_or("shell") == material)
        .collect();
    if required.is_empty() {
        bail!(
            "This fabric has no required style pieces. Choose the correct fabric group before approving."
        );
    }
    for (size, count) in size_ratio {
        if *count == 0 {
            continue;
        }
        for piece in &required {
            let id = piece["id"]
                .as_str()
                .context("Style piece has no id. Reopen the saved style.")?;
            ensure_piece(
                job,
                id,
                Some(size),
                kit_copies(piece, "quantity", 1)?,
                kit_copies(piece, "mirror_quantity", 0)?,
            )?;
        }
    }
    for piece in &job.pieces {
        let matches = required.iter().any(|r| {
            r["id"].as_str().is_some_and(|id| {
                piece.id == id
                    || piece
                        .size
                        .as_ref()
                        .is_some_and(|s| piece.id == format!("{id}-{s}"))
            })
        });
        if !matches {
            bail!(
                "Piece {} does not belong to this fabric's style kit. Choose the correct fabric, then nest its required pieces.",
                piece.id
            );
        }
    }
    Ok(())
}
fn kit_copies(piece: &serde_json::Value, key: &str, default: u32) -> Result<u32> {
    match piece.get(key) {
        None | Some(serde_json::Value::Null) => Ok(default),
        Some(value) => u32::try_from(value.as_u64().context("Style kit copies must be whole nonnegative numbers. Correct the style before approval.")?)
            .context("Style kit copies exceed the supported count. Correct the style before approval."),
    }
}
fn ensure_piece(
    job: &beta_marker_core::Job,
    id: &str,
    size: Option<&str>,
    quantity: u32,
    mirrored: u32,
) -> Result<()> {
    let found = job.pieces.iter().find(|x| {
        (x.id == id || size.is_some_and(|s| x.id == format!("{id}-{s}")))
            && (size.is_none() || x.size.as_deref() == size)
    });
    anyhow::ensure!(
        found.is_some_and(|x| x.quantity == quantity && x.mirror_quantity == mirrored),
        "Cannot approve complete garments: required piece {id} ({}) is missing or has the wrong copies. Select the correct material and nest every required style piece before approval.",
        size.unwrap_or("all sizes")
    );
    Ok(())
}

/// Exhaustive classification: adding an Entity variant requires a deliberate policy here.
/// Locked facts compare the entire serialized entity. New fields are frozen by default.
fn record_policy(p: &Project, r: &Record) -> (bool, &'static [&'static str]) {
    match &r.entity {
        Entity::Style {
            name: _,
            style_file: _,
            piece_ids: _,
            size_chart: _,
        } => (false, &["name", "style_file", "piece_ids", "size_chart"]),
        Entity::Order {
            po_number: _,
            buyer_ref: _,
            delivery_date: _,
            style_id: _,
            quantities: _,
            fabric_groups: _,
        } => (
            false,
            &[
                "po_number",
                "buyer_ref",
                "delivery_date",
                "style_id",
                "quantities",
                "fabric_groups",
            ],
        ),
        Entity::MarkerOrder {
            order_id: _,
            fabric_group_id: _,
            size_ratio: _,
            width_mm: _,
            lay_type: _,
            rules: _,
            quality_preset: _,
        } => (
            false,
            &[
                "order_id",
                "fabric_group_id",
                "size_ratio",
                "width_mm",
                "lay_type",
                "rules",
                "quality_preset",
            ],
        ),
        Entity::Marker {
            name: _,
            marker_order_id: _,
            result: _,
            length_m: _,
            efficiency: _,
            version: _,
        } => (
            r.status != "draft",
            &[
                "name",
                "marker_order_id",
                "result",
                "length_m",
                "efficiency",
                "version",
            ],
        ),
        Entity::CutPlan {
            order_id: _,
            name: _,
            legacy_v2: _,
        } => (false, &["order_id", "name", "legacy_v2"]),
        Entity::Lay {
            cut_plan_id: _,
            marker_id: _,
            plies: _,
            colour: _,
            assigned_rolls: _,
        } => (
            r.status != "planned",
            &[
                "cut_plan_id",
                "marker_id",
                "plies",
                "colour",
                "assigned_rolls",
            ],
        ),
        Entity::Roll {
            fabric_group_id: _,
            colour: _,
            roll: _,
        } => (p.stock.remnants.contains_key(&r.id) || p.stock.movements.iter().any(|m| m.roll_id == r.id && matches!(m.kind,crate::stock::MovementKind::Issue|crate::stock::MovementKind::Return|crate::stock::MovementKind::Waste)) || p.records.values().any(|lay| matches!(&lay.entity, Entity::Lay {assigned_rolls,..}
            if (crate::corrections::STARTED.contains(&lay.status.as_str()) || lay.status == "cancelled")
                && assigned_rolls.iter().any(|use_| use_.roll_id == r.id))), &["fabric_group_id", "colour", "roll"]),
        Entity::Bundle {
            lay_id: _,
            size: _,
            quantity: _,
            legacy_bundle: _,
        } => (true, &["lay_id", "size", "quantity", "legacy_bundle"]),
        Entity::FloorRecord {
            bundle_id: _,
            stage: _,
            quantity: _,
            date: _,
            legacy_record: _,
        } => (
            true,
            &["bundle_id", "stage", "quantity", "date", "legacy_record"],
        ),
        Entity::PatternRevision {
            style_id: _,
            number: _,
            pattern_hash: _,
            style_file: _,
            measurements: _,
            grading_rules: _,
            sample_notes: _,
            change_note: _,
            changes: _,
        } => (
            true,
            &[
                "style_id",
                "number",
                "pattern_hash",
                "style_file",
                "measurements",
                "grading_rules",
                "sample_notes",
                "change_note",
                "changes",
            ],
        ),
    }
}
pub(crate) fn fact_locked(p: &Project, r: &Record) -> bool {
    record_policy(p, r).0
}
pub(crate) fn check_put(p: &Project, old: &Record, status: &str, entity: &Entity) -> Result<()> {
    if let (
        Entity::MarkerOrder {
            order_id: a,
            fabric_group_id: ga,
            rules,
            ..
        },
        Entity::MarkerOrder {
            order_id: b,
            fabric_group_id: gb,
            ..
        },
    ) = (&old.entity, entity)
        && rules.get("beta_required_kit").is_some()
        && (a != b || ga != gb)
    {
        bail!(
            "Marker order {} keeps its locked style kit, order and fabric. Save a new marker order for another order or material.",
            old.id
        );
    }
    if fact_locked(p, old) && old.status != status {
        if matches!(old.entity, Entity::Roll { .. }) && old.status == "quarantined" {
            bail!(
                "Roll {} must stay on hold. Use its named shade/inspection or flaw review action before release.",
                old.id
            );
        }
        anyhow::ensure!(
            crate::engine::transition(old, status)
                && !matches!(
                    old.entity,
                    Entity::Roll { .. } | Entity::PatternRevision { .. }
                ),
            "Production status {} is locked. Use the named floor or stock correction with your name and reason; keep the existing history.",
            old.id
        );
    }
    // Only listed draft fields are editable. A new field remains frozen even if a
    // developer adds its classification without adding it to the editable list.
    if !fact_locked(p, old) {
        let mut before = serde_json::to_value(&old.entity)?;
        let mut after = serde_json::to_value(entity)?;
        for field in record_policy(p, old).1 {
            if let Some(data) = before["data"].as_object_mut() {
                data.remove(*field);
            }
            if let Some(data) = after["data"].as_object_mut() {
                data.remove(*field);
            }
        }
        anyhow::ensure!(
            before == after,
            "This field is frozen. Use a named correction or save a new version."
        );
    }
    if fact_locked(p, old) && !same_production_entity(&old.entity, entity) {
        let next = match &old.entity {
            Entity::FloorRecord { .. } => {
                "Open Cutting floor, Sewing issue, Correct floor event and enter your name and reason. Ticket-derived counts need a review of the original scan."
            }
            Entity::Lay { .. } if old.status == "cancelled" => {
                "Create a new planned lay if the work is needed again."
            }
            Entity::Lay { .. } => {
                "Open Orders, Lays and use Correct actual plies or Correct cut lay with your name and reason."
            }
            Entity::Bundle { .. } => {
                "Check its original tickets. For a cut-count entry mistake, use Orders, Lays, Correct actual plies before issue; keep issued bundles for review."
            }
            Entity::PatternRevision { .. } => {
                "Approve a new pattern revision for the changed pattern."
            }
            Entity::Roll { .. } => {
                "Use the roll's named flaw action, or ask an admin to use Correct roll details with a reason."
            }
            _ => "Save a new marker version for future work.",
        };
        bail!("Production fact {} is locked. {next}", old.id);
    }
    if matches!(old.entity, Entity::FloorRecord { .. }) && old.status != status {
        bail!(
            "Floor events keep their recorded status. Use Correct floor event with your name and reason."
        );
    }
    Ok(())
}

/// Check every lay, cut plan, bundle and floor record a write made or changed.
pub(crate) fn check_changes(before: &Project, after: &Project, source: Source) -> Result<()> {
    if source == Source::File {
        for lay in before.records.values().filter(|r| {
            matches!(r.entity, Entity::Lay { .. })
                && crate::corrections::STARTED.contains(&r.status.as_str())
        }) {
            let old: Vec<_> = before
                .floor_links
                .iter()
                .filter(|(_, id)| *id == &lay.id)
                .map(|(id, _)| id)
                .collect();
            let new: Vec<_> = after
                .floor_links
                .iter()
                .filter(|(_, id)| *id == &lay.id)
                .map(|(id, _)| id)
                .collect();
            anyhow::ensure!(
                old == new,
                "Lay {} keeps its recorded floor link. Use the named cut correction with your name and reason.",
                lay.id
            );
        }
        for (old, new, label) in [
            (
                serde_json::to_value(&before.stock.remnants)?,
                serde_json::to_value(&after.stock.remnants)?,
                "remnant receipts",
            ),
            (
                serde_json::to_value(&before.stock.plans)?,
                serde_json::to_value(&after.stock.plans)?,
                "saved stock actions",
            ),
        ] {
            for (id, value) in old.as_object().unwrap() {
                anyhow::ensure!(
                    new.get(id)
                        .is_some_and(|next| crate::engine::same_json(value, next)),
                    "This file changes {label} {id}. Keep the saved record and use its named stock correction with a reason."
                );
            }
        }
        if before.floor.is_some()
            && !crate::engine::same_json(
                &serde_json::to_value(&before.floor)?,
                &serde_json::to_value(&after.floor)?,
            )
        {
            bail!(
                "This file changes saved floor production. Open the unchanged backup and use the floor correction commands."
            );
        }
        for (old, new, label) in [
            (
                serde_json::to_value(&before.stock.movements)?,
                serde_json::to_value(&after.stock.movements)?,
                "stock movements",
            ),
            (
                serde_json::to_value(&before.stock.overcut)?,
                serde_json::to_value(&after.stock.overcut)?,
                "overcut decisions",
            ),
        ] {
            let old = old.as_array().unwrap();
            let new = new.as_array().unwrap();
            if new.len() < old.len()
                || !old
                    .iter()
                    .zip(new)
                    .all(|(a, b)| crate::engine::same_json(a, b))
            {
                bail!(
                    "This file changes saved {label}. Open the unchanged backup and use the named stock commands."
                );
            }
        }
        for old in before.records.values().filter(|r| fact_locked(before, r)) {
            let new = after.records.get(&old.id).context("This file removes a production fact. Open the unchanged backup and use a named correction instead.")?;
            check_put(before, old, &new.status, &new.entity)?;
            let old_history = serde_json::to_value(&old.history)?;
            let new_history = serde_json::to_value(&new.history)?;
            if !new_history
                .as_array()
                .unwrap()
                .starts_with(old_history.as_array().unwrap())
            {
                bail!(
                    "This file changes the history of {}. Open the unchanged backup; keep the original correction reasons.",
                    old.id
                );
            }
        }
    }
    for (id, now, then) in after.records.pointer_changes(&before.records) {
        if let (Some(a), Some(b)) = (then, now)
            && matches!(a.entity, Entity::MarkerOrder { .. })
        {
            check_put(before, a, &b.status, &b.entity)?;
        }
        if let (Some(a), Some(b)) = (then, now)
            && let (Entity::MarkerOrder { rules: a, .. }, Entity::MarkerOrder { rules: b, .. }) =
                (&a.entity, &b.entity)
            && !crate::engine::same_json(&a["beta_required_kit"], &b["beta_required_kit"])
        {
            bail!(
                "Marker order {id} keeps its locked style kit. Save a new marker order for a revised pattern."
            );
        }
    }
    // A raw record write cannot forge the reserved production basis for future work.
    for (_, now, then) in after.records.pointer_changes(&before.records) {
        let Some(record) = now else { continue };
        let Entity::MarkerOrder {
            order_id, rules, ..
        } = &record.entity
        else {
            continue;
        };
        let expected = then
            .and_then(|old| match &old.entity {
                Entity::MarkerOrder {
                    order_id: previous,
                    rules,
                    ..
                } if previous == order_id => rules
                    .get("beta_production_main_fabric")
                    .and_then(|v| v.as_str()),
                _ => None,
            })
            .or_else(|| main_fabric(before, order_id))
            .or_else(|| match before.records.get(order_id).map(|o| &o.entity) {
                Some(Entity::Order { fabric_groups, .. }) => {
                    fabric_groups.first().map(|g| g.id.as_str())
                }
                _ => None,
            });
        if expected.is_some()
            && rules
                .get("beta_production_main_fabric")
                .and_then(|v| v.as_str())
                != expected
        {
            bail!("The production main fabric is saved by BETA. Keep its recorded identity.");
        }
    }
    let mut checked_orders = std::collections::BTreeSet::new();
    // A started lay retains its production inputs even when an approval is withdrawn.
    for lay in before.records.values() {
        let Entity::Lay {
            marker_id,
            cut_plan_id,
            assigned_rolls,
            ..
        } = &lay.entity
        else {
            continue;
        };
        if !crate::corrections::STARTED.contains(&lay.status.as_str())
            && !(lay.status == "cancelled" && !assigned_rolls.is_empty())
        {
            continue;
        }
        let Some(marker) = before.records.get(marker_id) else {
            continue;
        };
        let Entity::Marker {
            marker_order_id, ..
        } = &marker.entity
        else {
            continue;
        };
        if let Some(Record {
            entity:
                Entity::MarkerOrder {
                    order_id,
                    fabric_group_id,
                    ..
                },
            ..
        }) = before.records.get(marker_order_id)
            && checked_orders.insert((order_id, fabric_group_id))
        {
            check_order_basis(before, after, order_id, fabric_group_id)?;
        }
        for parent in [marker_id, marker_order_id, cut_plan_id] {
            if before.records.same(&after.records, parent) {
                continue;
            }
            if let Some(old) = before.records.get(parent) {
                let unchanged = after
                    .records
                    .get(parent)
                    .is_some_and(|new| same_production_entity(&old.entity, &new.entity));
                if !unchanged {
                    bail!(
                        "Lay {} has started. Its marker, size ratio and cut plan are frozen. Save a new version for future lays.",
                        lay.id
                    );
                }
            }
        }
    }
    if source == Source::File {
        return Ok(());
    }
    // A parent edit can change an unchanged planned lay's order or garment demand.
    for lay in after.records.values() {
        if !matches!(lay.entity, Entity::Lay { .. }) || lay.status == "cancelled" {
            continue;
        }
        let Some(old) = before.records.get(&lay.id) else {
            continue;
        }; // new lays are checked below
        if before.records.same(&after.records, &lay.id)
            && let Entity::Lay {
                marker_id,
                cut_plan_id,
                ..
            } = &lay.entity
            && before.records.same(&after.records, marker_id)
            && before.records.same(&after.records, cut_plan_id)
            && let Some(Entity::Marker {
                marker_order_id, ..
            }) = after.records.get(marker_id).map(|m| &m.entity)
            && before.records.same(&after.records, marker_order_id)
        {
            continue;
        }
        let destination = order_of(after, &lay.entity);
        if order_of(before, &old.entity).map(|x| x.0) != destination.as_ref().map(|x| x.0.clone())
            && let Some((_, po, status)) = destination
            && crate::corrections::CLOSED_ORDER.contains(&status.as_str())
        {
            bail!(
                "Order {po} is {status}, so it gets no new lay. Change the order status first if more garments are needed."
            );
        }
        if plans_more(before, Some(&old.entity), after, &lay.entity)
            && let Some((over, message)) = crate::corrections::plan_excess(after, &lay.id)?
            && crate::corrections::accepted_excess(lay) < over
        {
            bail!("{message}");
        }
    }
    for (id, now, then) in after.records.pointer_changes(&before.records) {
        let Some(rec) = now.map(|r| &**r) else {
            continue;
        };
        if !matches!(
            rec.entity,
            Entity::Lay { .. }
                | Entity::CutPlan { .. }
                | Entity::Bundle { .. }
                | Entity::FloorRecord { .. }
        ) {
            continue;
        }
        if source == Source::Command
            && then.is_none()
            && let Entity::Lay { marker_id, .. } = &rec.entity
            && let Some((order, _, _)) = order_of_marker(after, marker_id)
            && let Entity::Order { style_id, .. } = &after.records[&order].entity
            && let Entity::Style { style_file, .. } = &after.records[style_id].entity
            && (style_file["format"] == "beta-marker.legacy-style/v1"
                || matches!(&after.records[marker_id].entity, Entity::Marker { marker_order_id, .. }
                    if matches!(&after.records[marker_order_id].entity, Entity::MarkerOrder { rules, .. }
                        if rules["beta_required_kit"]["source_style"]["format"] == "beta-marker.legacy-style/v1")))
        {
            bail!(
                "This style holds reviewed history only. Link its real pattern and make a new marker before planning new lays."
            );
        }
        let previous = then.map(|r| &**r);
        let parent_changed = previous.is_some_and(|o| match (&o.entity, &rec.entity) {
            (
                Entity::Lay {
                    marker_id: a,
                    cut_plan_id: c,
                    ..
                },
                Entity::Lay {
                    marker_id: b,
                    cut_plan_id: d,
                    ..
                },
            ) => a != b || c != d,
            (Entity::CutPlan { order_id: a, .. }, Entity::CutPlan { order_id: b, .. }) => a != b,
            (Entity::Bundle { lay_id: a, .. }, Entity::Bundle { lay_id: b, .. }) => a != b,
            (
                Entity::FloorRecord { bundle_id: a, .. },
                Entity::FloorRecord { bundle_id: b, .. },
            ) => a != b,
            _ => false,
        });
        if parent_changed
            && previous.is_some_and(|r| crate::corrections::STARTED.contains(&r.status.as_str()))
        {
            bail!(
                "Production record {id} has started. Its parent cannot change. Save a new version for future work."
            );
        }
        let old = previous.filter(|_| !parent_changed);
        let mut decision = rec.clone();
        if parent_changed && let Some(was) = previous {
            decision.history.retain(|h| {
                !was.history
                    .iter()
                    .any(|old| old.at == h.at && old.user == h.user && old.action == h.action)
            });
        }
        let same = old.is_some_and(|o| crate::engine::same_entity(&o.entity, &rec.entity));
        // Only its history changed (a note, a decision): nothing to check.
        if same && old.is_some_and(|o| o.status == rec.status) {
            continue;
        }
        let order = order_of(after, &rec.entity);
        let (po, order_status) = order
            .as_ref()
            .map_or(("", ""), |(_, po, s)| (po.as_str(), s.as_str()));
        let cancelled = order_status == "cancelled";
        let cancelled_origin = previous
            .and_then(|r| order_of(before, &r.entity))
            .filter(|(_, _, status)| status == "cancelled");
        let closed = crate::corrections::CLOSED_ORDER.contains(&order_status);
        match &rec.entity {
            Entity::Lay { .. } => {
                if rec.status == "cancelled" {
                    continue;
                }
                if old.is_none() && rec.status != "planned" && source == Source::Command {
                    bail!("{}", new_lay_message(id, &rec.status));
                }
                let bundling = old.is_some_and(|o| ["cut", "bundled"].contains(&o.status.as_str()))
                    && !plans_more(before, old.map(|o| &o.entity), after, &rec.entity);
                if cancelled && !bundling {
                    bail!(
                        "Order {po} is cancelled, so lay {id} cannot be made, started or changed. Make a new order if the garments are still needed."
                    );
                }
                if closed && old.is_none() {
                    bail!(
                        "Order {po} is {order_status}, so it gets no new lay. Change the order status first if more garments are needed."
                    );
                }
                if closed && old.is_some_and(|o| o.status == "planned" && rec.status != "planned") {
                    bail!(
                        "Order {po} is {order_status}, so its lay {id} cannot start. Change the order status first if the lay is still needed."
                    );
                }
                if plans_more(before, old.map(|o| &o.entity), after, &rec.entity)
                    && let Some((over, message)) = crate::corrections::plan_excess(after, id)?
                    && crate::corrections::accepted_excess(&decision) < over
                {
                    bail!("{message}");
                }
            }
            Entity::CutPlan { .. } => {
                if closed && (old.is_none() || !same) {
                    bail!(
                        "Order {po} is {order_status}, so it gets no new or changed cut plan. Change the order status first if more garments are needed."
                    );
                }
            }
            Entity::Bundle { lay_id, .. } => {
                if old.is_none() && rec.status != "created" && source == Source::Command {
                    bail!(
                        "A new bundle starts as created, so {id} cannot be saved as {}. Issue it to sewing on the cutting floor (Issue to sewing).",
                        rec.status
                    );
                }
                if cancelled && old.is_none() {
                    bail!(
                        "Order {po} is cancelled, so lay {lay_id} gets no new bundle. Make a new order if the garments are still needed."
                    );
                }
            }
            Entity::FloorRecord { .. } if cancelled || cancelled_origin.is_some() => {
                let po = cancelled_origin
                    .as_ref()
                    .map_or(po, |(_, po, _)| po.as_str());
                bail!(
                    "Order {po} is cancelled, so its bundles are not issued or sewn. Make a new order if the garments are still needed."
                );
            }
            _ => {}
        }
    }
    Ok(())
}

/// Lays of each order colour that started (prepared, spread, cut, bundled), with garments.
pub(crate) fn started_garments(p: &Project) -> BTreeMap<(String, String), Vec<(String, u64)>> {
    let mut out: BTreeMap<(String, String), Vec<(String, u64)>> = BTreeMap::new();
    for r in p.records.values() {
        if !crate::corrections::STARTED.contains(&r.status.as_str()) {
            continue;
        }
        let (Some((colour, sizes)), Some((order, ..))) =
            (planned(p, &r.entity), order_of(p, &r.entity))
        else {
            continue;
        };
        let planned_passes = match &r.entity {
            Entity::Lay {
                marker_id, plies, ..
            } => {
                let Entity::Marker {
                    marker_order_id, ..
                } = &p.records[marker_id].entity
                else {
                    continue;
                };
                let Entity::MarkerOrder { lay_type, .. } = &p.records[marker_order_id].entity
                else {
                    continue;
                };
                *plies / lay_type.layers()
            }
            _ => continue,
        };
        let actual = crate::engine::actual_passes(p, &r.id, planned_passes);
        let garments = sizes.values().sum::<u64>() / u64::from(planned_passes) * u64::from(actual);
        out.entry((order, colour))
            .or_default()
            .push((r.id.clone(), garments));
    }
    out
}

/// fix16a (C16-01): a project file (File, Open project file; the history import) must hold only
/// what the rules allow. A lay of a cancelled order is cancelled, or was made before the order was
/// cancelled and is cut. Started lays above the order and its approved overcut need a named
/// person's decision, unless the order changed after the lays were made (a reduced order).
pub(crate) fn check_file(p: &Project) -> Result<()> {
    // A file cannot invent a kit smaller than the style or its approved revisions.
    for r in p.records.values() {
        let Entity::MarkerOrder {
            order_id,
            fabric_group_id,
            rules,
            ..
        } = &r.entity
        else {
            continue;
        };
        let Some(snapshot) = rules.get("beta_required_kit") else {
            continue;
        };
        let Entity::Order {
            style_id,
            fabric_groups,
            ..
        } = &p
            .records
            .get(order_id)
            .context("Production order is missing. Reopen the saved order.")?
            .entity
        else {
            continue;
        };
        let Entity::Style { style_file, .. } = &p
            .records
            .get(style_id)
            .context("Style is missing. Reopen the saved style before approving.")?
            .entity
        else {
            continue;
        };
        let supported = std::iter::once(style_file)
            .chain(p.records.values().filter_map(|r| match &r.entity {
                Entity::PatternRevision {
                    style_id: id,
                    style_file,
                    ..
                } if id == style_id => Some(style_file),
                _ => None,
            }))
            .any(|file| same_group_kit(snapshot, file, fabric_group_id, fabric_groups.first().is_some_and(|g| g.id == *fabric_group_id)))
            || snapshot.get("source_style").is_some_and(|source| {
                crate::engine::same_json(&kit_snapshot(source), snapshot) && p.records.values().any(|m| {
                    matches!(&m.entity, Entity::Marker { marker_order_id, .. } if marker_order_id == &r.id)
                        && p.pattern_basis.get(&m.id).is_some_and(|basis|
                            basis.style_id == *style_id && Some(basis.pattern_hash.as_str()) == snapshot["pattern_hash"].as_str())
                })
            });
        anyhow::ensure!(
            supported,
            "Marker order {} has no matching style kit or approved revision. Open the unchanged backup, or approve the original pattern revision before importing its cuts.",
            r.id
        );
    }
    // Withdrawing approval does not exempt a production marker's saved geometry and ratio.
    let mut checked = std::collections::BTreeSet::new();
    for lay in p.records.values() {
        let Entity::Lay { marker_id, .. } = &lay.entity else {
            continue;
        };
        if crate::corrections::STARTED.contains(&lay.status.as_str()) && checked.insert(marker_id) {
            let marker = &p.records[marker_id];
            if let Entity::Marker { result, .. } = &marker.entity
                && result.get("job").is_some()
                && result.get("result").is_some()
            {
                crate::engine::approve_stored_geometry(p, &marker.id)?;
            }
        }
    }
    check_cancelled(p)?;
    check_over(p)
}
/// A lay of a cancelled order is cancelled, or was made before the order was cancelled and is cut.
pub(crate) fn check_cancelled(p: &Project) -> Result<()> {
    for r in p.records.values() {
        let Entity::Lay { .. } = &r.entity else {
            continue;
        };
        let Some((order_id, po, status)) = order_of(p, &r.entity) else {
            continue;
        };
        if status != "cancelled" || r.status == "cancelled" {
            continue;
        }
        let order = &p.records[&order_id];
        let cancelled_at = order
            .history
            .iter()
            .rev()
            .find(|h| h.action.starts_with("cancelled"))
            .map_or(order.updated_at, |h| h.at);
        if !["cut", "bundled"].contains(&r.status.as_str()) || r.created_at >= cancelled_at {
            bail!(
                "This file has lay {} ({}) on cancelled order {po}. A cancelled order keeps only lays cut before it was cancelled. Open the file BETA saved, or cancel the lay first.",
                r.id,
                r.status
            );
        }
    }
    Ok(())
}
/// Started lays above the order and its approved overcut carry a named person's decision, unless
/// the order changed after the lays were made (a reduced order).
fn check_over(p: &Project) -> Result<()> {
    let mut audited = std::collections::HashMap::new();
    let mut last_action = std::collections::HashMap::new();
    for (i, a) in p.audit.iter().enumerate() {
        if a.action.contains(":over order accepted: ") || a.action.ends_with(":lay parent changed")
        {
            audited.insert((a.action.as_str(), a.user.as_str(), a.at), i);
            last_action.insert(a.action.as_str(), i);
        }
    }
    for ((order_id, colour), lays) in started_garments(p) {
        let Some(order) = p.records.get(&order_id) else {
            continue;
        };
        let Entity::Order {
            po_number,
            quantities,
            ..
        } = &order.entity
        else {
            continue;
        };
        // Only the main fabric counts garments.
        let main: Vec<&(String, u64)> = lays
            .iter()
            .filter(|(id, _)| {
                let Some(Entity::Lay { marker_id, .. }) = p.records.get(id).map(|r| &r.entity)
                else {
                    return false;
                };
                let Some(Entity::Marker {
                    marker_order_id, ..
                }) = p.records.get(marker_id).map(|r| &r.entity)
                else {
                    return false;
                };
                matches!(p.records.get(marker_order_id).map(|r| &r.entity),
                    Some(Entity::MarkerOrder { fabric_group_id, .. })
                        if main_fabric(p, &order_id) == Some(fabric_group_id.as_str()))
            })
            .collect();
        if main.is_empty() {
            continue;
        }
        let started: u64 = main.iter().map(|(_, n)| n).sum();
        let mut allowed = 0;
        for q in quantities.iter().filter(|q| q.colour == colour) {
            allowed += u64::from(q.quantity)
                + u64::from(crate::stock::approved_overcut(
                    p, &order_id, &colour, &q.size,
                ));
        }
        let accepted: u64 = main
            .iter()
            .map(|(id, _)| {
                let r = &p.records[id];
                let mut checked = r.clone();
                let parent_action = format!("{id}:lay parent changed");
                let boundary = last_action
                    .get(parent_action.as_str())
                    .copied()
                    .unwrap_or(0);
                checked.history.retain(|h| {
                    let action = format!("{id}:{}", h.action);
                    audited
                        .get(&(action.as_str(), h.user.as_str(), h.at))
                        .is_some_and(|i| *i >= boundary)
                });
                crate::corrections::accepted_excess(&checked)
            })
            .sum();
        if started <= allowed + accepted {
            continue;
        }
        // Editable timestamps do not establish that an order was reduced.
        let reduction_prefix = format!("order-reduced:{order_id}:{colour}:");
        let reduced = p.audit.iter().rev().any(|a| {
            a.action
                .strip_prefix(&reduction_prefix)
                .and_then(|v| serde_json::from_str::<BTreeMap<String, u64>>(v).ok())
                .is_some_and(|snapshot| {
                    main.iter()
                        .all(|(id, n)| snapshot.get(id).is_some_and(|was| n <= was))
                })
        });
        if reduced {
            continue;
        }
        bail!(
            "This file has {} {colour} garments of order {po_number} in lays already on the floor or cut ({}), {} more than the order and its approved overcut, and no person's decision to cut them. Open the file BETA saved.",
            crate::engine::thousands(started),
            main.iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            crate::engine::thousands(started - allowed - accepted)
        );
    }
    Ok(())
}
