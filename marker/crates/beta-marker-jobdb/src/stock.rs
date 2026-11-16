//! Fabric stock in the job database (stock10).
//!
//! - Issue a roll to the cutting table, then receive its measured usable end as a
//!   new remnant. The return, the closed parent roll, the remnant record and the
//!   stock movement commit in one transaction.
//! - A remnant gets transferred flaw positions from its parent. It never inherits
//!   an unchecked shade or inspection: until both are checked it is on hold.
//! - Allocation checks free cloth, holds and shade in Rust. Best fit uses the
//!   smallest piece that holds the whole lay.
//! - Overcut is a bounded, recorded approval per colour and size.
//! - One planning action makes separate plans and lays for several colours, each
//!   against its own stock.
//!
//! Every write command has a caller-chosen action ID. Replaying the same action
//! returns the saved result and changes nothing; reusing an ID with other details
//! is refused. Two tabs are kept apart by the project revision check.
use crate::*;
use anyhow::{Context, Result, bail, ensure};
use beta_marker_roll::RollDefect;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Shade text of a remnant whose shade is not checked yet.
pub const UNCHECKED_SHADE: &str = "UNCHECKED";
/// Shortest end that can be received as stock, in metres.
pub const MIN_REMNANT_M: f64 = 0.1;
/// fix13a (C13-07): end allowance at each end of every pass, mm. The same value as the cut
/// planner's default (beta-marker-plan `defaults::END_ALLOWANCE_MM`; a test checks they agree).
pub const END_ALLOWANCE_MM: f64 = 20.0;
/// fix13a (C13-07): most approved markers one "Plan all colours" may use.
pub const MAX_PLAN_MARKERS: usize = 8;
/// Largest overcut one approval may allow, as a share of the ordered quantity.
pub const OVERCUT_LIMIT: f64 = 0.25;
const EPS: f64 = 1e-6;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StockLedger {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub movements: Vec<StockMovement>,
    /// Remnant roll ID -> where it came from and what was checked.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub remnants: BTreeMap<String, Remnant>,
    /// All approvals in time order. The last one for a colour and size is current.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overcut: Vec<OvercutApproval>,
    /// Multi-colour planning actions: ID -> {request, result}, for safe replay.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plans: BTreeMap<String, Value>,
}
impl StockLedger {
    pub fn is_empty(&self) -> bool {
        self.movements.is_empty()
            && self.remnants.is_empty()
            && self.overcut.is_empty()
            && self.plans.is_empty()
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementKind {
    /// A roll went to the cutting table for named lays.
    Issue,
    /// An issued roll came back as a measured remnant.
    Return,
    /// An issued roll was closed with no usable end.
    Waste,
    /// A held remnant's shade and inspection were checked.
    Verify,
    /// A planned lay's stock changed.
    Allocate,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockMovement {
    pub id: String,
    pub at: u64,
    pub user: String,
    pub kind: MovementKind,
    /// Empty only for allocations that clear a lay's stock.
    #[serde(default)]
    pub roll_id: String,
    #[serde(default)]
    pub lay_ids: Vec<String>,
    /// Issue: the roll's measured length. Return: the remnant length. Allocate: total.
    pub length_m: f64,
    #[serde(default)]
    pub remnant_id: Option<String>,
    #[serde(default)]
    pub note: String,
    /// The accepted request, used to recognise a replay.
    #[serde(default)]
    pub request: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Remnant {
    pub parent_roll_id: String,
    pub return_id: String,
    /// Where the end started on the parent roll, in parent metres.
    pub start_m: f64,
    /// Measured usable length received, metres. The record may not grow beyond it.
    pub length_m: f64,
    pub shade_verified: bool,
    pub inspection_verified: bool,
    #[serde(default)]
    pub verified_by: Option<String>,
    #[serde(default)]
    pub verified_at: Option<u64>,
    /// Parent flaw IDs that lie in this end (positions moved to remnant metres).
    #[serde(default)]
    pub defects_moved: Vec<String>,
    /// Parent flaw IDs left in the used cloth.
    #[serde(default)]
    pub defects_dropped: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OvercutApproval {
    pub id: String,
    pub order_id: String,
    pub colour: String,
    pub size: String,
    /// Most garments above the ordered quantity. Zero withdraws an approval.
    pub quantity: u32,
    pub reason: String,
    pub user: String,
    pub at: u64,
    /// int13 (C13-19): the person who approved (typed in the app). Empty in older files:
    /// `user` then names who approved.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReturnInput {
    pub id: String,
    pub roll_id: String,
    #[serde(default)]
    pub remnant_id: Option<String>,
    /// Measured usable length of the end, metres. Zero closes the roll as waste.
    pub length_m: f64,
    /// Usable width of the end; defaults to the parent's.
    #[serde(default)]
    pub width_mm: Option<f64>,
    /// Where the end starts on the parent roll; defaults to the roll's tail.
    #[serde(default)]
    pub start_m: Option<f64>,
    /// The end was compared with the shade card at return.
    #[serde(default)]
    pub shade_verified: bool,
    /// Shade group found at return; defaults to the parent's when checked.
    #[serde(default)]
    pub shade_group: Option<String>,
    /// The end was inspected at return. New flaws go in `new_defects`.
    #[serde(default)]
    pub inspected: bool,
    #[serde(default)]
    pub new_defects: Vec<RollDefect>,
    #[serde(default)]
    pub note: String,
}
fn yes() -> bool {
    true
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlanColoursInput {
    pub id: String,
    pub order_id: String,
    pub fabric_group_id: String,
    /// Approved markers of this style (this order or an earlier one).
    pub marker_ids: Vec<String>,
    /// Most fabric plies in one lay (table or knife limit).
    pub max_plies: u32,
    /// Colours to plan; empty means every colour of the order.
    #[serde(default)]
    pub colours: Vec<String>,
    /// Optional fixed passes: colour -> marker ID -> passes.
    #[serde(default)]
    pub passes: BTreeMap<String, BTreeMap<String, u32>>,
    /// Allocate free stock of each colour to its new lays.
    #[serde(default = "yes")]
    pub use_stock: bool,
    /// Calculate and return the result without saving.
    #[serde(default)]
    pub dry_run: bool,
    /// fix13a (C13-07): fabric at each end of every pass, mm. Absent: the cut plan default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_allowance_mm: Option<f64>,
}

// ---------- small helpers ----------

fn record<'a>(p: &'a Project, id: &str, kind: &str, what: &str) -> Result<&'a Record> {
    let r = p.records.get(id).with_context(|| {
        format!("{what} {id} is not in this project. Reopen Stock and choose a saved {what}.")
    })?;
    ensure!(
        r.entity.kind() == kind,
        "{id} is not a {what}. Choose a saved {what} in Stock."
    );
    Ok(r)
}
fn roll<'a>(
    p: &'a Project,
    id: &str,
) -> Result<(&'a Record, &'a str, &'a str, &'a beta_marker_roll::Roll)> {
    let r = record(p, id, "roll", "Roll")?;
    let Entity::Roll {
        fabric_group_id,
        colour,
        roll,
    } = &r.entity
    else {
        unreachable!()
    };
    Ok((r, fabric_group_id, colour, roll))
}
struct LayInfo<'a> {
    record: &'a Record,
    order_id: &'a str,
    group: &'a str,
    colour: &'a str,
    ratio: &'a Ratio,
    passes: u32,
    length_m: f64,
    width_mm: f64,
    rolls: &'a [RollUse],
}
fn lay<'a>(p: &'a Project, id: &str) -> Result<LayInfo<'a>> {
    let r = record(p, id, "lay", "Lay")?;
    let Entity::Lay {
        marker_id,
        plies,
        colour,
        assigned_rolls,
        ..
    } = &r.entity
    else {
        unreachable!()
    };
    let m = record(p, marker_id, "marker", "Marker")?;
    let Entity::Marker {
        marker_order_id,
        length_m,
        ..
    } = &m.entity
    else {
        unreachable!()
    };
    let mo = record(p, marker_order_id, "marker_order", "Marker order")?;
    let Entity::MarkerOrder {
        order_id,
        fabric_group_id,
        size_ratio,
        width_mm,
        lay_type,
        ..
    } = &mo.entity
    else {
        unreachable!()
    };
    Ok(LayInfo {
        record: r,
        order_id,
        group: fabric_group_id,
        colour,
        ratio: size_ratio,
        passes: plies / lay_type.layers(),
        length_m: *length_m,
        width_mm: *width_mm,
        rolls: assigned_rolls,
    })
}
/// Roll ID -> (lay ID, metres) for every lay allocation.
fn allocations(p: &Project) -> BTreeMap<&str, Vec<(&str, f64)>> {
    let mut out: BTreeMap<&str, Vec<(&str, f64)>> = BTreeMap::new();
    for r in p.records.values() {
        if let Entity::Lay { assigned_rolls, .. } = &r.entity {
            for a in assigned_rolls {
                out.entry(a.roll_id.as_str())
                    .or_default()
                    .push((r.id.as_str(), a.length_m));
            }
        }
    }
    out
}
fn used(p: &Project, roll_id: &str, except_lay: Option<&str>) -> f64 {
    allocations(p).get(roll_id).map_or(0.0, |v| {
        v.iter()
            .filter(|(l, _)| Some(*l) != except_lay)
            .map(|(l, m)| floor_lay_use(p, l, roll_id).unwrap_or(*m))
            .sum()
    })
}
/// fix13a (C13-02, C13-23): cloth a linked floor lay measured as used from this roll
/// (issued less reusable returns). None until the floor records the spread.
fn floor_lay_use(p: &Project, lay_id: &str, roll_id: &str) -> Option<f64> {
    let floor_id = p
        .floor_links
        .iter()
        .find(|(_, l)| l.as_str() == lay_id)
        .map(|(f, _)| f)?;
    let a = p
        .floor
        .as_ref()?
        .lays
        .iter()
        .find(|l| &l.id == floor_id)?
        .actuals
        .as_ref()?;
    a.rolls
        .iter()
        .find(|r| r.roll_id == roll_id)
        .map(|r| r.issued_m - r.returned_m)
}
/// Metres already received back from this roll as remnants.
fn ends_held(p: &Project, roll_id: &str) -> f64 {
    children(p, roll_id).iter().map(|(_, r)| r.length_m).sum()
}
/// Cloth of this roll that no lay uses and no received end holds: what is still on the roll.
fn left_on_roll(p: &Project, roll_id: &str, measured_m: f64) -> f64 {
    (measured_m - used(p, roll_id, None) - ends_held(p, roll_id)).max(0.0)
}
fn children<'a>(p: &'a Project, parent: &str) -> Vec<(&'a str, &'a Remnant)> {
    p.stock
        .remnants
        .iter()
        .filter(|(_, r)| r.parent_roll_id == parent)
        .map(|(id, r)| (id.as_str(), r))
        .collect()
}
/// The issue that put this roll on the table and has not been closed by a return.
pub fn open_issue<'a>(p: &'a Project, roll_id: &str) -> Option<&'a StockMovement> {
    let mut open = None;
    for m in p.stock.movements.iter().filter(|m| m.roll_id == roll_id) {
        match m.kind {
            MovementKind::Issue => open = Some(m),
            MovementKind::Return | MovementKind::Waste => open = None,
            _ => {}
        }
    }
    open
}
/// Linked floor lays that opened this roll, as job-database lay IDs.
fn floor_opened(p: &Project, roll_id: &str) -> Vec<String> {
    let Some(floor) = &p.floor else {
        return vec![];
    };
    floor
        .lays
        .iter()
        .filter(|l| {
            l.spread
                .rolls
                .iter()
                .any(|r| r.opened && r.roll_id == roll_id)
        })
        .filter_map(|l| p.floor_links.get(&l.id).cloned())
        .collect()
}
/// True when the cutting floor measured its spread from this roll (issued and returned metres).
fn floor_measured(p: &Project, roll_id: &str) -> bool {
    p.floor.as_ref().is_some_and(|f| {
        f.lays.iter().any(|l| {
            l.actuals
                .as_ref()
                .is_some_and(|a| a.rolls.iter().any(|r| r.roll_id == roll_id))
        })
    })
}
/// Floor lays that opened this roll but have not recorded their measured spread yet.
fn floor_unmeasured(p: &Project, roll_id: &str) -> Vec<String> {
    let Some(floor) = &p.floor else {
        return vec![];
    };
    floor
        .lays
        .iter()
        .filter(|l| {
            l.actuals.is_none()
                && l.spread
                    .rolls
                    .iter()
                    .any(|r| r.opened && r.roll_id == roll_id)
        })
        .map(|l| p.floor_links.get(&l.id).cloned().unwrap_or(l.id.clone()))
        .collect()
}
/// True when this roll physically went to this lay (stock issue or floor release).
pub fn issued_to(p: &Project, roll_id: &str, lay_id: &str) -> bool {
    p.stock.movements.iter().any(|m| {
        m.kind == MovementKind::Issue
            && m.roll_id == roll_id
            && m.lay_ids.iter().any(|l| l == lay_id)
    }) || floor_opened(p, roll_id).iter().any(|l| l == lay_id)
}
/// fix13a (C13-23): the roll passes the four-point limit the cutting floor uses.
pub(crate) fn inspection_passed(r: &beta_marker_roll::Roll) -> bool {
    beta_marker_roll::inspect(
        &beta_marker_roll::RollRegister {
            rolls: vec![r.clone()],
        },
        &Default::default(),
    )
    .map_or(true, |rep| rep.rolls.iter().all(|x| x.score.passed))
}
fn shade_key(r: &beta_marker_roll::Roll) -> String {
    format!("{} / {} / {}", r.lot, r.dye_lot, r.shade_group)
}
fn m2(v: f64) -> String {
    format!("{:.2}", v)
}
fn label_ok(s: &str, what: &str) -> Result<()> {
    ensure!(
        !s.trim().is_empty() && s.len() <= 80 && !s.chars().any(char::is_control),
        "Enter a {what} of 1 to 80 characters."
    );
    Ok(())
}
fn write(
    p: &mut Project,
    id: &str,
    status: &str,
    entity: Entity,
    user: &str,
    now: u64,
    action: &str,
) -> Result<()> {
    let old = p.records.get(id);
    // fix15a (C15-07): a clock behind the record's last change never freezes it.
    let (now, clock) = old.map_or((now, None), |r| {
        crate::engine::stamp(r.updated_at, now, user)
    });
    let mut history = old.map_or_else(Vec::new, |r| r.history.clone());
    history.extend(clock);
    history.push(History::new(now, user, format!("stock:{action}")));
    let rec = Record {
        id: id.into(),
        created_at: old.map_or(now, |r| r.created_at),
        updated_at: now,
        user: user.into(),
        status: status.into(),
        history,
        entity,
    };
    p.records.insert(id.into(), rec);
    p.audit
        .push(History::new(now, user, format!("stock:{action}:{id}")));
    Ok(())
}
fn commit(mut p: Project, data: Value) -> Result<Response> {
    p.revision = p.revision.checked_add(1).context(
        "Revision overflow. Keep a backup and ask the administrator to recover the project.",
    )?;
    crate::validate(&p)?;
    Ok(Response { project: p, data })
}
/// JSON numbers compared by value: a saved `100.0` reads back as `100` after a browser round trip.
pub(crate) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}
/// Replay of a saved action: same details give the saved result; other details are refused.
fn replay(p: &Project, id: &str, request: &Value) -> Result<Option<Value>> {
    label_ok(id, "action ID")?;
    if let Some(m) = p.stock.movements.iter().find(|m| m.id == id) {
        ensure!(
            same(&m.request, request),
            "This action was already saved with other details. Reload the stock list and try again."
        );
        return Ok(Some(
            json!({"id":id,"replay":true,"roll_id":m.roll_id,"remnant_id":m.remnant_id}),
        ));
    }
    Ok(None)
}
// One stock movement record has this many independent facts; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
fn movement(
    p: &mut Project,
    id: &str,
    kind: MovementKind,
    roll_id: &str,
    lay_ids: Vec<String>,
    length_m: f64,
    remnant_id: Option<String>,
    note: &str,
    request: Value,
    user: &str,
    now: u64,
) {
    p.stock.movements.push(StockMovement {
        id: id.into(),
        at: now,
        user: user.into(),
        kind,
        roll_id: roll_id.into(),
        lay_ids,
        length_m,
        remnant_id,
        note: note.into(),
        request,
    });
}

