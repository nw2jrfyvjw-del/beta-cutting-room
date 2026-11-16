//! One roll store (C11-13). The job database holds every roll. The Rolls screen reads its
//! register from here (`roll_register`) and adds rolls here (`receive_rolls`); an old
//! browser-only register moves in once with `receive_rolls` (first with `dry_run`).
use crate::*;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// `roll_register`: rolls as the floor register format, filtered like the Rolls screen.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RegisterQuery {
    /// Only rolls of this order's fabric groups.
    #[serde(default)]
    pub order_id: Option<String>,
    #[serde(default)]
    pub fabric_group_id: Option<String>,
    #[serde(default)]
    pub colour: Option<String>,
    /// Also list consumed and quarantined rolls (they never go to the cutting table).
    #[serde(default)]
    pub all: bool,
    /// Only rolls at least this wide (the marker width), for a lay (fix12, C12-10).
    #[serde(default)]
    pub min_width_mm: Option<f64>,
    /// Only rolls that can go to the cutting table now (status available).
    #[serde(default)]
    pub available_only: bool,
}

/// `receive_rolls`: add a register of rolls of one fabric group and colour.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiveRolls {
    pub order_id: String,
    pub fabric_group_id: String,
    pub colour: String,
    pub register: beta_marker_roll::RollRegister,
    /// Report what would change, change nothing (the migration preview).
    #[serde(default)]
    pub dry_run: bool,
}

fn order_groups(p: &Project, order_id: &str) -> Result<Vec<String>> {
    match p.records.get(order_id).map(|r| &r.entity) {
        Some(Entity::Order { fabric_groups, .. }) => {
            Ok(fabric_groups.iter().map(|f| f.id.clone()).collect())
        }
        _ => anyhow::bail!("Order {order_id} is not in this project."),
    }
}

pub fn register(p: &Project, q: &RegisterQuery) -> Result<Value> {
    let groups = q
        .order_id
        .as_deref()
        .map(|o| order_groups(p, o))
        .transpose()?;
    // C12-15: an order's rolls are its fabric groups in its own colours (a repeat order shares
    // the fabric groups, not the other order's colours).
    let colours: Option<Vec<&str>> =
        q.order_id
            .as_deref()
            .and_then(|o| match p.records.get(o).map(|r| &r.entity) {
                Some(Entity::Order { quantities, .. }) => {
                    Some(quantities.iter().map(|x| x.colour.as_str()).collect())
                }
                _ => None,
            });
    let mut rolls = Vec::new();
    let mut rows = Vec::new();
    for r in p.records.values() {
        let Entity::Roll {
            roll,
            fabric_group_id,
            colour,
        } = &r.entity
        else {
            continue;
        };
        if groups
            .as_ref()
            .is_some_and(|g| !g.contains(fabric_group_id))
            || q.fabric_group_id
                .as_ref()
                .is_some_and(|g| g != fabric_group_id)
            || q.colour.as_ref().is_some_and(|c| c != colour)
            || colours
                .as_ref()
                .is_some_and(|c| !c.contains(&colour.as_str()))
            || (!q.all && ["consumed", "quarantined"].contains(&r.status.as_str()))
            || (q.available_only && r.status != "available")
            || q.min_width_mm
                .is_some_and(|w| !beta_marker_roll::wide_enough(roll.usable_width_mm, w))
        {
            continue;
        }
        rolls.push(roll.clone());
        rows.push(json!({"id": r.id, "status": r.status, "fabric_group_id": fabric_group_id, "colour": colour}));
    }
    Ok(json!({"register": {"rolls": rolls}, "rows": rows}))
}

