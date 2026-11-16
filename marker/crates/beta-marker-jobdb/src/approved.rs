//! The order's approved markers for the cut planner (C11-65).
//!
//! The cut plan screen shows the order's approved marker as "In use". The planner must
//! offer that marker as a candidate, and a plan that needs more fabric than the approved
//! markers alone is not saved without a stated reason.
use crate::*;
use anyhow::Result;
use serde::Serialize;
use serde_json::{Value, json};

/// One approved marker of an order and fabric group, ready for `PlanRequest.markers`.
#[derive(Debug, Clone, Serialize)]
pub struct ApprovedMarker {
    pub id: String,
    pub name: String,
    pub ratio: Ratio,
    pub garments: u32,
    pub length_m: f64,
    pub efficiency: f64,
    pub width_mm: f64,
    /// The checked layout (`MarkerResult`).
    pub result: Value,
    /// Always true: the planner treats it as the order's approved marker.
    pub approved: bool,
    /// fix14a (C14-41): the PO of another order of the same style this marker was approved
    /// for. Planning with it saves an approved copy for this order (audited).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_order: Option<String>,
}

fn layout(result: &Value) -> &Value {
    if result.get("placements").is_some() {
        result
    } else {
        result.get("result").unwrap_or(&Value::Null)
    }
}

