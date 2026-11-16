//! Round 1.1 fixes (fixrust11): approved markers reach the cut planner (C11-65).
use crate::*;
use serde_json::{Value, json};

const NOW: u64 = 1_793_700_000_000;
fn run_as(p: Project, command: Command, user: &str) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: user.into(),
        now: NOW,
    })
}

fn polo_marker(p: &Project) -> (beta_marker_core::Job, Value) {
    let Entity::Marker { result, .. } = &p.records["marker1"].entity else {
        unreachable!()
    };
    let job = serde_json::from_value(result["job"].clone()).unwrap();
    (job, result["result"].clone())
}

#[test]
fn plan_markers_lists_the_orders_approved_marker_and_limits() {
    let p = sample::factory().unwrap();
    let r = run_as(
        p.clone(),
        Command::PlanMarkers {
            order_id: "order1".into(),
            fabric_group_id: "pique".into(),
        },
        "viewer",
    )
    .unwrap();
    let markers = r.data["markers"].as_array().unwrap();
    assert_eq!(markers.len(), 1, "{markers:?}");
    assert_eq!(markers[0]["name"], "pique-SXXL-175");
    assert_eq!(markers[0]["garments"], 5);
    assert_eq!(markers[0]["approved"], true);
    assert!(markers[0]["result"]["placements"].is_array());
    assert_eq!(r.data["max_garments_per_marker"], 5);
    // The draft width trial and the rib marker are not offered.
    assert!(markers.iter().all(|m| m["id"] != "draft1"));
    let rib = run_as(
        p.clone(),
        Command::PlanMarkers {
            order_id: "order1".into(),
            fabric_group_id: "rib1".into(),
        },
        "viewer",
    )
    .unwrap();
    assert!(
        rib.data["markers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["name"].as_str().unwrap().starts_with("RIB"))
    );
    assert!(
        run_as(
            p,
            Command::PlanMarkers {
                order_id: "order1".into(),
                fabric_group_id: "nope".into()
            },
            "viewer"
        )
        .is_err()
    );
}

fn save(p: Project, total_m: f64, keep_reason: &str) -> anyhow::Result<Response> {
    let (job, layout) = polo_marker(&p);
    let ratio = job.order.as_ref().unwrap().sizes.clone();
    let length_m = layout["length"].as_f64().unwrap() / 1000.0;
    let lay = json!({"ratio": ratio, "plies": 120, "passes": 120, "marker_length_mm": length_m * 1000.0,
        "efficiency": 0.86, "fabric_m": total_m, "result": layout});
    let quantities: Value = ratio
        .keys()
        .map(|s| (s.clone(), json!(120)))
        .collect::<serde_json::Map<_, _>>()
        .into();
    run_as(
        p,
        Command::SaveProductionPlan {
            id: format!("plan-grey-{}", keep_reason.len()),
            order_id: "order1".into(),
            fabric_group_id: "pique".into(),
            colour: "Grey".into(),
            job,
            plan: json!({"format": "beta-marker.cutplan/v2", "order_name": "PO-24118 Grey",
                "options": {"end_allowance_mm": 0.0}, "ordered": quantities, "planned": quantities,
                "total_fabric_m": total_m, "lays": [lay]}),
            keep_reason: keep_reason.into(),
        },
        "cutting",
    )
}

/// The sample has planned every colour; order 120 more Grey of each size.
fn more_grey(mut p: Project) -> Project {
    let Some(Record {
        entity: Entity::Order { quantities, .. },
        ..
    }) = p.records.get_mut("order1")
    else {
        unreachable!()
    };
    for q in quantities.iter_mut().filter(|q| q.colour == "Grey") {
        q.quantity += 120;
    }
    p
}

#[test]
fn a_plan_that_wastes_fabric_against_the_approved_marker_is_not_saved() {
    let p = more_grey(sample::factory().unwrap());
    let (_, layout) = polo_marker(&p);
    let alone = 120.0 * layout["length"].as_f64().unwrap() / 1000.0;
    // A plan 4.2% longer than the approved marker alone (the C11-65 case) is refused.
    let error = save(p.clone(), alone * 1.042, "").unwrap_err().to_string();
    assert!(error.starts_with("Not saved: this plan needs"), "{error}");
    assert!(error.contains("pique-SXXL-175"), "{error}");
    assert!(error.contains(&format!("{alone:.2} m")), "{error}");
    // The same plan is kept with a stated reason, and the reason is audited.
    let kept = save(p.clone(), alone * 1.042, "Shorter table this week").unwrap();
    assert!(kept.project.audit.iter().any(|h| {
        h.action
            .ends_with("kept-more-fabric:Shorter table this week")
    }));
    // A plan that needs no more fabric than the approved marker saves as before.
    assert!(save(p, alone, "").is_ok());
}

fn roll_register(p: &Project, query: Value) -> Value {
    run_as(
        p.clone(),
        Command::RollRegister(serde_json::from_value(query).unwrap()),
        "viewer",
    )
    .unwrap()
    .data
}

#[test]
fn the_job_database_is_the_one_roll_store() {
    let p = sample::factory().unwrap();
    // C11-13: the register view comes from the job database records, not a second copy.
    let all = roll_register(&p, json!({"all": true}));
    let in_db = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Roll { .. }))
        .count();
    assert_eq!(all["register"]["rolls"].as_array().unwrap().len(), in_db);
    let po = roll_register(&p, json!({"order_id": "order0"}));
    let rows = po["rows"].as_array().unwrap();
    assert!(!rows.is_empty());
    assert!(
        rows.iter()
            .all(|r| ["jersey", "rib0"].contains(&r["fabric_group_id"].as_str().unwrap()))
    );
    assert!(
        rows.iter()
            .all(|r| !["consumed", "quarantined"].contains(&r["status"].as_str().unwrap()))
    );

    // Moving an old browser register in: preview first, then receive.
    let existing_id = rows[0]["id"].as_str().unwrap().to_string();
    let existing: beta_marker_roll::Roll =
        serde_json::from_value(po["register"]["rolls"][0].clone()).unwrap();
    let mut fresh = existing.clone();
    fresh.id = "R-NEW-1".into();
    let colour = rows[0]["colour"].as_str().unwrap().to_string();
    let group = rows[0]["fabric_group_id"].as_str().unwrap().to_string();
    let receive = |p: Project, rolls: Vec<beta_marker_roll::Roll>, dry_run: bool| {
        run_as(
            p,
            Command::ReceiveRolls(crate::rolls::ReceiveRolls {
                order_id: "order0".into(),
                fabric_group_id: group.clone(),
                colour: colour.clone(),
                register: beta_marker_roll::RollRegister { rolls },
                dry_run,
            }),
            "store",
        )
    };
    let preview = receive(p.clone(), vec![existing.clone(), fresh.clone()], true).unwrap();
    assert_eq!(preview.data["added"], json!(["R-NEW-1"]));
    assert_eq!(
        preview.project.revision, p.revision,
        "a preview changes nothing"
    );
    let done = receive(p.clone(), vec![existing.clone(), fresh.clone()], false).unwrap();
    assert_eq!(done.data["added"], json!(["R-NEW-1"]));
    assert!(done.project.records.contains_key("R-NEW-1"));
    let after = roll_register(&done.project, json!({"order_id": "order0"}));
    assert_eq!(after["rows"].as_array().unwrap().len(), rows.len() + 1);
    // A roll already cut into a lay is never overwritten by an old copy.
    let used = p
        .records
        .values()
        .find_map(|r| match &r.entity {
            Entity::Lay {
                cut_plan_id,
                assigned_rolls,
                ..
            } if cut_plan_id == "plan0" && !assigned_rolls.is_empty() => {
                Some(assigned_rolls[0].roll_id.clone())
            }
            _ => None,
        })
        .unwrap();
    let Entity::Roll {
        roll: used_roll,
        fabric_group_id,
        colour: used_colour,
    } = &p.records[&used].entity
    else {
        unreachable!()
    };
    let mut changed = used_roll.clone();
    changed.measured_length_m += 5.0;
    let conflict = run_as(
        p.clone(),
        Command::ReceiveRolls(crate::rolls::ReceiveRolls {
            order_id: "order0".into(),
            fabric_group_id: fabric_group_id.clone(),
            colour: used_colour.clone(),
            register: beta_marker_roll::RollRegister {
                rolls: vec![changed],
            },
            dry_run: false,
        }),
        "store",
    );
    let conflict = conflict.unwrap();
    assert!(
        conflict.data["conflicts"][0]
            .as_str()
            .unwrap()
            .starts_with(&format!("{used}: already in the job database"))
    );
    assert_eq!(conflict.project.revision, p.revision);
    let _ = existing_id;
}