pub fn receive(p: Project, input: ReceiveRolls, user: &str, now: u64) -> Result<Response> {
    input.register.validate().context("Roll list")?;
    ensure!(!input.register.rolls.is_empty(), "The roll list is empty.");
    let groups = order_groups(&p, &input.order_id)?;
    ensure!(
        groups.contains(&input.fabric_group_id),
        "Order {} has no fabric group {}.",
        input.order_id,
        input.fabric_group_id
    );
    let colour_ok = matches!(&p.records[&input.order_id].entity,
        Entity::Order { quantities, .. } if quantities.iter().any(|q| q.colour == input.colour));
    ensure!(
        colour_ok,
        "Order {} has no colour {}.",
        input.order_id,
        input.colour
    );
    let (mut added, mut updated, mut unchanged, mut conflicts) = (vec![], vec![], vec![], vec![]);
    let mut next = p.clone();
    for roll in &input.register.rolls {
        let entity = Entity::Roll {
            roll: roll.clone(),
            fabric_group_id: input.fabric_group_id.clone(),
            colour: input.colour.clone(),
        };
        let history = |action: &str| History::new(now, user, action);
        match p.records.get(&roll.id) {
            None => {
                next.records.insert(
                    roll.id.clone(),
                    Record {
                        id: roll.id.clone(),
                        created_at: now,
                        updated_at: now,
                        user: user.into(),
                        status: "available".into(),
                        history: vec![history("received")],
                        entity,
                    },
                );
                added.push(roll.id.clone());
            }
            Some(old) if crate::engine::same_entity(&old.entity, &entity) => {
                unchanged.push(roll.id.clone())
            }
            Some(old)
                if matches!(old.entity, Entity::Roll { .. })
                    && old.status == "available"
                    && !allocated(&p, &roll.id) =>
            {
                // fix15a (C15-07): a clock behind the record's last change never freezes it.
                let (at, clock) = crate::engine::stamp(old.updated_at, now, user);
                let record = next.records.get_mut(&roll.id).expect("present");
                record.entity = entity;
                record.updated_at = at;
                record.user = user.into();
                record.history.extend(clock);
                record
                    .history
                    .push(History::new(at, user, "received again: details updated"));
                updated.push(roll.id.clone());
            }
            Some(old) => conflicts.push(format!(
                "{}: already in the job database as a {} roll{}; not changed. Give the new roll another ID.",
                roll.id,
                old.status,
                if allocated(&p, &roll.id) { " in a lay" } else { "" }
            )),
        }
    }
    let data = json!({"added": added, "updated": updated, "unchanged": unchanged, "conflicts": conflicts, "dry_run": input.dry_run});
    if input.dry_run || (added.is_empty() && updated.is_empty()) {
        return Ok(Response { project: p, data });
    }
    next.audit.push(History::new(
        now,
        user,
        format!(
            "rolls:received:{}:{}:{}",
            input.fabric_group_id,
            added.len(),
            updated.len()
        ),
    ));
    next.revision = next.revision.checked_add(1).context("Revision overflow")?;
    crate::engine::validate(&next)?;
    Ok(Response {
        project: next,
        data,
    })
}

fn allocated(p: &Project, roll_id: &str) -> bool {
    p.records.values().any(|r| {
        matches!(&r.entity, Entity::Lay { assigned_rolls, .. }
            if assigned_rolls.iter().any(|a| a.roll_id == roll_id))
    })
}

/// fix14b (C14-63): the lays that already used a roll on the table: job-database lays past
/// `planned`, and floor lays that opened it. Once a roll is in one, its lot, dye lot and shade
/// are the record of what was cut.
pub fn started_lays(p: &Project, roll_id: &str) -> Vec<String> {
    let mut out: Vec<String> = p
        .records
        .values()
        .filter(|r| {
            !matches!(r.status.as_str(), "planned" | "draft" | "cancelled")
                && matches!(&r.entity, Entity::Lay { assigned_rolls, .. }
                    if assigned_rolls.iter().any(|a| a.roll_id == roll_id))
        })
        .map(|r| r.id.clone())
        .collect();
    if let Some(floor) = &p.floor {
        for l in &floor.lays {
            let opened = l
                .spread
                .rolls
                .iter()
                .any(|x| x.opened && x.roll_id == roll_id);
            let job_id = p
                .floor_links
                .get(&l.id)
                .cloned()
                .unwrap_or_else(|| l.id.clone());
            if opened && !out.contains(&job_id) {
                out.push(job_id);
            }
        }
    }
    out.sort();
    out
}

/// The identity fields of a roll (what dye batch and shade it is).
fn identity(roll: &beta_marker_roll::Roll) -> (&str, &str, &str) {
    (&roll.lot, &roll.dye_lot, &roll.shade_group)
}

/// fix14b (C14-63): an ordinary edit may not change the lot, dye lot or shade of a roll that
/// is already in a started lay.
pub fn check_identity_edit(p: &Project, id: &str, new: &Entity) -> Result<()> {
    let (Some(Entity::Roll { roll: old, .. }), Entity::Roll { roll: next, .. }) =
        (p.records.get(id).map(|r| &r.entity), new)
    else {
        return Ok(());
    };
    ensure!(
        serde_json::to_value(&old.defects)? == serde_json::to_value(&next.defects)?
            || started_lays(p, id).is_empty(),
        "Roll {id} is already on the cutting table. Change its flaws through the roll flaw commands, with a name and reason."
    );
    let same_identity = identity(old) == identity(next);
    let same_size = size(old) == size(next);
    if same_identity && same_size {
        return Ok(());
    }
    let lays = started_lays(p, id);
    let (what, why) = match (same_identity, same_size) {
        (true, _) => (
            "measured length and width are",
            "the cut and the free cloth are counted from them. If they were measured wrongly",
        ),
        (false, true) => (
            "lot, dye lot and shade are",
            "they record what was cut. If they were entered wrongly",
        ),
        (false, false) => (
            "lot, shade, length and width are",
            "they record what was cut. If they were entered wrongly",
        ),
    };
    ensure!(
        lays.is_empty(),
        "Roll {id} is already in lay {} on the cutting table, so its {what} locked: {why}, an admin can correct them with a reason: Library › Rolls, right-click the roll, Correct roll details.",
        lays.join(", ")
    );
    Ok(())
}
/// fix15a (C15-08): the measured size of a roll (ticket and measured length, usable width).
fn size(roll: &beta_marker_roll::Roll) -> (u64, u64, u64) {
    (
        roll.ticket_length_m.to_bits(),
        roll.measured_length_m.to_bits(),
        roll.usable_width_mm.to_bits(),
    )
}