// ---------- issue, return, verify ----------

pub fn issue(
    mut p: Project,
    id: String,
    roll_id: String,
    lay_ids: Vec<String>,
    accept: Option<&Value>,
    user: &str,
    now: u64,
) -> Result<Response> {
    let request = json!({"op":"stock_issue","roll_id":roll_id,"lay_ids":lay_ids});
    if let Some(data) = replay(&p, &id, &request)? {
        return Ok(Response { project: p, data });
    }
    let (rec, _, _, r) = roll(&p, &roll_id)?;
    let measured = r.measured_length_m;
    if let Some(open) = open_issue(&p, &roll_id) {
        bail!(
            "Roll {roll_id} is already on the cutting table for lay {}. Return its end before you issue it again.",
            open.lay_ids.join(", ")
        );
    }
    let floor = floor_opened(&p, &roll_id);
    ensure!(
        floor.is_empty(),
        "The cutting floor already issued roll {roll_id} for lay {}. Receive its end from the floor record.",
        floor.join(", ")
    );
    match rec.status.as_str() {
        "available" | "reserved" => {}
        "quarantined" => bail!(
            "Roll {roll_id} is on hold until its shade and inspection are checked. Check it first."
        ),
        _ => bail!("Roll {roll_id} is used up. Choose another roll or one of its remnants."),
    }
    ensure!(
        !lay_ids.is_empty(),
        "Choose the lay that receives this roll."
    );
    let mut seen = BTreeSet::new();
    for l in &lay_ids {
        ensure!(
            seen.insert(l),
            "Lay {l} is listed twice. Remove the duplicate lay from this issue."
        );
        let info = lay(&p, l)?;
        ensure!(
            ["planned", "spreading", "spread"].contains(&info.record.status.as_str()),
            "Lay {l} is already {}. Issue cloth only to lays that are not cut yet.",
            info.record.status
        );
        ensure!(
            info.rolls.iter().any(|a| a.roll_id == roll_id),
            "Lay {l} has no cloth from roll {roll_id}. Allocate the roll to the lay first."
        );
    }
    let entity = p.records[&roll_id].entity.clone();
    write(&mut p, &roll_id, "reserved", entity, user, now, "issue")?;
    // Cloth on the table means the lay is being spread.
    for l in &lay_ids {
        if p.records[l].status == "planned" {
            crate::production::ensure_marker_approved(&p, l)?;
            // fix15a (C15-01): cloth on the table starts the lay: the same over-order check.
            crate::corrections::guard_lay_step(&mut p, l, accept, user, now)?;
            let e = p.records[l].entity.clone();
            write(&mut p, l, "spreading", e, user, now, "issue")?;
        }
    }
    movement(
        &mut p,
        &id,
        MovementKind::Issue,
        &roll_id,
        lay_ids.clone(),
        measured,
        None,
        "",
        request,
        user,
        now,
    );
    commit(
        p,
        json!({"id":id,"roll_id":roll_id,"lay_ids":lay_ids,"length_m":measured}),
    )
}

/// Flaws of the parent that lie in [start, start + length) and inside the end's width,
/// moved to remnant metres. Returns (moved, moved IDs, dropped IDs).
pub fn transfer_defects(
    parent: &beta_marker_roll::Roll,
    start_m: f64,
    length_m: f64,
    width_mm: f64,
) -> (Vec<RollDefect>, Vec<String>, Vec<String>) {
    let (mut out, mut moved, mut dropped) = (vec![], vec![], vec![]);
    for d in &parent.defects {
        let a = d.along_m.max(start_m);
        let b = (d.along_m + d.length_mm / 1000.0).min(start_m + length_m);
        let w = (d.width_mm).min(width_mm - d.across_mm);
        if b - a > 1e-9 && w > 1e-9 {
            let mut n = d.clone();
            n.along_m = ((a - start_m) * 1e6).round() / 1e6;
            n.length_mm = ((b - a) * 1000.0 * 1e3).round() / 1e3;
            n.width_mm = w;
            out.push(n);
            moved.push(d.id.clone());
        } else {
            dropped.push(d.id.clone());
        }
    }
    (out, moved, dropped)
}

