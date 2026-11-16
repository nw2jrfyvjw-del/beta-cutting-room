//! Deterministic synthetic stock and production ledger, never factory data.
use crate::*;
use anyhow::{Context, Result};
use serde_json::json;
pub fn record(id: impl Into<String>, status: &str, entity: Entity) -> Record {
    Record {
        id: id.into(),
        status: status.into(),
        created_at: 1792972800000,
        updated_at: 1792972800000,
        user: "local".into(),
        history: vec![History::new(
            1792972800000,
            "local",
            format!("import:{status}"),
        )],
        entity,
    }
}
fn add(p: &mut Project, id: impl Into<String>, status: &str, e: Entity) {
    let r = record(id, status, e);
    p.records.insert(r.id.clone(), r);
}
pub fn factory() -> Result<Project> {
    use beta_pattern_core::blocks::{self, BlockKind, Create};
    let mut p = Project {
        name: "Sunrise Knits (sample)".into(),
        ..Project::default()
    };
    let chart = blocks::size_chart("indian_adult")?;
    for (id, name, block) in [
        ("tee", "TS-101 Crew neck tee", BlockKind::TShirt),
        ("polo", "PL-204 Pique polo", BlockKind::Polo),
    ] {
        let doc = blocks::create(&Create {
            name: Some(name.into()),
            block: Some(block),
            chart: Some(chart.clone()),
            ..Default::default()
        })?;
        let mut v = serde_json::to_value(doc)?;
        for piece in v["pieces"].as_array_mut().unwrap() {
            if piece["id"] == "neck_rib" || (id == "polo" && piece["id"] == "collar") {
                piece["material"] = json!("rib");
            }
        }
        let ids = v["pieces"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| p["id"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_else(|| vec!["front".into(), "back".into()]);
        add(
            &mut p,
            id,
            "active",
            Entity::Style {
                name: name.into(),
                style_file: v,
                piece_ids: ids,
                size_chart: serde_json::to_value(&chart)?,
            },
        );
    }
    for i in 0..2 {
        let group = if i == 0 { "jersey" } else { "pique" };
        let quantities = ["Navy", "Red", "Grey"]
            .iter()
            .flat_map(|c| {
                ["S", "M", "L", "XL", "XXL"].iter().map(move |s| Quantity {
                    colour: (*c).into(),
                    size: (*s).into(),
                    quantity: 120,
                })
            })
            .collect();
        add(
            &mut p,
            format!("order{i}"),
            "in_production",
            Entity::Order {
                po_number: format!("PO-{}", 24117 + i),
                buyer_ref: Some(
                    if i == 0 {
                        "Northwind Retail (sample)"
                    } else {
                        "Riverbend Outfitters (sample)"
                    }
                    .into(),
                ),
                delivery_date: if i == 0 { "2026-11-02" } else { "2026-11-12" }.into(),
                style_id: if i == 0 { "tee" } else { "polo" }.into(),
                quantities,
                fabric_groups: vec![
                    FabricGroup {
                        id: group.into(),
                        name: if i == 0 {
                            "Single jersey 180 GSM, 100% cotton"
                        } else {
                            "Pique 200 GSM, cotton blend"
                        }
                        .into(),
                        width_mm: 1800.,
                        gsm: 180. + i as f64 * 20.,
                        lay_type: LayType::Open,
                        price: 220.,
                        price_unit: PriceUnit::PerKg,
                    },
                    FabricGroup {
                        id: format!("rib{i}"),
                        name: "1x1 rib 240 GSM".into(),
                        width_mm: if i == 0 { 720. } else { 850. },
                        gsm: 240.,
                        lay_type: LayType::Open,
                        price: 260.,
                        price_unit: PriceUnit::PerKg,
                    },
                ],
            },
        );
        add(
            &mut p,
            format!("mo{i}"),
            "complete",
            Entity::MarkerOrder {
                order_id: format!("order{i}"),
                fabric_group_id: group.into(),
                size_ratio: ["S", "M", "L", "XL", "XXL"]
                    .iter()
                    .map(|s| ((*s).into(), 1))
                    .collect(),
                width_mm: 1750.,
                lay_type: LayType::Open,
                rules: json!({"synthetic_sample":true,"piece_gap_mm":5,"edge_gap_mm":5}),
                quality_preset: "production".into(),
            },
        );
        let (job, result) = checked_marker(i, false)?;
        add(
            &mut p,
            format!("marker{i}"),
            "approved",
            Entity::Marker {
                name: format!("{}-SXXL-175", group),
                marker_order_id: format!("mo{i}"),
                result: json!({"job":job,"result":result}),
                length_m: result.length / 1000.,
                efficiency: result.efficiency,
                version: 1,
            },
        );
        let (rib_job, rib_result) = checked_marker(i, true)?;
        add(
            &mut p,
            format!("mo-rib{i}"),
            "complete",
            Entity::MarkerOrder {
                order_id: format!("order{i}"),
                fabric_group_id: format!("rib{i}"),
                size_ratio: ["S", "M", "L", "XL", "XXL"]
                    .iter()
                    .map(|s| ((*s).into(), 2))
                    .collect(),
                width_mm: if i == 0 { 720. } else { 850. },
                lay_type: LayType::Open,
                rules: json!({"synthetic_sample":true,"piece_gap_mm":5,"edge_gap_mm":5}),
                quality_preset: "production".into(),
            },
        );
        add(
            &mut p,
            format!("marker{}", i + 2),
            "approved",
            Entity::Marker {
                name: format!("RIB-{}-SXXL-2R", if i == 0 { "TS101" } else { "PL204" }),
                marker_order_id: format!("mo-rib{i}"),
                length_m: rib_result.length / 1000.,
                efficiency: rib_result.efficiency,
                result: json!({"job":rib_job,"result":rib_result}),
                version: 1,
            },
        );
        add(
            &mut p,
            format!("draft{i}"),
            "draft",
            Entity::Marker {
                name: "Width trial".into(),
                marker_order_id: format!("mo{i}"),
                result: json!({"job":job,"result":result}),
                length_m: result.length / 1000.,
                efficiency: result.efficiency,
                version: 2,
            },
        );
        add(
            &mut p,
            format!("plan{i}"),
            "approved",
            Entity::CutPlan {
                order_id: format!("order{i}"),
                name: "Main fabric".into(),
                legacy_v2: None,
            },
        );
    }
    for n in 0..30 {
        let i = n / 15;
        let colour = ["Navy", "Red", "Grey"][(n % 15) / 5];
        let mut roll = beta_marker_roll::demo_register().rolls[n].clone();
        roll.id = format!("RF-26-{:03}", n + 1);
        roll.ticket_length_m = 120.;
        roll.measured_length_m = if n % 5 == 4 {
            if n == 4 {
                8.4
            } else if n == 9 || n == 24 {
                6.2
            } else {
                64.8
            }
        } else {
            119.6
        };
        roll.ticket_length_m = (roll.measured_length_m * 10. + 4.).round() / 10.;
        roll.lot = format!("L-{}", 7781 + i);
        roll.dye_lot = format!("L-{}/D{}", 7781 + i, (n % 15) / 5 + 1);
        roll.defects.clear();
        let rib = n % 5 == 4;
        roll.usable_width_mm = if rib {
            if i == 0 { 720. } else { 850. }
        } else {
            1800.
        };
        roll.shade_group = format!("{colour}-A");
        // Compacted knits, tested at 0 % shrinkage: the sample markers (nested without
        // shrinkage) can be prepared on the floor with these rolls (int11).
        roll.shrinkage = Default::default();
        if n == 13 {
            roll.defects.push(beta_marker_roll::RollDefect {
                id: "hole1".into(),
                along_m: 23.4,
                across_mm: 200.,
                length_mm: 10.,
                width_mm: 10.,
                points: 4,
                defect_type: "hole".into(),
                action: beta_marker_roll::DefectAction::CutAround,
                decision: None,
            });
        }
        add(
            &mut p,
            roll.id.clone(),
            "available",
            Entity::Roll {
                fabric_group_id: if rib {
                    format!("rib{i}")
                } else {
                    if i == 0 { "jersey" } else { "pique" }.into()
                },
                colour: colour.into(),
                roll,
            },
        );
    }
    // PO-24117 rib rolls (int11): one 45 m roll per colour, enough for the rib lays below.
    for (k, colour) in ["Navy", "Red", "Grey"].iter().enumerate() {
        let mut roll = beta_marker_roll::demo_register().rolls[30 + k].clone();
        roll.id = format!("RF-26-{:03}", 31 + k);
        roll.measured_length_m = 45.;
        roll.ticket_length_m = 45.4;
        roll.lot = "L-7783".into();
        roll.dye_lot = format!("L-7783/D{}", k + 1);
        roll.defects.clear();
        roll.usable_width_mm = 720.;
        roll.shade_group = format!("{colour}-A");
        roll.shrinkage = Default::default();
        add(
            &mut p,
            roll.id.clone(),
            "available",
            Entity::Roll {
                fabric_group_id: "rib0".into(),
                colour: (*colour).into(),
                roll,
            },
        );
    }
    for n in 0..8 {
        let i = n / 4;
        let colour = ["Navy", "Navy", "Red", "Grey"][n % 4];
        let plies = if n % 4 < 2 { 60 } else { 120 };
        let status = ["bundled", "cut", "spreading", "planned"][n % 4];

        let length =
            if let Entity::Marker { length_m, .. } = &p.records[&format!("marker{i}")].entity {
                *length_m
            } else {
                unreachable!()
            };
        let mut left = plies;
        let mut assigned_rolls = Vec::new();
        for r in
            i * 15 + ((n % 4).saturating_sub(1)) * 5..i * 15 + ((n % 4).saturating_sub(1)) * 5 + 4
        {
            let id = format!("RF-26-{:03}", r + 1);
            let used: f64 = p
                .records
                .values()
                .filter_map(|r| {
                    if let Entity::Lay { assigned_rolls, .. } = &r.entity {
                        Some(
                            assigned_rolls
                                .iter()
                                .filter(|a| a.roll_id == id)
                                .map(|a| a.length_m)
                                .sum::<f64>(),
                        )
                    } else {
                        None
                    }
                })
                .sum();
            let capacity = if let Entity::Roll { roll, .. } = &p.records[&id].entity {
                roll.measured_length_m - used
            } else {
                0.
            };
            let passes = left.min((capacity / length).floor() as u32);
            if passes > 0 {
                assigned_rolls.push(RollUse {
                    roll_id: id,
                    length_m: length * passes as f64,
                });
                left -= passes;
            }
        }
        anyhow::ensure!(left == 0, "Sample roll stock does not cover lay {n}");
        add(
            &mut p,
            format!("L-{:03}", n + 1),
            status,
            Entity::Lay {
                cut_plan_id: format!("plan{i}"),
                marker_id: format!("marker{i}"),
                plies,
                colour: colour.into(),
                assigned_rolls,
            },
        );
        if n % 4 < 2 {
            for size in ["S", "M", "L", "XL", "XXL"] {
                for part in 0..3 {
                    let b = format!("bundle-{n}-{size}-{part}");
                    add(
                        &mut p,
                        &b,
                        if n % 4 == 0 { "sewn" } else { "created" },
                        Entity::Bundle {
                            lay_id: format!("L-{:03}", n + 1),
                            size: size.into(),
                            quantity: 20,
                            legacy_bundle: None,
                        },
                    );
                    if n % 4 == 0 {
                        add(
                            &mut p,
                            format!("issue-{b}"),
                            "recorded",
                            Entity::FloorRecord {
                                bundle_id: b.clone(),
                                stage: "issued".into(),
                                quantity: 20,
                                date: format!("2026-10-{}", 26 + part),
                                legacy_record: None,
                            },
                        );
                        add(
                            &mut p,
                            format!("sewn-{b}"),
                            "recorded",
                            Entity::FloorRecord {
                                bundle_id: b,
                                stage: "sewn".into(),
                                quantity: 20,
                                date: format!("2026-10-{}", 26 + part),
                                legacy_record: None,
                            },
                        );
                    }
                }
            }
        }
    }
    sample_rib_lays(&mut p)?;
    sample_remnants(&mut p)?;
    for r in p.records.values_mut() {
        let day = match r.status.as_str() {
            "bundled" => 0,
            "cut" => 1,
            "spreading" => 2,
            "planned" => 3,
            _ => 0,
        };
        r.created_at += day * 86_400_000;
        r.updated_at = r.created_at;
        for h in &mut r.history {
            h.at = r.created_at;
        }
    }
    validate(&p)?;
    crate::guard::capture_production(&mut p);
    Ok(p)
}

/// PO-24117 rib lays (int11): every colour of the order has its rib planned, so
/// "Planned (every fabric)" matches the main fabric, and Navy rib is cut with the Navy body.
/// PO-24118 keeps no rib lay, so the "rib has no lay yet" alert stays in the sample.
fn sample_rib_lays(p: &mut Project) -> Result<()> {
    add(
        p,
        "plan-rib0",
        "approved",
        Entity::CutPlan {
            order_id: "order0".into(),
            name: "1x1 rib".into(),
            legacy_v2: None,
        },
    );
    let length = match &p.records["marker2"].entity {
        Entity::Marker { length_m, .. } => *length_m,
        _ => anyhow::bail!("Sample rib marker missing"),
    };
    // Rib marker: 2 of each size per ply = 10 garments; 60 plies = 600 garments per colour.
    for (k, (colour, status)) in [("Navy", "cut"), ("Red", "planned"), ("Grey", "planned")]
        .into_iter()
        .enumerate()
    {
        let plies = 60;
        add(
            p,
            format!("L-{:03}", 9 + k),
            status,
            Entity::Lay {
                cut_plan_id: "plan-rib0".into(),
                marker_id: "marker2".into(),
                plies,
                colour: colour.into(),
                assigned_rolls: vec![RollUse {
                    roll_id: format!("RF-26-{:03}", 31 + k),
                    length_m: length * f64::from(plies),
                }],
            },
        );
    }
    Ok(())
}

/// Returned ends from cut lays (stock10): two checked remnants, one with a flaw
/// moved from its parent, one held until its shade and inspection are checked,
/// and a part roll returned after a short lay. One bounded overcut approval.
fn sample_remnants(p: &mut Project) -> Result<()> {
    use crate::stock::{MovementKind, Remnant, StockMovement, UNCHECKED_SHADE};
    let at = 1792972800000 + 86_400_000;
    // RF-26-017 gets a slub near its tail; the returned end carries it.
    if let Some(Entity::Roll { roll, .. }) = p.records.get_mut("RF-26-017").map(|r| &mut r.entity) {
        roll.defects.push(beta_marker_roll::RollDefect {
            id: "slub1".into(),
            along_m: 118.4,
            across_mm: 600.,
            length_mm: 40.,
            width_mm: 5.,
            points: 2,
            defect_type: "slub".into(),
            action: beta_marker_roll::DefectAction::CutAround,
            decision: None,
        });
    }
    for (parent, checked) in [
        ("RF-26-004", true),
        ("RF-26-016", true),
        ("RF-26-017", true),
        ("RF-26-018", false),
    ] {
        let lays: Vec<String> = p
            .records
            .values()
            .filter(|r| matches!(&r.entity, Entity::Lay { assigned_rolls, .. } if assigned_rolls.iter().any(|a| a.roll_id == parent)))
            .map(|r| r.id.clone())
            .collect();
        let used: f64 = p
            .records
            .values()
            .filter_map(|r| match &r.entity {
                Entity::Lay { assigned_rolls, .. } => Some(
                    assigned_rolls
                        .iter()
                        .filter(|a| a.roll_id == parent)
                        .map(|a| a.length_m)
                        .sum::<f64>(),
                ),
                _ => None,
            })
            .sum();
        let rec = p.records.get_mut(parent).context("Sample parent roll")?;
        let Entity::Roll {
            fabric_group_id,
            colour,
            roll,
        } = rec.entity.clone()
        else {
            anyhow::bail!("Sample parent is not a roll")
        };
        rec.status = "consumed".into();
        rec.history = vec![History::new(1792972800000, "local", "import:consumed")];
        // Measured end: what is left after the lays, less a 5 cm trim, in whole 10 cm.
        let length = ((roll.measured_length_m - used - 0.05) * 10.).floor() / 10.;
        let start = roll.measured_length_m - length;
        let (defects, moved, dropped) =
            crate::stock::transfer_defects(&roll, start, length, roll.usable_width_mm);
        let id = format!("{parent}-R1");
        let remnant = beta_marker_roll::Roll {
            id: id.clone(),
            shade_group: if checked {
                roll.shade_group.clone()
            } else {
                UNCHECKED_SHADE.into()
            },
            ticket_length_m: length,
            measured_length_m: length,
            defects,
            ..roll.clone()
        };
        let mut r = record(
            &id,
            if checked { "available" } else { "quarantined" },
            Entity::Roll {
                fabric_group_id,
                colour,
                roll: remnant,
            },
        );
        r.history[0].action = "stock:return".into();
        p.records.insert(id.clone(), r);
        let return_id = format!("sample-return-{parent}");
        p.stock.remnants.insert(
            id.clone(),
            Remnant {
                parent_roll_id: parent.into(),
                return_id: return_id.clone(),
                start_m: start,
                length_m: length,
                shade_verified: checked,
                inspection_verified: checked,
                verified_by: checked.then(|| "local".into()),
                verified_at: checked.then_some(at),
                defects_moved: moved,
                defects_dropped: dropped,
            },
        );
        for (mid, kind, len, remnant) in [
            (
                format!("sample-issue-{parent}"),
                MovementKind::Issue,
                roll.measured_length_m,
                None,
            ),
            (return_id, MovementKind::Return, length, Some(id.clone())),
        ] {
            p.stock.movements.push(StockMovement {
                id: mid,
                at,
                user: "local".into(),
                kind,
                roll_id: parent.into(),
                lay_ids: lays.clone(),
                length_m: len,
                remnant_id: remnant,
                note: "Sample return".into(),
                request: serde_json::Value::Null,
            });
        }
    }
    p.stock.overcut.push(crate::stock::OvercutApproval {
        id: "sample-overcut-1".into(),
        order_id: "order1".into(),
        colour: "Navy".into(),
        size: "M".into(),
        quantity: 3,
        reason: "Buyer asked for three extra M polos for the size set.".into(),
        user: "local".into(),
        at,
        by: "Cutting manager".into(),
    });
    Ok(())
}

/// Stored output of examples/nest_sample.mjs. The offline generator records real runtime.
fn checked_marker(
    index: usize,
    rib: bool,
) -> Result<(beta_marker_core::Job, beta_marker_core::MarkerResult)> {
    let bytes = match (index, rib) {
        (0, false) => include_str!("../sample/0-shell.json"),
        (1, false) => include_str!("../sample/1-shell.json"),
        (0, true) => include_str!("../sample/0-rib.json"),
        _ => include_str!("../sample/1-rib.json"),
    };
    let v: serde_json::Value = serde_json::from_str(bytes)?;
    let job = serde_json::from_value(v["job"].clone())?;
    let result = serde_json::from_value(v["result"].clone())?;
    let report = beta_marker_core::validate(&job, &result);
    anyhow::ensure!(report.ok, "Sample geometry invalid: {:?}", report.errors);
    Ok((job, result))
}
