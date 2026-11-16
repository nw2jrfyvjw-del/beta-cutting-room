//! Bounded single-field mutation sweep of every serialized production ancestor.
use crate::*;
use serde_json::{Value, json};
fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "Asha".into(),
        now: 1_800_000_000_000,
    })
}
fn put(r: &Record, entity: Entity) -> Command {
    Command::Put {
        id: r.id.clone(),
        status: r.status.clone(),
        entity,
        by: "Asha".into(),
        reason: "ancestor mutation regression".into(),
    }
}
/// Small real project: every ancestor kind, planned/spread/cut/bundled work, both fabrics,
/// two orders, and issued bundles. Straight panels keep the exhaustive field sweep fast in CI.
fn ancestor_fixture() -> Project {
    let mut p = Project {
        name: "Ancestor regression factory".into(),
        ..Default::default()
    };
    fn add(p: &mut Project, id: &str, status: &str, entity: Entity) {
        p.records
            .insert(id.into(), sample::record(id, status, entity));
    }
    for i in 0..2 {
        let style = if i == 0 { "tee" } else { "polo" };
        let order = format!("order{i}");
        let group = format!("main{i}");
        add(
            &mut p,
            style,
            "active",
            Entity::Style {
                name: format!("Panel {i}"),
                style_file: json!({"format":"legacy-panel/v1","name":"Panel","sizes":["M","L"],"pieces":[{"id":"panel","material":"main","points":[[0,0],[100,0],[100,10],[0,10]]},{"id":"trim_panel","material":"trim","points":[[0,0],[100,0],[100,10],[0,10]]}]}),
                piece_ids: vec!["panel".into(), "trim_panel".into()],
                size_chart: json!({"M":{"width":100},"L":{"width":110}}),
            },
        );
        let fabric = |id: String, name: &str| FabricGroup {
            id,
            name: name.into(),
            width_mm: 100.0,
            gsm: 173.0,
            lay_type: LayType::Open,
            price: 183.75,
            price_unit: if i == 0 {
                PriceUnit::PerM
            } else {
                PriceUnit::PerKg
            },
        };
        add(
            &mut p,
            &order,
            "in_production",
            Entity::Order {
                po_number: format!("TEST-{i}"),
                buyer_ref: Some("Synthetic buyer".into()),
                delivery_date: "2026-12-01".into(),
                style_id: style.into(),
                quantities: vec![
                    Quantity {
                        colour: "Navy".into(),
                        size: "M".into(),
                        quantity: 1000,
                    },
                    Quantity {
                        colour: "Grey".into(),
                        size: "M".into(),
                        quantity: 1000,
                    },
                    Quantity {
                        colour: "Grey".into(),
                        size: "L".into(),
                        quantity: 1000,
                    },
                ],
                fabric_groups: vec![fabric(group.clone(), "Main"), fabric("trim".into(), "Trim")],
            },
        );
        for component in 0..2 {
            let g = if component == 0 {
                group.clone()
            } else {
                "trim".into()
            };
            let mo = format!("mo-{i}-{component}");
            let marker = if component == 0 {
                format!("marker{i}")
            } else {
                format!("trim-marker{i}")
            };
            let plan = format!("plan-{i}-{component}");
            let roll_id = format!("roll-{i}-{component}");
            let piece_id = if component == 0 {
                "panel-M"
            } else {
                "trim_panel-M"
            };
            let job:beta_marker_core::Job=serde_json::from_value(json!({"format":"beta-marker.job/v1","name":"Synthetic panel","fabric":{"width":100,"repeat":{"period_x":37}},"order":{"sizes":{"M":1}},"pieces":[{"id":piece_id,"name":"Panel","size":"M","quantity":1,"outline":[[0,0],[100,0],[100,10],[0,10]]}]})).unwrap();
            let result:beta_marker_core::MarkerResult=serde_json::from_value(json!({"format":"beta-marker.result/v1","job_name":"Synthetic panel","width":100,"length":100,"piece_area":1000,"efficiency":0.1,"engine":"fixture","runtime_s":0,"placements":[{"piece_id":piece_id,"copy":0,"translate":[0,0],"rotation_deg":0,"mirrored":false,"on_fold":false}]})).unwrap();
            assert!(beta_marker_core::validate(&job, &result).ok);
            add(
                &mut p,
                &mo,
                "complete",
                Entity::MarkerOrder {
                    order_id: order.clone(),
                    fabric_group_id: g.clone(),
                    size_ratio: std::collections::BTreeMap::from([("M".into(), 1)]),
                    width_mm: 100.0,
                    lay_type: LayType::Open,
                    rules: json!({}),
                    quality_preset: "quick".into(),
                },
            );
            add(
                &mut p,
                &marker,
                "approved",
                Entity::Marker {
                    name: marker.clone(),
                    marker_order_id: mo,
                    result: json!({"job":job,"result":result}),
                    length_m: 0.1,
                    efficiency: 0.1,
                    version: 1,
                },
            );
            add(
                &mut p,
                &plan,
                "approved",
                Entity::CutPlan {
                    order_id: order.clone(),
                    name: plan.clone(),
                    legacy_v2: None,
                },
            );
            let roll=serde_json::from_value(json!({"id":roll_id,"lot":"L","dye_lot":"D","shade_group":"A","ticket_length_m":100,"measured_length_m":100,"usable_width_mm":100,"shrinkage":{"length_pct":0,"width_pct":0},"defects":[]})).unwrap();
            add(
                &mut p,
                &roll_id,
                "reserved",
                Entity::Roll {
                    fabric_group_id: g,
                    colour: "Navy".into(),
                    roll,
                },
            );
            let states: &[&str] = if component == 0 {
                &["planned", "spread", "cut", "bundled"]
            } else {
                &["cut"]
            };
            for state in states {
                let id = format!("lay-{i}-{component}-{state}");
                add(
                    &mut p,
                    &id,
                    state,
                    Entity::Lay {
                        cut_plan_id: plan.clone(),
                        marker_id: marker.clone(),
                        plies: 10,
                        colour: if *state == "planned" {
                            "Grey".into()
                        } else {
                            "Navy".into()
                        },
                        assigned_rolls: if *state == "planned" {
                            vec![]
                        } else {
                            vec![RollUse {
                                roll_id: roll_id.clone(),
                                length_m: 1.48,
                            }]
                        },
                    },
                );
                if *state == "bundled" {
                    let bundle = format!("bundle-{i}");
                    add(
                        &mut p,
                        &bundle,
                        "issued",
                        Entity::Bundle {
                            lay_id: id,
                            size: "M".into(),
                            quantity: 10,
                            legacy_bundle: None,
                        },
                    );
                    add(
                        &mut p,
                        &format!("issue-{i}"),
                        "recorded",
                        Entity::FloorRecord {
                            bundle_id: bundle,
                            stage: "issued".into(),
                            quantity: 10,
                            date: "2026-11-14".into(),
                            legacy_record: None,
                        },
                    );
                }
            }
        }
    }
    let sewn: Vec<_> = p
        .records
        .values()
        .filter_map(|r| {
            let Entity::FloorRecord {
                bundle_id,
                stage,
                quantity,
                date,
                ..
            } = &r.entity
            else {
                return None;
            };
            (stage == "issued").then(|| {
                (
                    format!("{}-sewn", r.id),
                    Entity::FloorRecord {
                        bundle_id: bundle_id.clone(),
                        stage: "sewn".into(),
                        quantity: *quantity,
                        date: date.clone(),
                        legacy_record: None,
                    },
                )
            })
        })
        .collect();
    for (id, entity) in sewn {
        add(&mut p, &id, "recorded", entity);
    }
    crate::guard::capture_production(&mut p);
    validate(&p).unwrap();
    assert_conservation(&p);
    p
}