pub fn receive(mut p: Project, input: ReturnInput, user: &str, now: u64) -> Result<Response> {
    let request = json!({"op":"stock_return","input":&input});
    if let Some(data) = replay(&p, &input.id, &request)? {
        return Ok(Response { project: p, data });
    }
    let roll_id = input.roll_id.clone();
    let (rec, _, _, parent) = roll(&p, &roll_id)?;
    let parent = parent.clone();
    if rec.status == "consumed" {
        if let Some((child, _)) = children(&p, &roll_id).first() {
            bail!(
                "Roll {roll_id} was already returned as remnant {child}. Open that remnant in Stock; each end is received once."
            );
        }
        bail!("Roll {roll_id} is already closed. Choose an available roll or remnant.");
    }
    let issue = open_issue(&p, &roll_id).cloned();
    let floor = floor_opened(&p, &roll_id);
    ensure!(
        issue.is_some() || !floor.is_empty(),
        "Roll {roll_id} is not on the cutting table. Issue it to a lay before you return an end."
    );
    // Every lay that counts on this roll must have received it, or be cut already.
    for (l, _) in allocations(&p)
        .get(roll_id.as_str())
        .cloned()
        .unwrap_or_default()
    {
        let status = &p.records[l].status;
        let received = issue
            .as_ref()
            .is_some_and(|m| m.lay_ids.iter().any(|x| x == l))
            || floor.iter().any(|x| x == l);
        ensure!(
            received || ["cut", "bundled"].contains(&status.as_str()),
            "Roll {roll_id} is still planned for lay {l}, which has not received it. Issue the roll to that lay too, or change that lay's stock first."
        );
    }
    ensure!(
        input.length_m.is_finite() && input.length_m >= 0.0,
        "Enter the measured length of the end in metres."
    );
    // fix13a (C13-02): an end is measured after the floor records what the lay used.
    let unmeasured = floor_unmeasured(&p, &roll_id);
    ensure!(
        issue.is_some() || unmeasured.is_empty(),
        "Lay {} has not recorded its spread yet. In Cutting floor › Cut tracking, enter the metres issued from roll {roll_id} and the ends returned, then return the end here.",
        unmeasured.join(", ")
    );
    let lays: Vec<String> = issue.as_ref().map_or(floor.clone(), |m| m.lay_ids.clone());
    let closed = p.records[&roll_id].entity.clone();
    if input.length_m == 0.0 {
        write(&mut p, &roll_id, "consumed", closed, user, now, "waste")?;
        movement(
            &mut p,
            &input.id,
            MovementKind::Waste,
            &roll_id,
            lays,
            0.0,
            None,
            &input.note,
            request,
            user,
            now,
        );
        return commit(
            p,
            json!({"id":input.id,"roll_id":roll_id,"remnant_id":null,"status":"consumed"}),
        );
    }
    ensure!(
        input.length_m >= MIN_REMNANT_M,
        "An end shorter than {MIN_REMNANT_M} m is waste. Enter 0 to close the roll."
    );
    // fix13a (C13-02): the end can hold the cloth its lays did not use (as measured on the
    // floor when it was measured) less the ends already received from this roll. The cutting
    // floor's returned end bits are part of it, never a cap on it.
    let in_lays = used(&p, &roll_id, None);
    let held = ends_held(&p, &roll_id);
    let left = parent.measured_length_m - in_lays - held;
    ensure!(
        input.length_m <= left + EPS,
        "The end is {} m, but only {} m of roll {roll_id} is not used by its lays{}. Measure the end again.",
        m2(input.length_m),
        m2(left.max(0.0)),
        if held > EPS {
            format!(" or held by its ends already received ({} m)", m2(held))
        } else {
            String::new()
        }
    );
    // A roll issued whole from stock comes back as one end: the rest is waste. A roll the
    // floor measured keeps the cloth still on it until every piece is back.
    let after = left - input.length_m;
    let close = issue.is_some() || !floor_measured(&p, &roll_id) || after < MIN_REMNANT_M;
    let width = input.width_mm.unwrap_or(parent.usable_width_mm);
    ensure!(
        width.is_finite() && width > 0.0 && width <= parent.usable_width_mm + EPS,
        "The end cannot be wider than its roll ({} mm). Measure the usable width again and enter it in millimetres.",
        parent.usable_width_mm
    );
    // Default start: after the cloth already used or received, so ends of one roll never overlap.
    let start = input
        .start_m
        .unwrap_or(if close {
            parent.measured_length_m - input.length_m
        } else {
            in_lays + held
        })
        .max(0.0);
    ensure!(
        start.is_finite()
            && start >= 0.0
            && start + input.length_m <= parent.measured_length_m + EPS,
        "The end must lie on roll {roll_id}: start plus length is more than {} m. Measure the end again and correct its start or length.",
        m2(parent.measured_length_m)
    );
    let remnant_id = match &input.remnant_id {
        Some(r) if !r.trim().is_empty() => r.trim().to_string(),
        _ => (1..)
            .map(|n| format!("{roll_id}-R{n}"))
            .find(|c| !p.records.contains_key(c))
            .unwrap(),
    };
    label_ok(&remnant_id, "remnant ID")?;
    ensure!(
        !p.records.contains_key(&remnant_id),
        "Stock ID {remnant_id} is already used. Choose another ID."
    );
    let shade_group = if input.shade_verified {
        let s = input
            .shade_group
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| parent.shade_group.clone());
        label_ok(&s, "shade group")?;
        ensure!(
            s != UNCHECKED_SHADE,
            "Enter the shade group you checked on the shade card."
        );
        s.trim().to_string()
    } else {
        UNCHECKED_SHADE.to_string()
    };
    let (mut defects, moved, dropped) = transfer_defects(&parent, start, input.length_m, width);
    for d in &input.new_defects {
        ensure!(
            !defects.iter().any(|x| x.id == d.id),
            "Flaw ID {} is already on this end. Give the new flaw another ID.",
            d.id
        );
        defects.push(d.clone());
    }
    let remnant = beta_marker_roll::Roll {
        id: remnant_id.clone(),
        lot: parent.lot.clone(),
        dye_lot: parent.dye_lot.clone(),
        shade_group,
        ticket_length_m: input.length_m,
        measured_length_m: input.length_m,
        usable_width_mm: width,
        shrinkage: parent.shrinkage,
        defects,
    };
    beta_marker_roll::RollRegister {
        rolls: vec![remnant.clone()],
    }
    .validate()?;
    let ready = input.shade_verified && input.inspected;
    let status = if ready { "available" } else { "quarantined" };
    let Entity::Roll {
        fabric_group_id,
        colour,
        ..
    } = &closed
    else {
        unreachable!()
    };
    let new = Entity::Roll {
        fabric_group_id: fabric_group_id.clone(),
        colour: colour.clone(),
        roll: remnant,
    };
    let parent_status = if close {
        "consumed".to_string()
    } else {
        p.records[&roll_id].status.clone()
    };
    write(
        &mut p,
        &roll_id,
        &parent_status,
        closed.clone(),
        user,
        now,
        if close { "return" } else { "return_part" },
    )?;
    write(&mut p, &remnant_id, status, new, user, now, "return")?;
    p.stock.remnants.insert(
        remnant_id.clone(),
        Remnant {
            parent_roll_id: roll_id.clone(),
            return_id: input.id.clone(),
            start_m: start,
            length_m: input.length_m,
            shade_verified: input.shade_verified,
            inspection_verified: input.inspected,
            verified_by: ready.then(|| user.to_string()),
            verified_at: ready.then_some(now),
            defects_moved: moved.clone(),
            defects_dropped: dropped.clone(),
        },
    );
    movement(
        &mut p,
        &input.id,
        MovementKind::Return,
        &roll_id,
        lays,
        input.length_m,
        Some(remnant_id.clone()),
        &input.note,
        request,
        user,
        now,
    );
    let hold = (!ready).then(|| hold_reason(input.shade_verified, input.inspected));
    commit(
        p,
        json!({"id":input.id,"roll_id":roll_id,"remnant_id":remnant_id,"status":status,"length_m":input.length_m,
        "used_m":in_lays,"defects_moved":moved,"defects_dropped":dropped,"hold":hold,
        "roll_closed":close,"left_on_roll_m":if close { 0.0 } else { after }}),
    )
}
fn hold_reason(shade: bool, inspection: bool) -> String {
    match (shade, inspection) {
        (false, false) => "Shade and inspection are not checked.",
        (false, true) => "Shade is not checked.",
        (true, false) => "Inspection is not done.",
        _ => "",
    }
    .into()
}

// The command fields of stock_verify, passed through unchanged.
#[allow(clippy::too_many_arguments)]
pub fn verify(
    mut p: Project,
    id: String,
    roll_id: String,
    shade_group: String,
    defects: Option<Vec<RollDefect>>,
    note: String,
    user: &str,
    now: u64,
) -> Result<Response> {
    let request = json!({"op":"stock_verify","roll_id":roll_id,"shade_group":shade_group,"defects":defects,"note":note});
    if let Some(data) = replay(&p, &id, &request)? {
        return Ok(Response { project: p, data });
    }
    ensure!(
        p.stock.remnants.contains_key(&roll_id),
        "Roll {roll_id} is not a returned remnant. Choose a held remnant in Stock to check."
    );
    let (rec, _, _, _) = roll(&p, &roll_id)?;
    ensure!(
        rec.status == "quarantined",
        "Remnant {roll_id} is {}. Only held remnants need this check. Choose a held remnant, or cancel this check.",
        rec.status
    );
    label_ok(&shade_group, "shade group")?;
    ensure!(
        shade_group.trim() != UNCHECKED_SHADE,
        "Enter the shade group you checked on the shade card."
    );
    let mut entity = p.records[&roll_id].entity.clone();
    if let Entity::Roll { roll, .. } = &mut entity {
        roll.shade_group = shade_group.trim().into();
        if let Some(d) = &defects {
            roll.defects = d.clone();
        }
        beta_marker_roll::RollRegister {
            rolls: vec![roll.clone()],
        }
        .validate()?;
    }
    write(&mut p, &roll_id, "available", entity, user, now, "verify")?;
    let r = p.stock.remnants.get_mut(&roll_id).unwrap();
    r.shade_verified = true;
    r.inspection_verified = true;
    r.verified_by = Some(user.into());
    r.verified_at = Some(now);
    let length = r.length_m;
    movement(
        &mut p,
        &id,
        MovementKind::Verify,
        &roll_id,
        vec![],
        length,
        None,
        &note,
        request,
        user,
        now,
    );
    commit(p, json!({"id":id,"roll_id":roll_id,"status":"available"}))
}

// ---------- allocation and best fit ----------

fn unavailable(p: &Project, roll_id: &str, status: &str) -> String {
    match status {
        "quarantined" => format!(
            "Remnant {roll_id} is on hold until its shade and inspection are checked. Check it before use."
        ),
        "reserved" => format!("Roll {roll_id} is on the cutting table. Return its end first."),
        _ => match children(p, roll_id).first() {
            Some((c, _)) => format!("Roll {roll_id} is used up. Use its remnant {c} instead."),
            None => format!("Roll {roll_id} is used up."),
        },
    }
}

