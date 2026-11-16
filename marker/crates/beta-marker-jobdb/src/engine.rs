use crate::*;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
fn positive(n: f64) -> bool {
    n.is_finite() && n > 0.0
}
pub fn statuses(kind: &str) -> Result<&'static [&'static str]> {
    Ok(match kind {
        "style" => &["draft", "active", "archived"],
        "order" => &[
            "draft",
            "confirmed",
            "in_production",
            "complete",
            "archived",
            // fix14a (C14-04): set only by cancel_order.
            "cancelled",
        ],
        "marker_order" => &["draft", "queued", "running", "complete", "archived"],
        "marker" => &["draft", "approved", "plotted", "cut", "archived"],
        "cut_plan" => &["draft", "approved", "complete", "archived"],
        // fix14a (C14-04): `cancelled` is set only by cancel_lay and cancel_order.
        "lay" => &[
            "planned",
            "spreading",
            "spread",
            "cut",
            "bundled",
            "cancelled",
        ],
        "roll" => &["available", "reserved", "consumed", "quarantined"],
        "bundle" => &["created", "issued", "sewn"],
        "floor_record" => &["recorded"],
        "pattern_revision" => &["approved", "superseded"],
        _ => bail!("Unknown record kind"),
    })
}
fn status(r: &Record) -> bool {
    statuses(r.entity.kind()).is_ok_and(|s| s.contains(&r.status.as_str()))
}
pub(crate) fn approve_geometry(project: &Project, entity: &Entity) -> Result<()> {
    approve_geometry_cached(project, entity, &mut BTreeSet::new(), None)
}
pub(crate) fn approve_stored_geometry(project: &Project, id: &str) -> Result<()> {
    let r = project
        .records
        .get(id)
        .context("Reopen the saved marker before checking it.")?;
    approve_geometry_cached(project, &r.entity, &mut BTreeSet::new(), Some(id))
}
thread_local! {
    /// fix15a (C15-04): approved markers (with their marker orders) that passed the geometry
    /// check, held by their shared record. A changed marker or marker order is a new record, so
    /// it is checked again; a project opened from a file has new records and is checked in full.
    static GEOMETRY_OK: std::cell::RefCell<Vec<(std::sync::Arc<Record>, std::sync::Arc<Record>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}
fn geometry_known(p: &Project, marker: &str, order: &str) -> bool {
    let (Some(m), Some(o)) = (p.records.shared(marker), p.records.shared(order)) else {
        return false;
    };
    GEOMETRY_OK.with(|c| {
        c.borrow()
            .iter()
            .any(|(a, b)| std::sync::Arc::ptr_eq(a, m) && std::sync::Arc::ptr_eq(b, o))
    })
}
fn geometry_passed(p: &Project, marker: &str, order: &str) {
    let (Some(m), Some(o)) = (p.records.shared(marker), p.records.shared(order)) else {
        return;
    };
    GEOMETRY_OK.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= 4096 {
            c.clear();
        }
        c.push((m.clone(), o.clone()));
    });
}
fn approve_geometry_cached(
    project: &Project,
    entity: &Entity,
    checked: &mut BTreeSet<String>,
    stored_id: Option<&str>,
) -> Result<()> {
    if let Entity::Marker {
        result,
        length_m,
        efficiency,
        marker_order_id,
        ..
    } = entity
    {
        let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone())
            .context("Cannot approve marker: save its job and nested layout first")?;
        crate::guard::check_marker_kit(project, marker_order_id, &job, stored_id)?;
        let layout: beta_marker_core::MarkerResult =
            serde_json::from_value(result["result"].clone())
                .context("Cannot approve marker: save its job and nested layout first")?;
        if let Entity::MarkerOrder {
            width_mm,
            size_ratio,
            lay_type,
            ..
        } = &get(project, marker_order_id, "marker_order")?.entity
        {
            let layout_name = match job.fabric.layout {
                beta_marker_core::Layout::Open => LayType::Open,
                beta_marker_core::Layout::Folded => LayType::Folded,
                beta_marker_core::Layout::Tubular => LayType::Tube,
            };
            ensure!(
                job.order.as_ref().is_some_and(|o| o.sizes == *size_ratio)
                    && (job.fabric.width - width_mm).abs() < 1e-6
                    && layout_name == *lay_type,
                "Cannot approve marker: size ratio, width or lay differs from its marker order. Select the correct material and lay setting, then save a new marker order."
            );
        }
        // Compatibility above is checked for every record. Only identical checked
        // geometry and measurements may share the expensive independent check.
        let key = serde_json::to_string(&json!([&job, &layout, length_m, efficiency]))?;
        if checked.contains(&key) {
            return Ok(());
        }
        let report = beta_marker_core::validate(&job, &layout);
        ensure!(
            report.ok,
            "Cannot approve marker: counts, spacing or fabric rules failed: {:?}",
            report
                .errors
                .iter()
                .map(|e| e.message.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        );
        ensure!(
            (layout.length / 1000. - length_m).abs() < 1e-6
                && (layout.efficiency - efficiency).abs() < 1e-6,
            "Cannot approve marker: saved measurements differ from its layout"
        );
        checked.insert(key);
    }
    Ok(())
}
fn get<'a>(p: &'a Project, id: &str, kind: &str) -> Result<&'a Record> {
    let r = p
        .records
        .get(id)
        .with_context(|| format!("Missing {kind}: {id}"))?;
    ensure!(r.entity.kind() == kind, "{id} must be {kind}");
    Ok(r)
}
fn marker_order<'a>(
    p: &'a Project,
    marker: &str,
) -> Result<(&'a str, &'a str, &'a Ratio, &'a LayType, f64)> {
    let m = get(p, marker, "marker")?;
    if let Entity::Marker {
        marker_order_id,
        length_m,
        ..
    } = &m.entity
        && let Entity::MarkerOrder {
            order_id,
            fabric_group_id,
            size_ratio,
            lay_type,
            ..
        } = &get(p, marker_order_id, "marker_order")?.entity
    {
        return Ok((order_id, fabric_group_id, size_ratio, lay_type, *length_m));
    }
    unreachable!()
}
/// fix15a: two JSON values hold the same data. Numbers compare by value (2 and 2.0 are the same):
/// a record that went through the browser (every number a JavaScript number) must match the one
/// Rust wrote. Since the browser keeps the project open in the Rust worker (C15-04), the two
/// meet; before, every command sent the whole project through JavaScript, which hid this.
pub(crate) fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_json(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_json(v, w)))
        }
        _ => a == b,
    }
}
/// `same_json` of two entities.
pub(crate) fn same_entity(a: &Entity, b: &Entity) -> bool {
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(a), Ok(b)) => same_json(&a, &b),
        _ => false,
    }
}
/// fix15a (C15-07): the time to record for a change to a record whose last change is at `last`.
/// A computer or server clock that was ahead and was put right (or reset after a power cut) is
/// behind the record: the change is kept, 1 ms after the last one, with a history line that says
/// so. Records never freeze until the clock catches up.
pub(crate) fn stamp(last: u64, now: u64, user: &str) -> (u64, Option<History>) {
    if now >= last {
        return (now, None);
    }
    let at = last + 1;
    let behind = last - now;
    let how = if behind >= 2 * 86_400_000 {
        format!("{} days", behind / 86_400_000)
    } else if behind >= 2 * 3_600_000 {
        format!("{} hours", behind / 3_600_000)
    } else if behind >= 120_000 {
        format!("{} minutes", behind / 60_000)
    } else {
        format!("{} seconds", behind.div_ceil(1000))
    };
    // fix16b (C16-26): the line keeps the time the clock said, so the real order of the work can
    // be read; the date stays just after the last change because a history is kept in order.
    (
        at,
        Some(History::new(
            at,
            user,
            format!(
                "clock: made at {} by the clock of this computer or server, {how} before the last change ({}); it is dated just after the last change so the history stays in order. One of the two clocks was wrong: check the date and time.",
                utc_text(now),
                utc_text(last)
            ),
        )),
    )
}
/// `2026-11-13 08:10 UTC`.
fn utc_text(ms: u64) -> String {
    // Howard Hinnant's civil_from_days.
    let z = (ms / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let secs = (ms / 1000) % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        secs / 3600,
        (secs / 60) % 60
    )
}
/// fix16b (C16-26): how far this clock is ahead of the job database's last change, so the app
/// can warn at once: a clock a year ahead dates every later change of a record a year ahead.
/// `ahead_days` is 0 up to a week ahead (weekends and short breaks).
pub(crate) fn clock_check(p: &Project, now: u64) -> Value {
    let latest = p
        .audit
        .iter()
        .map(|h| h.at)
        .chain(p.records.values().map(|r| r.updated_at))
        .max()
        .unwrap_or(0);
    let ahead = now.saturating_sub(latest);
    json!({
        "latest_change": latest,
        "ahead_days": if latest > 0 && ahead > 7 * 86_400_000 { ahead / 86_400_000 } else { 0 },
    })
}
pub fn validate(p: &Project) -> Result<()> {
    ensure!(
        p.schema_version == 1,
        "Unsupported project schema {}",
        p.schema_version
    );
    ensure!(
        p.records.len() <= 100_000,
        "Project exceeds 100,000 records"
    );
    let mut checked_geometry = BTreeSet::new();
    let mut consumption: BTreeMap<&str, f64> = BTreeMap::new();
    let mut bundled: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    let mut floor: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    let mut rolls = beta_marker_roll::RollRegister::default();
    let mut revision_numbers = BTreeSet::new();
    let mut approved_revisions = BTreeSet::new();
    let mut order_groups: Option<BTreeSet<&str>> = None;
    for (id, r) in &p.records {
        ensure!(!id.trim().is_empty() && id == &r.id, "Invalid record id");
        ensure!(
            r.created_at <= r.updated_at && !r.user.trim().is_empty() && status(r),
            "Invalid metadata or status: {id}"
        );
        ensure!(
            !r.history.is_empty()
                && r.history.windows(2).all(|w| w[0].at <= w[1].at)
                && r.history.iter().all(|h| h.at >= r.created_at
                    && h.at <= r.updated_at
                    && !h.user.trim().is_empty()),
            "Invalid history: {id}"
        );
        match &r.entity {
            Entity::Style {
                name, piece_ids, ..
            } => {
                ensure!(
                    !name.trim().is_empty() && !piece_ids.is_empty(),
                    "Style needs a name and pieces"
                );
            }
            Entity::Order {
                po_number,
                delivery_date,
                style_id,
                quantities,
                fabric_groups,
                ..
            } => {
                get(p, style_id, "style")?;
                ensure!(
                    !po_number.trim().is_empty() && date(delivery_date),
                    "Order needs a PO and ISO delivery date"
                );
                let mut cells = BTreeSet::new();
                // A cell may hold 0: a new order starts empty and the user types the quantities (fixui11, C11-49).
                for q in quantities {
                    ensure!(
                        !q.colour.trim().is_empty() && !q.size.trim().is_empty(),
                        "Every quantity needs a colour and a size"
                    );
                    ensure!(
                        cells.insert((&q.colour, &q.size)),
                        "Colour {} size {} is listed twice",
                        q.colour.trim(),
                        q.size.trim()
                    );
                }
                ensure!(!quantities.is_empty(), "Order needs quantities");
                let mut groups = BTreeSet::new();
                for f in fabric_groups {
                    ensure!(
                        !f.id.is_empty()
                            && groups.insert(&f.id)
                            && positive(f.width_mm)
                            // fix16a (C16-16): GSM 0 = not set.
                            && f.gsm.is_finite()
                            && f.gsm >= 0.0
                            && f.price.is_finite()
                            && f.price >= 0.0,
                        "Invalid fabric group: it needs a width; GSM and price are 0 or more (0 = not set)."
                    );
                }
                ensure!(!groups.is_empty(), "Order needs fabric groups");
            }
            Entity::MarkerOrder {
                order_id,
                fabric_group_id,
                size_ratio,
                width_mm,
                lay_type,
                quality_preset,
                ..
            } => {
                if let Entity::Order {
                    fabric_groups,
                    quantities,
                    ..
                } = &get(p, order_id, "order")?.entity
                {
                    let f = fabric_groups
                        .iter()
                        .find(|f| &f.id == fabric_group_id)
                        .context("Missing fabric group")?;
                    ensure!(
                        positive(*width_mm) && *width_mm <= f.width_mm && lay_type == &f.lay_type,
                        // fix16a: tests and the screens match "width or lay differs".
                        "Marker width or lay differs from fabric group {}: a marker of this order is wider than the fabric or made for another lay. Keep the fabric at least as wide as its markers, with the same lay.",
                        f.name
                    );
                    ensure!(
                        !size_ratio.is_empty()
                            && size_ratio
                                .iter()
                                .all(|(s, q)| *q > 0 && quantities.iter().any(|v| &v.size == s)),
                        "Invalid size ratio"
                    );
                }
                ensure!(!quality_preset.is_empty(), "Choose quality preset");
            }
            Entity::Marker {
                marker_order_id,
                length_m,
                efficiency,
                version,
                ..
            } => {
                get(p, marker_order_id, "marker_order")?;
                if ["approved", "plotted", "cut"].contains(&r.status.as_str())
                    && !geometry_known(p, id, marker_order_id)
                {
                    approve_geometry_cached(p, &r.entity, &mut checked_geometry, Some(&r.id))?;
                    geometry_passed(p, id, marker_order_id);
                }
                ensure!(
                    positive(*length_m)
                        && efficiency.is_finite()
                        && (0.0..=1.0).contains(efficiency)
                        && *version > 0,
                    "Invalid marker measurements"
                );
            }
            Entity::CutPlan {
                order_id,
                legacy_v2,
                ..
            } => {
                get(p, order_id, "order")?;
                if let Some(v) = legacy_v2 {
                    ensure!(
                        v["format"] == "beta-marker.cutplan/v2",
                        "Expected cut plan v2"
                    );
                }
            }
            Entity::Lay {
                cut_plan_id,
                marker_id,
                plies,
                colour,
                assigned_rolls,
            } => {
                let (order, group, ratio, layout, length) = marker_order(p, marker_id)?;
                let cp = get(p, cut_plan_id, "cut_plan")?;
                if let Entity::CutPlan { order_id, .. } = &cp.entity {
                    ensure!(
                        order == order_id,
                        "Lay marker and plan belong to different orders. Choose a marker and cut plan from the same order."
                    );
                }
                ensure!(
                    *plies > 0 && *plies <= 10000 && *plies % layout.layers() == 0,
                    "Plies must be positive whole passes"
                );
                if let Entity::Order { quantities, .. } = &get(p, order, "order")?.entity {
                    ensure!(
                        ratio.keys().all(|s| quantities
                            .iter()
                            .any(|q| q.size == *s && q.colour == *colour)),
                        "Lay colour/size is not ordered. Add the required colour and size to the order before planning this lay."
                    );
                }
                // fix14a (C14-04): a cancelled lay needs nothing more; a lay the floor took keeps
                // its marker when the approval is withdrawn later (the marker was approved when
                // the lay started; a new start or spread is refused by the floor).
                if r.status != "planned" && r.status != "cancelled" {
                    ensure!(
                        {
                            let marker = get(p, marker_id, "marker")?;
                            ["approved", "plotted", "cut"].contains(&marker.status.as_str())
                                || (marker.status == "archived"
                                    && ["cut", "bundled"].contains(&r.status.as_str())
                                    && marker
                                        .history
                                        .iter()
                                        .any(|h| h.action.ends_with(":approved")))
                                || (marker.status == "draft"
                                    && crate::corrections::withdrawn_note(marker).is_some())
                        },
                        "A production lay requires an approved marker"
                    );
                    ensure!(
                        cp.status == "approved" || cp.status == "complete",
                        "Production lay needs approved plan"
                    );
                }
                let mut total = 0.0;
                let mut seen = BTreeSet::new();
                for a in assigned_rolls {
                    ensure!(
                        positive(a.length_m) && seen.insert(&a.roll_id),
                        "Invalid or duplicate roll allocation"
                    );
                    let rr = get(p, &a.roll_id, "roll")?;
                    if let Entity::Roll {
                        fabric_group_id,
                        colour: c,
                        roll,
                    } = &rr.entity
                    {
                        ensure!(
                            fabric_group_id == group
                                && c == colour
                                && (["cut", "bundled"].contains(&r.status.as_str())
                                    || ["available", "reserved"].contains(&rr.status.as_str())
                                    // A roll closed by a measured return stays linked to the
                                    // lays that physically received it (stock10).
                                    || (r.status != "planned"
                                        && rr.status == "consumed"
                                        && crate::stock::issued_to(p, &a.roll_id, id))),
                            "Roll fabric or colour differs, or is unavailable for this lay. Choose checked stock matching the lay fabric and colour."
                        );
                        if let Entity::Marker {
                            marker_order_id, ..
                        } = &get(p, marker_id, "marker")?.entity
                            && let Entity::MarkerOrder { width_mm, .. } =
                                &get(p, marker_order_id, "marker_order")?.entity
                        {
                            ensure!(
                                beta_marker_roll::wide_enough(roll.usable_width_mm, *width_mm),
                                "Roll too narrow"
                            );
                        }
                    }
                    *consumption.entry(&a.roll_id).or_default() += a.length_m;
                    total += a.length_m;
                }
                // fix14a: a cancelled lay that never spread holds no cloth.
                if !["planned", "cancelled"].contains(&r.status.as_str())
                    || !assigned_rolls.is_empty()
                {
                    ensure!(
                        total + 1e-6 >= length * f64::from(*plies / layout.layers()),
                        "Roll allocations do not cover lay length"
                    );
                }
            }
            Entity::Roll {
                roll,
                fabric_group_id,
                colour,
            } => {
                ensure!(
                    id == &roll.id && !fabric_group_id.is_empty() && !colour.is_empty(),
                    "Invalid roll identity"
                );
                // fix15a (C15-04): one set of fabric groups, not a scan of every record per roll.
                let groups = order_groups.get_or_insert_with(|| {
                    p.records
                        .values()
                        .filter_map(|r| match &r.entity {
                            Entity::Order { fabric_groups, .. } => Some(fabric_groups),
                            _ => None,
                        })
                        .flatten()
                        .map(|f| f.id.as_str())
                        .collect::<BTreeSet<&str>>()
                });
                ensure!(
                    groups.contains(fabric_group_id.as_str()),
                    "Unknown roll fabric group"
                );
                rolls.rolls.push(roll.clone());
            }
            Entity::Bundle {
                lay_id,
                size,
                quantity,
                legacy_bundle,
            } => {
                let lay = get(p, lay_id, "lay")?;
                ensure!(
                    ["cut", "bundled"].contains(&lay.status.as_str()) && *quantity > 0,
                    "Bundles require a cut lay and positive quantity"
                );
                *bundled.entry((lay_id, size)).or_default() += u64::from(*quantity);
                if let Some(b) = legacy_bundle {
                    ensure!(
                        b.lay == *lay_id && b.size == *size,
                        "Legacy bundle link differs"
                    );
                }
            }
            Entity::FloorRecord {
                bundle_id,
                stage,
                quantity,
                date: d,
                ..
            } => {
                get(p, bundle_id, "bundle")?;
                ensure!(
                    ["issued", "sewn"].contains(&stage.as_str())
                        && (*quantity > 0
                            || r.history
                                .iter()
                                .any(|h| h.action.starts_with("floor event corrected by ")))
                        && date(d),
                    "Invalid floor event"
                );
                *floor.entry((bundle_id, stage)).or_default() += u64::from(*quantity);
            }
            Entity::PatternRevision {
                style_id,
                number,
                pattern_hash,
                sample_notes,
                ..
            } => {
                get(p, style_id, "style")?;
                ensure!(
                    *number > 0
                        && revision_numbers.insert((style_id.as_str(), *number))
                        && !pattern_hash.is_empty(),
                    "Invalid pattern revision: {id}"
                );
                if r.status == "approved" {
                    ensure!(
                        approved_revisions.insert(style_id.as_str()),
                        "A style can have only one approved revision"
                    );
                }
                ensure!(
                    sample_notes
                        .iter()
                        .all(|n| date(&n.date) && !n.text.trim().is_empty()),
                    "Invalid sample note: {id}"
                );
            }
        }
    }
    for (id, b) in &p.pattern_basis {
        ensure!(
            p.records.get(id).is_some_and(|r| matches!(
                r.entity,
                Entity::Marker { .. } | Entity::CutPlan { .. }
            )) && b.revision_id.as_ref().is_none_or(|r| p
                .records
                .get(r)
                .is_some_and(|r| r.entity.kind() == "pattern_revision")),
            "Invalid pattern link: {id}"
        );
    }
    for (id, s) in &p.stale {
        ensure!(
            p.pattern_basis.contains_key(id) && !s.reason.trim().is_empty(),
            "Invalid stale mark: {id}"
        );
    }
    let mut batches = BTreeSet::new();
    for b in &p.imports {
        ensure!(
            batches.insert(b.id.as_str()) && batches.insert(b.fingerprint.as_str()),
            "Duplicate import batch"
        );
    }
    if let Some(floor) = &p.floor {
        floor.validate()?;
    }
    for (floor_id, lay_id) in &p.floor_links {
        ensure!(
            p.floor
                .as_ref()
                .is_some_and(|f| f.lays.iter().any(|l| &l.id == floor_id)),
            "Missing linked floor lay"
        );
        let record = get(p, lay_id, "lay")?;
        let physical = p
            .floor
            .as_ref()
            .unwrap()
            .lays
            .iter()
            .find(|l| &l.id == floor_id)
            .unwrap();
        if let Entity::Lay {
            marker_id,
            plies,
            colour,
            ..
        } = &record.entity
        {
            let (order, _, ratio, layout, _) = marker_order(p, marker_id)?;
            let expected = match physical.status {
                beta_marker_floor::floor::LayStatus::Planned => "spreading",
                beta_marker_floor::floor::LayStatus::Spread => "spread",
                beta_marker_floor::floor::LayStatus::Cut => "cut",
                beta_marker_floor::floor::LayStatus::Bundled => "bundled",
            };
            let po = if let Entity::Order { po_number, .. } = &get(p, order, "order")?.entity {
                po_number.as_str()
            } else {
                unreachable!()
            };
            ensure!(
                // fix14a (C14-04): a spread lay that was cancelled keeps its floor record (the cloth it
                // used) while the job database says cancelled.
                (record.status == expected
                    || (record.status == "cancelled"
                        && physical.status == beta_marker_floor::floor::LayStatus::Spread))
                    && colour == &physical.colour
                    && (physical.order == order || physical.order == po)
                    && physical.spread.lays[0].allocated_plies == *plies / layout.layers()
                    && physical
                        .job
                        .order
                        .as_ref()
                        .is_some_and(|o| &o.sizes == ratio),
                "Linked floor actuals or status differ from the planned lay"
            );
        }
    }
    rolls.validate()?;
    crate::guard::validate_basis(p)?;
    crate::stock::validate(p)?;
    for (roll, n) in consumption {
        if let Entity::Roll { roll: r, .. } = &get(p, roll, "roll")?.entity {
            ensure!(
                n <= r.measured_length_m + 1e-6,
                "Roll {roll} is over allocated"
            );
        }
    }
    for ((lay, size), n) in bundled {
        if let Entity::Lay {
            marker_id, plies, ..
        } = &get(p, lay, "lay")?.entity
        {
            let (_, _, ratio, layout, _) = marker_order(p, marker_id)?;
            let max = u64::from(*ratio.get(size).unwrap_or(&0))
                * u64::from(actual_passes(p, lay, *plies / layout.layers()));
            ensure!(
                n <= max,
                "Bundles exceed cut garments for {lay}/{size}. Check the bundle quantities; use Correct actual plies for a mistaken cut count before issuing bundles."
            );
        }
    }
    for ((b, stage), n) in &floor {
        if let Entity::Bundle { quantity, .. } = &get(p, b, "bundle")?.entity {
            ensure!(
                *n <= u64::from(*quantity),
                "Floor quantity exceeds bundle {b}. Check the scan quantity; use Correct floor event to undo a duplicate scan."
            );
            if *stage == "sewn" {
                ensure!(
                    *n <= *floor.get(&(*b, "issued")).unwrap_or(&0),
                    "Sewing exceeds issued quantity. Record the sewing issue first, or use Correct floor event to correct the sewn scan."
                );
            }
        }
    }
    // A linked kit issue is derived from all its active part-ticket scans.
    if let Some(state) = &p.floor {
        for lay in &state.lays {
            let Some(linked) = p.floor_links.get(&lay.id) else {
                continue;
            };
            let active: BTreeSet<_> = state
                .issues
                .iter()
                .filter(|i| {
                    i.voided_by.is_none() && i.payload.l == lay.id && i.payload.o == lay.order
                })
                .map(|i| i.payload.b)
                .collect();
            let mut kits: BTreeMap<(&str, u32), Vec<u32>> = BTreeMap::new();
            for part in &lay.bundles {
                for sticker in &part.stickers {
                    kits.entry((&part.size, sticker.number))
                        .or_default()
                        .push(part.number);
                }
            }
            for ((size, number), parts) in kits {
                let id = format!("{linked}:kit:{size}:{number}");
                let actual = *floor.get(&(id.as_str(), "issued")).unwrap_or(&0);
                let expected = u64::from(parts.iter().all(|part| active.contains(part)));
                ensure!(
                    actual == expected,
                    "Kit {id} does not match its active ticket scans. Use Sewing issue to scan all its part tickets, or void the mistaken scan with a reason."
                );
            }
        }
    }
    Ok(())
}
pub(crate) fn is_date(s: &str) -> bool {
    date(s)
}
fn date(s: &str) -> bool {
    let b = s.as_bytes();
    if !s.is_ascii() || b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let y = s[..4].parse::<u32>();
    let m = s[5..7].parse::<u32>();
    let d = s[8..].parse::<u32>();
    if let (Ok(y), Ok(m), Ok(d)) = (y, m, d) {
        let days = match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) {
                    29
                } else {
                    28
                }
            }
            _ => 0,
        };
        y > 0 && d > 0 && d <= days
    } else {
        false
    }
}
fn day_number(s: &str) -> Result<i32> {
    ensure!(date(s), "Use a valid YYYY-MM-DD date");
    let y: i32 = s[..4].parse()?;
    let m: i32 = s[5..7].parse()?;
    let d: i32 = s[8..].parse()?;
    let mut days = 0;
    for year in 1..y {
        days += if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
            366
        } else {
            365
        };
    }
    for month in 1..m {
        days += match month {
            4 | 6 | 9 | 11 => 30,
            2 => {
                if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) {
                    29
                } else {
                    28
                }
            }
            _ => 31,
        };
    }
    Ok(days + d)
}
/// 1800 -> "1,800", as the screens show counts.
pub(crate) fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
/// "2026-11-02" -> "2 Nov 2026", as the screens show dates.
pub fn date_text(s: &str) -> String {
    if !date(s) {
        return s.to_string();
    }
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let m: usize = s[5..7].parse().unwrap_or(1);
    let d: u32 = s[8..].parse().unwrap_or(1);
    format!("{d} {} {}", MONTHS[m.clamp(1, 12) - 1], &s[..4])
}
/// fix15a (C15-06): "PO-24117: 3 garments are not in any lay (Red S 3). Plan them in Cut plan."
/// Counted per colour and size (main fabric): garments over the order in one cell never hide a
/// gap in another. None when every ordered garment is in a lay.
pub(crate) fn not_in_lay_alert(po: &str, rows: &Value) -> Option<String> {
    let mut cells = Vec::new();
    let mut total = 0_u64;
    for row in rows.as_array()? {
        let gap = row["ordered"]
            .as_u64()
            .unwrap_or(0)
            .saturating_sub(row["planned"].as_u64().unwrap_or(0));
        if gap > 0 {
            total += gap;
            cells.push(format!(
                "{} {} {}",
                row["colour"].as_str().unwrap_or(""),
                row["size"].as_str().unwrap_or(""),
                thousands(gap)
            ));
        }
    }
    if total == 0 {
        return None;
    }
    let shown = cells.len().min(6);
    let more = if cells.len() > shown {
        format!(" and {} more sizes", cells.len() - shown)
    } else {
        String::new()
    };
    Some(format!(
        "{po}: {} {} not in any lay ({}{more}). Plan them in Cut plan.",
        if total == 1 {
            "1 garment".to_string()
        } else {
            format!("{} garments", thousands(total))
        },
        if total == 1 { "is" } else { "are" },
        cells[..shown].join(", ")
    ))
}
pub fn alerts(p: &Project, today: &str) -> Result<Value> {
    let today = day_number(today)?;
    let mut rows = Vec::new();
    // fix15a (C15-04): every order's lays in one pass.
    let index = Index::build(p)?;
    for r in p.records.values() {
        match &r.entity {
            Entity::Order {po_number,delivery_date,..} if !crate::corrections::CLOSED_ORDER.contains(&r.status.as_str()) => {
                // fix14a (C14-03): garments planned above the order, and the lays it does not need.
                let prog = progress_in(p, &r.id, index.of(&r.id))?;
                rows.extend(crate::corrections::surplus_alerts(po_number, &r.id, &crate::corrections::surplus_from_rows(p, &r.id, &prog)?));
                // fix15a (C15-06): every garment of the order that is in no lay, whatever the delivery date.
                if let Some(text) = not_in_lay_alert(po_number, &prog) { rows.push(json!({"level":"warn","kind":"not_in_lay","text":text,"orderId":r.id})); }
                let remaining=day_number(delivery_date)?-today;
                // C12-23: say "late" and use the screen date ("2 Nov 2026"), not ISO.
                let days = |n: i32| if n == 1 { "1 day".to_string() } else { format!("{n} days") };
                let when = if remaining < 0 { format!("delivery is {} late (due {}).", days(-remaining), date_text(delivery_date)) }
                    else if remaining == 0 { format!("delivery is due today ({}).", date_text(delivery_date)) }
                    else { format!("delivery is due in {} ({}).", days(remaining), date_text(delivery_date)) };
                if remaining<=3 { rows.push(json!({"level":if remaining<0 {"bad"} else {"warn"},"text":format!("{po_number}: {when}"),"orderId":r.id})); }
                for gap in fabric_gaps_in(p, &r.id, index.of(&r.id))? { rows.push(json!({"level":"warn","text":format!("{po_number}: {gap}"),"orderId":r.id})); }
            },
            Entity::Roll {roll,..} if r.status=="available" && roll.measured_length_m<10. => rows.push(json!({"level":"warn","text":format!("{}: short roll, {:.1} m measured. Check before allocation.",r.id,roll.measured_length_m),"record_id":r.id})),
            // fix13a (C13-23): a roll that failed four-point inspection is not free stock.
            Entity::Roll {roll,..} if r.status=="available" && !crate::stock::inspection_passed(roll) => rows.push(json!({"level":"warn","text":format!("{}: failed four-point inspection. Return it to the supplier, or record the buyer's decision on its flaws in Rolls.",r.id),"record_id":r.id})),
            _=>{},
        }
    }
    // fix13a (C13-10): a lay spread with fewer passes than planned leaves garments short.
    for (lay_id, planned, spread) in short_spreads(p) {
        let Some(Entity::Lay {
            marker_id, colour, ..
        }) = p.records.get(&lay_id).map(|r| &r.entity)
        else {
            continue;
        };
        let (order, _, ratio, _, _) = marker_order(p, marker_id)?;
        let po = match p.records.get(order).map(|r| &r.entity) {
            Some(Entity::Order { po_number, .. }) => po_number.clone(),
            _ => order.to_string(),
        };
        if p.records
            .get(order)
            .is_some_and(|o| crate::corrections::CLOSED_ORDER.contains(&o.status.as_str()))
        {
            continue;
        }
        // fix14a (C14-03): a size is short only by what the order still lacks: an over-planned
        // size (more garments in lays than ordered) is not short after a short spread.
        let prog = progress_in(p, order, index.of(order))?;
        let lacking = |size: &str| -> u64 {
            prog.as_array()
                .and_then(|a| {
                    a.iter()
                        .find(|r| r["colour"] == *colour && r["size"] == size)
                })
                .map_or(0, |r| {
                    let allowed = r["ordered"].as_u64().unwrap_or(0)
                        + u64::from(crate::stock::approved_overcut(p, order, colour, size));
                    allowed.saturating_sub(r["planned"].as_u64().unwrap_or(0))
                })
        };
        let missing = u64::from(planned - spread);
        let short: Vec<(String, u64)> = sizes_in_order(ratio)
            .into_iter()
            .map(|(s, q)| {
                let n = (u64::from(q) * missing).min(lacking(&s));
                (s, n)
            })
            .filter(|(_, n)| *n > 0)
            .collect();
        if short.is_empty() {
            continue;
        }
        let sizes: Vec<String> = short.iter().map(|(s, n)| format!("{n} {s}")).collect();
        let garments: u64 = short.iter().map(|(_, n)| n).sum();
        rows.push(json!({"level":"bad","text":format!("{po}: lay {lay_id} was spread with {spread} of {planned} passes. {colour} is {} short ({}). Plan the missing garments.", if garments == 1 { "1 garment".to_string() } else { format!("{garments} garments") }, sizes.join(", ")),"orderId":order}));
    }
    // fix16c (C16-08): a planned lay that no single shade group of its colour can fill (the floor would refuse it).
    for r in p.records.values() {
        if !matches!(r.entity, Entity::Lay { .. }) || r.status != "planned" {
            continue;
        }
        let Some(text) = crate::stock::shade_split(p, &r.id) else {
            continue;
        };
        let Entity::Lay { marker_id, .. } = &r.entity else {
            continue;
        };
        let Ok((order, ..)) = marker_order(p, marker_id) else {
            continue;
        };
        if p.records
            .get(order)
            .is_some_and(|o| crate::corrections::CLOSED_ORDER.contains(&o.status.as_str()))
        {
            continue;
        }
        let po = match p.records.get(order).map(|o| &o.entity) {
            Some(Entity::Order { po_number, .. }) => po_number.clone(),
            _ => order.to_string(),
        };
        rows.push(json!({"level":"warn","kind":"shade_split","text":format!("{po}: {text}"),"orderId":order}));
    }
    // Late deliveries first, then the other order alerts, then rolls (the Home list shows the first eight).
    rows.sort_by_key(|a| (a["level"] != "bad", a.get("orderId").is_none()));
    Ok(json!(rows))
}
pub fn search<'a>(p: &'a Project, f: &Filter) -> Vec<&'a Record> {
    let text = f.text.as_deref().unwrap_or("").to_lowercase();
    p.records
        .values()
        .filter(|r| {
            f.kind.as_deref().is_none_or(|k| r.entity.kind() == k)
                && f.status.as_deref().is_none_or(|s| r.status == s)
                && f.updated_from.is_none_or(|t| r.updated_at >= t)
                && f.updated_to.is_none_or(|t| r.updated_at <= t)
                && (text.is_empty()
                    || serde_json::to_string(r)
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains(&text))
        })
        .collect()
}
/// Passes a lay counts for planning: the planned passes until the floor records the spread,
/// then the passes really spread.
pub(crate) fn planned_passes(p: &Project, lay: &str, status: &str, planned: u32) -> u32 {
    if ["spread", "cut", "bundled"].contains(&status) {
        actual_passes(p, lay, planned)
    } else {
        planned
    }
}
/// fix13a (C13-10): linked floor lays spread with fewer passes than planned:
/// (job-database lay, planned passes, spread passes).
pub(crate) fn short_spreads(p: &Project) -> Vec<(String, u32, u32)> {
    let Some(floor) = &p.floor else {
        return vec![];
    };
    p.floor_links
        .iter()
        .filter_map(|(floor_id, lay_id)| {
            // fix14a: a cancelled lay is short by design.
            if p.records
                .get(lay_id)
                .is_some_and(|r| r.status == "cancelled")
            {
                return None;
            }
            let l = floor.lays.iter().find(|l| &l.id == floor_id)?;
            let a = l.actuals.as_ref()?;
            let planned = l.spread.lays.first()?.allocated_plies;
            (a.plies < planned).then(|| (lay_id.clone(), planned, a.plies))
        })
        .collect()
}
/// Sizes of a ratio in garment order (S, M, L, XL, 3XL), not alphabetical.
pub(crate) fn sizes_in_order(ratio: &Ratio) -> Vec<(String, u32)> {
    let mut v: Vec<(String, u32)> = ratio.iter().map(|(s, q)| (s.clone(), *q)).collect();
    v.sort_by(|a, b| {
        beta_marker_core::rules::size_order_key(&a.0)
            .partial_cmp(&beta_marker_core::rules::size_order_key(&b.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    v
}
pub(crate) fn actual_passes(p: &Project, lay: &str, planned: u32) -> u32 {
    p.floor_links
        .iter()
        .find(|(_, id)| id.as_str() == lay)
        .and_then(|(id, _)| {
            p.floor
                .as_ref()?
                .lays
                .iter()
                .find(|l| &l.id == id)?
                .actuals
                .as_ref()
        })
        .map_or(planned, |a| a.plies)
}
/// fix15a (C15-04): one order's lays (every fabric group), issued floor records and marker
/// orders. Progress, totals, stages and alerts read these instead of scanning every record of
/// the job database once per order and per question.
#[derive(Default)]
pub(crate) struct Scope<'a> {
    pub lays: Vec<&'a Record>,
    pub issued: Vec<&'a Record>,
    pub marker_orders: Vec<&'a Record>,
}
/// Every order's [`Scope`], from one pass over the records.
pub(crate) struct Index<'a> {
    orders: BTreeMap<&'a str, Scope<'a>>,
    none: Scope<'a>,
}
impl<'a> Index<'a> {
    pub(crate) fn build(p: &'a Project) -> Result<Self> {
        let mut orders: BTreeMap<&'a str, Scope<'a>> = BTreeMap::new();
        for r in p.records.values() {
            match &r.entity {
                Entity::Lay { marker_id, .. } => {
                    let (order, ..) = marker_order(p, marker_id)?;
                    orders.entry(order).or_default().lays.push(r);
                }
                Entity::MarkerOrder { order_id, .. } => {
                    orders
                        .entry(order_id.as_str())
                        .or_default()
                        .marker_orders
                        .push(r);
                }
                Entity::FloorRecord {
                    bundle_id, stage, ..
                } if stage == "issued" => {
                    if let Entity::Bundle { lay_id, .. } = &get(p, bundle_id, "bundle")?.entity
                        && let Entity::Lay { marker_id, .. } = &get(p, lay_id, "lay")?.entity
                    {
                        let (order, ..) = marker_order(p, marker_id)?;
                        orders.entry(order).or_default().issued.push(r);
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            orders,
            none: Scope::default(),
        })
    }
    pub(crate) fn of(&self, order_id: &str) -> &Scope<'a> {
        self.orders.get(order_id).unwrap_or(&self.none)
    }
}
/// Fabric groups an order needs lays in: the main fabric and every other group that has a
/// marker order (C11-07). A garment is complete only when every one of them is cut.
fn needed_groups_in(
    p: &Project,
    order_id: &str,
    marker_orders: &[&Record],
) -> Vec<(String, String)> {
    let Some(Entity::Order {
        fabric_groups,
        style_id,
        ..
    }) = p.records.get(order_id).map(|r| &r.entity)
    else {
        return vec![];
    };
    // fix12: a fabric group named after a material of the style's pieces (Make a style saves
    // "shell" and "rib") is needed from the start, before it has a marker.
    let materials: BTreeSet<String> = match p.records.get(style_id).map(|r| &r.entity) {
        Some(Entity::Style { style_file, .. }) => style_file["pieces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|piece| piece["material"].as_str().map(str::to_string))
            .collect(),
        _ => BTreeSet::new(),
    };
    fabric_groups
        .iter()
        .enumerate()
        .filter(|(i, f)| {
            *i == 0
                || materials.contains(&f.id)
                || marker_orders.iter().any(|r| {
                    matches!(&r.entity, Entity::MarkerOrder { order_id: o, fabric_group_id: g, .. }
                        if o == order_id && g == &f.id)
                })
        })
        .map(|(_, f)| (f.id.clone(), f.name.clone()))
        .collect()
}

/// Garments planned per (fabric group, colour, size) of one order, from its lays.
fn planned_by_group_in(
    p: &Project,
    order_id: &str,
    lays: &[&Record],
) -> Result<BTreeMap<(String, String, String), u64>> {
    let mut out = BTreeMap::new();
    for r in lays {
        if let Entity::Lay {
            marker_id,
            plies,
            colour,
            ..
        } = &r.entity
        {
            let (order, group, ratio, layout, _) = marker_order(p, marker_id)?;
            if order != order_id {
                continue;
            }
            // fix13a (C13-10): a spread lay plans the passes it really has.
            let passes = planned_passes(p, &r.id, &r.status, *plies / layout.layers());
            for (s, q) in ratio {
                *out.entry((group.to_string(), colour.clone(), s.clone()))
                    .or_default() += u64::from(*q) * u64::from(passes);
            }
        }
    }
    Ok(out)
}

/// Component fabrics (rib, lining...) planned for fewer garments than the main fabric.
pub fn fabric_gaps(p: &Project, order_id: &str) -> Result<Vec<String>> {
    let index = Index::build(p)?;
    fabric_gaps_in(p, order_id, index.of(order_id))
}
pub(crate) fn fabric_gaps_in(p: &Project, order_id: &str, scope: &Scope) -> Result<Vec<String>> {
    let groups = needed_groups_in(p, order_id, &scope.marker_orders);
    let planned = planned_by_group_in(p, order_id, &scope.lays)?;
    let Some((main, _)) = groups.first() else {
        return Ok(vec![]);
    };
    let mut colours: Vec<String> = Vec::new();
    if let Some(Entity::Order { quantities, .. }) = p.records.get(order_id).map(|r| &r.entity) {
        for q in quantities {
            if !colours.contains(&q.colour) {
                colours.push(q.colour.clone());
            }
        }
    }
    let mut gaps = Vec::new();
    for (group, name) in groups.iter().skip(1) {
        let mut short: BTreeMap<String, u64> = BTreeMap::new();
        let mut any = false;
        for ((g, colour, size), main_n) in planned.iter().filter(|((g, _, _), _)| g == main) {
            let _ = g;
            let have = planned
                .get(&(group.clone(), colour.clone(), size.clone()))
                .copied()
                .unwrap_or(0);
            any |= have > 0;
            if have < *main_n {
                *short.entry(colour.clone()).or_default() += main_n - have;
            }
        }
        if short.is_empty() {
            continue;
        }
        // C12-04: one line per fabric group that names every colour still short, in the
        // order's colour order.
        let total: u64 = short.values().sum();
        let mut keys: Vec<&String> = short.keys().collect();
        keys.sort_by_key(|c| colours.iter().position(|x| x == *c).unwrap_or(usize::MAX));
        let none: Vec<&String> = keys
            .iter()
            .copied()
            .filter(|c| {
                !planned
                    .iter()
                    .any(|((g, pc, _), n)| g == group && pc == *c && *n > 0)
            })
            .collect();
        let fewer: Vec<String> = keys
            .iter()
            .filter(|c| !none.contains(c))
            .map(|c| format!("{c} {} fewer", short[*c]))
            .collect();
        let list = |v: &[&String]| -> String {
            match v.len() {
                0 => String::new(),
                1 => v[0].clone(),
                n => format!(
                    "{} and {}",
                    v[..n - 1]
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    v[n - 1]
                ),
            }
        };
        let _ = any;
        let mut parts = Vec::new();
        if !none.is_empty() {
            parts.push(format!("no lay yet for {}", list(&none)));
        }
        if !fewer.is_empty() {
            parts.push(format!(
                "planned for fewer garments than the main fabric ({})",
                fewer.join(", ")
            ));
        }
        gaps.push(format!(
            "{name}: {}; {} garment{} cannot be completed without it.",
            parts.join("; "),
            thousands(total),
            if total == 1 { "" } else { "s" }
        ));
    }
    Ok(gaps)
}

pub fn progress(p: &Project, order_id: &str) -> Result<Value> {
    let index = Index::build(p)?;
    progress_in(p, order_id, index.of(order_id))
}
/// fix15a (C15-04): progress rows of one order from its [`Scope`].
pub(crate) fn progress_in(p: &Project, order_id: &str, scope: &Scope) -> Result<Value> {
    let order = get(p, order_id, "order")?;
    let groups = needed_groups_in(p, order_id, &scope.marker_orders);
    let by_group = planned_by_group_in(p, order_id, &scope.lays)?;
    let mut cells: BTreeMap<(String, String), [u64; 5]> = BTreeMap::new();
    if let Entity::Order { quantities, .. } = &order.entity {
        for q in quantities {
            cells.entry((q.colour.clone(), q.size.clone())).or_default()[0] +=
                u64::from(q.quantity);
        }
    }
    for r in &scope.lays {
        if let Entity::Lay {
            marker_id,
            plies,
            colour,
            ..
        } = &r.entity
        {
            // fix14a (C14-04): a cancelled lay cuts no garments (a spread one keeps its cloth
            // in the stock figures, not in the order's counts).
            if r.status == "cancelled" {
                continue;
            }
            let (order, _, ratio, layout, _) = marker_order(p, marker_id)?;
            let primary = crate::guard::main_marker(p, marker_id);
            if !primary {
                continue;
            }
            if order != order_id {
                continue;
            }
            // fix13a (C13-10): once a lay is spread, its garments are the passes really spread.
            // A short spread leaves the missing garments "not in a lay", so they show as short.
            let passes = planned_passes(p, &r.id, &r.status, *plies / layout.layers());
            for (s, q) in ratio {
                let n = u64::from(*q) * u64::from(passes);
                let c = cells.entry((colour.clone(), s.clone())).or_default();
                c[1] += n;
                if ["spread", "cut", "bundled"].contains(&r.status.as_str()) {
                    c[2] +=
                        u64::from(*q) * u64::from(actual_passes(p, &r.id, *plies / layout.layers()))
                }
                if ["cut", "bundled"].contains(&r.status.as_str()) {
                    c[3] +=
                        u64::from(*q) * u64::from(actual_passes(p, &r.id, *plies / layout.layers()))
                }
            }
        }
    }
    for r in &scope.issued {
        if let Entity::FloorRecord {
            bundle_id,
            stage,
            quantity,
            ..
        } = &r.entity
        {
            if stage != "issued" {
                continue;
            }
            if let Entity::Bundle { lay_id, size, .. } = &get(p, bundle_id, "bundle")?.entity
                && let Entity::Lay {
                    marker_id, colour, ..
                } = &get(p, lay_id, "lay")?.entity
            {
                let (linked_order, _, _, _, _) = marker_order(p, marker_id)?;
                let main = crate::guard::main_marker(p, marker_id);
                if linked_order == order_id && main {
                    cells.entry((colour.clone(), size.clone())).or_default()[4] +=
                        u64::from(*quantity);
                }
            }
        }
    }
    // int13 (C13-21): rows in the order's colour order, sizes in garment order (S, M, L, XL,
    // XXL, 3XL), never alphabetical (3XL, L, M ...). Every progress table and "Overcut and
    // totals" read these rows.
    let colour_rank: BTreeMap<String, usize> = match &order.entity {
        Entity::Order { quantities, .. } => {
            let mut seen = BTreeMap::new();
            for q in quantities {
                let next = seen.len();
                seen.entry(q.colour.clone()).or_insert(next);
            }
            seen
        }
        _ => BTreeMap::new(),
    };
    let mut cells: Vec<((String, String), [u64; 5])> = cells.into_iter().collect();
    cells.sort_by(|((ca, sa), _), ((cb, sb), _)| {
        let rank = |c: &String| colour_rank.get(c).copied().unwrap_or(usize::MAX);
        rank(ca)
            .cmp(&rank(cb))
            .then_with(|| ca.cmp(cb))
            .then_with(|| {
                beta_marker_core::rules::size_order_key(sa)
                    .partial_cmp(&beta_marker_core::rules::size_order_key(sb))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| sa.cmp(sb))
    });
    // "planned" stays the main fabric; "planned_complete" counts garments with every needed
    // fabric group planned (C11-07), and "planned_by_group" shows each group.
    Ok(json!(cells.into_iter().map(|((colour,size),v)|{
        let per: serde_json::Map<String, Value> = groups.iter().map(|(g, _)| (g.clone(), json!(by_group.get(&(g.clone(), colour.clone(), size.clone())).copied().unwrap_or(0)))).collect();
        let complete = groups.iter().skip(1).map(|(g, _)| by_group.get(&(g.clone(), colour.clone(), size.clone())).copied().unwrap_or(0)).fold(v[1], u64::min);
        json!({"colour":colour,"size":size,"ordered":v[0],"planned":v[1],"planned_complete":complete,"planned_by_group":per,"spread":v[2],"cut":v[3],"issued":v[4]})
    }).collect::<Vec<_>>()))
}
/// Garment totals for one order, or all orders. Component fabrics do not count twice.
pub fn totals(p: &Project, order_id: Option<&str>) -> Result<Value> {
    totals_filtered(p, order_id, false)
}
/// int13 (C13-31): where an order is in production, from its lays and floor records:
/// `not_planned`, `part_planned` (some garments or fabrics not in a lay yet), `planned`,
/// `cutting` (a lay is being spread or cut), `cut` (every garment cut) and
/// `sent_to_sewing` (every garment issued). The user's own order status (draft,
/// confirmed, ...) is a separate field that this never changes.
pub fn production_stage(p: &Project, order_id: &str, sums: [u64; 6]) -> &'static str {
    let lays: Vec<&Record> = p
        .records
        .values()
        .filter(|r| match &r.entity {
            Entity::Lay { marker_id, .. } => {
                marker_order(p, marker_id).is_ok_and(|(o, ..)| o == order_id)
            }
            _ => false,
        })
        .collect();
    production_stage_in(&lays, sums)
}
/// fix15a (C15-04): the stage from the order's own lays.
pub(crate) fn production_stage_in(order_lays: &[&Record], sums: [u64; 6]) -> &'static str {
    let [ordered, planned, spread, cut, issued, planned_complete] = sums;
    let (mut lays, mut started) = (0_usize, false);
    for r in order_lays {
        if r.status == "cancelled" {
            continue;
        }
        lays += 1;
        started |= ["spreading", "spread", "cut", "bundled"].contains(&r.status.as_str());
    }
    if ordered > 0 && issued >= ordered {
        "sent_to_sewing"
    } else if ordered > 0 && cut >= ordered {
        "cut"
    } else if started || spread > 0 || cut > 0 || issued > 0 {
        "cutting"
    } else if ordered > 0 && planned_complete >= ordered {
        "planned"
    } else if lays > 0 || planned > 0 {
        "part_planned"
    } else {
        "not_planned"
    }
}
pub fn totals_filtered(p: &Project, order_id: Option<&str>, open_only: bool) -> Result<Value> {
    let orders: Vec<&str> = if let Some(id) = order_id {
        vec![id]
    } else {
        p.records
            .values()
            .filter(|r| matches!(r.entity, Entity::Order { .. }))
            .map(|r| r.id.as_str())
            .collect()
    };
    let mut sums = Sums::default();
    let mut over = 0_u64;
    let index = Index::build(p)?;
    for id in orders {
        let order = get(p, id, "order")?;
        if open_only && crate::corrections::CLOSED_ORDER.contains(&order.status.as_str()) {
            continue;
        }
        let rows = progress_in(p, id, index.of(id))?;
        add_progress(&mut sums, &rows)?;
        over += crate::corrections::surplus_from_rows(p, id, &rows)?.over;
    }
    let mut out = total_value(sums);
    // fix14a (C14-03): garments planned above the orders (and their approved overcut).
    if over > 0 {
        out["over_planned"] = json!(over);
    }
    // One order: its production stage too (int13, C13-31).
    if let (Some(id), false) = (order_id, open_only) {
        out["stage"] = json!(production_stage_in(&index.of(id).lays, sums.raw));
    }
    Ok(out)
}
/// Garment sums of progress rows. fix15a (C15-06): besides the plain sums, each count capped
/// per cell at the ordered quantity (garments over the order in one cell never fill another
/// cell's gap) and the garments of the order that are in no lay.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Sums {
    /// ordered, planned, spread, cut, issued, planned_complete.
    pub raw: [u64; 6],
    /// planned, spread, cut, issued, planned_complete, each at most the cell's ordered quantity.
    pub capped: [u64; 5],
    pub not_in_lay: u64,
}
const SUM_KEYS: [&str; 6] = [
    "ordered",
    "planned",
    "spread",
    "cut",
    "issued",
    "planned_complete",
];
fn add_progress(sums: &mut Sums, rows: &Value) -> Result<()> {
    for row in rows.as_array().context("Invalid progress rows")? {
        let mut v = [0_u64; 6];
        for (i, key) in SUM_KEYS.iter().enumerate() {
            v[i] = row[*key].as_u64().context("Invalid progress count")?;
            sums.raw[i] = sums.raw[i]
                .checked_add(v[i])
                .context("Quantity total overflow")?;
        }
        for i in 0..5 {
            sums.capped[i] += v[i + 1].min(v[0]);
        }
        sums.not_in_lay += v[0].saturating_sub(v[1]);
    }
    Ok(())
}
/// A share of the order in percent, to one decimal. fix15a (C15-06): a gap never shows as 100 (1,800 of 1,803 is
/// 99.8). fix16c (C16-36): otherwise it rounds normally, so 300 of 1,800 is 16.7 (it was floored to 16.6, which
/// looked wrong to anyone checking by hand): only a share just below 100 is held at 99.9, and a share just above 0 at
/// 0.1.
pub fn percent_share(part: u64, whole: u64) -> f64 {
    if whole == 0 || part == 0 {
        return 0.0;
    }
    let part = part.min(whole) as u128;
    let whole = whole as u128;
    if part == whole {
        return 100.0;
    }
    // Tenths of a percent, rounded half up, in whole numbers (no float rounding).
    let tenths = (part * 2000 + whole) / (2 * whole);
    (tenths.clamp(1, 999) as f64) / 10.0
}
fn total_value(sums: Sums) -> Value {
    let s = sums.raw;
    let pct = |i: usize| percent_share(sums.capped[i], s[0]);
    let mut out = json!({"ordered":s[0],"planned":s[1],"spread":s[2],"cut":s[3],"issued":s[4],"planned_complete":s[5],
        "percent":{"planned":pct(0),"spread":pct(1),"cut":pct(2),"issued":pct(3),"planned_complete":pct(4)}});
    if sums.not_in_lay > 0 {
        out["not_in_lay"] = json!(sums.not_in_lay);
    }
    out
}
/// Read one consistent project overview without repeated project serialization/validation.
pub fn overview(p: &Project) -> Result<Value> {
    let mut orders = BTreeMap::new();
    let mut factory = Sums::default();
    // fix15a (C15-04): every order's lays in one pass, not one scan per order and question.
    let index = Index::build(p)?;
    for r in p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Order { .. }))
    {
        let scope = index.of(&r.id);
        let rows = progress_in(p, &r.id, scope)?;
        let mut sums = Sums::default();
        add_progress(&mut sums, &rows)?;
        add_progress(&mut factory, &rows)?;
        let stage = production_stage_in(&scope.lays, sums.raw);
        // The order's totals read the same as `totals` for that order (with its stage).
        let mut order_totals = total_value(sums);
        order_totals["stage"] = json!(stage);
        // fix14a (C14-03): garments planned above the order, per cell, and the lays it does
        // not need (Home, the order and the floor show them).
        let surplus = crate::corrections::surplus_from_rows(p, &r.id, &rows)?;
        let mut item = json!({"rows": rows, "totals": order_totals, "stage": stage});
        if surplus.over > 0 {
            item["totals"]["over_planned"] = json!(surplus.over);
            item["surplus"] = serde_json::to_value(&surplus)?;
        }
        orders.insert(r.id.clone(), item);
    }
    let mut status_lists = BTreeMap::new();
    for kind in [
        "style",
        "order",
        "marker_order",
        "marker",
        "cut_plan",
        "lay",
        "roll",
        "bundle",
        "floor_record",
        "pattern_revision",
    ] {
        status_lists.insert(kind, statuses(kind)?);
    }
    let mut open = Sums::default();
    for r in p.records.values().filter(|r| {
        matches!(r.entity, Entity::Order { .. })
            && !crate::corrections::CLOSED_ORDER.contains(&r.status.as_str())
    }) {
        add_progress(&mut open, &orders[&r.id]["rows"])?;
    }
    Ok(
        json!({"orders":orders,"totals":total_value(factory),"open_totals":total_value(open),"statuses":status_lists}),
    )
}
pub(crate) fn transition(old: &Record, status: &str) -> bool {
    if old.status == status {
        return true;
    }
    let pair = (old.status.as_str(), status);
    match old.entity {
        Entity::Lay { .. } => matches!(
            pair,
            ("planned", "spreading")
                | ("spreading", "spread")
                | ("spread", "cut")
                | ("cut", "bundled")
        ),
        Entity::Marker { .. } => matches!(
            pair,
            ("draft", "approved")
                | ("approved", "plotted")
                | ("approved", "cut")
                | ("plotted", "cut")
                | ("draft" | "approved" | "plotted" | "cut", "archived")
        ),
        Entity::Bundle { .. } => matches!(pair, ("created", "issued") | ("issued", "sewn")),
        // fix14a (C14-04): an order is cancelled only by cancel_order (its lays go with it), and
        // a cancelled order stays cancelled.
        Entity::Order { .. } => old.status != "cancelled" && status != "cancelled",
        _ => true,
    }
}
/// A style record from a pattern document or from a marker job (C12-01). Rust reads the
/// piece list and sizes; the screen sends only what the user made.
#[cfg(not(feature = "startup"))]
fn style_entity(
    name: &str,
    style_file: Option<Value>,
    job: Option<beta_marker_core::Job>,
    fabrics: Vec<FabricGroup>,
) -> Result<(Entity, String)> {
    let mut groups = BTreeSet::new();
    for f in &fabrics {
        ensure!(
            !f.id.trim().is_empty()
                && groups.insert(f.id.clone())
                && positive(f.width_mm)
                // fix16a (C16-16): GSM 0 = not set; nobody guesses it.
                && f.gsm.is_finite()
                && f.gsm >= 0.0
                && f.price.is_finite()
                && f.price >= 0.0,
            "Each fabric of the style needs a name and a width; GSM and price are 0 or more (0 = not set)."
        );
    }
    let (doc_name, piece_ids, size_chart, file) = if let Some(file) = style_file {
        let doc: beta_pattern_core::Document = serde_json::from_value(file.clone())
            .map_err(|e| anyhow::anyhow!("This is not a BETA pattern: {e}"))?;
        ensure!(
            doc.format == beta_pattern_core::DOC_FORMAT,
            "This is not a BETA pattern."
        );
        let ids: Vec<String> = doc.pieces.iter().map(|p| p.id.clone()).collect();
        let chart =
            json!({"sizes": doc.sizes, "measurements": doc.measurements, "fabrics": fabrics});
        (doc.name.clone(), ids, chart, file)
    } else if let Some(mut job) = job {
        job.order = None;
        let mut ids: Vec<String> = Vec::new();
        let mut sizes: Vec<String> = Vec::new();
        for piece in &job.pieces {
            let base = if piece.name.trim().is_empty() {
                piece.id.clone()
            } else {
                piece.name.trim().to_string()
            };
            if !ids.contains(&base) {
                ids.push(base);
            }
            if let Some(size) = &piece.size
                && !size.trim().is_empty()
                && !sizes.contains(size)
            {
                sizes.push(size.clone());
            }
        }
        sizes.sort_by(|a, b| crate::names::by_size(a, b));
        let chart = json!({"sizes": sizes, "fabrics": fabrics});
        let name = job.name.clone();
        (
            name,
            ids,
            chart,
            json!({"format": "beta-marker.style-from-marker/v1", "job": job}),
        )
    } else {
        bail!("Make the pattern of the style first, or open a marker, then save the style.");
    };
    let name = if name.trim().is_empty() {
        doc_name.trim().to_string()
    } else {
        name.trim().to_string()
    };
    ensure!(!name.is_empty(), "Give the style a name.");
    ensure!(
        !piece_ids.is_empty(),
        "The style has no pieces yet. Add a piece, then save the style."
    );
    Ok((
        Entity::Style {
            name: name.clone(),
            style_file: file,
            piece_ids,
            size_chart,
        },
        name,
    ))
}