/// Independent raw-record inequalities and metre balance for the panel factory.
/// Remaining cloth is counted once, on its roll; repeat slack is waste, not garments.
fn assert_conservation(p: &Project) {
    use std::collections::BTreeMap;
    type Cell = (String, String, String, String);
    let mut cells: BTreeMap<Cell, [u64; 6]> = BTreeMap::new();
    let mut measured_used = 0.0;
    let mut marker_used = 0.0;
    let mut ends = 0.0;
    let mut repeat_waste = 0.0;
    for r in p.records.values() {
        let Entity::Lay {
            marker_id,
            plies,
            colour,
            assigned_rolls,
            ..
        } = &r.entity
        else {
            continue;
        };
        if r.status == "cancelled" {
            continue;
        }
        let Entity::Marker {
            marker_order_id,
            length_m,
            result,
            ..
        } = &p.records[marker_id].entity
        else {
            unreachable!()
        };
        let Entity::MarkerOrder {
            order_id,
            fabric_group_id,
            size_ratio,
            lay_type,
            ..
        } = &p.records[marker_order_id].entity
        else {
            unreachable!()
        };
        let passes = u64::from(*plies / lay_type.layers());
        let spread = ["spread", "cut", "bundled"].contains(&r.status.as_str());
        let cut = ["cut", "bundled"].contains(&r.status.as_str());
        for (size, ratio) in size_ratio {
            let n = u64::from(*ratio) * passes;
            let c = cells
                .entry((
                    order_id.clone(),
                    fabric_group_id.clone(),
                    colour.clone(),
                    size.clone(),
                ))
                .or_default();
            c[0] += n;
            if spread {
                c[1] += n;
            }
            if cut {
                c[2] += n;
            }
        }
        if spread {
            let repeat = result["job"]["fabric"]["repeat"]["period_x"]
                .as_f64()
                .unwrap_or(0.0);
            let raw = *length_m + 0.040;
            let per_pass = if repeat > 0.0 {
                (raw * 1000.0 / repeat - 1e-9).ceil() * repeat / 1000.0
            } else {
                raw
            };
            marker_used += length_m * passes as f64;
            ends += 0.040 * passes as f64;
            repeat_waste += (per_pass - raw) * passes as f64;
            measured_used += assigned_rolls.iter().map(|r| r.length_m).sum::<f64>();
        }
    }
    for r in p.records.values() {
        let (bundle, stage, quantity) = match &r.entity {
            Entity::Bundle { quantity, .. } => (r, 3, *quantity),
            Entity::FloorRecord {
                bundle_id,
                stage,
                quantity,
                ..
            } => (
                &p.records[bundle_id],
                if stage == "issued" { 4 } else { 5 },
                *quantity,
            ),
            _ => continue,
        };
        let Entity::Bundle { lay_id, size, .. } = &bundle.entity else {
            unreachable!()
        };
        let Entity::Lay {
            marker_id, colour, ..
        } = &p.records[lay_id].entity
        else {
            unreachable!()
        };
        let Entity::Marker {
            marker_order_id, ..
        } = &p.records[marker_id].entity
        else {
            unreachable!()
        };
        let Entity::MarkerOrder {
            order_id,
            fabric_group_id,
            ..
        } = &p.records[marker_order_id].entity
        else {
            unreachable!()
        };
        cells
            .entry((
                order_id.clone(),
                fabric_group_id.clone(),
                colour.clone(),
                size.clone(),
            ))
            .or_default()[stage] += u64::from(quantity);
    }
    for (key, c) in cells {
        assert!(c.windows(2).all(|n| n[0] >= n[1]), "{key:?}: {c:?}");
    }
    let bought: f64 = p
        .records
        .values()
        .filter_map(|r| match &r.entity {
            Entity::Roll { roll, .. } => Some(roll.measured_length_m),
            _ => None,
        })
        .sum();
    let uncut_balance = bought - measured_used;
    assert!(uncut_balance >= -1e-6);
    assert!(
        (bought - marker_used - ends - repeat_waste - uncut_balance).abs() < 1e-6,
        "fabric metres do not reconcile"
    );
    // This check also applies the documented order-reduction / overcut exceptions.
    crate::guard::check_file(p).unwrap();
}