pub fn allocate(
    mut p: Project,
    id: String,
    lay_id: String,
    allocations_in: Vec<RollUse>,
    user: &str,
    now: u64,
) -> Result<Response> {
    let request = json!({"op":"stock_allocate","lay_id":lay_id,"allocations":allocations_in});
    if let Some(data) = replay(&p, &id, &request)? {
        return Ok(Response { project: p, data });
    }
    let total = check_allocation(&p, &lay_id, &allocations_in)?;
    let mut entity = p.records[&lay_id].entity.clone();
    if let Entity::Lay { assigned_rolls, .. } = &mut entity {
        *assigned_rolls = allocations_in.clone();
    }
    write(&mut p, &lay_id, "planned", entity, user, now, "allocate")?;
    movement(
        &mut p,
        &id,
        MovementKind::Allocate,
        allocations_in.first().map_or("", |a| a.roll_id.as_str()),
        vec![lay_id.clone()],
        total,
        None,
        "",
        request,
        user,
        now,
    );
    commit(p, json!({"id":id,"lay_id":lay_id,"length_m":total}))
}
/// Plain-language checks for a planned lay's stock. Returns the allocated metres.
fn check_allocation(p: &Project, lay_id: &str, list: &[RollUse]) -> Result<f64> {
    let info = lay(p, lay_id)?;
    ensure!(
        info.record.status == "planned",
        "Lay {lay_id} is {}. Choose a planned lay to change stock; use the floor to record actual cloth use.",
        info.record.status
    );
    let mut seen = BTreeSet::new();
    let mut shade: Option<String> = None;
    let mut total = 0.0;
    for a in list {
        ensure!(
            seen.insert(&a.roll_id),
            "Roll {} is listed twice. Remove the duplicate allocation.",
            a.roll_id
        );
        ensure!(
            a.length_m.is_finite() && a.length_m > 0.0,
            "Enter a positive length for roll {}.",
            a.roll_id
        );
        let (rec, group, colour, r) = roll(p, &a.roll_id)?;
        ensure!(
            group == info.group && colour == info.colour,
            "Roll {} is {colour} {group}. Lay {lay_id} needs {} {}. Choose stock matching this fabric and colour.",
            a.roll_id,
            info.colour,
            info.group
        );
        ensure!(
            rec.status == "available",
            "{}",
            unavailable(p, &a.roll_id, &rec.status)
        );
        ensure!(
            beta_marker_roll::wide_enough(r.usable_width_mm, info.width_mm),
            "Roll {} is {} mm wide. The marker needs {} mm. Choose a wider roll or make a narrower marker.",
            a.roll_id,
            r.usable_width_mm,
            info.width_mm
        );
        // fix13a (C13-23): the cutting floor refuses a roll that failed inspection.
        ensure!(
            inspection_passed(r),
            "Roll {} failed four-point inspection. Choose another roll, or record the buyer's decision on its flaws in Rolls.",
            a.roll_id
        );
        // fix13a (C13-02): the floor keeps a roll it opened for one lay; what is left comes
        // back as an end with its own ID.
        let opened = floor_opened(p, &a.roll_id);
        ensure!(
            opened.is_empty(),
            "Roll {} was opened on the cutting floor for lay {}. Receive the cloth left on it as an end (Stock › Return an end), then use that end.",
            a.roll_id,
            opened.join(", ")
        );
        let other = used(p, &a.roll_id, Some(lay_id));
        let free = r.measured_length_m - other - ends_held(p, &a.roll_id);
        if a.length_m > free + EPS {
            let lays: Vec<_> = allocations(p)
                .get(a.roll_id.as_str())
                .map(|v| {
                    v.iter()
                        .filter(|(l, _)| *l != lay_id)
                        .map(|(l, _)| l.to_string())
                        .collect()
                })
                .unwrap_or_default();
            bail!(
                "Roll {} has {} m free. {} m is already allocated to lay {}. Reduce this allocation or choose another roll.",
                a.roll_id,
                m2(free.max(0.0)),
                m2(other),
                lays.join(", ")
            );
        }
        let key = shade_key(r);
        if let Some(s) = &shade {
            ensure!(
                s == &key,
                "Lay {lay_id} would mix shades {s} and {key}. Use one shade in each lay."
            );
        }
        shade = Some(key);
        total += a.length_m;
    }
    let need = pass_m(p, &info) * f64::from(info.passes);
    ensure!(
        list.is_empty() || total + EPS >= need,
        "These rolls give {} m. Lay {lay_id} needs {} m ({} passes of {} m). Add stock or shorten the planned lay.",
        m2(total),
        m2(need),
        info.passes,
        m2(pass_m(p, &info))
    );
    Ok(total)
}
struct Piece {
    id: String,
    remnant: bool,
    free: f64,
    shade: String,
}
fn pieces(
    p: &Project,
    group: &str,
    colour: &str,
    width: f64,
    except_lay: Option<&str>,
) -> Vec<Piece> {
    let mut out: Vec<Piece> = p
        .records
        .values()
        .filter(|r| r.status == "available")
        .filter_map(|r| {
            let Entity::Roll {
                fabric_group_id,
                colour: c,
                roll,
            } = &r.entity
            else {
                return None;
            };
            (fabric_group_id == group
                && c == colour
                && beta_marker_roll::wide_enough(roll.usable_width_mm, width)
                && inspection_passed(roll)
                && floor_opened(p, &r.id).is_empty())
            .then(|| Piece {
                id: r.id.clone(),
                remnant: p.stock.remnants.contains_key(&r.id),
                free: roll.measured_length_m - used(p, &r.id, except_lay) - ends_held(p, &r.id),
                shade: shade_key(roll),
            })
        })
        .filter(|x| x.free > EPS)
        .collect();
    out.sort_by(|a, b| {
        a.free
            .total_cmp(&b.free)
            .then(b.remnant.cmp(&a.remnant))
            .then(a.id.cmp(&b.id))
    });
    out
}
/// fix16c (C16-08): a planned lay that the order's free cloth of its colour could fill only by mixing shade
/// groups. The floor allocates one shade group per lay, so it will refuse such a lay; this says so when the plan is
/// made, with what each shade holds and the way out. `None` when one shade group holds the lay, or when the free
/// cloth is short anyway (more rolls are needed whatever the shades).
pub(crate) fn shade_split(p: &Project, lay_id: &str) -> Option<String> {
    let info = lay(p, lay_id).ok()?;
    if info.record.status != "planned" || info.passes == 0 {
        return None;
    }
    let pass_m = pass_m(p, &info);
    let pcs = pieces(p, info.group, info.colour, info.width_mm, Some(lay_id));
    let holds = |x: &Piece| ((x.free + EPS) / pass_m).floor() as u32;
    let mut shades: BTreeMap<&str, u32> = BTreeMap::new();
    for x in &pcs {
        *shades.entry(&x.shade).or_default() += holds(x);
    }
    let total: u32 = shades.values().sum();
    if shades.len() < 2 || total < info.passes || shades.values().any(|n| *n >= info.passes) {
        return None;
    }
    let (best, most) = shades.iter().max_by_key(|(_, n)| **n)?;
    let each: Vec<String> = shades
        .iter()
        .map(|(s, n)| format!("{} {n}", if s.is_empty() { "(no shade)" } else { s }))
        .collect();
    Some(format!(
        "lay {lay_id} ({}) needs {} passes, but one lay takes one shade group and no shade group of {} holds them all (passes each shade holds: {}). Shorten {lay_id} to {most} passes for shade {best} and plan the rest from another shade.",
        info.colour,
        info.passes,
        info.colour,
        each.join(", ")
    ))
}

/// Whole-pass stock for `passes` passes of `pass_m`: one shade only.
/// First choice: the smallest single piece that holds every pass (best fit).
/// Else: the shade group with the least free cloth that still holds every pass,
/// using its smallest pieces first. None when no single shade holds the lay.
fn best_fit(pcs: &[Piece], passes: u32, pass_m: f64) -> Option<(Vec<RollUse>, &'static str)> {
    let need = pass_m * f64::from(passes);
    let holds = |x: &Piece| ((x.free + EPS) / pass_m).floor() as u32;
    if let Some(x) = pcs.iter().find(|x| holds(x) >= passes) {
        return Some((
            vec![RollUse {
                roll_id: x.id.clone(),
                length_m: need,
            }],
            "single",
        ));
    }
    let mut groups: BTreeMap<&str, Vec<&Piece>> = BTreeMap::new();
    for x in pcs {
        groups.entry(&x.shade).or_default().push(x);
    }
    let mut best: Option<(f64, Vec<RollUse>)> = None;
    for list in groups.values() {
        let total: u32 = list.iter().map(|x| holds(x)).sum();
        if total < passes {
            continue;
        }
        let free: f64 = list.iter().map(|x| x.free).sum();
        if best.as_ref().is_some_and(|(f, _)| *f <= free) {
            continue;
        }
        let mut left = passes;
        let mut uses = vec![];
        for x in list {
            let n = holds(x).min(left);
            if n > 0 {
                uses.push(RollUse {
                    roll_id: x.id.clone(),
                    length_m: pass_m * f64::from(n),
                });
                left -= n;
            }
            if left == 0 {
                break;
            }
        }
        best = Some((free, uses));
    }
    best.map(|(_, u)| (u, "shade"))
}
fn pass_m(p: &Project, info: &LayInfo<'_>) -> f64 {
    let repeat = match &info.record.entity {
        Entity::Lay { marker_id, .. } => p
            .records
            .get(marker_id)
            .and_then(|m| match &m.entity {
                Entity::Marker { result, .. } => {
                    serde_json::from_value::<beta_marker_core::Job>(result["job"].clone()).ok()
                }
                _ => None,
            })
            .and_then(|j| beta_marker_core::rules::stripe_repeat_mm(&j)),
        _ => None,
    };
    let end_mm = match &info.record.entity {
        Entity::Lay { cut_plan_id, .. } => {
            p.records.get(cut_plan_id).and_then(|r| match &r.entity {
                Entity::CutPlan {
                    legacy_v2: Some(plan),
                    ..
                } => plan["options"]["end_allowance_mm"].as_f64(),
                _ => None,
            })
        }
        _ => None,
    }
    .unwrap_or(END_ALLOWANCE_MM);
    beta_marker_core::rules::pass_length_mm(repeat, info.length_m * 1000.0, end_mm) / 1000.0
}
pub fn suggest(p: &Project, lay_id: &str) -> Result<Value> {
    let info = lay(p, lay_id)?;
    let pass = pass_m(p, &info);
    let pcs = pieces(p, info.group, info.colour, info.width_mm, Some(lay_id));
    let need = pass * f64::from(info.passes);
    let holds = |x: &Piece| ((x.free + EPS) / pass).floor() as u32;
    let pick = best_fit(&pcs, info.passes, pass);
    let text = match &pick {
        Some((u, "single")) => format!(
            "Best fit: {} holds all {} passes ({} m). It is the smallest piece that fits.",
            u[0].roll_id,
            info.passes,
            m2(need)
        ),
        Some((u, _)) => format!(
            "No single piece holds this lay. Use {} pieces of one shade.",
            u.len()
        ),
        None => format!(
            "Not enough free {} {} in one shade for {} m. Plan fewer passes or receive stock.",
            info.colour,
            match &p.records[info.order_id].entity {
                Entity::Order { fabric_groups, .. } => fabric_groups
                    .iter()
                    .find(|f| f.id == info.group)
                    .map_or(info.group, |f| f.name.as_str()),
                _ => info.group,
            },
            m2(need)
        ),
    };
    Ok(json!({
        "lay_id": lay_id, "colour": info.colour, "fabric_group_id": info.group,
        "passes": info.passes, "pass_m": pass, "need_m": need, "status": info.record.status,
        "allocations": pick.as_ref().map(|(u, _)| u.clone()).unwrap_or_default(),
        "kind": pick.as_ref().map(|(_, k)| *k), "text": text,
        "pieces": pcs.iter().map(|x| json!({"roll_id":x.id,"remnant":x.remnant,"free_m":x.free,"passes":holds(x),"shade":x.shade})).collect::<Vec<_>>(),
    }))
}

// ---------- lists and tickets ----------

