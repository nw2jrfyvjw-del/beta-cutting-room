//! Round 1.6 fixes (fix16a): cutting-room findings of the sixth review of the 1.0 candidate.
use crate::*;
use serde_json::{Value, json};

const NOW: u64 = 1_793_800_000_000;
fn run_as(p: Project, command: Command, user: &str) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: user.into(),
        now: NOW,
    })
}
fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    run_as(p, command, "local")
}
fn err(r: anyhow::Result<Response>) -> String {
    match r {
        Ok(r) => panic!("expected a refusal, got revision {}", r.project.revision),
        Err(e) => format!("{e:#}"),
    }
}
fn put(id: &str, status: &str, entity: Entity, by: &str, reason: &str) -> Command {
    Command::Put {
        id: id.into(),
        status: status.into(),
        entity,
        by: by.into(),
        reason: reason.into(),
    }
}

// ---------- C16-01: no path makes or changes a lay, bundle or cut record around the rules ----------

/// The sample factory with 100 more Grey garments per size on PO-24118 (order1): a new Grey lay
/// of 20 plies of marker1 (1 garment per size per ply) fits the order.
fn room_for_grey() -> Project {
    let mut p = sample::factory().unwrap();
    let sizes: Vec<(String, u32)> = match &p.records["order1"].entity {
        Entity::Order { quantities, .. } => quantities
            .iter()
            .filter(|q| q.colour == "Grey")
            .map(|q| (q.size.clone(), q.quantity))
            .collect(),
        _ => unreachable!(),
    };
    for (size, q) in sizes {
        p = run(
            p,
            Command::SetOrderQuantity {
                order_id: "order1".into(),
                colour: "Grey".into(),
                size,
                quantity: q + 100,
            },
        )
        .unwrap()
        .project;
    }
    p
}
/// A Grey lay of PO-24118 that fits the order in `room_for_grey`.
fn grey_lay(plies: u32) -> Entity {
    Entity::Lay {
        cut_plan_id: "plan1".into(),
        marker_id: "marker1".into(),
        plies,
        colour: "Grey".into(),
        assigned_rolls: vec![],
    }
}
/// A Grey pique roll with 200 m of cloth nobody uses, for crafted cut lays.
fn spare_roll(p: &mut Project) -> String {
    let mut r = p
        .records
        .values()
        .find(|r| {
            matches!(&r.entity, Entity::Roll { fabric_group_id, colour, .. }
                if fabric_group_id == "pique" && colour == "Grey")
        })
        .unwrap()
        .clone();
    r.id = "RF-SPARE".into();
    r.status = "available".into();
    if let Entity::Roll { roll, .. } = &mut r.entity {
        roll.id = "RF-SPARE".into();
        roll.measured_length_m = 200.0;
        roll.ticket_length_m = 200.0;
        roll.defects.clear();
    }
    p.records.insert(r.id.clone(), r);
    "RF-SPARE".into()
}
fn marker1_length(p: &Project) -> f64 {
    match &p.records["marker1"].entity {
        Entity::Marker { length_m, .. } => *length_m,
        _ => unreachable!(),
    }
}
fn cancel_order1(p: Project) -> Project {
    run(
        p,
        Command::CancelOrder(crate::corrections::CancelOrder {
            order_id: "order1".into(),
            reason: "Buyer cancelled".into(),
            by: "Asha".into(),
        }),
    )
    .unwrap()
    .project
}
/// A project file (File, Save project file) opened again.
fn open_file(p: &Project) -> anyhow::Result<Response> {
    run_as(
        Project::default(),
        Command::OpenProject {
            json: String::from_utf8(save(p).unwrap()).unwrap(),
        },
        "admin",
    )
}

#[test]
fn c16_01_the_critics_new_cut_lay_is_refused_for_a_cutting_user() {
    // srv6-newcut N1: Kiran (Cutting) sends one put of a NEW lay as cut, spread or spreading.
    let mut p = sample::factory().unwrap();
    let roll = spare_roll(&mut p);
    let len = marker1_length(&p);
    let kiran = server::LocalUser {
        name: "Kiran".into(),
        role: server::Role::Cutting,
    };
    for status in ["cut", "spread", "spreading", "bundled"] {
        let entity = Entity::Lay {
            cut_plan_id: "plan1".into(),
            marker_id: "marker1".into(),
            plies: 20,
            colour: "Grey".into(),
            assigned_rolls: vec![RollUse {
                roll_id: roll.clone(),
                length_m: len * 20.0,
            }],
        };
        let command = put("L-910", status, entity, "", "");
        // The role table lets Cutting write lays; the rules still refuse the record.
        assert!(server::authorize(&kiran, &command).is_ok());
        let e = err(run_as(p.clone(), command, "Kiran"));
        assert!(e.contains("A new lay starts as planned"), "{status}: {e}");
    }
    // N2: the order is cancelled, then a new lay of it is put as cut: refused.
    let p = cancel_order1(p);
    let e = err(run_as(
        p.clone(),
        put("L-920", "cut", grey_lay(4), "", ""),
        "Kiran",
    ));
    assert!(e.contains("starts as planned"), "{e}");
    let e = err(run_as(
        p,
        put("L-920", "planned", grey_lay(4), "", ""),
        "Kiran",
    ));
    assert!(e.contains("PO-24118 is cancelled"), "{e}");
}

