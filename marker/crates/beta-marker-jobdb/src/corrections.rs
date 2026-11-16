//! fix14a (C14-03, C14-04): corrections in the cutting room.
//!
//! A wrong quantity, a lay that is no longer needed, an order the buyer cancelled half-way or a
//! marker approved too early must be undone with a name, a reason and a history line, never by
//! deleting records:
//! - `cancel_lay`: a planned or prepared lay frees its stock; a spread lay keeps the cloth it used.
//!   A cut lay stays: its garments exist.
//! - `shorten_lay`: fewer passes for a planned lay.
//! - `cancel_order`: the order's open lays are cancelled; cut lays stay in its history.
//! - `withdraw_approval`: the marker becomes a draft again; lays not yet spread cannot use it.
//! - `surplus`: per colour and size, garments planned above the order (and approved overcut),
//!   and the lays the order no longer needs (the latest unstarted lays first).
//! - `lay_excess`: what a lay would cut above what the order still needs, for the floor guard.
use crate::*;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CancelLay {
    pub lay_id: String,
    pub reason: String,
    /// The person who decides. Needed when the app has no signed-in user (`local`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortenLay {
    pub lay_id: String,
    /// New number of plies (whole passes; a folded pass has two plies).
    pub plies: u32,
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// Correct a mistaken cut back to spread, before any bundle is issued.
    #[serde(default)]
    pub reverse_cut: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CancelOrder {
    pub order_id: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WithdrawApproval {
    pub marker_id: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}

/// Lay statuses after the floor took the lay (prepared, spread, cut, bundled).
pub const STARTED: [&str; 4] = ["spreading", "spread", "cut", "bundled"];
/// Order statuses whose lays leave Home and the floor lists.
pub const CLOSED_ORDER: [&str; 3] = ["complete", "archived", "cancelled"];

/// The person named in the history: the typed name, or the signed-in server user.
pub(crate) fn who(by: &str, user: &str) -> Result<String> {
    let by = by.trim();
    ensure!(
        by.chars().count() <= 80,
        "Enter a name with at most 80 characters."
    );
    if !by.is_empty() {
        return Ok(by.into());
    }
    ensure!(
        user != "local" && !user.trim().is_empty(),
        "Write the name of the person who decides this."
    );
    Ok(user.trim().into())
}
pub(crate) fn why(reason: &str) -> Result<String> {
    let reason = reason.trim();
    ensure!(
        reason.chars().count() >= 3 && reason.chars().count() <= 300,
        "Write the reason (3 to 300 characters)."
    );
    Ok(reason.into())
}
/// Add one history line to a record and the project audit, and count the revision.
fn note(p: &mut Project, id: &str, action: String, user: &str, now: u64) -> Result<()> {
    let r = p
        .records
        .get_mut(id)
        .context("Missing record. Reopen the saved record before correcting it.")?;
    // fix15a (C15-07): a clock behind the record's last change never freezes it.
    let (now, clock) = crate::engine::stamp(r.updated_at, now, user);
    r.updated_at = now;
    r.history.extend(clock);
    r.history.push(history(now, user, action.clone())?);
    p.audit.push(history(now, user, format!("{id}:{action}"))?);
    p.revision = p.revision.checked_add(1).context(
        "Revision overflow. Keep a backup and ask the administrator to recover the project.",
    )?;
    Ok(())
}
/// One history line. Built from its JSON form so fields added to `History` later (with serde
/// defaults) need no change here.
fn history(at: u64, user: &str, action: String) -> Result<History> {
    Ok(serde_json::from_value(
        json!({"at": at, "user": user, "action": action}),
    )?)
}
fn po_of(p: &Project, order_id: &str) -> String {
    match p.records.get(order_id).map(|r| &r.entity) {
        Some(Entity::Order { po_number, .. }) => po_number.clone(),
        _ => order_id.into(),
    }
}
/// (order, fabric group, ratio, passes, colour, main fabric) of a lay.
struct LayFacts {
    order: String,
    ratio: Ratio,
    layers: u32,
    plies: u32,
    colour: String,
    main: bool,
}
fn lay_facts(p: &Project, lay_id: &str) -> Result<LayFacts> {
    let r = p.records.get(lay_id).with_context(|| {
        format!("Lay {lay_id} is not in the job database. Reopen Lays and choose a saved lay.")
    })?;
    let Entity::Lay {
        marker_id,
        plies,
        colour,
        ..
    } = &r.entity
    else {
        bail!("{lay_id} is not a lay. Choose a saved lay in Orders, Lays.");
    };
    let Entity::Marker {
        marker_order_id, ..
    } = &p
        .records
        .get(marker_id)
        .context("Missing marker. Reopen the unchanged project backup.")?
        .entity
    else {
        bail!("Missing marker. Reopen the unchanged project backup.");
    };
    let Entity::MarkerOrder {
        order_id,
        fabric_group_id,
        size_ratio,
        lay_type,
        ..
    } = &p
        .records
        .get(marker_order_id)
        .context("Missing marker order. Reopen the unchanged project backup.")?
        .entity
    else {
        bail!("Missing marker order. Reopen the unchanged project backup.");
    };
    let main = crate::guard::main_fabric(p, order_id) == Some(fabric_group_id.as_str());
    Ok(LayFacts {
        order: order_id.clone(),
        ratio: size_ratio.clone(),
        layers: lay_type.layers(),
        plies: *plies,
        colour: colour.clone(),
        main,
    })
}
/// (PO, order status) of a lay.
pub(crate) fn order_of_lay(p: &Project, lay_id: &str) -> Option<(String, String)> {
    let f = lay_facts(p, lay_id).ok()?;
    let status = p.records.get(&f.order)?.status.clone();
    Some((po_of(p, &f.order), status))
}
/// The floor lay linked to a job-database lay.
fn floor_id_of(p: &Project, lay_id: &str) -> Option<String> {
    p.floor_links
        .iter()
        .find(|(_, l)| l.as_str() == lay_id)
        .map(|(f, _)| f.clone())
}
fn garments(n: u64) -> String {
    if n == 1 {
        "1 garment".into()
    } else {
        format!("{} garments", crate::engine::thousands(n))
    }
}

/// Cancel one lay (the record stays, with status `cancelled`). Shared by `cancel_order`.
fn cancel_lay_in(
    p: &mut Project,
    lay_id: &str,
    by: &str,
    reason: &str,
    user: &str,
    now: u64,
) -> Result<Value> {
    let r = p.records.get(lay_id).with_context(|| {
        format!("Lay {lay_id} is not in the job database. Reopen Lays and choose a saved lay.")
    })?;
    ensure!(
        matches!(r.entity, Entity::Lay { .. }),
        "{lay_id} is not a lay. Choose a saved lay in Orders, Lays."
    );
    let status = r.status.clone();
    match status.as_str() {
        "cancelled" => {
            bail!("{lay_id} is already cancelled. Create a new lay if the work is needed again.")
        }
        "cut" | "bundled" => bail!(
            "{lay_id} is already cut. For a mistaken record, right-click the lay in Orders, Lays and choose Correct actual plies or Correct cut lay. Real cut garments stay counted."
        ),
        _ => {}
    }
    let floor_id = floor_id_of(p, lay_id);
    let mut freed: Vec<String> = Vec::new();
    let mut used_m = 0.0;
    if status == "spread" {
        // The cloth on the table was used: the floor's measured issue and returns stay in the
        // stock and the consumption figures. Only the garments leave the order's counts.
        if let (Some(fid), Some(floor)) = (&floor_id, &p.floor)
            && let Some(a) = floor
                .lays
                .iter()
                .find(|l| &l.id == fid)
                .and_then(|l| l.actuals.as_ref())
        {
            used_m = a.rolls.iter().map(|r| r.issued_m - r.returned_m).sum();
        }
    } else {
        // Planned or prepared: nothing was spread. The floor lay (if prepared) and its roll
        // reservation go; the job-database lay keeps its number and history.
        if let Some(fid) = &floor_id {
            if let Some(floor) = p.floor.as_mut() {
                if let Some(l) = floor.lays.iter().find(|l| &l.id == fid) {
                    ensure!(
                        l.actuals.is_none(),
                        "{lay_id} has a recorded spread on the floor. Reload and try again."
                    );
                }
                floor.lays.retain(|l| &l.id != fid);
            }
            p.floor_links.remove(fid);
        }
        if let Some(Entity::Lay { assigned_rolls, .. }) =
            p.records.get_mut(lay_id).map(|r| &mut r.entity)
        {
            freed = assigned_rolls.iter().map(|a| a.roll_id.clone()).collect();
            assigned_rolls.clear();
        }
    }
    // Rolls issued to the table for this lay come back through Stock, Return an end.
    let to_return: Vec<String> = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Roll { .. }))
        .filter(|r| {
            crate::stock::open_issue(p, &r.id)
                .is_some_and(|m| m.lay_ids.iter().any(|l| l == lay_id))
        })
        .map(|r| r.id.clone())
        .collect();
    p.records
        .get_mut(lay_id)
        .context("Missing lay. Reopen Lays and choose a saved lay.")?
        .status = "cancelled".into();
    note(
        p,
        lay_id,
        format!("cancelled (was {status}) by {by}: {reason}"),
        user,
        now,
    )?;
    Ok(
        json!({"lay": lay_id, "was": status, "rolls_freed": freed, "cloth_used_m": used_m, "rolls_to_return": to_return}),
    )
}