pub fn list(p: &Project) -> Result<Value> {
    let alloc = allocations(p);
    let mut rows = vec![];
    for r in p.records.values() {
        let Entity::Roll {
            fabric_group_id,
            colour,
            roll,
        } = &r.entity
        else {
            continue;
        };
        let lays = alloc.get(r.id.as_str()).cloned().unwrap_or_default();
        let used_m: f64 = lays.iter().map(|(_, m)| m).sum();
        let info = p.stock.remnants.get(&r.id);
        let kids: Vec<_> = children(p, &r.id)
            .iter()
            .map(|(c, _)| c.to_string())
            .collect();
        let on_table = open_issue(p, &r.id)
            .map(|m| m.lay_ids.clone())
            .unwrap_or_else(|| floor_opened(p, &r.id));
        // fix13a (C13-02, C13-23): lays count what the floor measured once it measured it,
        // and ends already received from a roll are not counted twice.
        let in_use = used(p, &r.id, None);
        let ends = ends_held(p, &r.id);
        let left = left_on_roll(p, &r.id, roll.measured_length_m);
        let failed = !inspection_passed(roll);
        let free = if r.status == "available" && !failed {
            left
        } else {
            0.0
        };
        // C12-30: the longest end that "Return an end" accepts, with the reason, by the same
        // rules as `receive`.
        let max_end = left;
        let max_end_reason = match (floor_measured(p, &r.id), ends > EPS) {
            (true, true) => "the roll length less the cloth the cutting floor measured as used and the ends already received",
            (true, false) => "the roll length less the cloth the cutting floor measured as used",
            (false, true) => "the roll length less the cloth its lays use and the ends already received",
            (false, false) => "the roll length less the cloth its lays use",
        }
        .to_string();
        let hold = info
            .filter(|_| r.status == "quarantined")
            .map(|i| hold_reason(i.shade_verified, i.inspection_verified))
            .or_else(|| (r.status == "quarantined").then(|| "On hold.".to_string()));
        rows.push(json!({
            "id": r.id, "kind": if info.is_some() {"remnant"} else {"roll"}, "status": r.status,
            "fabric_group_id": fabric_group_id, "colour": colour, "lot": roll.lot, "dye_lot": roll.dye_lot,
            "shade": roll.shade_group, "measured_m": roll.measured_length_m, "width_mm": roll.usable_width_mm,
            "allocated_m": used_m, "used_m": in_use, "ends_m": ends, "free_m": free, "lays": lays.iter().map(|(l, _)| l).collect::<Vec<_>>(),
            "on_table": on_table, "defects": roll.defects.len(), "inspection_failed": failed,
            "max_end_m": max_end, "max_end_reason": max_end_reason,
            "parent": info.map(|i| &i.parent_roll_id), "remnants": kids, "hold": hold,
            "received_at": info.and_then(|i| p.stock.movements.iter().find(|m| m.id == i.return_id).map(|m| m.at)),
            "updated_at": r.updated_at,
        }));
    }
    let mut free: BTreeMap<(String, String), (f64, u32, f64)> = BTreeMap::new();
    for row in &rows {
        let e = free
            .entry((
                row["fabric_group_id"].as_str().unwrap_or("").into(),
                row["colour"].as_str().unwrap_or("").into(),
            ))
            .or_default();
        e.0 += row["free_m"].as_f64().unwrap_or(0.0);
        if row["kind"] == "remnant" && row["status"] == "available" {
            e.1 += 1;
        }
        // Cloth on rolls that failed inspection: not free, shown apart.
        if row["inspection_failed"] == true && row["status"] == "available" {
            e.2 += row["max_end_m"].as_f64().unwrap_or(0.0);
        }
    }
    Ok(json!({
        "rows": rows,
        "free": free.into_iter().map(|((g, c), (m, n, f))| json!({"fabric_group_id":g,"colour":c,"free_m":m,"remnants":n,"failed_m":f})).collect::<Vec<_>>(),
        "movements": p.stock.movements.iter().rev().take(200).map(|m| json!({"id":m.id,"at":m.at,"user":m.user,"kind":m.kind,"roll_id":m.roll_id,"lay_ids":m.lay_ids,"length_m":m.length_m,"remnant_id":m.remnant_id,"note":m.note})).collect::<Vec<_>>(),
    }))
}
fn qr_svg(text: &str) -> Result<String> {
    use qrcode::{Color, EcLevel, QrCode};
    let qr = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M)?;
    let side = qr.width();
    let mut path = String::new();
    for y in 0..side {
        for x in 0..side {
            if qr[(x, y)] == Color::Dark {
                path.push_str(&format!("M{} {}h1v1h-1z", x + 4, y + 4));
            }
        }
    }
    let n = side + 8;
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {n} {n}\" shape-rendering=\"crispEdges\" role=\"img\" aria-label=\"QR code\"><rect width=\"{n}\" height=\"{n}\" fill=\"#fff\"/><path d=\"{path}\" fill=\"#000\"/></svg>"
    ))
}
pub fn ticket(p: &Project, roll_id: &str) -> Result<Value> {
    let (rec, group, colour, r) = roll(p, roll_id)?;
    let info = p.stock.remnants.get(roll_id);
    let free = left_on_roll(p, roll_id, r.measured_length_m);
    // Short, fixed fields: a phone camera reads it as plain text.
    let code = format!(
        "BETA-STOCK|1|{}|{}|{}|{}|{:.2}|{:.0}",
        r.id, colour, r.dye_lot, r.shade_group, r.measured_length_m, r.usable_width_mm
    );
    Ok(json!({
        "id": r.id, "kind": if info.is_some() {"remnant"} else {"roll"}, "status": rec.status,
        "fabric_group_id": group, "colour": colour, "lot": r.lot, "dye_lot": r.dye_lot, "shade": r.shade_group,
        "length_m": r.measured_length_m, "free_m": if rec.status == "available" { free.max(0.0) } else { 0.0 },
        "width_mm": r.usable_width_mm, "parent": info.map(|i| &i.parent_roll_id),
        "start_on_parent_m": info.map(|i| i.start_m),
        "shade_checked": info.map_or(rec.status != "quarantined", |i| i.shade_verified),
        "inspected": info.map_or(rec.status != "quarantined", |i| i.inspection_verified),
        "checked_by": info.and_then(|i| i.verified_by.clone()),
        "defects": r.defects.iter().map(|d| json!({"id":d.id,"along_m":d.along_m,"across_mm":d.across_mm,"length_mm":d.length_mm,"width_mm":d.width_mm,"type":d.defect_type,"points":d.points})).collect::<Vec<_>>(),
        "code": code, "qr_svg": qr_svg(&code)?,
    }))
}

// ---------- overcut ----------

/// Current approved overcut for one order cell (0 when none).
pub fn approved_overcut(p: &Project, order_id: &str, colour: &str, size: &str) -> u32 {
    p.stock
        .overcut
        .iter()
        .rev()
        .find(|a| a.order_id == order_id && a.colour == colour && a.size == size)
        .map_or(0, |a| a.quantity)
}
fn ordered(p: &Project, order_id: &str, colour: &str, size: &str) -> Option<u32> {
    let Entity::Order { quantities, .. } = &p.records.get(order_id)?.entity else {
        return None;
    };
    quantities
        .iter()
        .find(|q| q.colour == colour && q.size == size)
        .map(|q| q.quantity)
}
/// fix13a (C13-20): most garments one approval may add: 25 % of the order rounded down,
/// and at least 1 garment (so 1 of 1-7 ordered, 2 of 8-11, 25 of 100).
pub fn overcut_limit(ordered: u32) -> u32 {
    ((f64::from(ordered) * OVERCUT_LIMIT + 1e-9).floor() as u32).max(1)
}
/// The limit before fix13a (rounded up). Approvals saved under it stay readable.
fn saved_overcut_limit(ordered: u32) -> u32 {
    ((f64::from(ordered) * OVERCUT_LIMIT).ceil() as u32).max(1)
}
// The command fields of approve_overcut, passed through unchanged.
#[allow(clippy::too_many_arguments)]
pub fn approve(
    mut p: Project,
    id: String,
    order_id: String,
    colour: String,
    size: String,
    quantity: u32,
    reason: String,
    by: &str,
    user: &str,
    now: u64,
) -> Result<Response> {
    label_ok(&id, "action ID")?;
    // int13 (C13-19): the log names a person, never "local". Without a signed-in user the
    // approver types a name; a server user is named by the sign-in.
    let by = by.trim();
    ensure!(
        by.chars().count() <= 80,
        "Enter the approver name with at most 80 characters."
    );
    ensure!(
        !by.is_empty() || (user != "local" && !user.trim().is_empty()),
        "Write the name of the person who approves this overcut."
    );
    if let Some(a) = p.stock.overcut.iter().find(|a| a.id == id) {
        ensure!(
            a.order_id == order_id
                && a.colour == colour
                && a.size == size
                && a.quantity == quantity
                && a.reason == reason,
            "This approval was already saved with other details. Reload and try again."
        );
        return Ok(Response {
            project: p,
            data: json!({"id":id,"replay":true}),
        });
    }
    let order = record(&p, &order_id, "order", "Order")?;
    let Entity::Order { po_number, .. } = &order.entity else {
        unreachable!()
    };
    let po = po_number.clone();
    let n = ordered(&p, &order_id, &colour, &size).with_context(|| {
        format!("Order {po} has no {colour} {size}. Add that order cell before planning it.")
    })?;
    ensure!(
        reason.trim().chars().count() >= 3 && reason.len() <= 300,
        "Write why the overcut is needed (3 to 300 characters)."
    );
    let limit = overcut_limit(n);
    ensure!(
        quantity <= limit,
        "Overcut is limited to {limit} garment{} for {colour} {size}: {}% of {n} ordered, rounded down, and at least 1. Change the order quantity instead.",
        if limit == 1 { "" } else { "s" },
        (OVERCUT_LIMIT * 100.0) as u32
    );
    let planned = planned_cell(&p, &order_id, &colour, &size)?;
    let over = planned.saturating_sub(u64::from(n));
    ensure!(
        u64::from(quantity) >= over,
        "{over} garments above the order are already planned for {colour} {size}. The approval cannot be less than {over}: cancel or shorten the lays first (order screen, Lays)."
    );
    p.stock.overcut.push(OvercutApproval {
        id: id.clone(),
        order_id: order_id.clone(),
        colour: colour.clone(),
        size: size.clone(),
        quantity,
        reason: reason.trim().into(),
        user: user.into(),
        at: now,
        by: by.into(),
    });
    p.audit.push(History::new(
        now,
        user,
        format!("stock:overcut:{order_id}:{colour}:{size}:{quantity}"),
    ));
    commit(
        p,
        json!({"id":id,"order_id":order_id,"colour":colour,"size":size,"quantity":quantity,"allowed":n + quantity}),
    )
}
fn planned_cell(p: &Project, order_id: &str, colour: &str, size: &str) -> Result<u64> {
    let rows = crate::progress(p, order_id)?;
    Ok(rows
        .as_array()
        .context("Invalid progress. Reopen the order; if this repeats, open the unchanged project backup.")?
        .iter()
        .find(|r| r["colour"] == colour && r["size"] == size)
        .and_then(|r| r["planned"].as_u64())
        .unwrap_or(0))
}