#[test]
fn c16_01_a_new_or_larger_lay_above_the_order_needs_a_named_decision() {
    let p = room_for_grey();
    // Within the order: saved, with no decision.
    let ok = run(p.clone(), put("L-910", "planned", grey_lay(20), "", "")).unwrap();
    assert_eq!(ok.project.records["L-910"].status, "planned");
    // Above the order (100 more per size are ordered): refused in words.
    let e = err(run(
        p.clone(),
        put("L-911", "planned", grey_lay(120), "", ""),
    ));
    assert!(
        e.contains("L-911 would cut 600 Grey garments (sizes S, M, L, XL, XXL)")
            && e.contains("100 garments over the order"),
        "{e}"
    );
    assert!(e.contains("name of the person who decides"), "{e}");
    // A reason without a name from a computer with no signed-in user: refused.
    let e = err(run(
        p.clone(),
        put(
            "L-911",
            "planned",
            grey_lay(120),
            "",
            "spares for the buyer",
        ),
    ));
    assert!(e.contains("Write the name of the person"), "{e}");
    // A name and a reason: kept, and the lay's history names the decision.
    let saved = run(
        p.clone(),
        put(
            "L-911",
            "planned",
            grey_lay(120),
            "Asha",
            "spares for the buyer",
        ),
    )
    .unwrap()
    .project;
    assert!(
        saved.records["L-911"]
            .history
            .iter()
            .any(|h| h.action == "over order accepted: 100 garments by Asha: spares for the buyer"),
        "{:?}",
        saved.records["L-911"].history
    );
    // An existing planned lay made larger with a plain put: checked the same way.
    let p = ok.project;
    let e = err(run(
        p.clone(),
        put("L-910", "planned", grey_lay(140), "", ""),
    ));
    assert!(e.contains("L-910 would cut 700 Grey garments"), "{e}");
    // Smaller is fine.
    run(p, put("L-910", "planned", grey_lay(10), "", "")).unwrap();
}

#[test]
fn c16_01_a_new_lay_needs_an_approved_marker_whose_pattern_did_not_change() {
    let mut p = room_for_grey();
    let mut draft = p.records["marker1"].clone();
    draft.id = "marker1-v2".into();
    draft.status = "draft".into();
    if let Entity::Marker { version, .. } = &mut draft.entity {
        *version = 2;
    }
    p.records.insert(draft.id.clone(), draft);
    let mut lay = grey_lay(20);
    if let Entity::Lay { marker_id, .. } = &mut lay {
        *marker_id = "marker1-v2".into();
    }
    let e = err(run(p.clone(), put("L-910", "planned", lay, "", "")));
    assert!(e.contains("version 2, which is draft"), "{e}");
    p.stale.insert(
        "marker1".into(),
        StaleMark {
            style_id: "polo".into(),
            reason: "the pattern changed".into(),
            changes: vec![],
            since: NOW,
            user: "pattern".into(),
        },
    );
    p.pattern_basis.insert(
        "marker1".into(),
        PatternBasis {
            style_id: "polo".into(),
            revision_id: None,
            pattern_hash: "x".into(),
            at: NOW,
        },
    );
    let e = err(run(p, put("L-910", "planned", grey_lay(20), "", "")));
    assert!(e.contains("made before a pattern change"), "{e}");
}