pub fn cancel_lay(mut p: Project, c: CancelLay, user: &str, now: u64) -> Result<Response> {
    let by = who(&c.by, user)?;
    let reason = why(&c.reason)?;
    let data = cancel_lay_in(&mut p, &c.lay_id, &by, &reason, user, now)?;
    validate(&p)?;
    Ok(Response { project: p, data })
}

pub fn shorten_lay(mut p: Project, c: ShortenLay, user: &str, now: u64) -> Result<Response> {
    let by = who(&c.by, user)?;
    let reason = why(&c.reason)?;
    let f = lay_facts(&p, &c.lay_id)?;
    let status = p.records[&c.lay_id].status.clone();
    if c.reverse_cut {
        ensure!(
            ["cut", "bundled"].contains(&status.as_str()),
            "Only a cut lay can be corrected back to spread. Choose a cut lay in Orders, Lays."
        );
        let bundles: Vec<String> = p
            .records
            .values()
            .filter(|r| matches!(&r.entity, Entity::Bundle { lay_id, .. } if lay_id == &c.lay_id))
            .map(|r| r.id.clone())
            .collect();
        ensure!(
            !p.records.values().any(|r| matches!(&r.entity,
            Entity::FloorRecord { bundle_id, quantity, .. } if *quantity > 0 && bundles.contains(bundle_id))),
            "A bundle has been issued. Return it before correcting the cut."
        );
        ensure!(
            bundles.iter().all(|id| p.records[id].status == "created"),
            "A bundle has been issued. Return it before correcting the cut."
        );
        if let Some(floor) = &mut p.floor {
            for l in &mut floor.lays {
                if p.floor_links.get(&l.id) != Some(&c.lay_id) {
                    continue;
                }
                ensure!(
                    !floor
                        .issues
                        .iter()
                        .any(|i| i.voided_by.is_none() && i.payload.l == l.id),
                    "A bundle has been issued. Return it before correcting the cut."
                );
                l.status = beta_marker_floor::floor::LayStatus::Spread;

                ensure!(
                    l.damage.is_empty() && l.recuts.is_empty(),
                    "This lay has damage or recuts. Open Cutting floor, Damage and recuts and resolve them before correcting the cut."
                );
                l.events.truncate(1);
                beta_marker_floor::floor::rebuild_lay_bundles(l)?;
                if let Some(a) = &mut l.actuals {
                    a.note = format!("{}; cut corrected by {by}: {reason}", a.note);
                }
            }
        }
        p.records.retain(|_,r| !matches!(&r.entity, Entity::FloorRecord {bundle_id,quantity,..} if *quantity == 0 && bundles.contains(bundle_id)));
        for id in bundles {
            p.records.remove(&id);
        }
        p.records.get_mut(&c.lay_id).unwrap().status = "spread".into();
        note(
            &mut p,
            &c.lay_id,
            format!("cut corrected back to spread by {by}: {reason}"),
            user,
            now,
        )?;
        validate(&p)?;
        return Ok(Response {
            project: p,
            data: json!({"lay":c.lay_id,"status":"spread"}),
        });
    }
    if ["cut", "bundled"].contains(&status.as_str()) {
        let old_actual = crate::engine::actual_passes(&p, &c.lay_id, f.plies / f.layers) * f.layers;
        ensure!(
            c.plies >= f.layers
                && c.plies <= 10000
                && c.plies != old_actual
                && c.plies.is_multiple_of(f.layers),
            "Enter a different actual ply count in whole passes."
        );
        ensure!(
            !p.floor_links.values().any(|id| id == &c.lay_id) || c.plies <= f.plies,
            "Actual plies cannot exceed the released lay. Replan extra plies."
        );
        let bundles: Vec<String> = p
            .records
            .values()
            .filter(|r| {
                matches!(&r.entity,
            Entity::Bundle { lay_id, .. } if lay_id == &c.lay_id)
            })
            .map(|r| r.id.clone())
            .collect();
        ensure!(bundles.iter().all(|id| p.records[id].status == "created") && !p.records.values().any(|r|
            matches!(&r.entity, Entity::FloorRecord { bundle_id, quantity, .. } if *quantity > 0 && bundles.contains(bundle_id))),
            "A bundle has been issued. Return it before correcting the cut.");
        if let Some(floor) = &mut p.floor {
            for l in &mut floor.lays {
                if p.floor_links.get(&l.id) != Some(&c.lay_id) {
                    continue;
                }
                ensure!(
                    !floor
                        .issues
                        .iter()
                        .any(|i| i.voided_by.is_none() && i.payload.l == l.id)
                        && l.damage.is_empty()
                        && l.recuts.is_empty(),
                    "Resolve issued bundles, damage and recuts before correcting the cut."
                );

                if let Some(a) = &mut l.actuals {
                    a.plies = c.plies / f.layers;
                    a.note = format!("{}; actual passes corrected by {by}: {reason}", a.note);
                }
                l.status = beta_marker_floor::floor::LayStatus::Cut;
                l.events.truncate(2);
                beta_marker_floor::floor::rebuild_lay_bundles(l)?;
            }
        }
        p.records.retain(|_,r| !matches!(&r.entity, Entity::FloorRecord {bundle_id,quantity,..} if *quantity == 0 && bundles.contains(bundle_id)));
        for id in bundles {
            p.records.remove(&id);
        }
        if !p.floor_links.values().any(|id| id == &c.lay_id)
            && let Entity::Lay { plies, .. } = &mut p.records.get_mut(&c.lay_id).unwrap().entity
        {
            *plies = c.plies;
        }
        p.records.get_mut(&c.lay_id).unwrap().status = "cut".into();
        if c.plies > old_actual {
            let accept = acceptance(&by, &reason);
            accept_plan_excess(&mut p, &c.lay_id, accept.as_ref(), user, now)?;
        }
        note(
            &mut p,
            &c.lay_id,
            format!(
                "cut actual plies corrected from {} to {} by {by}: {reason}",
                old_actual, c.plies
            ),
            user,
            now,
        )?;
        validate(&p)?;
        return Ok(Response {
            project: p,
            data: json!({"lay": c.lay_id,"plies_before": old_actual,"plies":c.plies,"rolls_cleared":false}),
        });
    }
    // fix15a (C15-22): one plain sentence per case.
    match status.as_str() {
        "planned" => {}
        "cancelled" => bail!(
            "{} is cancelled, so it cannot be shortened. Create a new lay if more work is needed.",
            c.lay_id
        ),
        "spreading" | "spread" => bail!(
            "{} is already on the cutting table ({}). Only a planned lay can be shortened: cancel it if it is not needed, or record the passes really spread on the floor.",
            c.lay_id,
            if status == "spread" {
                "spread"
            } else {
                "being spread"
            }
        ),
        _ => bail!(
            "{} is {status}: its garments are already cut. Use Correct actual plies for an entry mistake, or choose a planned lay to shorten.",
            c.lay_id
        ),
    }
    ensure!(
        c.plies >= f.layers && c.plies < f.plies && c.plies.is_multiple_of(f.layers),
        "Choose fewer plies than now ({}), at least {} and in whole passes.",
        f.plies,
        f.layers
    );
    let old = f.plies;
    let mut cleared = false;
    if let Some(Entity::Lay {
        plies,
        assigned_rolls,
        ..
    }) = p.records.get_mut(&c.lay_id).map(|r| &mut r.entity)
    {
        *plies = c.plies;
        // The rolls were chosen for the longer lay: choose them again for the new length.
        cleared = !assigned_rolls.is_empty();
        assigned_rolls.clear();
    }
    note(
        &mut p,
        &c.lay_id,
        format!(
            "shortened from {old} to {} plies by {by}: {reason}",
            c.plies
        ),
        user,
        now,
    )?;
    validate(&p)?;
    Ok(Response {
        project: p,
        data: json!({"lay": c.lay_id, "plies_before": old, "plies": c.plies, "rolls_cleared": cleared}),
    })
}