// ---------- reconcile ----------

pub fn reconcile(p: &Project, order_id: &str) -> Result<Value> {
    let order = record(p, order_id, "order", "Order")?;
    let Entity::Order { po_number, .. } = &order.entity else {
        unreachable!()
    };
    let rows = crate::progress(p, order_id)?;
    let mut out = vec![];
    let mut colours: BTreeMap<String, [u64; 9]> = BTreeMap::new();
    let mut problems = vec![];
    for r in rows.as_array().context(
        "Invalid progress. Reopen the order; if this repeats, open the unchanged project backup.",
    )? {
        let colour = r["colour"].as_str().unwrap_or("");
        let size = r["size"].as_str().unwrap_or("");
        let g = |k: &str| r[k].as_u64().unwrap_or(0);
        let (o, pl, sp, cu, is) = (
            g("ordered"),
            g("planned"),
            g("spread"),
            g("cut"),
            g("issued"),
        );
        let ap = u64::from(approved_overcut(p, order_id, colour, size));
        let allowed = o + ap;
        let over_planned = pl.saturating_sub(o);
        let over_cut = cu.saturating_sub(o);
        let status = if pl > allowed || cu > allowed {
            problems.push(format!(
                "{colour} {size}: {} planned and {cu} cut, but only {allowed} allowed ({o} ordered + {ap} approved overcut).",
                pl
            ));
            "over"
        } else if pl < o {
            "short"
        } else {
            "ok"
        };
        let c = colours.entry(colour.into()).or_default();
        for (i, v) in [o, ap, allowed, pl, sp, cu, is, over_planned, over_cut]
            .into_iter()
            .enumerate()
        {
            c[i] += v;
        }
        out.push(json!({"colour":colour,"size":size,"ordered":o,"approved_overcut":ap,"allowed":allowed,
            "planned":pl,"spread":sp,"cut":cu,"issued":is,"overcut_planned":over_planned,"overcut_cut":over_cut,
            "not_planned":o.saturating_sub(pl),"status":status}));
    }
    let keys = [
        "ordered",
        "approved_overcut",
        "allowed",
        "planned",
        "spread",
        "cut",
        "issued",
        "overcut_planned",
        "overcut_cut",
    ];
    let mut total = [0_u64; 9];
    let colour_rows: Vec<Value> = colours
        .iter()
        .map(|(c, v)| {
            let mut row = serde_json::Map::new();
            row.insert("colour".into(), json!(c));
            for (i, k) in keys.iter().enumerate() {
                row.insert((*k).into(), json!(v[i]));
                total[i] += v[i];
            }
            Value::Object(row)
        })
        .collect();
    let totals: serde_json::Map<String, Value> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| ((*k).to_string(), json!(total[i])))
        .collect();
    // fix13a (C13-10): a lay spread short is a problem until the missing garments are planned.
    for (lay_id, planned, spread) in crate::engine::short_spreads(p) {
        let Some(Entity::Lay {
            marker_id, colour, ..
        }) = p.records.get(&lay_id).map(|r| &r.entity)
        else {
            continue;
        };
        let Ok(info) = lay(p, &lay_id) else { continue };
        if info.order_id != order_id {
            continue;
        }
        let _ = marker_id;
        let missing = planned - spread;
        let sizes: Vec<String> = crate::engine::sizes_in_order(info.ratio)
            .into_iter()
            .map(|(s, q)| format!("{} {s}", q * missing))
            .collect();
        problems.push(format!(
            "Lay {lay_id} was spread with {spread} of {planned} passes: {colour} {} short. Plan the missing garments.",
            sizes.join(", ")
        ));
    }
    let approvals: Vec<_> = p
        .stock
        .overcut
        .iter()
        .filter(|a| a.order_id == order_id)
        .collect();
    Ok(
        json!({"order_id":order_id,"po":po_number,"rows":out,"colours":colour_rows,"totals":totals,
        "approvals":approvals,"ok":problems.is_empty(),"problems":problems}),
    )
}

// ---------- multi-colour plans ----------