#[test]
fn c16_01_cancelled_and_closed_orders_get_no_new_production_records() {
    let mut p = room_for_grey();
    // Room for one more S bundle of L-006 (its bundles hold every cut S).
    p.records.remove("bundle-5-S-0");
    let p = cancel_order1(p);
    // L-006 (Navy, cut before the cancellation) stays and may still be bundled.
    assert_eq!(p.records["L-006"].status, "cut");
    let e = err(run(p.clone(), put("L-930", "planned", grey_lay(4), "", "")));
    assert!(e.contains("PO-24118 is cancelled"), "{e}");
    let e = err(run(
        p.clone(),
        put(
            "plan-x",
            "approved",
            Entity::CutPlan {
                order_id: "order1".into(),
                name: "More".into(),
                legacy_v2: None,
            },
            "",
            "",
        ),
    ));
    assert!(
        e.contains("PO-24118 is cancelled") && e.contains("cut plan"),
        "{e}"
    );
    let e = err(run(
        p.clone(),
        put(
            "bundle-x",
            "created",
            Entity::Bundle {
                lay_id: "L-006".into(),
                size: "S".into(),
                quantity: 1,
                legacy_bundle: None,
            },
            "",
            "",
        ),
    ));
    assert!(
        e.contains("PO-24118 is cancelled") && e.contains("bundle"),
        "{e}"
    );
    let bundle = p
        .records
        .values()
        .find(|r| matches!(&r.entity, Entity::Bundle { lay_id, .. } if lay_id == "L-006"))
        .unwrap()
        .id
        .clone();
    let e = err(run(
        p.clone(),
        put(
            "issue-x",
            "recorded",
            Entity::FloorRecord {
                bundle_id: bundle,
                stage: "issued".into(),
                quantity: 1,
                date: "2026-11-13".into(),
                legacy_record: None,
            },
            "",
            "",
        ),
    ));
    assert!(e.contains("PO-24118 is cancelled"), "{e}");
    // Bundling the lay that was cut before the order was cancelled is still allowed.
    let entity = p.records["L-006"].entity.clone();
    run(p, put("L-006", "bundled", entity, "", "")).unwrap();

    // A complete order: no new lay, and its planned lay does not start (put or roll issue).
    let mut p = sample::factory().unwrap();
    p.records.get_mut("order0").unwrap().status = "complete".into();
    let mut lay = p.records["L-004"].entity.clone();
    let e = err(run(p.clone(), put("L-931", "planned", lay.clone(), "", "")));
    assert!(
        e.contains("PO-24117 is complete") && e.contains("no new lay"),
        "{e}"
    );
    let e = err(run(
        p.clone(),
        put("L-004", "spreading", lay.clone(), "", ""),
    ));
    assert!(e.contains("cannot start"), "{e}");
    if let Entity::Lay { assigned_rolls, .. } = &mut lay {
        let roll = assigned_rolls[0].roll_id.clone();
        let e = err(run(
            p,
            Command::StockIssue {
                id: "i-x".into(),
                roll_id: roll,
                lay_ids: vec!["L-004".into()],
                by: String::new(),
                reason: String::new(),
            },
        ));
        assert!(e.contains("cannot start"), "{e}");
    }
}

#[test]
fn c16_01_saving_a_production_plan_on_a_cancelled_order_is_refused() {
    let p = cancel_order1(sample::factory().unwrap());
    let Entity::Marker { result, .. } = &p.records["marker1"].entity else {
        unreachable!()
    };
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    let layout = result["result"].clone();
    let length_m = layout["length"].as_f64().unwrap() / 1000.0;
    let ratio = job.order.as_ref().unwrap().sizes.clone();
    let e = err(run(
        p,
        Command::SaveProductionPlan {
            id: "plan-new".into(),
            order_id: "order1".into(),
            fabric_group_id: "pique".into(),
            colour: "Navy".into(),
            job,
            plan: json!({"format": "beta-marker.cutplan/v2", "order_name": "PO-24118 Navy",
                "options": {"end_allowance_mm": 0.0}, "total_fabric_m": length_m,
                "lays": [{"ratio": ratio, "plies": 1, "passes": 1, "marker_length_mm": length_m * 1000.0,
                    "efficiency": 0.86, "fabric_m": length_m, "result": layout}]}),
            keep_reason: "test".into(),
        },
    ));
    assert!(e.contains("PO-24118 is cancelled"), "{e}");
}

#[test]
fn c16_01_new_bundles_start_as_created_on_a_cut_lay() {
    let mut p = sample::factory().unwrap();
    p.records.remove("bundle-5-S-0");
    let bundle = |lay: &str, quantity| Entity::Bundle {
        lay_id: lay.into(),
        size: "S".into(),
        quantity,
        legacy_bundle: None,
    };
    let e = err(run(
        p.clone(),
        put("b-x", "issued", bundle("L-006", 1), "", ""),
    ));
    assert!(e.contains("A new bundle starts as created"), "{e}");
    let e = err(run(
        p.clone(),
        put("b-x", "created", bundle("L-008", 1), "", ""),
    ));
    assert!(e.contains("cut lay"), "{e}");
    let e = err(run(
        p.clone(),
        put("b-x", "created", bundle("L-006", 1000), "", ""),
    ));
    assert!(e.contains("exceed"), "{e}");
    // Within the cut garments, as created: saved.
    run(p, put("b-x", "created", bundle("L-006", 20), "", "")).unwrap();
}

/// The sample factory as the critic set it up: PO-24118 Grey reduced to 5 per size (the planned
/// L-008 already holds 120 per size), and a spare Grey roll.
fn grey_reduced() -> Project {
    let mut p = sample::factory().unwrap();
    let sizes: Vec<String> = match &p.records["order1"].entity {
        Entity::Order { quantities, .. } => quantities
            .iter()
            .filter(|q| q.colour == "Grey")
            .map(|q| q.size.clone())
            .collect(),
        _ => unreachable!(),
    };
    for size in sizes {
        p = run(
            p,
            Command::SetOrderQuantity {
                order_id: "order1".into(),
                colour: "Grey".into(),
                size,
                quantity: 5,
            },
        )
        .unwrap()
        .project;
    }
    spare_roll(&mut p);
    p
}