/// "First style" -> "first-style", made unique in the project.
#[cfg(not(feature = "startup"))]
fn unique_style_id(p: &Project, name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.chars().take(40).collect();
    let base = slug.trim_matches('-').to_string();
    let base = if base.is_empty() {
        "style".to_string()
    } else {
        base
    };
    if !p.records.contains_key(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !p.records.contains_key(id))
        .unwrap_or(base)
}

/// Run one command. A write also records, on its first audit entry, what it changed field by
/// field (C14-20); commands that replace the whole project (open, sample, history import) record
/// only their action.
// A transport asks this before promotion; the same pattern removes those implementations from startup WASM.
macro_rules! complete_commands {
    () => {
        Command::OpenSample
            | Command::Floor { .. }
            | Command::ApprovePatternRevision { .. }
            | Command::CompareRevisions { .. }
            | Command::MigrationPreview { .. }
            | Command::MigrationCommit { .. }
            | Command::StockTicket { .. }
            | Command::SaveStyle { .. }
    };
}
pub fn requires_complete_tools(command: &Command) -> bool {
    matches!(command, complete_commands!())
}

pub fn execute(mut req: Request) -> Result<Response> {
    crate::guard::capture_production(&mut req.project);
    // Capture legacy marker bases before their first edit can change the style.
    if req.command.is_write() {
        crate::revisions::track(&mut req.project, req.now);
    }
    let replaces = matches!(
        req.command,
        Command::OpenSample | Command::MigrationCommit { .. }
    );
    let source = if matches!(req.command, Command::OpenProject { .. }) {
        crate::guard::Source::File
    } else {
        crate::guard::Source::Command
    };
    let before = (req.command.is_write() && !replaces).then(|| req.project.clone());
    let mut r = execute_inner(req)?;
    crate::guard::capture_production(&mut r.project);
    // fix16a (C16-01): whatever command made them, new and changed lays, cut plans, bundles and
    // floor records keep the cutting-room rules.
    if let Some(before) = &before {
        crate::guard::check_changes(before, &r.project, source)?;
    }
    if let Some(before) = before
        && r.project.revision != before.revision
    {
        let changes = crate::audit::changes(&before, &r.project);
        let first = before.audit.len().min(r.project.audit.len());
        // fix15b (C15-19): each entry of a command gets the changes of the record it names.
        crate::audit::attach(&mut r.project.audit[first..], changes);
    }
    Ok(r)
}

