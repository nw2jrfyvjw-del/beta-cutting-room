//! Atomic production writes. Physical floor parts are mapped to complete garment kits.
use crate::*;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn put(
    mut p: Project,
    id: String,
    status: &str,
    entity: Entity,
    user: &str,
    now: u64,
) -> Result<Project> {
    let old = p.records.get(&id);
    if old.is_some_and(|r| r.status == status && crate::engine::same_entity(&r.entity, &entity)) {
        return Ok(p);
    }
    // fix15a (C15-07): a clock behind the record's last change never freezes it.
    let (now, clock) = old.map_or((now, None), |r| {
        crate::engine::stamp(r.updated_at, now, user)
    });
    let mut history = old.map_or_else(Vec::new, |r| r.history.clone());
    history.extend(clock);
    history.push(History::new(now, user, format!("production:{status}")));
    let record = Record {
        id: id.clone(),
        created_at: old.map_or(now, |r| r.created_at),
        updated_at: now,
        user: user.into(),
        status: status.into(),
        history,
        entity,
    };
    p.records.insert(id.clone(), record);
    p.audit
        .push(History::new(now, user, format!("production:{id}:{status}")));
    p.revision = p.revision.checked_add(1).context("Revision overflow")?;
    Ok(p)
}
/// One `save_production_plan` request.
pub struct PlanSave {
    pub id: String,
    pub order_id: String,
    pub group: String,
    pub colour: String,
    pub job: beta_marker_core::Job,
    pub plan: Value,
    pub keep_reason: String,
}