struct MarkerUse {
    id: String,
    name: String,
    ratio: Ratio,
    length_m: f64,
    efficiency: f64,
    layout: Value,
    job: beta_marker_core::Job,
}
fn source_markers(
    p: &Project,
    order_id: &str,
    group: &FabricGroup,
    ids: &[String],
) -> Result<Vec<MarkerUse>> {
    ensure!(
        !ids.is_empty() && ids.len() <= MAX_PLAN_MARKERS,
        "Choose one to {MAX_PLAN_MARKERS} approved markers."
    );
    let style = match &record(p, order_id, "order", "Order")?.entity {
        Entity::Order { style_id, .. } => style_id.clone(),
        _ => unreachable!(),
    };
    let mut out: Vec<MarkerUse> = vec![];
    let mut base: Option<String> = None;
    for id in ids {
        let m = record(p, id, "marker", "Marker")?;
        let Entity::Marker {
            name,
            marker_order_id,
            result,
            length_m,
            efficiency,
            ..
        } = &m.entity
        else {
            unreachable!()
        };
        ensure!(
            ["approved", "plotted", "cut"].contains(&m.status.as_str()),
            "Marker {name} is {}. Approve it before planning.",
            m.status
        );
        // fix14a (C14-39): name the stale marker, and say what to do.
        if let Some(s) = p.stale.get(&m.id) {
            anyhow::bail!(
                "Marker {name} is stale: {} Leave it out of the plan, or make it again from the current pattern.",
                s.reason
            );
        }
        let Entity::MarkerOrder {
            order_id: source_order,
            size_ratio,
            width_mm,
            lay_type,
            ..
        } = &record(p, marker_order_id, "marker_order", "Marker order")?.entity
        else {
            unreachable!()
        };
        let source_style = match &record(p, source_order, "order", "Order")?.entity {
            Entity::Order { style_id, .. } => style_id,
            _ => unreachable!(),
        };
        ensure!(
            *source_style == style,
            "Marker {name} belongs to another style. Use markers of this order's style."
        );
        ensure!(
            *lay_type == group.lay_type && *width_mm <= group.width_mm + EPS,
            "Marker {name} needs {:?} fabric {} mm wide; fabric {} is {:?}, {} mm. Choose the matching fabric and lay setting, or make a new marker.",
            lay_type,
            width_mm,
            group.name,
            group.lay_type,
            group.width_mm
        );
        let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone())
            .context("Marker has no saved job. Save its nested layout first.")?;
        let mut key = job.clone();
        key.order = None;
        let key = serde_json::to_string(&key)?;
        if let Some(b) = &base {
            ensure!(
                *b == key,
                "Markers come from different pattern or fabric settings. Choose markers of one pattern version."
            );
        }
        base = Some(key);
        ensure!(
            !out.iter().any(|x| x.id == *id),
            "Marker {name} is chosen twice. Remove the duplicate marker from the plan."
        );
        out.push(MarkerUse {
            id: id.clone(),
            name: name.clone(),
            ratio: size_ratio.clone(),
            length_m: *length_m,
            efficiency: *efficiency,
            layout: result["result"].clone(),
            job,
        });
    }
    Ok(out)
}
/// Passes per marker: most garments up to the order first, then least fabric,
/// then fewest passes. Never more than `cap` per size.
pub(crate) fn solve(
    need: &[u64],
    cap: &[u64],
    ratios: &[Vec<u64>],
    lens: &[f64],
) -> Result<Vec<u64>> {
    let m = ratios.len();
    let sizes = need.len();
    let mut best: Option<(u64, f64, u64, Vec<u64>)> = None;
    let mut nodes = 0_u64;
    let mut x = vec![0_u64; m];
    fn ub(r: &[u64], rc: &[u64]) -> u64 {
        r.iter()
            .zip(rc)
            .filter(|(r, _)| **r > 0)
            .map(|(r, c)| c / r)
            .min()
            .unwrap_or(0)
    }
    #[allow(clippy::too_many_arguments)]
    fn go(
        j: usize,
        planned: &mut Vec<u64>,
        x: &mut Vec<u64>,
        need: &[u64],
        cap: &[u64],
        ratios: &[Vec<u64>],
        lens: &[f64],
        best: &mut Option<(u64, f64, u64, Vec<u64>)>,
        nodes: &mut u64,
    ) -> Result<()> {
        *nodes += 1;
        ensure!(
            *nodes <= 3_000_000,
            "Too many marker combinations. Choose up to three markers, or plan the colours one at a time."
        );
        let m = ratios.len();
        let rc: Vec<u64> = cap.iter().zip(planned.iter()).map(|(c, p)| c - p).collect();
        let hi = ub(&ratios[j], &rc);
        let range: Vec<u64> = if j + 1 == m {
            // Last marker: the fewest passes that reach the most garments.
            let want = ratios[j]
                .iter()
                .zip(need.iter().zip(planned.iter()))
                .filter(|(r, _)| **r > 0)
                .map(|(r, (n, p))| n.saturating_sub(*p).div_ceil(*r))
                .max()
                .unwrap_or(0);
            vec![want.min(hi)]
        } else {
            (0..=hi).collect()
        };
        for v in range {
            x[j] = v;
            for (s, r) in ratios[j].iter().enumerate() {
                planned[s] += r * v;
            }
            if j + 1 == m {
                let cover: u64 = planned.iter().zip(need).map(|(p, n)| *p.min(n)).sum();
                let fabric: f64 = x.iter().zip(lens).map(|(x, l)| *x as f64 * l).sum();
                let passes: u64 = x.iter().sum();
                let better = match best {
                    None => true,
                    Some((c, f, n, _)) => {
                        cover > *c
                            || (cover == *c
                                && (fabric < *f - 1e-9
                                    || ((fabric - *f).abs() <= 1e-9 && passes < *n)))
                    }
                };
                if better {
                    *best = Some((cover, fabric, passes, x.clone()));
                }
            } else {
                go(j + 1, planned, x, need, cap, ratios, lens, best, nodes)?;
            }
            for (s, r) in ratios[j].iter().enumerate() {
                planned[s] -= r * v;
            }
        }
        Ok(())
    }
    let mut planned = vec![0_u64; sizes];
    go(
        0,
        &mut planned,
        &mut x,
        need,
        cap,
        ratios,
        lens,
        &mut best,
        &mut nodes,
    )?;
    Ok(best.map(|b| b.3).unwrap_or_else(|| vec![0; m]))
}
/// fix13a (C13-07): the same choice as `solve` (most garments up to the order, then least
/// fabric, then fewest passes) for four to eight markers: a depth-first search that tries
/// the most passes first and stops a branch that cannot beat the best plan found.
pub(crate) fn solve_many(need: &[u64], cap: &[u64], ratios: &[Vec<u64>], lens: &[f64]) -> Vec<u64> {
    struct S<'a> {
        need: &'a [u64],
        cap: &'a [u64],
        ratios: &'a [Vec<u64>],
        lens: &'a [f64],
        /// Least fabric per garment among markers j.. (a lower bound for the rest).
        per_garment: Vec<f64>,
        /// Sizes markers j.. can still add.
        reach: Vec<Vec<bool>>,
        best: Option<(u64, f64, u64, Vec<u64>)>,
        x: Vec<u64>,
        nodes: u64,
    }
    impl S<'_> {
        fn go(&mut self, j: usize, planned: &mut [u64], fabric: f64, passes: u64) {
            self.nodes += 1;
            if self.nodes > 2_000_000 {
                return;
            }
            let m = self.ratios.len();
            let cover: u64 = planned.iter().zip(self.need).map(|(p, n)| *p.min(n)).sum();
            if j == m {
                let better = match &self.best {
                    None => true,
                    Some((c, f, n, _)) => {
                        cover > *c
                            || (cover == *c
                                && (fabric < *f - 1e-9
                                    || ((fabric - *f).abs() <= 1e-9 && passes < *n)))
                    }
                };
                if better {
                    self.best = Some((cover, fabric, passes, self.x.clone()));
                }
                return;
            }
            // Bound: every size the rest can reach is covered at the cheapest fabric per garment.
            let missing: u64 = planned
                .iter()
                .zip(self.need)
                .enumerate()
                .filter(|(s, _)| self.reach[j][*s])
                .map(|(_, (p, n))| n.saturating_sub(*p))
                .sum();
            let cover_ub = cover + missing;
            let fabric_lb = fabric + missing as f64 * self.per_garment[j];
            if let Some((c, f, _, _)) = &self.best
                && (cover_ub < *c || (cover_ub == *c && fabric_lb > *f + 1e-9))
            {
                return;
            }
            let room: Vec<u64> = self
                .cap
                .iter()
                .zip(planned.iter())
                .map(|(c, p)| c - p)
                .collect();
            let hi = self.ratios[j]
                .iter()
                .zip(&room)
                .filter(|(r, _)| **r > 0)
                .map(|(r, c)| c / r)
                .min()
                .unwrap_or(0);
            // Passes that still add a needed garment; more only cut extra.
            let useful = self.ratios[j]
                .iter()
                .zip(self.need.iter().zip(planned.iter()))
                .filter(|(r, _)| **r > 0)
                .map(|(r, (n, p))| n.saturating_sub(*p).div_ceil(*r))
                .max()
                .unwrap_or(0)
                .min(hi);
            for v in (0..=useful).rev() {
                self.x[j] = v;
                for (s, r) in self.ratios[j].iter().enumerate() {
                    planned[s] += r * v;
                }
                self.go(j + 1, planned, fabric + v as f64 * self.lens[j], passes + v);
                for (s, r) in self.ratios[j].iter().enumerate() {
                    planned[s] -= r * v;
                }
            }
            self.x[j] = 0;
        }
    }
    let m = ratios.len();
    let mut per_garment = vec![f64::INFINITY; m + 1];
    let mut reach = vec![vec![false; need.len()]; m + 1];
    for j in (0..m).rev() {
        let garments: u64 = ratios[j].iter().sum();
        let own = if garments > 0 {
            lens[j] / garments as f64
        } else {
            f64::INFINITY
        };
        per_garment[j] = per_garment[j + 1].min(own);
        reach[j] = reach[j + 1]
            .iter()
            .zip(&ratios[j])
            .map(|(a, r)| *a || *r > 0)
            .collect();
    }
    let per_garment: Vec<f64> = per_garment
        .into_iter()
        .map(|v| if v.is_finite() { v } else { 0.0 })
        .collect();
    let mut s = S {
        need,
        cap,
        ratios,
        lens,
        per_garment,
        reach,
        best: None,
        x: vec![0; m],
        nodes: 0,
    };
    let mut planned = vec![0_u64; need.len()];
    s.go(0, &mut planned, 0.0, 0);
    s.best.map(|b| b.3).unwrap_or_else(|| vec![0; m])
}
fn slug(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let t = t.trim_matches('-').to_string();
    if t.is_empty() { "colour".into() } else { t }
}
pub fn plan_colours(p: Project, input: PlanColoursInput, user: &str, now: u64) -> Result<Response> {
    label_ok(&input.id, "plan ID")?;
    let mut stored = input.clone();
    stored.dry_run = false;
    let request = serde_json::to_value(&stored)?;
    if let Some(old) = p.stock.plans.get(&input.id) {
        ensure!(
            same(&old["request"], &request),
            "Plan {} is already saved with other choices. Start a new plan.",
            input.id
        );
        let mut data = old["result"].clone();
        data["replay"] = json!(true);
        return Ok(Response { project: p, data });
    }
    let original = p.clone();
    let mut p = p;
    // fix16a (C16-01): a closed order gets no new cut plan.
    let order_record = record(&p, &input.order_id, "order", "Order")?;
    if let Entity::Order { po_number, .. } = &order_record.entity
        && crate::corrections::CLOSED_ORDER.contains(&order_record.status.as_str())
    {
        bail!(
            "Order {po_number} is {}, so it gets no new cut plan. Change the order status first if more garments are needed.",
            order_record.status
        );
    }
    let (po, sizes_all, colours_all, group, main) = match &record(
        &p,
        &input.order_id,
        "order",
        "Order",
    )?
    .entity
    {
        Entity::Order {
            po_number,
            quantities,
            fabric_groups,
            ..
        } => {
            let mut sizes = vec![];
            let mut colours = vec![];
            for q in quantities {
                if !sizes.contains(&q.size) {
                    sizes.push(q.size.clone());
                }
                if !colours.contains(&q.colour) {
                    colours.push(q.colour.clone());
                }
            }
            let g = fabric_groups
                    .iter()
                    .find(|f| f.id == input.fabric_group_id)
                    .with_context(|| {
                        format!(
                            "Order {po_number} has no fabric group {}. Add the fabric on the order screen before planning it.",
                            input.fabric_group_id
                        )
                    })?
                    .clone();
            let main = crate::guard::main_fabric(&p, &input.order_id)
                .or_else(|| fabric_groups.first().map(|f| f.id.as_str()))
                == Some(g.id.as_str());
            (po_number.clone(), sizes, colours, g, main)
        }
        _ => unreachable!(),
    };
    let layers = group.lay_type.layers();
    ensure!(
        input.max_plies >= layers && input.max_plies <= 10_000,
        "Enter the most plies in one lay (at least {layers})."
    );
    let max_passes = u64::from(input.max_plies / layers);
    let markers = source_markers(&p, &input.order_id, &group, &input.marker_ids)?;
    // fix13a (C13-07): the same end allowance as Make cut plan, added at both ends of every pass.
    let end_mm = input.end_allowance_mm.unwrap_or(END_ALLOWANCE_MM);
    ensure!(
        end_mm.is_finite() && (0.0..=1000.0).contains(&end_mm),
        "Enter an end allowance from 0 to 1000 mm."
    );
    let colours: Vec<String> = if input.colours.is_empty() {
        colours_all.clone()
    } else {
        for c in &input.colours {
            ensure!(
                colours_all.contains(c),
                "Order {po} has no colour {c}. Add the colour to the order before planning it."
            );
        }
        input.colours.clone()
    };
    ensure!(!colours.is_empty(), "Choose at least one colour.");
    for c in input.passes.keys() {
        ensure!(
            colours.contains(c),
            "Passes are given for {c}, which is not being planned. Select that colour or remove its passes."
        );
    }
    for m in &markers {
        for s in m.ratio.keys() {
            ensure!(
                sizes_all.contains(s),
                "Marker {} has size {s}, which order {po} does not have. Add the size to the order or choose a matching marker.",
                m.name
            );
        }
    }
    let ratios: Vec<Vec<u64>> = markers
        .iter()
        .map(|m| {
            sizes_all
                .iter()
                .map(|s| u64::from(*m.ratio.get(s).unwrap_or(&0)))
                .collect()
        })
        .collect();
    // Fabric of one pass: the marker plus the end allowance at both ends, in whole stripe repeats on striped fabric
    // (one rule with Make cut plan, the lay sheet and the floor: C16-03).
    let pass_of = |m: &MarkerUse| {
        beta_marker_core::rules::pass_length_mm(
            beta_marker_core::rules::stripe_repeat_mm(&m.job),
            m.length_m * 1000.0,
            end_mm,
        ) / 1000.0
    };
    let pass_lens: Vec<f64> = markers.iter().map(pass_of).collect();
    // Garments already in lays of this order and fabric group, per colour and size.
    let mut before: BTreeMap<(String, String), u64> = BTreeMap::new();
    for r in p.records.values() {
        if let Entity::Lay { .. } = &r.entity {
            let info = lay(&p, &r.id)?;
            if info.order_id == input.order_id && info.group == group.id {
                // fix13a (C13-10): a lay spread short counts the passes really spread.
                let passes = crate::engine::planned_passes(&p, &r.id, &r.status, info.passes);
                for (s, q) in info.ratio {
                    *before.entry((info.colour.into(), s.clone())).or_default() +=
                        u64::from(*q) * u64::from(passes);
                }
            }
        }
    }
    let mut results = vec![];
    let mut changed = false;
    let mut problems = vec![];
    for (ci, colour) in colours.iter().enumerate() {
        let mut need = vec![];
        let mut cap = vec![];
        let mut rows = vec![];
        for s in &sizes_all {
            let o = u64::from(ordered(&p, &input.order_id, colour, s).unwrap_or(0));
            let ap = u64::from(approved_overcut(&p, &input.order_id, colour, s));
            let b = *before.get(&(colour.clone(), s.clone())).unwrap_or(&0);
            need.push(o.saturating_sub(b));
            cap.push((o + ap).saturating_sub(b));
            rows.push((s.clone(), o, ap, b));
        }
        let x: Vec<u64> = if let Some(fixed) = input.passes.get(colour) {
            for k in fixed.keys() {
                ensure!(
                    markers.iter().any(|m| &m.id == k),
                    "Passes are given for marker {k}, which is not chosen. Select the marker or remove its passes."
                );
            }
            let x: Vec<u64> = markers
                .iter()
                .map(|m| u64::from(*fixed.get(&m.id).unwrap_or(&0)))
                .collect();
            for (si, (s, o, ap, b)) in rows.iter().enumerate() {
                let n: u64 = ratios.iter().zip(&x).map(|(r, x)| r[si] * x).sum();
                if n > cap[si] {
                    bail!(
                        "{colour} {s}: these passes cut {n}, but only {} more are allowed ({o} ordered, {ap} overcut approved, {b} already planned). Approve {} more overcut or use fewer passes.",
                        cap[si],
                        n - cap[si]
                    );
                }
            }
            x
        } else if markers.len() <= 3 {
            solve(&need, &cap, &ratios, &pass_lens)?
        } else {
            // fix13a (C13-07): every approved marker of the style can take part.
            solve_many(&need, &cap, &ratios, &pass_lens)
        };
        let added: Vec<u64> = (0..sizes_all.len())
            .map(|si| ratios.iter().zip(&x).map(|(r, x)| r[si] * x).sum())
            .collect();
        let mut lays_out = vec![];
        let mut stock_short = 0.0;
        let mut allocated_m = 0.0;
        let free_before: f64 = pieces(&p, &group.id, colour, 0.0, None)
            .iter()
            .map(|x| x.free)
            .sum();
        let plan_id = format!("{}-{}", input.id, slug(colour));
        if x.iter().any(|v| *v > 0) {
            let mut v2 = vec![];
            for (mi, m) in markers.iter().enumerate() {
                if x[mi] == 0 {
                    continue;
                }
                let count = x[mi].div_ceil(max_passes);
                for k in 0..count {
                    let passes = x[mi] / count + u64::from(k < x[mi] % count);
                    v2.push(json!({"ratio":m.ratio,"plies":passes * u64::from(layers),"passes":passes,
                        "marker_length_mm":m.length_m * 1000.0,"efficiency":m.efficiency,
                        "fabric_m":pass_of(m) * passes as f64,"result":m.layout,"marker_id":m.id,"marker_name":m.name}));
                }
            }
            let plan = json!({"format":"beta-marker.cutplan/v2","order_name":format!("{po} {colour}"),"lays":v2,
                "options":{"end_allowance_mm":end_mm,"stripe_repeat_mm":beta_marker_core::rules::stripe_repeat_mm(&markers[0].job)},
                "source":{"multi_colour_plan":input.id,"colour":colour,"markers":input.marker_ids}});
            let mut job = markers[0].job.clone();
            job.order = None;
            p = crate::production::plan(
                p,
                crate::production::PlanSave {
                    id: plan_id.clone(),
                    order_id: input.order_id.clone(),
                    group: group.id.clone(),
                    colour: colour.clone(),
                    job,
                    plan,
                    keep_reason: String::new(),
                },
                user,
                now,
            )?
            .project;
            changed = true;
            let lay_ids = crate::production::plan_lays(&p, &plan_id);
            for (li, lid) in lay_ids.iter().enumerate() {
                let (passes, pass_m, width_mm, marker_name) = {
                    let info = lay(&p, lid)?;
                    let name = markers
                        .iter()
                        .find(|m| m.ratio == *info.ratio)
                        .map(|m| m.name.clone())
                        .unwrap_or_default();
                    (info.passes, info.length_m, info.width_mm, name)
                };
                // Each pass takes the marker plus the end allowance at both ends (whole repeats on stripes).
                let pass_m = beta_marker_core::rules::pass_length_mm(
                    beta_marker_core::rules::stripe_repeat_mm(&markers[0].job),
                    pass_m * 1000.0,
                    end_mm,
                ) / 1000.0;
                let need_m = pass_m * f64::from(passes);
                let mut uses = vec![];
                if input.use_stock {
                    let pcs = pieces(&p, &group.id, colour, width_mm, Some(lid));
                    if let Some((u, _)) = best_fit(&pcs, passes, pass_m) {
                        check_allocation(&p, lid, &u)?;
                        let mut e = p.records[lid].entity.clone();
                        if let Entity::Lay { assigned_rolls, .. } = &mut e {
                            *assigned_rolls = u.clone();
                        }
                        write(&mut p, lid, "planned", e, user, now, "allocate")?;
                        let total: f64 = u.iter().map(|a| a.length_m).sum();
                        allocated_m += total;
                        movement(
                            &mut p,
                            &format!("{}:alloc:{ci}:{li}", input.id),
                            MovementKind::Allocate,
                            &u[0].roll_id,
                            vec![lid.clone()],
                            total,
                            None,
                            "multi-colour plan",
                            json!({"op":"plan_colours","plan":input.id,"lay_id":lid}),
                            user,
                            now,
                        );
                        uses = u;
                    } else {
                        stock_short += need_m;
                    }
                }
                lays_out.push(json!({"id":lid,"marker":marker_name,"passes":passes,"plies":passes * layers,
                    "length_m":pass_m,"fabric_m":need_m,"rolls":uses,"stock_short_m":if uses.is_empty() && input.use_stock {need_m} else {0.0}}));
            }
        }
        let size_rows: Vec<Value> = rows
            .iter()
            .enumerate()
            .map(|(si, (s, o, ap, b))| {
                let total = b + added[si];
                json!({"size":s,"ordered":o,"approved_overcut":ap,"planned_before":b,"planned_now":added[si],
                    "planned":total,"short":o.saturating_sub(total),"over":total.saturating_sub(*o)})
            })
            .collect();
        let sum = |k: &str| {
            size_rows
                .iter()
                .map(|r| r[k].as_u64().unwrap_or(0))
                .sum::<u64>()
        };
        let short = sum("short");
        if short > 0 {
            let which: Vec<String> = size_rows
                .iter()
                .filter(|r| r["short"].as_u64().unwrap_or(0) > 0)
                .map(|r| format!("{} {}", r["size"].as_str().unwrap_or(""), r["short"]))
                .collect();
            problems.push(format!(
                "{colour}: {short} garments still need a lay ({}). Plan all colours uses the approved markers only: make a cut plan for this colour (it nests new size ratios), or approve overcut.",
                which.join(", ")
            ));
        }
        if stock_short > EPS {
            problems.push(format!(
                "{colour}: no single shade has enough free cloth for {} m of lays. Receive stock or split the lay.",
                m2(stock_short)
            ));
        }
        let fabric: f64 = lays_out
            .iter()
            .map(|l| l["fabric_m"].as_f64().unwrap_or(0.0))
            .sum();
        results.push(json!({"colour":colour,"plan_id":if added.iter().any(|v| *v > 0) {json!(plan_id)} else {Value::Null},
            "ordered":sum("ordered"),"approved_overcut":sum("approved_overcut"),"planned_before":sum("planned_before"),
            "planned_now":sum("planned_now"),"planned":sum("planned"),"short":short,"over":sum("over"),
            "lays":lays_out,"fabric_m":fabric,"allocated_m":allocated_m,"stock_short_m":stock_short,
            "free_before_m":free_before,"sizes":size_rows}));
    }
    let keys = [
        "ordered",
        "approved_overcut",
        "planned_before",
        "planned_now",
        "planned",
        "short",
        "over",
    ];
    let mut totals = serde_json::Map::new();
    for k in keys {
        totals.insert(
            k.into(),
            json!(
                results
                    .iter()
                    .map(|r| r[k].as_u64().unwrap_or(0))
                    .sum::<u64>()
            ),
        );
    }
    for k in ["fabric_m", "allocated_m", "stock_short_m"] {
        totals.insert(
            k.into(),
            json!(
                results
                    .iter()
                    .map(|r| r[k].as_f64().unwrap_or(0.0))
                    .sum::<f64>()
            ),
        );
    }
    totals.insert(
        "lays".into(),
        json!(
            results
                .iter()
                .map(|r| r["lays"].as_array().map_or(0, Vec::len))
                .sum::<usize>()
        ),
    );
    let data = json!({"id":input.id,"order_id":input.order_id,"po":po,"fabric_group_id":group.id,"main_fabric":main,
        "colours":results,"totals":totals,"problems":problems,"saved":changed && !input.dry_run,"dry_run":input.dry_run,
        "markers":markers.iter().map(|m| json!({"id":m.id,"name":m.name,"ratio":m.ratio,"length_m":m.length_m})).collect::<Vec<_>>()});
    if input.dry_run || !changed {
        crate::validate(&p)?;
        return Ok(Response {
            project: original,
            data,
        });
    }
    p.stock.plans.insert(
        input.id.clone(),
        json!({"request":request,"result":data,"user":user,"at":now}),
    );
    p.audit.push(History::new(
        now,
        user,
        format!("stock:plan_colours:{}", input.id),
    ));
    commit(p, data)
}