pub fn cancel_order(mut p: Project, c: CancelOrder, user: &str, now: u64) -> Result<Response> {
    let by = who(&c.by, user)?;
    let reason = why(&c.reason)?;
    let order = p
        .records
        .get(&c.order_id)
        .context("The order is not in the job database. Reopen Orders and choose a saved order.")?;
    ensure!(
        matches!(order.entity, Entity::Order { .. }),
        "{} is not an order. Choose a saved order in Orders.",
        c.order_id
    );
    let po = po_of(&p, &c.order_id);
    ensure!(
        order.status != "cancelled",
        "{po} is already cancelled. Create a new order if the garments are needed again."
    );
    let mut lays: Vec<(u64, String)> = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Lay { .. }))
        .filter(|r| lay_facts(&p, &r.id).is_ok_and(|f| f.order == c.order_id))
        .map(|r| (r.created_at, r.id.clone()))
        .collect();
    lays.sort();
    let (mut cancelled, mut kept) = (Vec::new(), Vec::new());
    for (_, id) in lays {
        let status = p.records[&id].status.clone();
        if ["planned", "spreading", "spread"].contains(&status.as_str()) {
            cancelled.push(cancel_lay_in(
                &mut p,
                &id,
                &by,
                &format!("order {po} cancelled: {reason}"),
                user,
                now,
            )?);
        } else if status != "cancelled" {
            kept.push(json!({"lay": id, "status": status}));
        }
    }
    let old = p.records[&c.order_id].status.clone();
    p.records
        .get_mut(&c.order_id)
        .context("Missing order. Reopen the unchanged project backup.")?
        .status = "cancelled".into();
    note(
        &mut p,
        &c.order_id,
        format!("cancelled (was {old}) by {by}: {reason}"),
        user,
        now,
    )?;
    validate(&p)?;
    Ok(Response {
        project: p,
        data: json!({"order": c.order_id, "po": po, "lays_cancelled": cancelled, "lays_kept": kept}),
    })
}