fn facts(p: &Project) -> Value {
    let mut out = serde_json::Map::new();
    out.insert(
        "recorded stock facts".into(),
        json!(
            p.records
                .values()
                .filter(|r| matches!(r.entity, Entity::Roll { .. }))
                .map(|r| (&r.id, &r.status, &r.entity))
                .collect::<Vec<_>>()
        ),
    );
    for id in ["order0", "order1"] {
        let rows = progress(p, id).unwrap();
        out.insert(
            id.into(),
            json!(
                rows.as_array()
                    .unwrap()
                    .iter()
                    .filter(|r| ["spread", "cut", "issued"]
                        .iter()
                        .any(|key| r[*key].as_u64().unwrap_or(0) > 0))
                    .map(|r| json!([r["colour"], r["size"], r["spread"], r["cut"], r["issued"]]))
                    .collect::<Vec<_>>()
            ),
        );
    }
    out.insert(
        "floor facts".into(),
        json!(
            p.records
                .values()
                .filter(|r| matches!(r.entity, Entity::FloorRecord { .. }))
                .map(|r| (&r.id, &r.entity))
                .collect::<Vec<_>>()
        ),
    );
    // Independent per-lay garments, fabric and money for started work, including secondary fabric.
    for r in p
        .records
        .values()
        .filter(|r| corrections::STARTED.contains(&r.status.as_str()))
    {
        let Entity::Lay {
            marker_id,
            cut_plan_id,
            plies,
            assigned_rolls,
            colour,
        } = &r.entity
        else {
            continue;
        };
        let Entity::Marker {
            marker_order_id,
            length_m,
            result,
            ..
        } = &p.records[marker_id].entity
        else {
            unreachable!()
        };
        let Entity::MarkerOrder {
            order_id,
            fabric_group_id,
            size_ratio,
            lay_type,
            ..
        } = &p.records[marker_order_id].entity
        else {
            unreachable!()
        };
        let Entity::Order { fabric_groups, .. } = &p.records[order_id].entity else {
            unreachable!()
        };
        let group = fabric_groups
            .iter()
            .find(|g| &g.id == fabric_group_id)
            .unwrap();
        let passes = engine::actual_passes(p, &r.id, *plies / lay_type.layers());
        let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
        let end = match &p.records[cut_plan_id].entity {
            Entity::CutPlan {
                legacy_v2: Some(v), ..
            } => v["options"]["end_allowance_mm"].as_f64().unwrap_or(20.0),
            _ => 20.0,
        };
        let fabric = beta_marker_core::rules::pass_length_mm(
            beta_marker_core::rules::stripe_repeat_mm(&job),
            length_m * 1000.0,
            end,
        ) / 1000.0
            * f64::from(passes);
        let area = fabric * group.width_mm / 1000.0 * f64::from(lay_type.layers());
        let kg = area * group.gsm / 1000.0;
        let price = match group.price_unit {
            PriceUnit::PerM => group.price,
            PriceUnit::PerKg => {
                group.price * group.gsm * group.width_mm * f64::from(lay_type.layers())
                    / 1_000_000.0
            }
        };
        let garments: std::collections::BTreeMap<_, _> = size_ratio
            .iter()
            .map(|(s, q)| (s.clone(), u64::from(*q) * u64::from(passes)))
            .collect();
        out.insert(r.id.clone(),json!({"colour":colour,"garments":garments,"fabric":fabric,"area_m2":area,"kg":kg,"money":fabric*price,"allocated":assigned_rolls}));
    }
    if let Some(floor) = &p.floor {
        for lay in &floor.lays {
            out.insert(format!("measured:{}", lay.id), json!(lay.actuals));
        }
    }
    Value::Object(out)
}
fn mutations(v: &Value) -> Vec<(String, Value)> {
    fn walk(v: &Value, path: String, out: &mut Vec<(String, Value)>) {
        match v {
            Value::Object(o) => {
                for (k, value) in o {
                    walk(
                        value,
                        format!("{}/{}", path, k.replace('~', "~0").replace('/', "~1")),
                        out,
                    );
                }
            }
            Value::Array(a) => {
                for (i, value) in a.iter().enumerate() {
                    walk(value, format!("{path}/{i}"), out);
                }
                if !a.is_empty() {
                    let mut m = a.clone();
                    m.remove(0);
                    out.push((path.clone(), json!(m)));
                }
                if a.len() > 1 {
                    let mut m = a.clone();
                    m.reverse();
                    out.push((path, json!(m)));
                }
            }
            Value::String(s) => {
                out.push((path.clone(), json!(format!("{s}-edited"))));
                out.push((path.clone(), json!("")));
                let alternatives: &[&str] = match s.as_str() {
                    "open" | "folded" | "tube" => &["open", "folded", "tube"],
                    "per_m" | "per_kg" => &["per_m", "per_kg"],
                    "none" | "one_way" | "one_way_per_bundle" => {
                        &["none", "one_way", "one_way_per_bundle"]
                    }
                    "ignore" | "cut_around" | "cut_out" => &["ignore", "cut_around", "cut_out"],
                    _ => &[],
                };
                for a in alternatives {
                    if a != s {
                        out.push((path.clone(), json!(a)));
                    }
                }
            }
            Value::Number(n) => {
                out.push((path.clone(), json!(0)));
                out.push((
                    path,
                    n.as_u64().map_or_else(
                        || json!(n.as_f64().unwrap() + 1.0),
                        |n| json!(n.saturating_add(1)),
                    ),
                ));
            }
            Value::Bool(b) => out.push((path, json!(!b))),
            Value::Null => out.push((path, json!("edited"))),
        }
    }
    let mut out = vec![];
    walk(v, String::new(), &mut out);
    out
}
#[test]
fn c18_ancestor_single_field_sweep_all_roles() {
    let mut p = ancestor_fixture();
    for style_id in ["tee", "polo"] {
        p = run(
            p,
            Command::ApprovePatternRevision {
                style_id: style_id.into(),
                change_note: "Initial regression snapshot".into(),
                sample_notes: vec![],
            },
        )
        .unwrap()
        .project;
    }
    let expected = facts(&p);
    let mut accepted = 0;
    let mut refused = 0;
    let mut failures = vec![];
    for record in p.records.values() {
        let original = serde_json::to_value(&record.entity).unwrap();
        let mut edits = mutations(&original);
        let paths: std::collections::BTreeSet<_> =
            edits.iter().map(|(path, _)| path.clone()).collect();
        for path in paths {
            let kind = match path.rsplit('/').next().unwrap_or("") {
                "style_id" => Some("style"),
                "order_id" => Some("order"),
                "marker_order_id" => Some("marker_order"),
                "marker_id" => Some("marker"),
                "cut_plan_id" => Some("cut_plan"),
                "roll_id" => Some("roll"),
                _ => None,
            };
            if let Some(kind) = kind {
                for parent in p.records.values().filter(|r| r.entity.kind() == kind) {
                    if original.pointer(&path) != Some(&json!(parent.id)) {
                        edits.push((path.clone(), json!(parent.id)));
                    }
                }
            }
            if path.ends_with("/fabric_group_id")
                || path.ends_with("/colour")
                || path.ends_with("/size")
            {
                let mut values = std::collections::BTreeSet::new();
                for order in p.records.values() {
                    if let Entity::Order {
                        fabric_groups,
                        quantities,
                        ..
                    } = &order.entity
                    {
                        if path.ends_with("/fabric_group_id") {
                            values.extend(fabric_groups.iter().map(|g| g.id.clone()));
                        } else {
                            values.extend(quantities.iter().map(|q| {
                                if path.ends_with("/colour") {
                                    q.colour.clone()
                                } else {
                                    q.size.clone()
                                }
                            }));
                        }
                    }
                }
                for value in values {
                    if original.pointer(&path) != Some(&json!(value)) {
                        edits.push((path.clone(), json!(value)));
                    }
                }
            }
        }
        for (path, replacement) in edits {
            let mut edited = original.clone();
            *edited.pointer_mut(&path).unwrap() = replacement;
            let Ok(entity) = serde_json::from_value::<Entity>(edited.clone()) else {
                continue;
            };
            for role in server::Role::ALL {
                let command = put(record, entity.clone());
                let user = server::LocalUser {
                    name: "Asha".into(),
                    role,
                };
                if server::authorize(&user, &command).is_err() {
                    refused += 1;
                    continue;
                }
                match run(p.clone(), command) {
                    Err(_) => refused += 1,
                    Ok(r) => {
                        accepted += 1;
                        assert_conservation(&r.project);
                        if facts(&r.project) != expected {
                            failures.push(format!("{} {:?} {}", record.id, role, path));
                        }
                    }
                }
            }
        }
    }
    println!("ancestor sweep: {accepted} accepted, {refused} refused");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
#[test]
fn c18_primary_identity_and_honest_edits() {
    let p = sample::factory().unwrap();
    let order = &p.records["order1"];
    let mut e = order.entity.clone();
    if let Entity::Order { fabric_groups, .. } = &mut e {
        let mut g = fabric_groups[0].clone();
        g.id = "new-group".into();
        fabric_groups.insert(0, g);
    }
    assert!(run(p.clone(), put(order, e)).is_err());
    let mut e = order.entity.clone();
    if let Entity::Order {
        fabric_groups,
        quantities,
        po_number,
        ..
    } = &mut e
    {
        let mut g = fabric_groups[0].clone();
        g.id = "new-group".into();
        fabric_groups.push(g);
        quantities[0].quantity += 100;
        *po_number = "Renamed".into();
    }
    assert!(run(p.clone(), put(order, e)).is_ok());
    let marker = &p.records["marker1"];
    let mut renamed = marker.entity.clone();
    if let Entity::Marker { name, .. } = &mut renamed {
        *name = "Clearer marker label".into();
    }
    let r = run(p.clone(), put(marker, renamed)).unwrap();
    assert_eq!(facts(&p), facts(&r.project));
    let mut reordered = p.clone();
    let mut r = order.clone();
    if let Entity::Order { fabric_groups, .. } = &mut r.entity {
        fabric_groups.reverse();
    }
    reordered.records.insert(r.id.clone(), r);
    assert_eq!(facts(&p), facts(&reordered));
}

#[test]
fn c18_legacy_rules_survive_basis_upgrade_and_invalid_basis_is_refused() {
    let mut p = ancestor_fixture();
    let expected = totals(&p, Some("order0")).unwrap();
    let mut mo = p.records["mo-0-0"].clone();
    if let Entity::MarkerOrder { rules, .. } = &mut mo.entity {
        *rules = json!("Old cutting instructions");
    }
    p.records.insert(mo.id.clone(), mo);
    let r = run(
        p,
        Command::Totals {
            order_id: Some("order0".into()),
            open_only: false,
        },
    )
    .unwrap();
    assert_eq!(r.data, expected);
    let mut mo = r.project.records["mo-0-0"].clone();
    if let Entity::MarkerOrder { rules, .. } = &mut mo.entity {
        assert_eq!(rules["beta_legacy_rules"], "Old cutting instructions");
        rules["beta_production_main_fabric"] = json!(42);
    }
    assert!(
        run(
            r.project.clone(),
            put(&r.project.records["mo-0-0"], mo.entity)
        )
        .is_err()
    );
}

#[test]
fn c19_event_multiwrite_grammar_retains_facts_all_roles() {
    let base = ancestor_fixture();
    let events: Vec<_> = base
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::FloorRecord { .. } | Entity::Bundle { .. }))
        .map(|r| r.id.clone())
        .collect();
    let expected = facts(&base);
    let mut attempts = 0;
    for role in server::Role::ALL {
        let user = server::LocalUser {
            name: "Asha".into(),
            role,
        };
        for seed in 0..140 {
            let mut p = base.clone();
            for step in 0..4 {
                let id = &events[(seed + step) % events.len()];
                let old = &p.records[id];
                let mut entity = old.entity.clone();
                match &mut entity {
                    Entity::FloorRecord {
                        quantity,
                        bundle_id,
                        stage,
                        ..
                    } => match (seed + step) % 3 {
                        0 => *quantity = 1,
                        1 => *bundle_id = "bundle-0-1".into(),
                        _ => *stage = "sewn".into(),
                    },
                    Entity::Bundle { quantity, .. } => *quantity = 1,
                    _ => unreachable!(),
                }
                let command = if seed % 7 == 0 {
                    let mut entity = p.records["marker0"].entity.clone();
                    if let Entity::Marker { result, .. } = &mut entity {
                        result["job"]["pieces"].as_array_mut().unwrap().pop();
                    }
                    Command::Put {
                        id: format!("component-{seed}-{step}"),
                        status: "approved".into(),
                        entity,
                        by: "Asha".into(),
                        reason: "component grammar probe".into(),
                    }
                } else if seed % 5 == 0 {
                    Command::Delete { id: id.clone() }
                } else {
                    put(old, entity)
                };
                attempts += 1;
                if server::authorize(&user, &command).is_ok()
                    && let Ok(reply) = run(p.clone(), command)
                {
                    p = reply.project;
                }
                validate(&p).unwrap();
                assert_eq!(
                    facts(&p),
                    expected,
                    "role {role:?}, seed {seed}, step {step}"
                );
            }
        }
    }
    assert_eq!(attempts, 3360);
}