/// fix14b (C14-63): correct the identity of a roll in a started lay, with the reason. The
/// old and new values go into the audit log. fix15a (C15-08): its measured length and usable
/// width too (`size`: measured length m, usable width mm).
#[allow(clippy::too_many_arguments)]
pub fn correct(
    mut p: Project,
    roll_id: &str,
    lot: Option<String>,
    dye_lot: Option<String>,
    shade_group: Option<String>,
    size: (Option<f64>, Option<f64>),
    reason: &str,
    user: &str,
    now: u64,
) -> Result<Response> {
    let reason = reason.trim();
    ensure!(
        !reason.is_empty() && reason.chars().count() <= 200,
        "Say why the roll is corrected (up to 200 characters)."
    );
    let record = p
        .records
        .get(roll_id)
        .with_context(|| format!("Roll {roll_id} is not in the job database."))?;
    let Entity::Roll { roll, .. } = &record.entity else {
        anyhow::bail!("{roll_id} is not a roll.");
    };
    let mut next = roll.clone();
    for (field, value) in [
        (&mut next.lot, lot),
        (&mut next.dye_lot, dye_lot),
        (&mut next.shade_group, shade_group),
    ] {
        if let Some(v) = value {
            let v = v.trim().to_string();
            ensure!(
                !v.is_empty() && v.chars().count() <= 60,
                "Lot, dye lot and shade need 1 to 60 characters."
            );
            *field = v;
        }
    }
    let (length, width) = size;
    if let Some(m) = length {
        ensure!(
            m.is_finite() && m > 0.0 && m <= 10_000.0,
            "The measured length must be more than 0 and at most 10,000 m."
        );
        next.measured_length_m = m;
    }
    if let Some(mm) = width {
        ensure!(
            mm.is_finite() && mm > 0.0 && mm <= 10_000.0,
            "The usable width must be more than 0 and at most 10,000 mm."
        );
        next.usable_width_mm = mm;
    }
    if identity(&next) == identity(roll) && self::size(&next) == self::size(roll) {
        return Ok(Response {
            project: p,
            data: json!({"changed": false}),
        });
    }
    // fix15a (C15-07): a clock behind the record's last change never freezes it.
    let (now, clock) = crate::engine::stamp(p.records[roll_id].updated_at, now, user);
    let record = p.records.get_mut(roll_id).expect("checked");
    if let Entity::Roll { roll, .. } = &mut record.entity {
        *roll = next;
    }
    record.updated_at = now;
    record.user = user.into();
    record.history.extend(clock);
    record
        .history
        .push(History::new(now, user, format!("corrected: {reason}")));
    p.audit.push(History::new(
        now,
        user,
        format!("correct_roll:{roll_id}: {reason}"),
    ));
    p.revision = p.revision.checked_add(1).context("Revision overflow")?;
    Ok(Response {
        project: p,
        data: json!({"changed": true}),
    })
}

/// `roll_add_defect` (fix13a, C13-09): add one four-point observation to a roll in one
/// step. Rust appends it, so quick entries never overwrite each other.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddDefect {
    pub roll_id: String,
    /// The observation. An empty `id` gets the next free `D<n>`.
    pub defect: beta_marker_roll::RollDefect,
}

/// `roll_defect_decision` (fix13a, C13-04): accept a flaw (leave it in the cloth) or cut
/// it out at spreading, with who decided, the date and why.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefectDecisionInput {
    pub roll_id: String,
    pub defect_id: String,
    /// `ignore` = accept it in the cloth; `cut_out` = the spreader skips it.
    pub action: beta_marker_roll::DefectAction,
    /// Who decided; empty uses the signed-in user.
    #[serde(default)]
    pub by: String,
    /// Calendar date (YYYY-MM-DD) of the decision.
    pub date: String,
    #[serde(default)]
    pub note: String,
}