pub fn plan(mut p: Project, save: PlanSave, user: &str, now: u64) -> Result<Response> {
    let PlanSave {
        id,
        order_id,
        group,
        colour,
        job,
        plan,
        keep_reason,
    } = save;
    ensure!(
        plan["format"] == "beta-marker.cutplan/v2",
        "Expected a checked cut plan"
    );
    if let Some(old) = p.records.get(&id) {
        ensure!(
            matches!(&old.entity,Entity::CutPlan{legacy_v2:Some(v),order_id:o,..} if v == &plan && o == &order_id),
            "Plan ID is already used. Make a new plan version."
        );
        let lays = plan_lays(&p, &id);
        return Ok(Response {
            project: p,
            data: json!({"id":id,"lays":lays,"replay":true}),
        });
    }
    let order = p.records.get(&order_id).context("Choose an order")?;
    // fix16a (C16-01): a closed order gets no new cut plan, whatever screen or API asks.
    if let Entity::Order { po_number, .. } = &order.entity
        && crate::corrections::CLOSED_ORDER.contains(&order.status.as_str())
    {
        anyhow::bail!(
            "Order {po_number} is {}, so it gets no new cut plan. Change the order status first if more garments are needed.",
            order.status
        );
    }
    let Entity::Order {
        fabric_groups,
        quantities,
        ..
    } = &order.entity
    else {
        anyhow::bail!("Choose an order");
    };
    let f = fabric_groups
        .iter()
        .find(|f| f.id == group)
        .context("Choose a fabric group")?
        .clone();
    ensure!(
        !colour.is_empty() && quantities.iter().any(|q| q.colour == colour),
        "Choose one order colour before making a production plan"
    );
    ensure!(
        job.fabric.width <= f.width_mm + 1e-6,
        "Marker width differs from the fabric group"
    );
    // Replanning a fully reserved colour would otherwise allow duplicate cutting.
    let quantities = quantities.clone();
    let existing = crate::progress(&p, &order_id)?;
    if crate::guard::main_fabric(&p, &order_id)
        .or_else(|| fabric_groups.first().map(|g| g.id.as_str()))
        == Some(group.as_str())
    {
        for q in quantities.iter().filter(|q| q.colour == colour) {
            let reserved = existing
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["colour"] == colour && r["size"] == q.size)
                .and_then(|r| r["planned"].as_u64())
                .unwrap_or(0);
            let added = plan["lays"]
                .as_array()
                .context("Plan has no lays")?
                .iter()
                .try_fold(0_u64, |sum, l| -> Result<u64> {
                    let n = l["ratio"][&q.size]
                        .as_u64()
                        .unwrap_or(0)
                        .checked_mul(
                            l["plies"].as_u64().context("Missing plies")?
                                / u64::from(f.lay_type.layers()),
                        )
                        .context("Quantity overflow")?;
                    sum.checked_add(n).context("Quantity overflow")
                })?;
            // Overcut needs an explicit, recorded approval for this colour and size.
            let overcut = u64::from(crate::stock::approved_overcut(
                &p, &order_id, &colour, &q.size,
            ));
            let allowed = u64::from(q.quantity) + overcut;
            if reserved + added > allowed {
                anyhow::ensure!(
                    reserved < allowed,
                    "{colour} {} is already planned ({reserved} of {} ordered{}). Open its saved lays before making more.",
                    q.size,
                    q.quantity,
                    if overcut > 0 {
                        format!(", {overcut} overcut approved")
                    } else {
                        String::new()
                    }
                );
                anyhow::bail!(
                    "{colour} {}: this plan cuts {} more, but only {} more are allowed ({} ordered, {overcut} overcut approved, {reserved} already planned). Approve {} more overcut or remove garments from the plan.",
                    q.size,
                    added,
                    allowed - reserved,
                    q.quantity,
                    reserved + added - allowed
                );
            }
        }
    }
    let lays = plan["lays"].as_array().context("Plan has no lays")?;
    ensure!(!lays.is_empty(), "Plan has no lays");
    // Never save a plan that wastes fabric against the order's approved marker (C11-65).
    let keep_reason = keep_reason.trim();
    if keep_reason.is_empty()
        && let Some((name, need)) =
            crate::approved::cheaper_alone(&p, &order_id, &group, job.fabric.width, &plan)
    {
        anyhow::bail!(
            "Not saved: this plan needs {:.2} m of fabric, but the approved marker {name} alone needs {need:.2} m for the same garments. Plan again with the approved marker, or give a reason to keep this plan.",
            plan["total_fabric_m"].as_f64().unwrap_or(0.0)
        );
    }
    p = put(
        p,
        id.clone(),
        "approved",
        Entity::CutPlan {
            order_id: order_id.clone(),
            name: plan["order_name"].as_str().unwrap_or("Cut plan").into(),
            legacy_v2: Some(plan.clone()),
        },
        user,
        now,
    )?;
    // fix12 (C12-02, C12-06): lays get the next factory lay number (L-012) and new markers a
    // name from the naming rule. Planner markers stay drafts until a person approves them; a lay
    // that uses an approved marker unchanged refers to that marker instead of a copy.
    let style_id = match p.records.get(&order_id).map(|r| &r.entity) {
        Some(Entity::Order { style_id, .. }) => style_id.clone(),
        _ => String::new(),
    };
    let mut lay_ids = Vec::new();
    let mut new_markers = Vec::new();
    let mut reused = Vec::new();
    for (next_lay, (i, l)) in (crate::names::next_lay_number(&p)..).zip(lays.iter().enumerate()) {
        let ratio: Ratio = serde_json::from_value(l["ratio"].clone())?;
        let layout: beta_marker_core::MarkerResult = serde_json::from_value(l["result"].clone())
            .context("Plan needs saved checked layouts")?;
        // Read again for every lay: a copy approved for an earlier lay of this save counts.
        let approved = crate::approved::approved_markers(&p, &order_id, &group);
        let same = approved.iter().find(|m| {
            m.ratio == ratio
                && (m.width_mm - job.fabric.width).abs() <= 1.0
                && same_layout(&m.result, &layout)
        });
        // The same layout approved on another order of this style (Plan all colours on a repeat
        // order): its copy for this order is approved too, and the audit names the source.
        let copy_of = if same.is_none() {
            style_approved(
                &p,
                &style_id,
                &order_id,
                &group,
                &ratio,
                job.fabric.width,
                &layout,
            )
        } else {
            None
        };
        // fix14a (C14-06): a draft of the same ratio, width and layout (made earlier in this save,
        // or by an earlier plan of this order) is the same marker: several lays share it, and
        // it is approved once. One plan made 13 drafts for 5 layouts before.
        let draft = if same.is_none() && copy_of.is_none() {
            same_draft(&p, &order_id, &group, &ratio, job.fabric.width, &layout)
        } else {
            None
        };
        let marker = if let Some(m) = same {
            if !reused.contains(&m.name) {
                reused.push(m.name.clone());
            }
            m.id.clone()
        } else if let Some(d) = draft {
            d
        } else {
            let mut source = job.clone();
            source.order = Some(beta_marker_core::Order {
                sizes: ratio.clone(),
            });
            let mo = format!("{id}:marker-order:{i}");
            let marker = format!("{id}:marker:{i}");
            let name = crate::names::marker_name(&f.name, &ratio, job.fabric.width);
            let version = crate::names::next_marker_version(&p, &order_id, &group, &name);
            p = put(
                p,
                mo.clone(),
                "complete",
                Entity::MarkerOrder {
                    order_id: order_id.clone(),
                    fabric_group_id: group.clone(),
                    size_ratio: ratio,
                    width_mm: job.fabric.width,
                    lay_type: f.lay_type.clone(),
                    rules: json!({"from": "cut plan"}),
                    quality_preset: "production".into(),
                },
                user,
                now,
            )?;
            // A draft: the independent checker passes the layout now (as for an approval), but a
            // person approves it for cutting.
            let entity = Entity::Marker {
                name: name.clone(),
                marker_order_id: mo,
                result: json!({"job":source,"result":layout}),
                length_m: layout.length / 1000.,
                efficiency: layout.efficiency,
                version,
            };
            crate::engine::approve_geometry(&p, &entity)?;
            if let Some((source_id, source_name)) = &copy_of {
                p = put(p, marker.clone(), "approved", entity, user, now)?;
                p.audit.push(History::new(
                    now,
                    user,
                    format!("production:{marker}:approved-as-copy-of:{source_id}"),
                ));
                if !reused.contains(source_name) {
                    reused.push(source_name.clone());
                }
            } else {
                p = put(p, marker.clone(), "draft", entity, user, now)?;
                new_markers.push(json!({"id": marker, "name": name, "version": version}));
            }
            marker
        };
        let lay = crate::names::lay_id(next_lay);
        p = put(
            p,
            lay.clone(),
            "planned",
            Entity::Lay {
                cut_plan_id: id.clone(),
                marker_id: marker,
                plies: serde_json::from_value(l["plies"].clone())?,
                colour: colour.clone(),
                assigned_rolls: vec![],
            },
            user,
            now,
        )?;
        lay_ids.push(lay);
    }
    if !keep_reason.is_empty() {
        p.audit.push(History::new(
            now,
            user,
            format!("production:{id}:kept-more-fabric:{keep_reason}"),
        ));
    }
    validate(&p)?;
    Ok(Response {
        project: p,
        data: json!({"id":id,"lays":lay_ids,"draft_markers":new_markers,"approved_markers_used":reused}),
    })
}