// ---------- validation ----------

/// Ledger rules. Called from `validate` for every command and every opened file.
pub fn validate(p: &Project) -> Result<()> {
    let s = &p.stock;
    let mut ids = BTreeSet::new();
    for m in &s.movements {
        ensure!(
            !m.id.trim().is_empty() && ids.insert(&m.id),
            "Stock movement IDs must be unique: {}",
            m.id
        );
        ensure!(
            m.length_m.is_finite() && m.length_m >= 0.0,
            "Invalid stock movement length: {}",
            m.id
        );
        if m.kind != MovementKind::Allocate {
            roll(p, &m.roll_id).with_context(|| format!("Stock movement {} has no roll", m.id))?;
        }
    }
    let mut kids: BTreeMap<&str, f64> = BTreeMap::new();
    for (id, r) in &s.remnants {
        let (rec, group, colour, roll_) = roll(p, id)?;
        let (parent, pg, pc, _) = roll(p, &r.parent_roll_id)?;
        ensure!(
            id != &r.parent_roll_id,
            "A remnant cannot be its own parent: {id}"
        );
        // fix13a (C13-02): a roll the floor measured stays open while cloth is left on it.
        ensure!(
            parent.status == "consumed" || floor_measured(p, &r.parent_roll_id),
            "Roll {} was returned as remnant {id}; it must stay closed.",
            r.parent_roll_id
        );
        ensure!(
            group == pg && colour == pc,
            "Remnant {id} must keep its parent's fabric and colour"
        );
        ensure!(
            r.length_m.is_finite()
                && r.length_m >= MIN_REMNANT_M
                && roll_.measured_length_m <= r.length_m + EPS,
            "Remnant {id} cannot hold more cloth than was received ({} m)",
            m2(r.length_m)
        );
        let checked = r.shade_verified && r.inspection_verified;
        ensure!(
            checked || ["quarantined", "consumed"].contains(&rec.status.as_str()),
            "Remnant {id} is not checked for shade and inspection. It must stay on hold."
        );
        ensure!(
            r.shade_verified || roll_.shade_group == UNCHECKED_SHADE,
            "Remnant {id} cannot carry a shade group before its shade is checked."
        );
        *kids.entry(r.parent_roll_id.as_str()).or_default() += r.length_m;
    }
    for (parent, held) in kids {
        let (_, _, _, r) = roll(p, parent)?;
        let in_lays = used(p, parent, None);
        ensure!(
            in_lays + held <= r.measured_length_m + EPS,
            "Cloth on roll {parent} is counted twice: lays use {} m and remnants hold {} m of {} m.",
            m2(in_lays),
            m2(held),
            m2(r.measured_length_m)
        );
    }
    let mut seen = BTreeSet::new();
    for a in &s.overcut {
        ensure!(
            seen.insert(&a.id),
            "Overcut approval IDs must be unique: {}",
            a.id
        );
        let n = ordered(p, &a.order_id, &a.colour, &a.size)
            .with_context(|| format!("Overcut approval {} names a missing order cell", a.id))?;
        ensure!(
            !a.user.trim().is_empty()
                && !a.reason.trim().is_empty()
                && a.quantity <= saved_overcut_limit(n),
            "Invalid overcut approval {}",
            a.id
        );
    }
    for r in p.records.values() {
        if matches!(r.entity, Entity::Roll { .. }) && open_issue(p, &r.id).is_some() {
            ensure!(
                ["reserved", "consumed"].contains(&r.status.as_str()),
                "Roll {} is on the cutting table; it cannot be {}. Record its actual use and return its end on the floor first.",
                r.id,
                r.status
            );
        }
    }
    Ok(())
}