#[test]
fn an_order_is_not_fully_planned_while_its_rib_has_no_lay() {
    // C11-07: PO-24118 has main fabric lays and an approved rib marker, but no rib lay.
    let p = sample::factory().unwrap();
    let rows = progress(&p, "order1").unwrap();
    let navy_s = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["colour"] == "Navy" && r["size"] == "S")
        .unwrap();
    assert!(navy_s["planned"].as_u64().unwrap() > 0);
    assert_eq!(navy_s["planned_complete"], 0, "{navy_s}");
    assert_eq!(navy_s["planned_by_group"]["rib1"], 0);
    let t = totals(&p, Some("order1")).unwrap();
    assert!(t["planned_complete"].as_u64().unwrap() < t["planned"].as_u64().unwrap());
    let gaps = crate::engine::fabric_gaps(&p, "order1").unwrap();
    assert!(
        gaps.iter()
            .any(|g| g.starts_with("1x1 rib 240 GSM: no lay yet for Navy, Red and Grey")),
        "{gaps:?}"
    );
    let alerts = run_as(
        p,
        Command::Alerts {
            date: "2026-11-01".into(),
        },
        "viewer",
    )
    .unwrap();
    assert!(
        alerts.data.as_array().unwrap().iter().any(|a| a["text"]
            .as_str()
            .unwrap()
            .starts_with("PO-24118: 1x1 rib 240 GSM: no lay yet for Navy, Red and Grey")),
        "{}",
        alerts.data
    );
}