pub fn withdraw_approval(
    mut p: Project,
    c: WithdrawApproval,
    user: &str,
    now: u64,
) -> Result<Response> {
    let by = who(&c.by, user)?;
    let reason = why(&c.reason)?;
    let m = p.records.get(&c.marker_id).context(
        "The marker is not in the job database. Reopen Markers and choose a saved marker.",
    )?;
    let Entity::Marker { name, version, .. } = &m.entity else {
        bail!(
            "{} is not a marker. Choose a saved marker in Markers.",
            c.marker_id
        );
    };
    let label = format!("{name} v{version}");
    ensure!(
        ["approved", "plotted", "cut"].contains(&m.status.as_str()),
        "{label} is {}: there is no approval to withdraw. Choose an approved marker, or cancel this action.",
        m.status
    );
    let old = m.status.clone();
    let (mut blocked, mut kept) = (Vec::new(), Vec::new());
    for r in p.records.values() {
        if let Entity::Lay { marker_id, .. } = &r.entity
            && marker_id == &c.marker_id
        {
            match r.status.as_str() {
                "planned" | "spreading" => blocked.push(r.id.clone()),
                "cancelled" => {}
                _ => kept.push(r.id.clone()),
            }
        }
    }
    p.records
        .get_mut(&c.marker_id)
        .context("Missing marker. Reopen the unchanged project backup.")?
        .status = "draft".into();
    note(
        &mut p,
        &c.marker_id,
        format!("approval withdrawn (was {old}) by {by}: {reason}"),
        user,
        now,
    )?;
    validate(&p)?;
    Ok(Response {
        project: p,
        data: json!({"marker": c.marker_id, "name": label, "lays_blocked": blocked, "lays_already_spread": kept}),
    })
}

/// The last "approval withdrawn" line of a marker, for messages.
pub(crate) fn withdrawn_note(r: &Record) -> Option<String> {
    let h =
        r.history.iter().rev().find(|h| {
            h.action.starts_with("approval withdrawn") || h.action.ends_with(":approved")
        })?;
    h.action
        .starts_with("approval withdrawn")
        .then(|| h.action.clone())
}

/// One colour and size of an order: garments allowed (ordered + approved overcut), planned
/// (main fabric) and over.
#[derive(Debug, Clone, Serialize)]
pub struct OverCell {
    pub colour: String,
    pub size: String,
    pub ordered: u64,
    pub overcut: u64,
    pub planned: u64,
    pub over: u64,
}
/// A lay the order does not need in full: garments over per size, latest unstarted lays first.
#[derive(Debug, Clone, Serialize)]
pub struct SurplusLay {
    pub lay: String,
    pub colour: String,
    pub status: String,
    pub garments: u64,
    pub over: u64,
    pub over_by_size: BTreeMap<String, u64>,
    /// True when no garment of the lay is needed: cancel it. Else shorten it.
    pub whole: bool,
    /// fix15a (C15-01): garments over the order a named person accepted for this lay (its
    /// history `over order accepted: N ...`), and that decision. The lay keeps its "over" tag
    /// until it is cut.
    #[serde(skip_serializing_if = "is_zero")]
    pub accepted: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub decision: String,
}
fn is_zero(n: &u64) -> bool {
    *n == 0
}
#[derive(Debug, Clone, Serialize, Default)]
pub struct Surplus {
    pub cells: Vec<OverCell>,
    pub lays: Vec<SurplusLay>,
    /// Garments over the order in lays already cut (cannot be undone).
    pub started_over: BTreeMap<String, u64>,
    pub over: u64,
}