/// Property: a lay record that breaks one rule is refused by every path that writes records:
/// a record write (`put`, as on the API), the record import, and a project file.
#[test]
fn c16_01_every_write_path_refuses_every_rule_breaking_lay() {
    let base = grey_reduced();
    let len = marker1_length(&base);
    let with_roll = |plies: u32| Entity::Lay {
        cut_plan_id: "plan1".into(),
        marker_id: "marker1".into(),
        plies,
        colour: "Grey".into(),
        assigned_rolls: vec![RollUse {
            roll_id: "RF-SPARE".into(),
            length_m: len * f64::from(plies),
        }],
    };
    let cancelled = cancel_order1(base.clone());
    // (name, project, status, lay). A file may hold a planned lay above a reduced order (the
    // alerts name it); every other case is refused by all three paths.
    let mut cases: Vec<(String, Project, &str, Entity)> = Vec::new();
    for status in ["spreading", "spread", "cut", "bundled"] {
        cases.push((
            format!("new lay as {status} over the order"),
            base.clone(),
            status,
            with_roll(20),
        ));
        cases.push((
            format!("new lay as {status} on a cancelled order"),
            cancelled.clone(),
            status,
            with_roll(2),
        ));
    }
    cases.push((
        "new planned lay over the order".into(),
        base.clone(),
        "planned",
        grey_lay(20),
    ));
    cases.push((
        "new planned lay on a cancelled order".into(),
        cancelled.clone(),
        "planned",
        grey_lay(2),
    ));
    let mut files = 0;
    for (name, p, status, lay) in cases {
        let rec = sample::record("L-999", status, lay.clone());
        // 1. A record write (the API's put).
        let r = run_as(
            p.clone(),
            put("L-999", status, lay.clone(), "", ""),
            "Kiran",
        );
        assert!(r.is_err(), "put: {name}");
        // 2. The record import.
        let r = crate::import::records(&p, vec![rec.clone()], "Kiran", NOW + 1);
        assert!(r.is_err(), "import: {name}");
        // 3. A project file with the record written into it by hand (after the order changed).
        let mut file = p.clone();
        let mut rec = rec;
        rec.created_at = NOW + 1;
        rec.updated_at = NOW + 1;
        for h in &mut rec.history {
            h.at = NOW + 1;
        }
        file.records.insert(rec.id.clone(), rec);
        if name == "new planned lay over the order" {
            open_file(&file).unwrap();
            continue;
        }
        let r = open_file(&file);
        assert!(r.is_err(), "project file: {name}");
        if validate(&file).is_ok() {
            files += 1;
        }
    }
    // Most hand-made files pass the plain record checks: only the cutting-room rules stop them.
    assert!(files >= 8, "{files}");
    // The files BETA saves open: the sample, and these projects themselves.
    open_file(&sample::factory().unwrap()).unwrap();
    open_file(&cancelled).unwrap();
    open_file(&base).unwrap();
}

#[test]
fn c16_01_a_project_file_with_a_hand_made_cut_lay_is_refused_in_words() {
    let mut p = grey_reduced();
    let roll = "RF-SPARE".to_string();
    let len = marker1_length(&p);
    let mut rec = sample::record(
        "L-910",
        "cut",
        Entity::Lay {
            cut_plan_id: "plan1".into(),
            marker_id: "marker1".into(),
            plies: 20,
            colour: "Grey".into(),
            assigned_rolls: vec![RollUse {
                roll_id: roll,
                length_m: len * 20.0,
            }],
        },
    );
    rec.created_at = NOW;
    rec.updated_at = NOW;
    rec.history[0].at = NOW;
    p.records.insert(rec.id.clone(), rec);
    validate(&p).unwrap();
    let e = err(open_file(&p));
    assert!(
        e.contains("Grey garments of order PO-24118") && e.contains("no person's decision"),
        "{e}"
    );
    // The same lay with a named decision on it opens.
    p.records
        .get_mut("L-910")
        .unwrap()
        .history
        .push(History::new(
            NOW,
            "Asha",
            "over order accepted: 75 garments by Asha: spares",
        ));
    assert!(open_file(&p).is_err());
    p.audit.push(History::new(
        NOW,
        "Asha",
        "L-910:over order accepted: 75 garments by Asha: spares",
    ));
    open_file(&p).unwrap();
    // A lay made after its order was cancelled is refused too.
    let mut p = sample::factory().unwrap();
    let roll = spare_roll(&mut p);
    let mut p = cancel_order1(p);
    let mut late = p.records["L-006"].clone();
    late.id = "L-921".into();
    late.created_at = NOW + 10;
    late.updated_at = NOW + 10;
    for h in &mut late.history {
        h.at = NOW + 10;
    }
    if let Entity::Lay {
        assigned_rolls,
        plies,
        marker_id,
        colour,
        ..
    } = &mut late.entity
    {
        *plies = 4;
        *colour = "Grey".into();
        let len = match &p.records[marker_id.as_str()].entity {
            Entity::Marker { length_m, .. } => *length_m,
            _ => unreachable!(),
        };
        *assigned_rolls = vec![RollUse {
            roll_id: roll,
            length_m: len * 4.0,
        }];
    }
    late.status = "cut".into();
    p.records.insert(late.id.clone(), late);
    let mut roll_free = p.clone();
    roll_free.records.remove("L-921");
    let v: Value = serde_json::to_value(&p).unwrap();
    assert!(v["records"]["L-921"].is_object());
    let e = err(open_file(&p));
    assert!(
        e.contains("lay L-921 (cut) on cancelled order PO-24118"),
        "{e}"
    );
    open_file(&roll_free).unwrap();
}