#[test]
fn c19_correct_event_requires_reason_and_conserves_sewing() {
    let p = sample::factory().unwrap();
    let issued = p
        .records
        .values()
        .find(|r| matches!(&r.entity, Entity::FloorRecord { stage, .. } if stage == "issued"))
        .unwrap()
        .clone();
    let Entity::FloorRecord {
        bundle_id, date, ..
    } = &issued.entity
    else {
        unreachable!()
    };
    let sewn = p.records.values().find(|r| matches!(&r.entity, Entity::FloorRecord { bundle_id: b, stage, .. } if b == bundle_id && stage == "sewn")).unwrap().clone();
    let correction = |id: &str, reason: &str| Command::Floor {
        floor_op: "correct_event".into(),
        data: json!({"id": id,"quantity":1,"date":date,"by":"Asha","reason":reason}),
    };
    assert!(run(p.clone(), correction(&issued.id, "wrong count")).is_err());
    assert!(run(p.clone(), correction(&sewn.id, "")).is_err());
    let p = run(p, correction(&sewn.id, "wrong count")).unwrap().project;
    let p = run(p, correction(&issued.id, "wrong count"))
        .unwrap()
        .project;
    assert!(
        p.audit
            .iter()
            .any(|h| h.action.contains("before=") && h.action.contains("wrong count"))
    );
    validate(&p).unwrap();
}