/// Lays of an order's main fabric that are not cancelled: (id, status, created, facts).
fn main_lays(p: &Project, order_id: &str) -> Vec<(String, String, u64, LayFacts)> {
    let mut v: Vec<_> = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Lay { .. }) && r.status != "cancelled")
        .filter_map(|r| {
            let f = lay_facts(p, &r.id).ok()?;
            (f.order == order_id && f.main)
                .then(|| (r.id.clone(), r.status.clone(), r.created_at, f))
        })
        .collect();
    v.sort_by(|a, b| {
        a.2.cmp(&b.2)
            .then_with(|| a.0.len().cmp(&b.0.len()))
            .then_with(|| a.0.cmp(&b.0))
    });
    v
}
fn passes_of(p: &Project, id: &str, status: &str, f: &LayFacts) -> u64 {
    u64::from(crate::engine::planned_passes(
        p,
        id,
        status,
        f.plies / f.layers,
    ))
}

/// Garments planned above the order per colour and size, from its progress rows.
pub fn surplus_from_rows(p: &Project, order_id: &str, rows: &Value) -> Result<Surplus> {
    let mut s = Surplus::default();
    for row in rows.as_array().context("Invalid progress rows. Reopen the order; if this repeats, open the unchanged project backup.")? {
        let (Some(colour), Some(size)) = (row["colour"].as_str(), row["size"].as_str()) else {
            continue;
        };
        let ordered = row["ordered"].as_u64().unwrap_or(0);
        let planned = row["planned"].as_u64().unwrap_or(0);
        let overcut = u64::from(crate::stock::approved_overcut(p, order_id, colour, size));
        let over = planned.saturating_sub(ordered + overcut);
        if over > 0 {
            s.over += over;
            s.cells.push(OverCell {
                colour: colour.into(),
                size: size.into(),
                ordered,
                overcut,
                planned,
                over,
            });
        }
    }
    if s.cells.is_empty() {
        return Ok(s);
    }
    let lays = main_lays(p, order_id);
    let mut remaining: BTreeMap<(String, String), u64> = s
        .cells
        .iter()
        .map(|c| ((c.colour.clone(), c.size.clone()), c.over))
        .collect();
    // Planned lays first, the latest first; then prepared lays, then spread lays not cut yet
    // (fix15a, C15-01: an over-order lay keeps its tag until it is cut).
    for wanted in ["planned", "spreading", "spread"] {
        for (id, status, _, f) in lays.iter().rev().filter(|l| l.1 == wanted) {
            let passes = passes_of(p, id, status, f);
            let mut by_size = BTreeMap::new();
            let mut lay_garments = 0;
            for (size, q) in &f.ratio {
                let n = u64::from(*q) * passes;
                lay_garments += n;
                if let Some(left) = remaining.get_mut(&(f.colour.clone(), size.clone())) {
                    let e = n.min(*left);
                    *left -= e;
                    if e > 0 {
                        by_size.insert(size.clone(), e);
                    }
                }
            }
            let over: u64 = by_size.values().sum();
            if over > 0 {
                s.lays.push(SurplusLay {
                    lay: id.clone(),
                    colour: f.colour.clone(),
                    status: status.clone(),
                    garments: lay_garments,
                    over,
                    over_by_size: by_size,
                    whole: over == lay_garments,
                    accepted: accepted_excess(&p.records[id]),
                    decision: p.records[id]
                        .history
                        .iter()
                        .rev()
                        .find(|h| h.action.starts_with("over order accepted: "))
                        .map(|h| h.action["over order accepted: ".len()..].to_string())
                        .unwrap_or_default(),
                });
            }
        }
    }
    for ((colour, size), left) in remaining {
        if left > 0 {
            s.started_over.insert(format!("{colour} {size}"), left);
        }
    }
    Ok(s)
}
pub fn surplus(p: &Project, order_id: &str) -> Result<Surplus> {
    let rows = crate::progress(p, order_id)?;
    surplus_from_rows(p, order_id, &rows)
}
/// Alert lines for an over-planned order: one per colour.
pub fn surplus_alerts(po: &str, order_id: &str, s: &Surplus) -> Vec<Value> {
    let mut colours: Vec<&str> = s.cells.iter().map(|c| c.colour.as_str()).collect();
    colours.dedup();
    let mut out = Vec::new();
    for colour in colours {
        let cells: Vec<&OverCell> = s.cells.iter().filter(|c| c.colour == colour).collect();
        let over: u64 = cells.iter().map(|c| c.over).sum();
        let sizes: Vec<String> = cells
            .iter()
            .map(|c| {
                format!(
                    "{} {} planned for {} ordered{}",
                    c.size,
                    crate::engine::thousands(c.planned),
                    crate::engine::thousands(c.ordered),
                    if c.overcut > 0 {
                        format!(" + {} overcut", c.overcut)
                    } else {
                        String::new()
                    }
                )
            })
            .collect();
        let whole: Vec<&str> = s
            .lays
            .iter()
            .filter(|l| l.colour == colour && l.whole)
            .map(|l| l.lay.as_str())
            .collect();
        let part: Vec<String> = s
            .lays
            .iter()
            .filter(|l| l.colour == colour && !l.whole)
            .map(|l| format!("{} cuts {} more than needed", l.lay, l.over))
            .collect();
        let mut what = Vec::new();
        if !whole.is_empty() {
            what.push(format!("not needed: {}", whole.join(", ")));
        }
        what.extend(part);
        let action = if what.is_empty() {
            " The extra garments are already spread or cut.".to_string()
        } else {
            format!(
                " Lays {}. Cancel or shorten them on the order screen (Lays).",
                what.join("; ")
            )
        };
        out.push(json!({"level":"bad","kind":"over_planned","text":format!("{po}: {colour} is planned {} over the order ({}).{action}", garments(over), sizes.join(", ")),"orderId":order_id}));
    }
    out
}