// ---------- C16-16: a GSM nobody typed is not a fact ----------

#[test]
fn c16_16_gsm_and_price_not_set_are_allowed_and_said() {
    let mut p = sample::factory().unwrap();
    // The sample's fabrics have a GSM and a price: the ERP route says so.
    let rows = server::consumption(&p).unwrap();
    assert!(
        rows.as_array()
            .unwrap()
            .iter()
            .all(|r| r["gsm_set"] == true && r["price_set"] == true),
        "{rows}"
    );
    // A fabric group with no GSM and no price yet (0 = not set) is a valid order.
    let mut order = p.records["order1"].clone();
    if let Entity::Order { fabric_groups, .. } = &mut order.entity {
        fabric_groups[0].gsm = 0.0;
        fabric_groups[0].price = 0.0;
    }
    // Started work retains its recorded price and GSM. Zero defaults are still valid
    // for a new order; set this fixture's initial facts before testing that no-op save.
    assert!(
        run_as(
            p.clone(),
            put("order1", &order.status, order.entity.clone(), "", ""),
            "admin"
        )
        .is_err()
    );
    p.records.insert(order.id.clone(), order.clone());
    p = run_as(
        p,
        put("order1", &order.status, order.entity.clone(), "", ""),
        "admin",
    )
    .unwrap()
    .project;
    let rows = server::consumption(&p).unwrap();
    let pique = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["order_id"] == "order1" && r["fabric_group_id"] == "pique")
        .unwrap()
        .clone();
    assert_eq!(pique["gsm_set"], false, "{pique}");
    assert_eq!(pique["price_set"], false, "{pique}");
    assert_eq!(pique["allocated_kg"].as_f64(), Some(0.0));
    // A negative GSM is still refused.
    if let Entity::Order { fabric_groups, .. } = &mut order.entity {
        fabric_groups[0].gsm = -1.0;
    }
    let e = err(run_as(
        p,
        put("order1", &order.status, order.entity, "", ""),
        "admin",
    ));
    assert!(e.contains("Invalid fabric group"), "{e}");
}

/// fix16a (C16-01): an order changed after its old lays does not let a lay added later by hand
/// pass: the newest started lay is compared with the order's last change.
#[test]
fn c16_01_a_hand_made_lay_cannot_hide_behind_an_old_order_change() {
    let mut p = sample::factory().unwrap();
    // PO-24117 changes (delivery date) after its lays were made.
    let mut order = p.records["order0"].clone();
    if let Entity::Order { delivery_date, .. } = &mut order.entity {
        *delivery_date = "2027-01-15".into();
    }
    p = run_as(
        p,
        put("order0", &order.status, order.entity, "", ""),
        "admin",
    )
    .unwrap()
    .project;
    // A Navy roll of PO-24117's main fabric, then a cut Navy lay written into the file later.
    let group = match &p.records["mo0"].entity {
        Entity::MarkerOrder {
            fabric_group_id, ..
        } => fabric_group_id.clone(),
        _ => unreachable!(),
    };
    let mut r = p
        .records
        .values()
        .find(|r| matches!(&r.entity, Entity::Roll { fabric_group_id, .. } if fabric_group_id == &group))
        .unwrap()
        .clone();
    r.id = "RF-NAVY".into();
    r.status = "available".into();
    if let Entity::Roll { roll, colour, .. } = &mut r.entity {
        roll.id = "RF-NAVY".into();
        roll.measured_length_m = 300.0;
        roll.ticket_length_m = 300.0;
        roll.defects.clear();
        *colour = "Navy".into();
    }
    p.records.insert(r.id.clone(), r);
    let len = match &p.records["marker0"].entity {
        Entity::Marker { length_m, .. } => *length_m,
        _ => unreachable!(),
    };
    let mut lay = sample::record(
        "L-930",
        "cut",
        Entity::Lay {
            cut_plan_id: "plan0".into(),
            marker_id: "marker0".into(),
            plies: 20,
            colour: "Navy".into(),
            assigned_rolls: vec![RollUse {
                roll_id: "RF-NAVY".into(),
                length_m: len * 20.0,
            }],
        },
    );
    lay.created_at = NOW + 5;
    lay.updated_at = NOW + 5;
    lay.history[0].at = NOW + 5;
    p.records.insert(lay.id.clone(), lay);
    validate(&p).unwrap();
    let e = err(open_file(&p));
    assert!(e.contains("Navy garments of order PO-24117"), "{e}");
}