fn execute_inner(req: Request) -> Result<Response> {
    let Request {
        mut project,
        command,
        user,
        now,
    } = req;
    ensure!(!user.trim().is_empty(), "User is required");
    let write = command.is_write();
    let replaces = matches!(
        command,
        Command::OpenProject { .. } | Command::OpenSample | Command::MigrationCommit { .. }
    );
    let before = (write && !replaces).then(|| crate::revisions::statuses_before(&project));
    // Remember the pattern of new markers and plans; refuse reuse of stale approvals.
    let finish = |p: &mut Project| -> Result<()> {
        crate::revisions::track(p, now);
        if let Some(before) = &before {
            crate::revisions::check_stale_use(p, before)?;
        }
        Ok(())
    };
    let data = match command {
        Command::SaveProductionPlan {
            id,
            order_id,
            fabric_group_id,
            colour,
            job,
            plan,
            keep_reason,
        } => {
            let mut r = crate::production::plan(
                project,
                crate::production::PlanSave {
                    id,
                    order_id,
                    group: fabric_group_id,
                    colour,
                    job,
                    plan,
                    keep_reason,
                },
                &user,
                now,
            )?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::ReceiveRolls(input) => {
            let mut r = crate::rolls::receive(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::RollAddDefect(input) => {
            let mut r = crate::rolls::add_defect(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::RollDefectDecision(input) => {
            let mut r = crate::rolls::decide_defect(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::CorrectRoll {
            roll_id,
            lot,
            dye_lot,
            shade_group,
            measured_length_m,
            usable_width_mm,
            reason,
        } => {
            let mut r = crate::rolls::correct(
                project,
                &roll_id,
                lot,
                dye_lot,
                shade_group,
                (measured_length_m, usable_width_mm),
                &reason,
                &user,
                now,
            )?;
            validate(&r.project)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        #[cfg(feature = "startup")]
        complete_commands!() => bail!("Additional tools must load before this operation"),
        #[cfg(not(feature = "startup"))]
        Command::Floor { floor_op, data } => {
            if floor_op == "void_issue" {
                crate::corrections::void_issue(&mut project, data, &user, now)?;
                finish(&mut project)?;
                return Ok(Response {
                    project,
                    data: Value::Null,
                });
            }
            if floor_op == "correct_issue_line" {
                crate::corrections::correct_issue_line(&mut project, data, &user, now)?;
                finish(&mut project)?;
                return Ok(Response {
                    project,
                    data: Value::Null,
                });
            }
            if floor_op == "correct_event" {
                crate::corrections::correct_event(&mut project, data, &user, now)?;
                finish(&mut project)?;
                return Ok(Response {
                    project,
                    data: Value::Null,
                });
            }
            let mut r = crate::production::floor(project, &floor_op, data, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        #[cfg(not(feature = "startup"))]
        Command::ApprovePatternRevision {
            style_id,
            change_note,
            sample_notes,
        } => crate::revisions::approve(
            &mut project,
            &style_id,
            &change_note,
            sample_notes,
            &user,
            now,
        )?,
        Command::AddSampleNote { revision_id, note } => {
            crate::revisions::add_note(&mut project, &revision_id, note, &user, now)?;
            Value::Null
        }
        Command::RevisionHistory { style_id } => crate::revisions::history(&project, &style_id)?,
        #[cfg(not(feature = "startup"))]
        Command::CompareRevisions { style_id, from, to } => {
            crate::revisions::compare_command(&project, &style_id, from.as_deref(), to.as_deref())?
        }
        #[cfg(not(feature = "startup"))]
        Command::MigrationPreview {
            source,
            mapping,
            file_name,
        } => serde_json::to_value(crate::migration::preview(
            &project, &source, &mapping, &file_name,
        )?)?,
        #[cfg(not(feature = "startup"))]
        Command::MigrationCommit {
            source,
            mapping,
            file_name,
            preview_key,
        } => {
            let (mut next, data) = crate::migration::commit(
                &project,
                &source,
                &mapping,
                &file_name,
                &preview_key,
                &user,
                now,
            )?;
            // fix16a (C16-01): past cuts never land on a cancelled order. Past cuts above the
            // order are facts: each such lay records that the importing person accepted them.
            crate::guard::capture_production(&mut next);
            let new_lays: Vec<String> = next
                .records
                .pointer_changes(&project.records)
                .into_iter()
                .filter(|(_, now, then)| {
                    then.is_none() && now.is_some_and(|r| matches!(r.entity, Entity::Lay { .. }))
                })
                .map(|(id, ..)| id.to_string())
                .collect();
            let why: String = format!("past cut from the history import of {file_name}")
                .chars()
                .take(300)
                .collect();
            let accept = json!({"by": user, "reason": why});
            for id in new_lays {
                crate::corrections::accept_plan_excess(&mut next, &id, Some(&accept), &user, now)?;
            }
            crate::guard::check_changes(&project, &next, crate::guard::Source::History)
                .and_then(|()| crate::guard::check_cancelled(&next))
                .map_err(|e| anyhow::anyhow!("Import stopped. Nothing was changed. {e:#}"))?;
            project = next;
            data
        }
        // Stock writes return early like save_production_plan; they pass the same
        // pattern checks (plan_colours makes markers and plans; issue starts lays).
        Command::StockIssue {
            id,
            roll_id,
            lay_ids,
            by,
            reason,
        } => {
            let accept = crate::corrections::acceptance(&by, &reason);
            let mut r =
                crate::stock::issue(project, id, roll_id, lay_ids, accept.as_ref(), &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::StockReturn(input) => {
            let mut r = crate::stock::receive(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::StockVerify {
            id,
            roll_id,
            shade_group,
            defects,
            note,
        } => {
            let mut r =
                crate::stock::verify(project, id, roll_id, shade_group, defects, note, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::StockAllocate {
            id,
            lay_id,
            allocations,
        } => {
            let mut r = crate::stock::allocate(project, id, lay_id, allocations, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::ApproveOvercut {
            id,
            order_id,
            colour,
            size,
            quantity,
            reason,
            by,
        } => {
            let mut r = crate::stock::approve(
                project, id, order_id, colour, size, quantity, reason, &by, &user, now,
            )?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::PlanColours(input) => {
            let mut r = crate::stock::plan_colours(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::StockSuggest { lay_id } => crate::stock::suggest(&project, &lay_id)?,
        Command::StockList => crate::stock::list(&project)?,
        #[cfg(not(feature = "startup"))]
        Command::StockTicket { roll_id } => crate::stock::ticket(&project, &roll_id)?,
        Command::Reconcile { order_id } => crate::stock::reconcile(&project, &order_id)?,
        Command::MigrateFloor { state } => {
            ensure!(
                project.floor.is_none(),
                "Floor records are already in this project. Open the project before restoring old floor data."
            );
            state.validate()?;
            project.floor = Some(state);
            project
                .audit
                .push(History::new(now, user.clone(), "migrate_floor"));
            project.revision = project
                .revision
                .checked_add(1)
                .context("Revision overflow")?;
            json!(project.floor)
        }
        Command::ImportOrders {
            lines,
            fabric_groups,
        } => {
            ensure!(!lines.is_empty(), "The file has no order lines.");
            let records = crate::import::orders_from_lines(&project, &lines, &fabric_groups)?;
            let pos: Vec<String> = records
                .iter()
                .filter_map(|r| match &r.entity {
                    Entity::Order { po_number, .. } => Some(po_number.clone()),
                    _ => None,
                })
                .collect();
            let mut next = crate::import::records(&project, records, &user, now)?;
            crate::names::migrate(&mut next, now)?;
            return Ok(Response {
                project: next,
                data: json!({"orders": pos}),
            });
        }
        #[cfg(not(feature = "startup"))]
        Command::SaveStyle {
            id,
            name,
            style_file,
            job,
            fabrics,
        } => {
            let (entity, given) = style_entity(&name, style_file, job, fabrics)?;
            let id = match id.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
                Some(id) => id,
                None => unique_style_id(&project, &given),
            };
            let old = project.records.get(&id);
            if let Some(old) = old {
                ensure!(
                    matches!(old.entity, Entity::Style { .. }),
                    "{id} is already used by another record. Choose another style code."
                );
            }
            let created = old.is_none();
            let status = old.map_or_else(|| "active".to_string(), |r| r.status.clone());
            if old.is_some_and(|r| same_entity(&r.entity, &entity)) {
                return Ok(Response {
                    project,
                    data: json!({"id": id, "created": false, "changed": false}),
                });
            }
            let mut r = execute_inner(Request {
                project,
                command: Command::Put {
                    id: id.clone(),
                    status,
                    entity,
                    by: String::new(),
                    reason: String::new(),
                },
                user,
                now,
            })?;
            r.data = json!({"id": id, "created": created, "changed": true});
            return Ok(r);
        }
        Command::SetOrderQuantity {
            order_id,
            colour,
            size,
            quantity,
        } => {
            let old = get(&project, &order_id, "order")?;
            let status = old.status.clone();
            let mut entity = old.entity.clone();
            if let Entity::Order { quantities, .. } = &mut entity {
                let cell = quantities
                    .iter_mut()
                    .find(|q| q.colour == colour && q.size == size)
                    .context("The order does not contain this colour and size")?;
                cell.quantity = quantity;
            }
            // Preserve the normal write guards, history, revision and final validation.
            return execute_inner(Request {
                project,
                command: Command::Put {
                    id: order_id,
                    status,
                    entity,
                    by: String::new(),
                    reason: String::new(),
                },
                user,
                now,
            });
        }
        Command::Put {
            id,
            status,
            mut entity,
            by,
            reason,
        } => {
            ensure!(
                !matches!(entity, Entity::PatternRevision { .. }),
                "Pattern revisions are locked. Approve a new revision instead."
            );
            crate::rolls::check_identity_edit(&project, &id, &entity)?;
            if let Some(old) = project.records.get(&id) {
                crate::guard::check_put(&project, old, &status, &entity)?;
            }
            if let Entity::MarkerOrder { rules, .. } = &mut entity
                && !project.records.contains_key(&id)
                && rules.is_object()
            {
                // Copied marker orders get the target style's authoritative kit.
                rules.as_object_mut().unwrap().remove("beta_required_kit");
            }
            let old_style_file = match project.records.get(&id).map(|r| &r.entity) {
                Some(Entity::Style { style_file, .. }) => Some(style_file.clone()),
                _ => None,
            };
            if matches!(status.as_str(), "approved" | "plotted" | "cut") {
                let saved = project.records.get(&id).filter(|old| {
                    matches!(old.entity, Entity::Marker { .. })
                        && old.status != "draft"
                        && crate::guard::same_production_entity(&old.entity, &entity)
                });
                if let Some(old) = saved {
                    approve_stored_geometry(&project, &old.id)?;
                } else {
                    approve_geometry(&project, &entity)?;
                }
            }
            // fix16a (C16-01): a lay made by a record write starts as planned, from an approved
            // marker whose pattern did not change since.
            let old_lay = project
                .records
                .get(&id)
                .filter(|r| matches!(r.entity, Entity::Lay { .. }))
                .map(|r| r.entity.clone());
            let parent_changed = old_lay.as_ref().is_some_and(|old| matches!((old, &entity),
                (Entity::Lay { marker_id:a, cut_plan_id:c, .. }, Entity::Lay { marker_id:b, cut_plan_id:d, .. }) if a != b || c != d));
            let old_lay = old_lay.filter(|_| !parent_changed);
            if let Entity::Lay { marker_id, .. } = &entity
                && (!project.records.contains_key(&id) || parent_changed)
            {
                ensure!(
                    status == "planned",
                    "A new lay starts as planned, so {id} cannot be saved as {status}. Start, spread and cut it step by step (order screen, Lays; or the cutting floor): each step checks the order, the marker and the cloth. Cuts made before BETA come in through File, Import history."
                );
                if let Some((_, po, order_status)) = crate::guard::order_of(&project, &entity)
                    && crate::corrections::CLOSED_ORDER.contains(&order_status.as_str())
                {
                    bail!(
                        "Order {po} is {order_status}, so it gets no new lay. Change the order status first if more garments are needed."
                    );
                }
                let marker = get(&project, marker_id, "marker")?;
                if let Entity::Marker { name, version, .. } = &marker.entity {
                    ensure!(
                        ["approved", "plotted", "cut"].contains(&marker.status.as_str()),
                        "Lay {id} would use marker {name} version {version}, which is {}. Use an approved marker, or make the lay with Make cut plan.",
                        marker.status
                    );
                    if let Some(stale) = project.stale.get(marker_id) {
                        bail!(
                            "Lay {id} would use marker {name} version {version}, made before a pattern change: {}. Make the marker again first.",
                            stale.reason
                        );
                    }
                }
            }
            let mut start_check = false;
            if let Some(old) = project.records.get(&id) {
                // fix14a (C14-04): plain words for the corrections that have their own command.
                if let Entity::Order { po_number, .. } = &old.entity {
                    ensure!(
                        old.status != "cancelled",
                        "{po_number} is cancelled. Make a new order instead."
                    );
                    ensure!(
                        status != "cancelled",
                        "Use Cancel order (order screen) to cancel {po_number}: it asks for the reason and cancels the lays that are not cut."
                    );
                }
                if matches!(old.entity, Entity::Lay { .. }) {
                    ensure!(
                        old.status != "cancelled",
                        "Lay {id} is cancelled and cannot change."
                    );
                    ensure!(
                        status != "cancelled",
                        "Use Cancel lay to cancel {id}: it asks for the reason and frees its stock."
                    );
                }
                if let Entity::Marker { name, .. } = &old.entity
                    && old.status == "draft"
                    && !crate::guard::same_production_entity(&old.entity, &entity)
                {
                    // A marker whose approval was withdrawn may still be the marker of lays the
                    // floor spread or cut: its layout stays as it was.
                    let used = project.records.values().any(|l| {
                        matches!(&l.entity, Entity::Lay { marker_id, .. } if marker_id == &id)
                            && !["planned", "cancelled"].contains(&l.status.as_str())
                    });
                    ensure!(
                        !used,
                        "Marker {name} is the marker of lays already on the floor. Save the change as a new marker version."
                    );
                }
                ensure!(
                    old.entity.kind() == entity.kind() && transition(old, &status),
                    "Invalid record kind or status transition. Reopen the record and use its next production step or named correction."
                );
                if matches!(old.entity, Entity::Lay { .. })
                    && old.status == "planned"
                    && status != "planned"
                {
                    crate::production::ensure_marker_approved(&project, &id)?;
                }
                // fix15a (C15-01): starting, spreading or cutting a lay goes through the same
                // over-order check as the floor, whatever screen or API sends it.
                if matches!(old.entity, Entity::Lay { .. })
                    && old.status != status
                    && ["spreading", "spread", "cut"].contains(&status.as_str())
                {
                    start_check = true;
                }
                if matches!(
                    &old.entity,
                    Entity::Marker { .. } | Entity::Lay { .. } | Entity::Bundle { .. }
                ) && !["draft", "planned", "created"].contains(&old.status.as_str())
                {
                    ensure!(
                        crate::guard::same_production_entity(&old.entity, &entity),
                        "Production record is locked; create a new version"
                    );
                }
            }
            if start_check {
                let accept = crate::corrections::acceptance(&by, &reason);
                crate::corrections::guard_lay_step(&mut project, &id, accept.as_ref(), &user, now)?;
            }
            let mut metadata_actions = Vec::new();
            if let (Some(old), Entity::Order { quantities, .. }) =
                (project.records.get(&id), &entity)
                && let Entity::Order {
                    quantities: was, ..
                } = &old.entity
            {
                let colours: std::collections::BTreeSet<_> =
                    was.iter().map(|q| q.colour.clone()).collect();
                for colour in colours {
                    let total: u64 = was
                        .iter()
                        .filter(|q| q.colour == colour)
                        .map(|q| u64::from(q.quantity))
                        .sum();
                    let next: u64 = quantities
                        .iter()
                        .filter(|q| q.colour == colour)
                        .map(|q| u64::from(q.quantity))
                        .sum();
                    if next < total {
                        let snapshot: BTreeMap<String, u64> =
                            crate::guard::started_garments(&project)
                                .remove(&(id.clone(), colour.clone()))
                                .unwrap_or_default()
                                .into_iter()
                                .collect();
                        metadata_actions.push(format!(
                            "order-reduced:{id}:{colour}:{}",
                            serde_json::to_string(&snapshot)?
                        ));
                    }
                }
            }
            let old = project.records.get(&id);
            // fix15a (C15-07): a clock behind the record's last change never freezes it.
            let (now, clock) = old.map_or((now, None), |r| stamp(r.updated_at, now, &user));
            let created_at = old.map_or(now, |r| r.created_at);
            let mut history = old.map_or(Vec::new(), |r| r.history.clone());
            history.extend(clock);
            if parent_changed {
                history.push(History::new(now, user.clone(), "lay parent changed"));
                metadata_actions.push(format!("{id}:lay parent changed"));
            }
            history.push(History::new(now, user.clone(), format!("put:{status}")));
            project.records.insert(
                id.clone(),
                Record {
                    id: id.clone(),
                    created_at,
                    updated_at: now,
                    user,
                    status,
                    history,
                    entity,
                },
            );
            project.audit.push(History::new(
                now,
                project.records[&id].user.clone(),
                format!("put:{id}"),
            ));
            // Keep the ordinary put first so the audit dispatcher attaches field changes to it.
            let audit_user = project.records[&id].user.clone();
            for action in metadata_actions {
                project
                    .audit
                    .push(History::new(now, audit_user.clone(), action));
            }
            project.revision = project
                .revision
                .checked_add(1)
                .context("Revision overflow")?;
            // fix16a (C16-01): a lay made or enlarged here that plans more than its order needs
            // is kept only with a named person's decision, recorded on the lay.
            if project.records[&id].status != "cancelled"
                && crate::guard::plans_more(
                    &project,
                    old_lay.as_ref(),
                    &project,
                    &project.records[&id].entity,
                )
            {
                let accept = crate::corrections::acceptance(&by, &reason);
                let user = project.records[&id].user.clone();
                crate::corrections::accept_plan_excess(
                    &mut project,
                    &id,
                    accept.as_ref(),
                    &user,
                    now,
                )?;
            }
            if let Some(old) = old_style_file {
                let user = project.records[&id].user.clone();
                crate::revisions::style_changed(&mut project, &id, &old, &user, now)?;
            }
            Value::Null
        }
        Command::Delete { id } => {
            let old = project.records.get(&id).context("Missing record")?;
            ensure!(
                old.status == "draft",
                "Only drafts can be deleted; archive production records"
            );
            project.records.remove(&id);
            project
                .audit
                .push(History::new(now, user.clone(), format!("delete:{id}")));
            project.revision = project
                .revision
                .checked_add(1)
                .context("Revision overflow")?;
            Value::Null
        }
        Command::CancelLay(input) => {
            let mut r = crate::corrections::cancel_lay(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::ShortenLay(input) => {
            let mut r = crate::corrections::shorten_lay(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::CancelOrder(input) => {
            let mut r = crate::corrections::cancel_order(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::WithdrawApproval(input) => {
            let mut r = crate::corrections::withdraw_approval(project, input, &user, now)?;
            finish(&mut r.project)?;
            return Ok(r);
        }
        Command::OrderSurplus { order_id } => {
            get(&project, &order_id, "order")?;
            serde_json::to_value(crate::corrections::surplus(&project, &order_id)?)?
        }
        Command::Search { filter } => serde_json::to_value(search(&project, &filter))?,
        Command::Progress { order_id } => progress(&project, &order_id)?,
        Command::PlanMarkers {
            order_id,
            fabric_group_id,
        } => crate::approved::plan_markers(&project, &order_id, &fabric_group_id)?,
        Command::RollRegister(query) => crate::rolls::register(&project, &query)?,
        Command::Totals {
            order_id,
            open_only,
        } => totals_filtered(&project, order_id.as_deref(), open_only)?,
        Command::Alerts { date } => alerts(&project, &date)?,
        Command::Statuses { kind } => json!(statuses(&kind)?),
        Command::NextVersion {
            order_id,
            fabric_group_id,
            name,
        } => {
            get(&project, &order_id, "order")?;
            let mut version = 0_u32;
            for r in project.records.values() {
                if let Entity::Marker {
                    name: n,
                    version: v,
                    ..
                } = &r.entity
                {
                    let (order, group, ..) = marker_order(&project, &r.id)?;
                    if n == &name && order == order_id && group == fabric_group_id {
                        version = version.max(*v);
                    }
                }
            }
            json!(version.checked_add(1).context("Marker version overflow")?)
        }
        Command::Overview { date } => {
            let mut v = overview(&project)?;
            if let Some(date) = date {
                v["alerts"] = alerts(&project, &date)?;
            }
            v["clock"] = clock_check(&project, now);
            v
        }
        Command::Validate => json!({"valid":true}),
        Command::OpenProject { json } => {
            let revision = project
                .revision
                .checked_add(1)
                .context("Revision overflow")?;
            let previous_audit = std::mem::take(&mut project.audit);
            project = open(json.as_bytes())?;
            // fix16a (C16-01): a project file holds only what the cutting-room rules allow.
            crate::guard::check_file(&project)?;
            let imported_audit = std::mem::take(&mut project.audit);
            project.audit = previous_audit;
            project.audit.extend(imported_audit);
            project.revision = revision;
            project
                .audit
                .push(History::new(now, user.clone(), "open_project"));
            Value::Null
        }
        #[cfg(not(feature = "startup"))]
        Command::OpenSample => {
            let revision = project
                .revision
                .checked_add(1)
                .context("Revision overflow")?;
            let previous_audit = std::mem::take(&mut project.audit);
            project = crate::sample::factory()?;
            project.audit = previous_audit;
            project.revision = revision;
            project
                .audit
                .push(History::new(now, user.clone(), "open_sample"));
            Value::Null
        }
    };
    if write {
        finish(&mut project)?;
    }
    // Old cut plans named lays `plan-<uuid>:lay:0`: give them factory lay numbers (C12-02).
    crate::names::migrate(&mut project, now)?;
    validate(&project)?;
    Ok(Response { project, data })
}
pub fn open(bytes: &[u8]) -> Result<Project> {
    ensure!(bytes.len() <= 50_000_000, "Project exceeds 50 MB");
    let mut v: Value = serde_json::from_slice(bytes)?;
    // C14-62: the app's own project file (File > Save project file) wraps the job database
    // (`job_database`); one saved before the job database holds only floor records.
    if v.get("format")
        .and_then(Value::as_str)
        .is_some_and(|f| f.starts_with("beta-cutting-room.backup/"))
    {
        v = if v.get("job_database").is_some_and(Value::is_object) {
            v["job_database"].take()
        } else {
            let floor = crate::migration::importable(&v)?;
            json!({"schema_version": 1, "revision": 0, "name": "Imported floor records", "records": {}, "floor": floor})
        };
    }
    match v["schema_version"].as_u64() {
        Some(0) => {
            v["schema_version"] = json!(1);
            if v.get("revision").is_none() {
                v["revision"] = json!(0);
            }
        }
        Some(1) => {}
        _ => bail!("Unsupported project schema"),
    };
    let mut p: Project = serde_json::from_value(v)?;
    crate::guard::capture_production(&mut p);
    validate(&p)?;
    let at = p.audit.last().map_or(0, |h| h.at);
    crate::names::migrate(&mut p, at)?;
    validate(&p)?;
    // A revision snapshot must match its recorded hash. Checked when a file is opened;
    // revisions are made only by Rust and are locked afterwards.
    for r in p.records.values() {
        if let Entity::PatternRevision {
            pattern_hash,
            style_file,
            ..
        } = &r.entity
        {
            ensure!(
                *pattern_hash == crate::revisions::pattern_hash(style_file),
                "Pattern revision {} was changed outside BETA",
                r.id
            );
        }
    }
    Ok(p)
}
pub fn save(p: &Project) -> Result<Vec<u8>> {
    validate(p)?;
    Ok(serde_json::to_vec(p)?)
}