#[test]
fn c19_rib_only_job_cannot_be_approved_as_main_fabric() {
    let p = sample::factory().unwrap();
    let mut marker = p.records["marker0"].clone();
    let Entity::Marker {
        result,
        length_m,
        efficiency,
        ..
    } = &mut marker.entity
    else {
        unreachable!()
    };
    let Entity::Marker {
        result: rib,
        length_m: length,
        efficiency: eff,
        ..
    } = &p.records["marker2"].entity
    else {
        unreachable!()
    };
    *result = rib.clone();
    *length_m = *length;
    *efficiency = *eff;
    let error = crate::engine::approve_geometry(&p, &marker.entity)
        .unwrap_err()
        .to_string();
    assert!(error.contains("required piece"), "{error}");
}

#[test]
fn c19_created_bundle_is_a_fact_before_first_issue() {
    let p = sample::factory().unwrap();
    let old = p
        .records
        .values()
        .find(|r| matches!(r.entity, Entity::Bundle { .. }) && r.status == "created")
        .unwrap()
        .clone();
    let mut edited = old.entity.clone();
    if let Entity::Bundle { quantity, .. } = &mut edited {
        *quantity = 1;
    }
    assert!(
        run(p, put(&old, edited))
            .unwrap_err()
            .to_string()
            .contains("locked")
    );
}