/// What a lay with `passes` passes would cut above what its order still needs, given the
/// order's other lays already on the floor (prepared, spread, cut). `None` when it fits.
/// Returns (garments over, plain message).
pub(crate) fn lay_excess(p: &Project, lay_id: &str, passes: u32) -> Result<Option<(u64, String)>> {
    let f = lay_facts(p, lay_id)?;
    if !f.main {
        return Ok(None);
    }
    let mut committed: BTreeMap<String, u64> = BTreeMap::new();
    for (id, status, _, g) in main_lays(p, &f.order) {
        if id == lay_id || g.colour != f.colour || !STARTED.contains(&status.as_str()) {
            continue;
        }
        let n = passes_of(p, &id, &status, &g);
        for (size, q) in &g.ratio {
            *committed.entry(size.clone()).or_default() += u64::from(*q) * n;
        }
    }
    let Some(Entity::Order { quantities, .. }) = p.records.get(&f.order).map(|r| &r.entity) else {
        return Ok(None);
    };
    let mut over = 0;
    let mut parts = Vec::new();
    for (size, q) in &f.ratio {
        let n = u64::from(*q) * u64::from(passes);
        let ordered = quantities
            .iter()
            .find(|x| x.colour == f.colour && &x.size == size)
            .map_or(0, |x| u64::from(x.quantity));
        let overcut = u64::from(crate::stock::approved_overcut(p, &f.order, &f.colour, size));
        let done = committed.get(size).copied().unwrap_or(0);
        let need = (ordered + overcut).saturating_sub(done);
        if n > need {
            over += n - need;
            parts.push(format!(
                "{n} {} {size}, but the order needs only {need} more ({ordered} ordered{}{})",
                f.colour,
                if overcut > 0 {
                    format!(", {overcut} overcut approved")
                } else {
                    String::new()
                },
                if done > 0 {
                    format!(", {done} in lays already on the floor")
                } else {
                    String::new()
                }
            ));
        }
    }
    if over == 0 {
        return Ok(None);
    }
    Ok(Some((
        over,
        format!(
            "{lay_id} cuts {}: {} over the order. Cancel or shorten this lay on the order screen, or give the name of the person who decides to cut it anyway.",
            parts.join("; "),
            garments(over)
        ),
    )))
}
/// fix16a (C16-01): what a lay plans above its order, counting every other lay of the order
/// colour that is not cancelled (planned lays too). The cut planner never saves such a plan; a
/// lay made or changed by any other command needs a named person's decision. Returns (garments
/// over, plain message). `None` when it fits or the lay is not of the main fabric.
pub(crate) fn plan_excess(p: &Project, lay_id: &str) -> Result<Option<(u64, String)>> {
    let f = lay_facts(p, lay_id)?;
    if !f.main {
        return Ok(None);
    }
    let mut others: BTreeMap<String, u64> = BTreeMap::new();
    for (id, status, _, g) in main_lays(p, &f.order) {
        if id == lay_id || g.colour != f.colour {
            continue;
        }
        let n = passes_of(p, &id, &status, &g);
        for (size, q) in &g.ratio {
            *others.entry(size.clone()).or_default() += u64::from(*q) * n;
        }
    }
    let Some(Entity::Order { quantities, .. }) = p.records.get(&f.order).map(|r| &r.entity) else {
        return Ok(None);
    };
    let status = p.records[lay_id].status.clone();
    let passes = passes_of(p, lay_id, &status, &f);
    let (mut over, mut cut, mut need_sum, mut ordered_sum, mut overcut_sum, mut done_sum) =
        (0, 0, 0, 0, 0, 0);
    for (size, q) in &f.ratio {
        let n = u64::from(*q) * passes;
        let ordered = quantities
            .iter()
            .find(|x| x.colour == f.colour && &x.size == size)
            .map_or(0, |x| u64::from(x.quantity));
        let overcut = u64::from(crate::stock::approved_overcut(p, &f.order, &f.colour, size));
        let done = others.get(size).copied().unwrap_or(0);
        let need = (ordered + overcut).saturating_sub(done);
        cut += n;
        need_sum += need.min(n);
        ordered_sum += ordered;
        overcut_sum += overcut;
        done_sum += done;
        over += n.saturating_sub(need);
    }
    if over == 0 {
        return Ok(None);
    }
    // One sentence for the lay; the order screen shows each size.
    Ok(Some((
        over,
        format!(
            "{lay_id} would cut {} {} {} (sizes {}), but the order needs only {} more of them ({} ordered{}, {} in its other lays): {} over the order. Make the lay smaller, approve an overcut (Stock, Overcut and totals), or give the name of the person who decides to cut it anyway and the reason.",
            crate::engine::thousands(cut),
            f.colour,
            if cut == 1 { "garment" } else { "garments" },
            {
                let mut sizes: Vec<String> = f.ratio.keys().cloned().collect();
                sizes.sort_by(|a, b| crate::names::by_size(a, b));
                sizes.join(", ")
            },
            crate::engine::thousands(need_sum),
            crate::engine::thousands(ordered_sum),
            if overcut_sum > 0 {
                format!(
                    ", {} overcut approved",
                    crate::engine::thousands(overcut_sum)
                )
            } else {
                String::new()
            },
            crate::engine::thousands(done_sum),
            garments(over)
        ),
    )))
}
/// fix16a (C16-01): a lay made or enlarged by a record write (`put`) that plans more than its
/// order needs is kept only with a named person's decision, recorded on the lay.
pub(crate) fn accept_plan_excess(
    p: &mut Project,
    lay_id: &str,
    accept: Option<&Value>,
    user: &str,
    now: u64,
) -> Result<()> {
    let Some((over, message)) = plan_excess(p, lay_id)? else {
        return Ok(());
    };
    if accepted_excess(&p.records[lay_id]) >= over {
        return Ok(());
    }
    let Some(accept) = accept else {
        bail!("{message}");
    };
    let by = who(accept["by"].as_str().unwrap_or(""), user)?;
    let reason = why(accept["reason"].as_str().unwrap_or(""))?;
    note(
        p,
        lay_id,
        format!("over order accepted: {over} garments by {by}: {reason}"),
        user,
        now,
    )
}
/// The garments over the order a person already accepted for this lay (history line
/// `over order accepted: N ...`), if any.
pub(crate) fn accepted_excess(r: &Record) -> u64 {
    r.history
        .iter()
        .rev()
        .take_while(|h| h.action != "lay parent changed")
        .filter_map(|h| {
            h.action
                .strip_prefix("over order accepted: ")?
                .split(' ')
                .next()?
                .parse::<u64>()
                .ok()
        })
        .max()
        .unwrap_or(0)
}
/// fix15a (C15-01): a decision given as top-level `by` and `reason` (put, stock issue), in the
/// floor's `over_order` shape. None when no reason was given.
pub(crate) fn acceptance(by: &str, reason: &str) -> Option<Value> {
    (!reason.trim().is_empty()).then(|| json!({"by": by, "reason": reason}))
}
/// fix15a (C15-01): the one over-order check for a lay step that is not a floor action (the
/// order screen's Start spreading / Record spread / Record cut, the API, a roll issued to the
/// lay): the lay's planned passes against what the order still needs.
pub(crate) fn guard_lay_step(
    p: &mut Project,
    lay_id: &str,
    accept: Option<&Value>,
    user: &str,
    now: u64,
) -> Result<()> {
    let f = lay_facts(p, lay_id)?;
    let status = p.records[lay_id].status.clone();
    let passes = crate::engine::planned_passes(p, lay_id, &status, f.plies / f.layers);
    guard_floor_lay(p, lay_id, passes, accept, user, now)
}
/// The floor asks to prepare or spread a lay that cuts more than its order needs: refuse
/// unless a person accepted it (`over_order: {by, reason}` in the floor request).
pub(crate) fn guard_floor_lay(
    p: &mut Project,
    lay_id: &str,
    passes: u32,
    accept: Option<&Value>,
    user: &str,
    now: u64,
) -> Result<()> {
    let Some((over, message)) = lay_excess(p, lay_id, passes)? else {
        return Ok(());
    };
    if accepted_excess(&p.records[lay_id]) >= over {
        return Ok(());
    }
    let Some(accept) = accept else {
        bail!("{message}");
    };
    let by = who(accept["by"].as_str().unwrap_or(""), user)?;
    let reason = why(accept["reason"].as_str().unwrap_or(""))?;
    note(
        p,
        lay_id,
        format!("over order accepted: {over} garments by {by}: {reason}"),
        user,
        now,
    )
}