/// An approved, not stale marker of another order of the same style with this fabric group,
/// ratio, width and exact layout: (id, name).
fn style_approved(
    p: &Project,
    style_id: &str,
    order_id: &str,
    group: &str,
    ratio: &Ratio,
    width_mm: f64,
    layout: &beta_marker_core::MarkerResult,
) -> Option<(String, String)> {
    if style_id.is_empty() {
        return None;
    }
    p.records.values().find_map(|r| {
        let Entity::Marker {
            name,
            marker_order_id,
            result,
            ..
        } = &r.entity
        else {
            return None;
        };
        if !["approved", "plotted", "cut"].contains(&r.status.as_str())
            || p.stale.contains_key(&r.id)
        {
            return None;
        }
        let Some(Entity::MarkerOrder {
            order_id: o,
            fabric_group_id: g,
            size_ratio,
            width_mm: w,
            ..
        }) = p.records.get(marker_order_id).map(|m| &m.entity)
        else {
            return None;
        };
        let same_style = matches!(p.records.get(o).map(|x| &x.entity),
            Some(Entity::Order { style_id: s, .. }) if s == style_id);
        let saved = if result.get("placements").is_some() {
            result
        } else {
            &result["result"]
        };
        (o != order_id
            && g == group
            && same_style
            && size_ratio == ratio
            && (w - width_mm).abs() <= 1.0
            && same_layout(saved, layout))
        .then(|| (r.id.clone(), name.clone()))
    })
}