#[test]
fn c19_file_cannot_delete_recreate_or_swap_event_ids() {
    let p = sample::factory().unwrap();
    let ids: Vec<_> = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::FloorRecord { .. }))
        .take(2)
        .map(|r| r.id.clone())
        .collect();
    for mode in 0..3 {
        let mut file = p.clone();
        match mode {
            0 => {
                file.records.remove(&ids[0]);
            }
            1 => {
                let mut event = file.records[&ids[0]].clone();
                if let Entity::FloorRecord { quantity, .. } = &mut event.entity {
                    *quantity = 1;
                }
                file.records.insert(ids[0].clone(), event);
            }
            _ => {
                let mut a = file.records[&ids[0]].clone();
                let b = file.records[&ids[1]].clone();
                a.entity = b.entity;
                file.records.insert(ids[0].clone(), a);
            }
        }
        assert!(
            run(
                p.clone(),
                Command::OpenProject {
                    json: serde_json::to_string(&file).unwrap()
                }
            )
            .is_err(),
            "mode {mode}"
        );
    }
}

#[test]
fn c19_imported_kit_snapshot_must_match_style_or_revision() {
    let mut p = sample::factory().unwrap();
    if let Entity::MarkerOrder { rules, .. } = &mut p.records.get_mut("mo0").unwrap().entity {
        rules["beta_required_kit"] = json!({"pieces":[{"id":"neck_rib","material":"shell","quantity":1,"mirror_quantity":0}]});
    }
    assert!(
        crate::guard::check_file(&p)
            .unwrap_err()
            .to_string()
            .contains("no matching style kit")
    );
}