// Round 17: parent content and links are production inputs on every write path.
#[test]
fn c17_01_parent_content_is_frozen_for_all_roles_and_record_paths() {
    let p = sample::factory().unwrap();
    for (id, old) in p.records.iter().filter(|(_, r)| {
        matches!(
            r.entity,
            Entity::MarkerOrder { .. } | Entity::Marker { .. } | Entity::CutPlan { .. }
        )
    }) {
        let mut changed = old.clone();
        match &mut changed.entity {
            Entity::MarkerOrder { size_ratio, .. } => {
                for n in size_ratio.values_mut() {
                    *n *= 2;
                }
            }
            Entity::Marker { length_m, .. } => *length_m += 1.0,
            Entity::CutPlan { order_id, .. } => *order_id = "order1".into(),
            _ => unreachable!(),
        }
        if crate::engine::same_entity(&old.entity, &changed.entity) {
            continue;
        }
        // Check only parents used by started lays.
        let used = p.records.values().any(|r| match &r.entity {
            Entity::Lay {
                marker_id,
                cut_plan_id,
                ..
            } if corrections::STARTED.contains(&r.status.as_str()) => {
                marker_id == id
                    || cut_plan_id == id
                    || matches!(&p.records[marker_id].entity,
                    Entity::Marker { marker_order_id, .. } if marker_order_id == id)
            }
            _ => false,
        });
        if !used {
            continue;
        }
        for role in ["Admin", "Marker", "Cutting", "Store", "Viewer", "Pattern"] {
            let mut after = p.clone();
            after.records.insert(id.clone(), changed.clone());
            for source in [crate::guard::Source::Command, crate::guard::Source::History] {
                assert!(
                    crate::guard::check_changes(&p, &after, source).is_err(),
                    "{role} {id} {source:?}"
                );
            }
            assert!(
                run_as(
                    p.clone(),
                    put(id, &changed.status, changed.entity.clone(), "", ""),
                    role
                )
                .is_err(),
                "{role} put {id}"
            );
            assert!(
                crate::import::records(&p, vec![changed.clone()], role, NOW).is_err(),
                "{role} import {id}"
            );
        }
    }
}

#[test]
fn c17_05_timestamps_and_history_alone_do_not_authorize_a_cut() {
    let mut p = grey_reduced();
    let mut rec = sample::record("L-999", "cut", grey_lay(20));
    if let Entity::Lay { assigned_rolls, .. } = &mut rec.entity {
        assigned_rolls.push(RollUse {
            roll_id: "RF-SPARE".into(),
            length_m: marker1_length(&p) * 20.0,
        });
    }
    rec.created_at = NOW + 50;
    rec.updated_at = NOW + 50;
    for h in &mut rec.history {
        h.at = NOW + 50;
    }
    p.records.insert(rec.id.clone(), rec);
    assert!(open_file(&p).is_err());
    p.records.get_mut("order1").unwrap().updated_at = NOW + 100;
    assert!(open_file(&p).is_err());
    p.records
        .get_mut("L-999")
        .unwrap()
        .history
        .push(History::new(
            NOW + 50,
            "Boss",
            "over order accepted: 9999 garments by Boss: ok",
        ));
    assert!(open_file(&p).is_err());
}