/// fix14a (C14-06): a draft marker of this order and fabric group, not stale, with this ratio,
/// width and exact layout.
fn same_draft(
    p: &Project,
    order_id: &str,
    group: &str,
    ratio: &Ratio,
    width_mm: f64,
    layout: &beta_marker_core::MarkerResult,
) -> Option<String> {
    p.records.values().find_map(|r| {
        let Entity::Marker {
            marker_order_id,
            result,
            ..
        } = &r.entity
        else {
            return None;
        };
        if r.status != "draft" || p.stale.contains_key(&r.id) {
            return None;
        }
        // A marker whose approval was withdrawn is a draft for a reason: never reuse it quietly.
        if crate::corrections::withdrawn_note(r).is_some() {
            return None;
        }
        let Some(Entity::MarkerOrder {
            order_id: o,
            fabric_group_id: g,
            size_ratio,
            width_mm: w,
            ..
        }) = p.records.get(marker_order_id).map(|m| &m.entity)
        else {
            return None;
        };
        let saved = if result.get("placements").is_some() {
            result
        } else {
            &result["result"]
        };
        (o == order_id
            && g == group
            && size_ratio == ratio
            && (w - width_mm).abs() <= 1.0
            && same_layout(saved, layout))
        .then(|| r.id.clone())
    })
}

/// Lays of one cut plan, in lay-number order.
pub fn plan_lays(p: &Project, plan_id: &str) -> Vec<String> {
    let mut out: Vec<&Record> = p
        .records
        .values()
        .filter(|r| matches!(&r.entity, Entity::Lay { cut_plan_id, .. } if cut_plan_id == plan_id))
        .collect();
    out.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.len().cmp(&b.id.len()))
            .then_with(|| a.id.cmp(&b.id))
    });
    out.into_iter().map(|r| r.id.clone()).collect()
}

/// Same checked layout: same length and the same pieces in the same places.
fn same_layout(saved: &Value, layout: &beta_marker_core::MarkerResult) -> bool {
    let Ok(saved) = serde_json::from_value::<beta_marker_core::MarkerResult>(saved.clone()) else {
        return false;
    };
    (saved.length - layout.length).abs() < 1e-6
        && saved.placements.len() == layout.placements.len()
        && saved
            .placements
            .iter()
            .zip(&layout.placements)
            .all(|(a, b)| {
                a.piece_id == b.piece_id
                    && a.copy == b.copy
                    && a.mirrored == b.mirrored
                    && (a.rotation_deg - b.rotation_deg).abs() < 1e-6
                    && (a.translate[0] - b.translate[0]).abs() < 1e-6
                    && (a.translate[1] - b.translate[1]).abs() < 1e-6
            })
}

/// A lay starts (spreading, a roll issued) only with an approved marker (C12-06).
pub(crate) fn ensure_marker_approved(p: &Project, lay_id: &str) -> Result<()> {
    let Some(Entity::Lay { marker_id, .. }) = p.records.get(lay_id).map(|r| &r.entity) else {
        return Ok(());
    };
    let Some(m) = p.records.get(marker_id) else {
        return Ok(());
    };
    if let Entity::Marker { name, version, .. } = &m.entity
        && !["approved", "plotted", "cut"].contains(&m.status.as_str())
    {
        // fix14a (C14-04): say why when the approval was taken back.
        if let Some(why) = crate::corrections::withdrawn_note(m) {
            anyhow::bail!(
                "Lay {lay_id} uses marker {name} version {version}: {why}. Approve the marker again, or cancel the lay."
            );
        }
        anyhow::bail!(
            "Lay {lay_id} uses marker {name} version {version}, which is still a draft. Approve the marker first (order screen, Markers, Approve)."
        );
    }
    Ok(())
}