#[test]
fn c19_kit_copy_counts_cannot_wrap_to_a_smaller_garment_kit() {
    let mut p = sample::factory().unwrap();
    if let Entity::MarkerOrder { rules, .. } = &mut p.records.get_mut("mo0").unwrap().entity {
        rules["beta_required_kit"]["pieces"][0]["quantity"] = json!(4_294_967_297u64);
    }
    assert!(
        crate::engine::approve_geometry(&p, &p.records["marker0"].entity)
            .unwrap_err()
            .to_string()
            .contains("supported count")
    );
}

#[test]
fn c19_saved_kit_keeps_its_pattern_basis_after_unapproved_style_change() {
    let p = run(sample::factory().unwrap(), Command::Validate)
        .unwrap()
        .project;
    let old = p.records["tee"].clone();
    let mut entity = old.entity.clone();
    if let Entity::Style { style_file, .. } = &mut entity {
        style_file["pieces"][0]["quantity"] = json!(2);
    }
    let p = run(p, put(&old, entity)).unwrap().project;
    crate::guard::check_file(&p).unwrap();
    let r = run(
        Project::default(),
        Command::OpenProject {
            json: serde_json::to_string(&p).unwrap(),
        },
    )
    .unwrap();
    assert_eq!(
        totals(&p, Some("order0")).unwrap(),
        totals(&r.project, Some("order0")).unwrap()
    );
}