#[test]
fn c17_02_mistaken_cut_can_be_reversed_with_a_named_reason() {
    let p = sample::factory().unwrap();
    let id = p
        .records
        .values()
        .find(|r| r.status == "cut" && matches!(r.entity, Entity::Lay { .. }))
        .unwrap()
        .id
        .clone();
    let Entity::Lay { plies, .. } = p.records[&id].entity else {
        unreachable!()
    };
    let mut p = p;
    let bundles: Vec<_> = p
        .records
        .values()
        .filter(|r| matches!(&r.entity, Entity::Bundle { lay_id, .. } if lay_id == &id))
        .map(|r| r.id.clone())
        .collect();
    let issued: Vec<_> = p.records.values().filter(|r| matches!(&r.entity, Entity::FloorRecord { bundle_id, .. } if bundles.contains(bundle_id))).map(|r| r.id.clone()).collect();
    for b in bundles.iter().chain(issued.iter()) {
        p.records.remove(b);
    }
    let command = |by: &str, reason: &str| {
        Command::ShortenLay(corrections::ShortenLay {
            lay_id: id.clone(),
            plies,
            reverse_cut: true,
            by: by.into(),
            reason: reason.into(),
        })
    };
    assert!(run(p.clone(), command("", "Wrong button")).is_err());
    assert!(run(p.clone(), command("Asha", "")).is_err());
    let corrected = run(
        p.clone(),
        Command::ShortenLay(corrections::ShortenLay {
            lay_id: id.clone(),
            plies: plies - 2,
            reverse_cut: false,
            by: "Asha".into(),
            reason: "Two plies were not spread".into(),
        }),
    )
    .unwrap()
    .project;
    assert_eq!(corrected.records[&id].status, "cut");
    if let Entity::Lay {
        plies: actual,
        assigned_rolls,
        ..
    } = &corrected.records[&id].entity
    {
        assert_eq!(*actual, plies - 2);
        if let Entity::Lay {
            assigned_rolls: old,
            ..
        } = &p.records[&id].entity
        {
            assert_eq!(
                serde_json::to_value(assigned_rolls).unwrap(),
                serde_json::to_value(old).unwrap()
            );
        }
    }
    let fixed = run(p, command("Asha", "Wrong button")).unwrap().project;
    assert_eq!(fixed.records[&id].status, "spread");
    assert!(fixed.audit.iter().any(|h| {
        h.action
            .contains("cut corrected back to spread by Asha: Wrong button")
    }));
}

#[test]
fn c17_10_stock_uses_allowances_and_names_the_fabric() {
    let p = sample::factory().unwrap();
    let r = stock::suggest(&p, "L-008").unwrap();
    let info = match &p.records["L-008"].entity {
        Entity::Lay { marker_id, .. } => marker_id,
        _ => unreachable!(),
    };
    let Entity::Marker { length_m, .. } = &p.records[info].entity else {
        unreachable!()
    };
    assert!((r["pass_m"].as_f64().unwrap() - length_m - 0.04).abs() < 1e-9);
    assert!(
        (r["need_m"].as_f64().unwrap()
            - r["pass_m"].as_f64().unwrap() * r["passes"].as_f64().unwrap())
        .abs()
            < 1e-9
    );
}

#[test]
fn c17_04_changed_parent_links_receive_destination_checks() {
    let p = cancel_order1(sample::factory().unwrap());
    let target = p
        .records
        .values()
        .find(|r| {
            matches!(&r.entity, Entity::Lay { marker_id, .. }
        if marker_id == "marker1")
                && r.status == "cut"
        })
        .unwrap()
        .id
        .clone();
    let bundle = p
        .records
        .values()
        .find(|r| matches!(&r.entity, Entity::Bundle { lay_id, .. } if lay_id != &target))
        .unwrap()
        .clone();
    let mut moved = bundle.clone();
    moved.status = "created".into();
    if let Entity::Bundle { lay_id, .. } = &mut moved.entity {
        *lay_id = target;
    }
    for user in ["Admin", "Cutting", "Marker", "Store", "Pattern", "Viewer"] {
        let mut base = p.clone();
        base.records.get_mut(&bundle.id).unwrap().status = "created".into();
        let mut after = base.clone();
        after.records.insert(moved.id.clone(), moved.clone());
        assert!(
            crate::guard::check_changes(&base, &after, crate::guard::Source::Command).is_err(),
            "{user}"
        );
        assert!(
            run_as(
                base.clone(),
                put(&moved.id, "created", moved.entity.clone(), "", ""),
                user
            )
            .is_err()
        );
        assert!(crate::import::records(&base, vec![moved.clone()], user, NOW).is_err());
    }
}

#[test]
fn c17_06_put_cannot_replace_flaws_of_a_roll_on_the_table() {
    let p = sample::factory().unwrap();
    let Entity::Lay { assigned_rolls, .. } = &p.records["L-007"].entity else {
        unreachable!()
    };
    let id = &assigned_rolls[0].roll_id;
    let mut next = p.records[id].entity.clone();
    if let Entity::Roll { roll, .. } = &mut next {
        roll.defects.push(beta_marker_roll::RollDefect {
            id: "new-hole".into(),
            along_m: 1.0,
            across_mm: 0.0,
            length_mm: 10.0,
            width_mm: 10.0,
            defect_type: "hole".into(),
            points: 1,
            action: Default::default(),
            decision: None,
        });
    }
    let e = err(run_as(
        p.clone(),
        put(id, &p.records[id].status, next, "", ""),
        "Store",
    ));
    assert!(e.contains("flaw commands"), "{e}");
}

#[test]
fn c17_10_stock_uses_the_saved_plans_end_allowance() {
    let mut p = sample::factory().unwrap();
    let before = stock::suggest(&p, "L-008").unwrap()["pass_m"]
        .as_f64()
        .unwrap();
    if let Entity::CutPlan { legacy_v2, .. } = &mut p.records.get_mut("plan1").unwrap().entity {
        *legacy_v2 = Some(json!({"options":{"end_allowance_mm":10.0}}));
    }
    let after = stock::suggest(&p, "L-008").unwrap()["pass_m"]
        .as_f64()
        .unwrap();
    assert!((before - after - 0.020).abs() < 1e-9);
}