fn release_empty_bundle(
    p: &mut Project,
    bundle: &str,
    by: &str,
    reason: &str,
    user: &str,
    now: u64,
) -> Result<()> {
    if p.records.values().any(|r| matches!(&r.entity, Entity::FloorRecord { bundle_id, quantity, .. } if bundle_id == bundle && *quantity > 0)) { return Ok(()); }
    if let Some(r) = p.records.get_mut(bundle)
        && r.status != "created"
    {
        r.status = "created".into();
        note(
            p,
            bundle,
            format!(
                "bundle issue corrected by {by}: {reason}; no active issue or sewing quantity remains"
            ),
            user,
            now,
        )?;
    }
    Ok(())
}
/// Correct an honest event-entry mistake without losing its original value or identity.
/// Quantity zero voids a duplicate; the record and its audit remain.
pub fn correct_event(p: &mut Project, data: Value, user: &str, now: u64) -> Result<()> {
    #[derive(Deserialize)]
    struct Input {
        id: String,
        quantity: u32,
        date: String,
        by: String,
        reason: String,
    }
    let input: Input = serde_json::from_value(data)?;
    let by = who(&input.by, user)?;
    let reason = why(&input.reason)?;
    ensure!(
        crate::engine::is_date(&input.date),
        "Enter the event date as YYYY-MM-DD."
    );
    let event = p
        .records
        .get(&input.id)
        .context("Choose a saved floor event.")?;
    if let Entity::FloorRecord {
        bundle_id, stage, ..
    } = &event.entity
        && stage == "issued"
        && let Some(Entity::Bundle { lay_id, .. }) = p.records.get(bundle_id).map(|r| &r.entity)
    {
        ensure!(
            !p.floor_links.values().any(|id| id == lay_id),
            "This event comes from ticket scans. Use Void mistaken scan on Sewing issue. If its ticket quantity was wrong, void the scan, correct the actual plies and reprint the tickets."
        );
    }
    let r = p
        .records
        .get_mut(&input.id)
        .context("Choose a saved floor event, then reopen Correct floor event.")?;
    let old = serde_json::to_value(&r.entity)?;
    let Entity::FloorRecord { quantity, date, .. } = &mut r.entity else {
        bail!("Choose a floor event to correct.");
    };
    *quantity = input.quantity;
    *date = input.date;
    note(
        p,
        &input.id,
        format!(
            "floor event corrected by {by}: {reason}; before={old}; after={}",
            serde_json::to_value(&p.records[&input.id].entity)?
        ),
        user,
        now,
    )?;
    if let Entity::FloorRecord { bundle_id, .. } = &p.records[&input.id].entity {
        let bundle = bundle_id.clone();
        release_empty_bundle(p, &bundle, &by, &reason, user, now)?;
    }
    // Execute is transactional: an invalid correction is refused before publication.
    crate::engine::validate(p)
}