#[test]
fn c19_missing_style_kit_is_not_treated_as_complete_garments() {
    let mut p = sample::factory().unwrap();
    if let Entity::MarkerOrder { rules, .. } = &mut p.records.get_mut("mo0").unwrap().entity {
        rules["beta_required_kit"] = json!({"format":"unknown-style"});
    }
    assert!(
        crate::engine::approve_geometry(&p, &p.records["marker0"].entity)
            .unwrap_err()
            .to_string()
            .contains("no usable piece kit")
    );
}

#[test]
fn c19_kit_cannot_be_rebound_to_another_order_before_any_lay_exists() {
    let mut before = Project::default();
    before.records.insert(
        "mo".into(),
        sample::record(
            "mo",
            "complete",
            Entity::MarkerOrder {
                order_id: "old-order".into(),
                fabric_group_id: "shell".into(),
                size_ratio: std::collections::BTreeMap::from([("M".into(), 1)]),
                width_mm: 100.0,
                lay_type: LayType::Open,
                rules: json!({"beta_required_kit":{"pieces":[{"id":"panel","quantity":1}]}}),
                quality_preset: "quick".into(),
            },
        ),
    );
    let mut after = before.clone();
    if let Entity::MarkerOrder { order_id, .. } = &mut after.records.get_mut("mo").unwrap().entity {
        *order_id = "new-order".into();
    }
    assert!(
        crate::guard::check_put(
            &before,
            &before.records["mo"],
            "complete",
            &after.records["mo"].entity
        )
        .unwrap_err()
        .to_string()
        .contains("keeps its locked style kit")
    );
    assert!(crate::guard::check_changes(&before, &after, crate::guard::Source::File).is_err());
}

#[test]
fn c19_copied_marker_order_gets_target_style_kit_not_supplied_metadata() {
    let p = sample::factory().unwrap();
    let expected = match &p.records["mo0"].entity {
        Entity::MarkerOrder { rules, .. } => rules["beta_required_kit"].clone(),
        _ => unreachable!(),
    };
    let mut entity = p.records["mo0"].entity.clone();
    if let Entity::MarkerOrder { rules, .. } = &mut entity {
        rules["beta_required_kit"] = json!({"pieces":[{"id":"neck_rib","quantity":1}]});
    }
    let p = run(
        p,
        Command::Put {
            id: "fresh-mo".into(),
            status: "complete".into(),
            entity,
            by: "Asha".into(),
            reason: "repeat marker order".into(),
        },
    )
    .unwrap()
    .project;
    if let Entity::MarkerOrder { rules, .. } = &p.records["fresh-mo"].entity {
        assert_eq!(rules["beta_required_kit"], expected);
    } else {
        unreachable!()
    }
}

#[test]
fn c19_project_file_cannot_turn_an_unbundled_cut_back_to_spread() {
    let p = ancestor_fixture();
    let mut file = p.clone();
    file.records.get_mut("lay-0-0-cut").unwrap().status = "spread".into();
    assert!(
        run(
            p,
            Command::OpenProject {
                json: serde_json::to_string(&file).unwrap()
            }
        )
        .unwrap_err()
        .to_string()
        .contains("Production status")
    );
}