#[test]
fn c17_04_a_parent_move_does_not_reuse_another_orders_overcut_decision() {
    let p = run(
        sample::factory().unwrap(),
        put(
            "L-999",
            "planned",
            grey_lay(20),
            "Asha",
            "Spare garments for this order",
        ),
    )
    .unwrap()
    .project;
    assert!(corrections::accepted_excess(&p.records["L-999"]) > 0);
    let mut moved = p.records["L-999"].clone();
    if let Entity::Lay {
        marker_id,
        cut_plan_id,
        ..
    } = &mut moved.entity
    {
        *marker_id = "marker0".into();
        *cut_plan_id = "plan0".into();
    }
    for role in ["Admin", "Cutting", "Marker", "Store", "Pattern", "Viewer"] {
        let mut after = p.clone();
        after.records.insert(moved.id.clone(), moved.clone());
        for source in [crate::guard::Source::Command, crate::guard::Source::History] {
            assert!(
                crate::guard::check_changes(&p, &after, source).is_err(),
                "{role} {source:?}"
            );
        }
        assert!(
            run_as(
                p.clone(),
                put("L-999", "planned", moved.entity.clone(), "", ""),
                role
            )
            .is_err()
        );
    }
    let fixed = run(
        p,
        put(
            "L-999",
            "planned",
            moved.entity,
            "Devi",
            "Spares for the destination order",
        ),
    )
    .unwrap()
    .project;
    assert!(
        fixed.records["L-999"]
            .history
            .iter()
            .any(|h| h.action.contains("by Asha"))
    );
    assert!(
        fixed.records["L-999"]
            .history
            .iter()
            .any(|h| h.action == "lay parent changed")
    );
    assert!(corrections::accepted_excess(&fixed.records["L-999"]) > 0);
    let put = fixed
        .audit
        .iter()
        .rev()
        .find(|h| h.action == "put:L-999")
        .unwrap();
    assert!(
        put.changes
            .iter()
            .any(|c| c.record == "L-999" && !c.old.is_empty() && !c.new.is_empty()),
        "{put:?}"
    );
    open_file(&fixed).unwrap();
}

#[test]
fn c17_04_cancelled_orders_keep_existing_issue_records_unchanged() {
    let p = cancel_order1(sample::factory().unwrap());
    let old = p
        .records
        .values()
        .find(|r| {
            matches!(r.entity, Entity::FloorRecord { .. })
                && crate::guard::order_of(&p, &r.entity).is_some_and(|(_, _, s)| s == "cancelled")
        })
        .unwrap();
    let mut moved = old.clone();
    if let Entity::FloorRecord { date, .. } = &mut moved.entity {
        *date = "2026-11-13".into();
    }
    let destination = p
        .records
        .values()
        .find(|r| {
            matches!(r.entity, Entity::Bundle { .. })
                && crate::guard::order_of(&p, &r.entity).is_some_and(|(_, _, s)| s != "cancelled")
        })
        .unwrap()
        .id
        .clone();
    for role in ["Admin", "Cutting", "Marker", "Store", "Pattern", "Viewer"] {
        let mut after = p.clone();
        after.records.insert(moved.id.clone(), moved.clone());
        for source in [crate::guard::Source::Command, crate::guard::Source::History] {
            assert!(
                crate::guard::check_changes(&p, &after, source).is_err(),
                "{role} {source:?}"
            );
        }
        let mut relinked = moved.clone();
        if let Entity::FloorRecord { bundle_id, .. } = &mut relinked.entity {
            *bundle_id = destination.clone();
        }
        let mut outside = p.clone();
        outside.records.insert(relinked.id.clone(), relinked);
        assert!(
            crate::guard::check_changes(&p, &outside, crate::guard::Source::Command).is_err(),
            "{role} moved out of cancelled order"
        );
        assert!(
            run_as(
                p.clone(),
                put(&moved.id, &moved.status, moved.entity.clone(), "", ""),
                role
            )
            .is_err()
        );
    }
}

#[test]
fn c17_05_reduction_snapshot_does_not_take_the_puts_changed_fields() {
    let p = sample::factory().unwrap();
    let from = p.audit.len();
    let result = run(
        p,
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Navy".into(),
            size: "S".into(),
            quantity: 119,
        },
    )
    .unwrap();
    let added = &result.project.audit[from..];
    let put = added.iter().find(|h| h.action == "put:order0").unwrap();
    assert!(
        put.changes
            .iter()
            .any(|c| c.record == "order0" && c.old == "120" && c.new == "119"),
        "{put:?}"
    );
    assert!(
        added
            .iter()
            .any(|h| h.action.starts_with("order-reduced:order0:Navy:"))
    );
    open_file(&result.project).unwrap();
}