/// Wrong-line correction of an existing whole-ticket scan. Counts and ticket identity stay fixed.
#[cfg_attr(feature = "startup", allow(dead_code))]
pub(crate) fn correct_issue_line(p: &mut Project, data: Value, user: &str, now: u64) -> Result<()> {
    #[derive(Deserialize)]
    struct Input {
        event_id: String,
        line: String,
        by: String,
        reason: String,
    }
    let input: Input = serde_json::from_value(data)?;
    let by = who(&input.by, user)?;
    let reason = why(&input.reason)?;
    let line = input.line.trim();
    ensure!(
        !line.is_empty() && line.chars().count() <= 80,
        "Enter the correct sewing line (1 to 80 characters)."
    );
    let floor = p
        .floor
        .as_mut()
        .context("Open Cutting floor, Sewing issue and choose a saved scan.")?;
    let issue = floor
        .issues
        .iter_mut()
        .find(|i| i.event_id == input.event_id)
        .context("Reopen Sewing issue and choose an existing scan.")?;
    let old = serde_json::to_value(&*issue)?;
    ensure!(
        issue.line != line,
        "Choose a different sewing line, or cancel the correction."
    );
    issue.line = line.into();
    p.audit.push(History::new(
        now,
        user,
        format!(
            "floor scan {} line corrected by {by}: {reason}; before={old}; after={}",
            input.event_id,
            serde_json::to_value(&*issue)?
        ),
    ));
    p.revision = p.revision.checked_add(1).context(
        "Revision overflow. Keep a backup and ask the administrator to recover the project.",
    )?;
    crate::engine::validate(p)
}

/// Undo a mistaken whole-ticket scan, keeping its original payload and id forever.
/// Recompute only the generated kit issue facts affected by that part ticket.
#[cfg_attr(feature = "startup", allow(dead_code))]
pub(crate) fn void_issue(p: &mut Project, data: Value, user: &str, now: u64) -> Result<()> {
    #[derive(Deserialize)]
    struct Input {
        event_id: String,
        by: String,
        reason: String,
        date: String,
    }
    let input: Input = serde_json::from_value(data)?;
    let by = who(&input.by, user)?;
    let reason = why(&input.reason)?;
    ensure!(
        crate::engine::is_date(&input.date),
        "Enter the correction date as YYYY-MM-DD."
    );
    let correction = beta_marker_floor::floor::IssueVoid {
        by,
        reason,
        date: input.date,
    };
    let state = p
        .floor
        .as_mut()
        .context("Open Sewing issue and choose a saved scan.")?;
    let scan = state
        .issues
        .iter_mut()
        .find(|i| i.event_id == input.event_id)
        .context("Choose an existing ticket scan in Sewing issue.")?;
    if let Some(saved) = &scan.voided_by {
        ensure!(
            *saved == correction,
            "This scan was already voided. Reopen its saved correction in Audit."
        );
        return Ok(());
    }
    let old = serde_json::to_value(&*scan)?;
    let payload = scan.payload.clone();
    scan.voided_by = Some(correction.clone());
    let active: std::collections::BTreeSet<_> = state
        .issues
        .iter()
        .filter(|i| i.voided_by.is_none() && i.payload.o == payload.o && i.payload.l == payload.l)
        .map(|i| i.payload.b)
        .collect();
    let mut updates = Vec::new();
    if let Some(linked) = p.floor_links.get(&payload.l)
        && let Some(lay) = state.lays.iter().find(|l| l.id == payload.l)
        && let Some(part) = lay.bundles.iter().find(|b| b.number == payload.b)
    {
        for sticker in &part.stickers {
            let complete = lay
                .bundles
                .iter()
                .filter(|b| {
                    b.size == part.size && b.stickers.iter().any(|s| s.number == sticker.number)
                })
                .all(|b| active.contains(&b.number));
            updates.push((
                format!("{linked}:kit:{}:{}:issued", part.size, sticker.number),
                u32::from(complete),
            ));
        }
    }
    for (id, expected) in updates {
        let Some(r) = p.records.get_mut(&id) else {
            continue;
        };
        let Entity::FloorRecord { quantity, .. } = &mut r.entity else {
            bail!("The saved issue link is invalid. Open the unchanged backup.")
        };
        if *quantity == expected {
            continue;
        }
        let was = *quantity;
        *quantity = expected;
        note(
            p,
            &id,
            format!(
                "floor event corrected by {}: {}; ticket {} voided; quantity {was} -> {expected}",
                correction.by, correction.reason, input.event_id
            ),
            user,
            now,
        )?;
        if let Entity::FloorRecord { bundle_id, .. } = &p.records[&id].entity {
            let bundle = bundle_id.clone();
            release_empty_bundle(p, &bundle, &correction.by, &correction.reason, user, now)?;
        }
    }
    p.audit.push(History::new(
        now,
        user,
        format!(
            "ticket scan {} voided by {}: {}; date {}; original={old}",
            input.event_id, correction.by, correction.reason, correction.date
        ),
    ));
    p.revision = p.revision.checked_add(1).context("Revision overflow")?;
    crate::engine::validate(p)
}