/// A roll whose flaws may still change: in the job database, not used up, not frozen in a
/// floor lay.
fn editable_roll(p: &Project, roll_id: &str) -> Result<beta_marker_roll::Roll> {
    let r = p
        .records
        .get(roll_id)
        .with_context(|| format!("Roll {roll_id} is not in the job database."))?;
    let Entity::Roll { roll, .. } = &r.entity else {
        anyhow::bail!("{roll_id} is not a roll.");
    };
    ensure!(
        r.status != "consumed",
        "Roll {roll_id} is used up. Its flaws cannot change."
    );
    if let Some(floor) = &p.floor {
        let lays: Vec<_> = floor
            .lays
            .iter()
            .filter(|l| {
                l.spread
                    .rolls
                    .iter()
                    .any(|x| x.opened && x.roll_id == roll_id)
            })
            .map(|l| l.id.clone())
            .collect();
        ensure!(
            lays.is_empty(),
            "Roll {roll_id} was prepared on the cutting floor for lay {}. Its flaws were fixed when the lay was prepared.",
            lays.join(", ")
        );
    }
    Ok(roll.clone())
}

fn save_roll(
    mut p: Project,
    roll: beta_marker_roll::Roll,
    action: String,
    user: &str,
    now: u64,
    data: Value,
) -> Result<Response> {
    beta_marker_roll::RollRegister {
        rolls: vec![roll.clone()],
    }
    .validate()
    .context("Roll")?;
    let record = p.records.get_mut(&roll.id).expect("checked");
    // fix15a (C15-07): a clock behind the record's last change never freezes it.
    let (now, clock) = crate::engine::stamp(record.updated_at, now, user);
    if let Entity::Roll { roll: r, .. } = &mut record.entity {
        *r = roll.clone();
    }
    record.updated_at = now;
    record.user = user.into();
    record.history.extend(clock);
    record.history.push(History::new(now, user, action.clone()));
    p.audit
        .push(History::new(now, user, format!("{action}:{}", roll.id)));
    p.revision = p.revision.checked_add(1).context("Revision overflow")?;
    crate::engine::validate(&p)?;
    Ok(Response { project: p, data })
}

pub fn add_defect(p: Project, input: AddDefect, user: &str, now: u64) -> Result<Response> {
    let mut roll = editable_roll(&p, &input.roll_id)?;
    let mut d = input.defect;
    d.id = d.id.trim().to_string();
    if d.id.is_empty() {
        d.id = (roll.defects.len() + 1..)
            .map(|n| format!("D{n}"))
            .find(|id| !roll.defects.iter().any(|x| &x.id == id))
            .expect("free id");
    }
    ensure!(
        !roll.defects.iter().any(|x| x.id == d.id),
        "Observation {} is already on roll {}. Leave the ID empty for the next number.",
        d.id,
        roll.id
    );
    ensure!(
        !d.defect_type.trim().is_empty() && d.defect_type.chars().count() <= 80,
        "Enter the defect type (for example hole, slub or stain)."
    );
    let id = d.id.clone();
    roll.defects.push(d);
    let count = roll.defects.len();
    let roll_id = roll.id.clone();
    save_roll(
        p,
        roll,
        "rolls:observation_added".into(),
        user,
        now,
        json!({"roll_id": roll_id, "defect_id": id, "observations": count}),
    )
}

pub fn decide_defect(
    p: Project,
    input: DefectDecisionInput,
    user: &str,
    now: u64,
) -> Result<Response> {
    let mut roll = editable_roll(&p, &input.roll_id)?;
    ensure!(
        crate::engine::is_date(&input.date),
        "Use a valid YYYY-MM-DD date for the decision."
    );
    ensure!(
        input.note.chars().count() <= 300 && !input.note.chars().any(char::is_control),
        "Keep the reason under 300 characters on one line."
    );
    let by = if input.by.trim().is_empty() {
        user.trim().to_string()
    } else {
        input.by.trim().to_string()
    };
    ensure!(
        !by.is_empty() && by.chars().count() <= 80 && !by.chars().any(char::is_control),
        "Enter who decided (1 to 80 characters)."
    );
    let d = roll
        .defects
        .iter_mut()
        .find(|d| d.id == input.defect_id)
        .with_context(|| {
            format!(
                "Roll {} has no observation {}.",
                input.roll_id, input.defect_id
            )
        })?;
    d.action = input.action;
    d.decision = Some(beta_marker_roll::DefectDecision {
        by,
        date: input.date.clone(),
        note: input.note.trim().into(),
    });
    let word = match input.action {
        beta_marker_roll::DefectAction::Ignore => "accepted",
        beta_marker_roll::DefectAction::CutOut => "cut_out",
        beta_marker_roll::DefectAction::CutAround => "cut_around",
    };
    let roll_id = roll.id.clone();
    save_roll(
        p,
        roll,
        format!("rolls:defect_{word}:{}", input.defect_id),
        user,
        now,
        json!({"roll_id": roll_id, "defect_id": input.defect_id, "action": input.action}),
    )
}