/// Approved, plotted or cut markers of one order and fabric group that are not stale.
/// One marker per ratio: the shortest one.
pub fn approved_markers(p: &Project, order_id: &str, group: &str) -> Vec<ApprovedMarker> {
    let mut out: Vec<ApprovedMarker> = Vec::new();
    for r in p.records.values() {
        let Entity::Marker {
            name,
            marker_order_id,
            result,
            length_m,
            efficiency,
            ..
        } = &r.entity
        else {
            continue;
        };
        if !["approved", "plotted", "cut"].contains(&r.status.as_str())
            || p.stale.contains_key(&r.id)
        {
            continue;
        }
        let Some(Entity::MarkerOrder {
            order_id: o,
            fabric_group_id: g,
            size_ratio,
            width_mm,
            ..
        }) = p.records.get(marker_order_id).map(|m| &m.entity)
        else {
            continue;
        };
        let layout = layout(result);
        if o != order_id || g != group || layout.get("placements").is_none() {
            continue;
        }
        let ratio: Ratio = size_ratio
            .iter()
            .filter(|(_, n)| **n > 0)
            .map(|(s, n)| (s.clone(), *n))
            .collect();
        let garments = ratio.values().sum::<u32>();
        if garments == 0 || !length_m.is_finite() || *length_m <= 0.0 {
            continue;
        }
        let marker = ApprovedMarker {
            id: r.id.clone(),
            name: name.clone(),
            ratio,
            garments,
            length_m: *length_m,
            efficiency: *efficiency,
            width_mm: layout["width"].as_f64().unwrap_or(*width_mm),
            result: layout.clone(),
            approved: true,
            from_order: None,
        };
        match out.iter_mut().find(|m| m.ratio == marker.ratio) {
            Some(old) if old.length_m > marker.length_m => *old = marker,
            Some(_) => {}
            None => out.push(marker),
        }
    }
    out.sort_by(|a, b| {
        (a.length_m / f64::from(a.garments))
            .total_cmp(&(b.length_m / f64::from(b.garments)))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// fix14a (C14-41): approved markers of other orders of the same style and fabric group, for
/// ratios `own` does not cover. The shortest per ratio.
pub fn style_markers(
    p: &Project,
    order_id: &str,
    group: &str,
    own: &[ApprovedMarker],
) -> Vec<ApprovedMarker> {
    let Some(Entity::Order { style_id, .. }) = p.records.get(order_id).map(|r| &r.entity) else {
        return vec![];
    };
    let mut out: Vec<ApprovedMarker> = Vec::new();
    for r in p.records.values() {
        let Entity::Order {
            style_id: s,
            po_number,
            ..
        } = &r.entity
        else {
            continue;
        };
        if r.id == order_id || s != style_id || style_id.is_empty() {
            continue;
        }
        for mut m in approved_markers(p, &r.id, group) {
            if own
                .iter()
                .any(|o| o.ratio == m.ratio && (o.width_mm - m.width_mm).abs() <= 1.0)
            {
                continue;
            }
            m.from_order = Some(po_number.clone());
            match out
                .iter_mut()
                .find(|x| x.ratio == m.ratio && (x.width_mm - m.width_mm).abs() <= 1.0)
            {
                Some(old) if old.length_m > m.length_m => *old = m,
                Some(_) => {}
                None => out.push(m),
            }
        }
    }
    out
}

/// `plan_markers`: the approved markers plus limits the plan screen should start from.
pub fn plan_markers(p: &Project, order_id: &str, group: &str) -> Result<Value> {
    let Some(Entity::Order { fabric_groups, .. }) = p.records.get(order_id).map(|r| &r.entity)
    else {
        anyhow::bail!("Choose an order");
    };
    anyhow::ensure!(
        fabric_groups.iter().any(|f| f.id == group),
        "Order has no fabric group {group}"
    );
    let mut markers = approved_markers(p, order_id, group);
    // fix14a (C14-41): a repeat order of the same style may use the style's approved markers of
    // other orders (same fabric group): one per ratio this order has no marker for.
    markers.extend(style_markers(p, order_id, group, &markers));
    let max_garments = markers.iter().map(|m| m.garments).max();
    // The table limit the factory already uses for this order, if any lay exists.
    let max_plies = p
        .records
        .values()
        .filter_map(|r| match &r.entity {
            Entity::Lay {
                cut_plan_id, plies, ..
            } => match p.records.get(cut_plan_id).map(|c| &c.entity) {
                Some(Entity::CutPlan { order_id: o, .. }) if o == order_id => Some(*plies),
                _ => None,
            },
            _ => None,
        })
        .max();
    Ok(json!({"markers": markers, "max_garments_per_marker": max_garments, "max_plies": max_plies}))
}

/// The approved marker that alone cuts the same garments with less fabric than `plan`,
/// as (name, metres needed). Only markers made for the plan's fabric width count, and
/// they must not cut more of any size than the plan does (or than ordered).
pub fn cheaper_alone(
    p: &Project,
    order_id: &str,
    group: &str,
    width_mm: f64,
    plan: &Value,
) -> Option<(String, f64)> {
    let total = plan["total_fabric_m"].as_f64()?;
    let ordered: Ratio = serde_json::from_value(plan["ordered"].clone()).ok()?;
    let planned: Ratio = serde_json::from_value(plan["planned"].clone()).unwrap_or_default();
    let allowance_mm = plan["options"]["end_allowance_mm"].as_f64().unwrap_or(0.0);
    // fix16c (C16-03): the same pass length as the plan and the floor (whole stripe repeats on striped fabric).
    let repeat_mm = plan["options"]["stripe_repeat_mm"].as_f64();
    let mut best: Option<(String, f64)> = None;
    for m in approved_markers(p, order_id, group) {
        if (m.width_mm - width_mm).abs() > 1.0 {
            continue;
        }
        let wanted: Vec<_> = ordered.iter().filter(|(_, q)| **q > 0).collect();
        if wanted.is_empty()
            || wanted
                .iter()
                .any(|(s, _)| m.ratio.get(*s).copied().unwrap_or(0) == 0)
            || m.ratio
                .keys()
                .any(|s| ordered.get(s).copied().unwrap_or(0) == 0)
        {
            continue;
        }
        let passes = wanted
            .iter()
            .map(|(s, q)| q.div_ceil(m.ratio[*s]))
            .max()
            .unwrap_or(0);
        let within = m.ratio.iter().all(|(s, n)| {
            let cap = ordered[s].max(planned.get(s).copied().unwrap_or(0));
            u64::from(passes) * u64::from(*n) <= u64::from(cap)
        });
        if !within {
            continue;
        }
        let need = f64::from(passes)
            * beta_marker_core::rules::pass_length_mm(repeat_mm, m.length_m * 1000.0, allowance_mm)
            / 1000.0;
        if best.as_ref().is_none_or(|b| need < b.1) {
            best = Some((m.name.clone(), need));
        }
    }
    best.filter(|(_, need)| total > need + (0.001 * need).max(0.01))
}