pub fn floor(mut p: Project, op: &str, data: Value, user: &str, now: u64) -> Result<Response> {
    ensure!(
        !["validate", "template", "quantities", "dashboard", "export"].contains(&op),
        "Use the floor reader for reports"
    );
    let old = p.floor.clone().unwrap_or_default();
    // fix14a (C14-03): a person may accept a lay that cuts more than its order needs.
    let accept = data.get("over_order").filter(|v| v.is_object()).cloned();
    // fix14a (C14-10): voided damage records and lost bundles name why in the audit.
    let reason = data
        .get("reason")
        .and_then(Value::as_str)
        .map(str::to_string);
    let reply = beta_marker_floor::api::execute(beta_marker_floor::api::Request {
        op: op.into(),
        state: old.clone(),
        data,
    })?;
    let state = reply.state.clone();
    if p.floor.is_some() && serde_json::to_value(&old)? == serde_json::to_value(&state)? {
        return Ok(Response {
            project: p,
            data: serde_json::to_value(reply)?,
        });
    }
    // Only newly prepared or changed lays are projected. Old unmatched backups stay readable.
    let has_orders = p
        .records
        .values()
        .any(|r| matches!(r.entity, Entity::Order { .. }));
    for l in &state.lays {
        // Standalone 0.8 work has no order demand to report. Keep its complete
        // physical ledger in the project; never invent an order or kit totals.
        if !has_orders {
            continue;
        }
        let previous = old.lays.iter().find(|x| x.id == l.id);
        if previous.is_some_and(|x| serde_json::to_value(x).ok() == serde_json::to_value(l).ok()) {
            continue;
        }
        let linked = if let Some(id) = p.floor_links.get(&l.id) {
            id.clone()
        } else {
            ensure!(
                previous.is_none(),
                "This old floor lay has no order link. Keep its backup and make a linked production lay."
            );
            let order=p.records.values().find(|r|matches!(&r.entity,Entity::Order{po_number,..} if r.id==l.order || po_number==&l.order)).context("Floor order is not in the job database. Choose its PO before release.")?.id.clone();
            let candidates: Vec<_> = p
                .records
                .values()
                .filter_map(|r| {
                    let Entity::Lay {
                        cut_plan_id,
                        marker_id,
                        colour,
                        plies,
                        ..
                    } = &r.entity
                    else {
                        return None;
                    };
                    if r.status != "planned"
                        || colour != &l.colour
                        || p.floor_links.values().any(|id| id == &r.id)
                    {
                        return None;
                    }
                    let Entity::CutPlan { order_id, .. } = &p.records.get(cut_plan_id)?.entity
                    else {
                        return None;
                    };
                    let Entity::Marker {
                        result,
                        marker_order_id,
                        ..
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
                    let saved_job: beta_marker_core::Job =
                        serde_json::from_value(result["job"].clone()).ok()?;
                    let saved_layout: beta_marker_core::MarkerResult =
                        serde_json::from_value(result["result"].clone()).ok()?;
                    (order_id == &order
                        && l.job.order.as_ref().is_some_and(|o| o.sizes == *size_ratio)
                        && *plies / lay_type.layers() == l.spread.lays[0].allocated_plies
                        && json!(saved_layout.placements) == json!(l.marker.placements)
                        && json!(saved_job.pieces) == json!(l.job.pieces)
                        && json!(saved_job.fabric) == json!(l.job.fabric)
                        && result["result"]["length"]
                            .as_f64()
                            .is_some_and(|v| (v - l.marker.length).abs() < 1e-6))
                    .then(|| r.id.clone())
                })
                .collect();
            ensure!(
                !candidates.is_empty(),
                "No matching planned lay. Make and save this order's cut plan before release."
            );
            let id = candidates[0].clone();
            p.floor_links.insert(l.id.clone(), id.clone());
            id
        };
        let record = p.records[&linked].clone();
        // fix14a (C14-04): a cancelled lay is not cut, and a closed order's lays do not start.
        ensure!(
            record.status != "cancelled",
            "Lay {linked} was cancelled. It cannot be prepared, spread or cut."
        );
        let Entity::Lay {
            cut_plan_id,
            marker_id,
            plies,
            colour,
            ..
        } = record.entity
        else {
            unreachable!()
        };
        let target = match l.status {
            beta_marker_floor::floor::LayStatus::Planned => "spreading",
            beta_marker_floor::floor::LayStatus::Spread => "spread",
            beta_marker_floor::floor::LayStatus::Cut => "cut",
            beta_marker_floor::floor::LayStatus::Bundled => "bundled",
        };
        if record.status == "planned" {
            if let Some((po, status)) = crate::corrections::order_of_lay(&p, &linked)
                .filter(|(_, s)| crate::corrections::CLOSED_ORDER.contains(&s.as_str()))
            {
                anyhow::bail!(
                    "Order {po} is {status}, so its lay {linked} cannot start. Change the order status first if the lay is still needed."
                );
            }
            // C14-03: the order may have been reduced after planning.
            let passes = l.spread.lays.first().map_or(0, |s| s.allocated_plies);
            crate::corrections::guard_floor_lay(
                &mut p,
                &linked,
                passes,
                accept.as_ref(),
                user,
                now,
            )?;
        }
        if target == "spread" && record.status != "spread" {
            // A withdrawn approval stops a prepared lay before spreading (C14-04).
            ensure_marker_approved(&p, &linked)?;
            if let Some(a) = &l.actuals {
                crate::corrections::guard_floor_lay(
                    &mut p,
                    &linked,
                    a.plies,
                    accept.as_ref(),
                    user,
                    now,
                )?;
            }
        }
        let Entity::Marker {
            marker_order_id, ..
        } = &p.records[&marker_id].entity
        else {
            unreachable!()
        };
        let Entity::MarkerOrder {
            fabric_group_id, ..
        } = &p.records[marker_order_id].entity
        else {
            unreachable!()
        };
        let group = fabric_group_id.clone();
        for roll in &l.stock.rolls {
            if !p.records.contains_key(&roll.id) {
                p = put(
                    p,
                    roll.id.clone(),
                    "available",
                    Entity::Roll {
                        fabric_group_id: group.clone(),
                        colour: colour.clone(),
                        roll: roll.clone(),
                    },
                    user,
                    now,
                )?;
            }
        }
        let allocations = l
            .spread
            .rolls
            .iter()
            .filter(|r| r.opened)
            .map(|r| RollUse {
                roll_id: r.roll_id.clone(),
                length_m: r.used_m,
            })
            .collect();
        if record.status == "planned" {
            ensure_marker_approved(&p, &linked)?;
            p = put(
                p,
                linked.clone(),
                "spreading",
                Entity::Lay {
                    cut_plan_id,
                    marker_id,
                    plies,
                    colour,
                    assigned_rolls: allocations,
                },
                user,
                now,
            )?;
        }
        let entity = p.records[&linked].entity.clone();
        p = put(p, linked.clone(), target, entity, user, now)?;
        // Keep exact part identities. One kit row per size and garment sticker number.
        if ["cut", "bundled"].contains(&target) {
            let kits: BTreeSet<_> = l
                .bundles
                .iter()
                .flat_map(|b| b.stickers.iter().map(move |s| (b.size.clone(), s.number)))
                .collect();
            for (size, number) in kits {
                p = put(
                    p,
                    format!("{linked}:kit:{size}:{number}"),
                    "created",
                    Entity::Bundle {
                        lay_id: linked.clone(),
                        size,
                        quantity: 1,
                        legacy_bundle: None,
                    },
                    user,
                    now,
                )?;
            }
        }
    }
    // Issue a kit only after every required part ticket containing that kit is issued.
    for l in &state.lays {
        let Some(linked) = p.floor_links.get(&l.id).cloned() else {
            continue;
        };
        let issued: BTreeSet<_> = state
            .issues
            .iter()
            .filter(|i| i.voided_by.is_none() && i.payload.l == l.id && i.payload.o == l.order)
            .map(|i| i.payload.b)
            .collect();
        let mut kits: BTreeMap<(String, u32), Vec<u32>> = BTreeMap::new();
        for b in &l.bundles {
            for s in &b.stickers {
                kits.entry((b.size.clone(), s.number))
                    .or_default()
                    .push(b.number);
            }
        }
        for ((size, number), parts) in kits {
            if !parts.iter().all(|b| issued.contains(b)) {
                continue;
            }
            let bundle = format!("{linked}:kit:{size}:{number}");
            let date = state
                .issues
                .iter()
                .filter(|i| {
                    i.voided_by.is_none() && i.payload.l == l.id && parts.contains(&i.payload.b)
                })
                .map(|i| i.date.as_str())
                .max()
                .context("Missing issue date")?;
            p = put(
                p,
                format!("{bundle}:issued"),
                "recorded",
                Entity::FloorRecord {
                    bundle_id: bundle,
                    stage: "issued".into(),
                    quantity: 1,
                    date: date.into(),
                    legacy_record: None,
                },
                user,
                now,
            )?;
        }
    }
    p.floor = Some(state);
    p.revision = p.revision.checked_add(1).context("Revision overflow")?;
    p.audit.push(History::new(
        now,
        user,
        match &reason {
            Some(why) if !why.trim().is_empty() => format!("floor:{op}: {}", why.trim()),
            _ => format!("floor:{op}"),
        },
    ));
    validate(&p)?;
    Ok(Response {
        project: p,
        data: serde_json::to_value(reply)?,
    })
}
