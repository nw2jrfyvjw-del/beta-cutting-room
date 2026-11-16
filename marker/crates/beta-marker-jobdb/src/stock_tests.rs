//! stock10 acceptance tests: returns, remnants, allocation, overcut and multi-colour plans.
use crate::stock::*;
use crate::*;
use serde_json::json;

const NOW: u64 = 1793400000000;
fn sample() -> Project {
    sample::factory().unwrap()
}
fn run_as(p: Project, command: Command, user: &str) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: user.into(),
        now: NOW,
    })
}
fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    run_as(p, command, "store")
}
fn err(r: anyhow::Result<Response>) -> String {
    match r {
        Ok(_) => panic!("expected a refusal"),
        Err(e) => e.to_string(),
    }
}
fn ret(id: &str, roll: &str, length_m: f64, shade: bool, inspected: bool) -> Command {
    Command::StockReturn(ReturnInput {
        id: id.into(),
        roll_id: roll.into(),
        remnant_id: None,
        length_m,
        width_mm: None,
        start_m: None,
        shade_verified: shade,
        shade_group: None,
        inspected,
        new_defects: vec![],
        note: String::new(),
    })
}
fn issue(id: &str, roll: &str, lays: &[&str]) -> Command {
    Command::StockIssue {
        by: String::new(),
        reason: String::new(),
        id: id.into(),
        roll_id: roll.into(),
        lay_ids: lays.iter().map(|s| s.to_string()).collect(),
    }
}
fn new_lay(p: Project, id: &str, colour: &str, passes: u32, rolls: Vec<RollUse>) -> Project {
    // fix16a (C16-01): the sample's colours are fully planned, so a lay made by a record write is
    // above the order and needs a named decision.
    run_as(
        p,
        Command::Put {
            by: "Test lead".into(),
            reason: "extra test lay above the order".into(),
            id: id.into(),
            status: "planned".into(),
            entity: Entity::Lay {
                cut_plan_id: "plan0".into(),
                marker_id: "marker0".into(),
                plies: passes,
                colour: colour.into(),
                assigned_rolls: rolls,
            },
        },
        "cutting",
    )
    .unwrap()
    .project
}
fn marker0_length(p: &Project) -> f64 {
    match &p.records["marker0"].entity {
        Entity::Marker { length_m, .. } => *length_m,
        _ => unreachable!(),
    }
}
fn free(p: &Project, roll: &str) -> f64 {
    let rows = list(p).unwrap();
    rows["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == roll)
        .unwrap()["free_m"]
        .as_f64()
        .unwrap()
}

#[test]
fn issue_return_allocate_reopen_never_double_allocates() {
    let p = sample();
    let len = marker0_length(&p) + 0.04;
    // RF-26-009 is Red jersey. Lay L-003 (spreading) uses three passes of it.
    let r = run(p, issue("i1", "RF-26-009", &["L-003"])).unwrap();
    assert_eq!(r.project.records["RF-26-009"].status, "reserved");
    let e = err(run(r.project.clone(), issue("i2", "RF-26-009", &["L-003"])));
    assert!(e.contains("already on the cutting table"), "{e}");
    let e = err(run(
        r.project.clone(),
        ret("r0", "RF-26-009", 115.0, true, true),
    ));
    assert!(e.contains("not used by its lays"), "{e}");
    let r = run(r.project, ret("r1", "RF-26-009", 100.0, true, true)).unwrap();
    assert_eq!(r.data["remnant_id"], "RF-26-009-R1");
    let p = r.project;
    assert_eq!(p.records["RF-26-009"].status, "consumed");
    assert_eq!(p.records["RF-26-009-R1"].status, "available");
    assert_eq!(p.records["L-003"].status, "spreading");
    // Same action again: the saved result, no new revision.
    let again = run(p.clone(), ret("r1", "RF-26-009", 100.0, true, true)).unwrap();
    assert_eq!(again.project.revision, p.revision);
    assert_eq!(again.data["replay"], true);
    // The same retry after the project went through JSON (a browser tab) is still a replay.
    let reopened = open(&save(&p).unwrap()).unwrap();
    let again = run(reopened, ret("r1", "RF-26-009", 100.0, true, true)).unwrap();
    assert_eq!(again.data["replay"], true);
    // Same action ID with other details is refused.
    let e = err(run(p.clone(), ret("r1", "RF-26-009", 90.0, true, true)));
    assert!(e.contains("other details"), "{e}");

    // A second lay takes the remnant: best fit is the only Red piece that holds 20 passes.
    let p = new_lay(p, "L-RED-2", "Red", 20, vec![]);
    let s = suggest(&p, "L-RED-2").unwrap();
    assert_eq!(s["kind"], "single");
    assert_eq!(s["allocations"][0]["roll_id"], "RF-26-009-R1");
    let allocations: Vec<RollUse> = serde_json::from_value(s["allocations"].clone()).unwrap();
    let p = run(
        p,
        Command::StockAllocate {
            id: "a1".into(),
            lay_id: "L-RED-2".into(),
            allocations,
        },
    )
    .unwrap()
    .project;

    // Reopen the saved project file: the ledger and links survive.
    let p = open(&save(&p).unwrap()).unwrap();
    assert_eq!(p.stock.remnants["RF-26-009-R1"].parent_roll_id, "RF-26-009");
    let left = free(&p, "RF-26-009-R1");
    assert!((left - (100.0 - 20.0 * len)).abs() < 1e-6, "{left}");

    // A third lay cannot take cloth that is already allocated.
    let p = new_lay(p, "L-RED-3", "Red", 30, vec![]);
    let e = err(run(
        p.clone(),
        Command::StockAllocate {
            id: "a2".into(),
            lay_id: "L-RED-3".into(),
            allocations: vec![RollUse {
                roll_id: "RF-26-009-R1".into(),
                length_m: 30.0 * len,
            }],
        },
    ));
    assert!(e.contains("m free") && e.contains("L-RED-2"), "{e}");
    // A direct record edit cannot do it either: the Rust validator counts all lays.
    let e = err(run_as(
        p.clone(),
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "L-RED-3".into(),
            status: "planned".into(),
            entity: Entity::Lay {
                cut_plan_id: "plan0".into(),
                marker_id: "marker0".into(),
                plies: 30,
                colour: "Red".into(),
                assigned_rolls: vec![RollUse {
                    roll_id: "RF-26-009-R1".into(),
                    length_m: 30.0 * len,
                }],
            },
        },
        "cutting",
    ));
    assert!(e.contains("over allocated"), "{e}");
    // The closed parent cannot be returned, issued or allocated again.
    let e = err(run(p.clone(), ret("r2", "RF-26-009", 1.0, true, true)));
    assert!(
        e.contains("already returned as remnant RF-26-009-R1"),
        "{e}"
    );
    let e = err(run(p.clone(), issue("i3", "RF-26-009", &["L-RED-3"])));
    assert!(e.contains("used up"), "{e}");
    let e = err(run(
        p.clone(),
        Command::StockAllocate {
            id: "a3".into(),
            lay_id: "L-RED-3".into(),
            allocations: vec![RollUse {
                roll_id: "RF-26-009".into(),
                length_m: 30.0 * len,
            }],
        },
    ));
    assert!(e.contains("Use its remnant RF-26-009-R1"), "{e}");
    // Re-opening the parent by a record edit breaks the remnant link and is refused.
    let mut parent = p.records["RF-26-009"].clone();
    parent.status = "available".into();
    let e = err(run_as(
        p.clone(),
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: parent.id.clone(),
            status: "available".into(),
            entity: parent.entity,
        },
        "admin",
    ));
    assert!(e.contains("must stay closed"), "{e}");
    // The remnant cannot grow either.
    let mut grown = p.records["RF-26-009-R1"].entity.clone();
    if let Entity::Roll { roll, .. } = &mut grown {
        roll.measured_length_m = 105.0;
        roll.ticket_length_m = 105.0;
    }
    let e = err(run_as(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "RF-26-009-R1".into(),
            status: "available".into(),
            entity: grown,
        },
        "admin",
    ));
    assert!(e.contains("more cloth than was received"), "{e}");
}

#[test]
fn unchecked_end_is_held_until_shade_and_inspection_are_checked() {
    let p = run(sample(), issue("i1", "RF-26-009", &["L-003"]))
        .unwrap()
        .project;
    let r = run(p, ret("r1", "RF-26-009", 50.0, false, true)).unwrap();
    assert_eq!(r.data["status"], "quarantined");
    assert_eq!(r.data["hold"], "Shade is not checked.");
    let p = r.project;
    match &p.records["RF-26-009-R1"].entity {
        Entity::Roll { roll, .. } => assert_eq!(roll.shade_group, UNCHECKED_SHADE),
        _ => unreachable!(),
    }
    let p = new_lay(p, "L-RED-2", "Red", 10, vec![]);
    let len = marker0_length(&p) + 0.04;
    let take = |id: &str| Command::StockAllocate {
        id: id.into(),
        lay_id: "L-RED-2".into(),
        allocations: vec![RollUse {
            roll_id: "RF-26-009-R1".into(),
            length_m: 10.0 * len,
        }],
    };
    let e = err(run(p.clone(), take("a1")));
    assert!(e.contains("on hold"), "{e}");
    assert_eq!(
        suggest(&p, "L-RED-2").unwrap()["kind"],
        serde_json::Value::Null
    );
    // Releasing it by a record edit is refused: it never inherits the parent's checks.
    let rec = p.records["RF-26-009-R1"].clone();
    let e = err(run_as(
        p.clone(),
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: rec.id.clone(),
            status: "available".into(),
            entity: rec.entity,
        },
        "admin",
    ));
    assert!(e.contains("must stay on hold"), "{e}");
    let e = err(run(
        p.clone(),
        Command::StockVerify {
            id: "v0".into(),
            roll_id: "RF-26-009-R1".into(),
            shade_group: UNCHECKED_SHADE.into(),
            defects: None,
            note: String::new(),
        },
    ));
    assert!(e.contains("shade card"), "{e}");
    let p = run(
        p,
        Command::StockVerify {
            id: "v1".into(),
            roll_id: "RF-26-009-R1".into(),
            shade_group: "Red-A".into(),
            defects: None,
            note: "Checked under daylight lamp".into(),
        },
    )
    .unwrap()
    .project;
    assert_eq!(p.records["RF-26-009-R1"].status, "available");
    assert_eq!(
        p.stock.remnants["RF-26-009-R1"].verified_by.as_deref(),
        Some("store")
    );
    let p = run(p, take("a1")).unwrap().project;
    let e = err(run(
        p,
        Command::StockVerify {
            id: "v2".into(),
            roll_id: "RF-26-009-R1".into(),
            shade_group: "Red-A".into(),
            defects: None,
            note: String::new(),
        },
    ));
    assert!(e.contains("Only held remnants"), "{e}");
}

#[test]
fn flaws_move_to_remnant_coordinates() {
    let p = sample();
    // Sample: RF-26-017 had a slub at 118.4 m; its end starts near 117.3 m.
    let info = &p.stock.remnants["RF-26-017-R1"];
    assert_eq!(info.defects_moved, vec!["slub1".to_string()]);
    match &p.records["RF-26-017-R1"].entity {
        Entity::Roll { roll, .. } => {
            assert_eq!(roll.defects.len(), 1);
            assert!((roll.defects[0].along_m - (118.4 - info.start_m)).abs() < 1e-6);
        }
        _ => unreachable!(),
    }
    assert_eq!(p.records["RF-26-018-R1"].status, "quarantined");
    let mut parent = beta_marker_roll::demo_register().rolls[0].clone();
    parent.measured_length_m = 100.0;
    parent.usable_width_mm = 1500.0;
    let d = |id: &str, along: f64, across: f64| beta_marker_roll::RollDefect {
        id: id.into(),
        along_m: along,
        across_mm: across,
        length_mm: 200.0,
        width_mm: 50.0,
        points: 3,
        defect_type: "stain".into(),
        action: beta_marker_roll::DefectAction::CutAround,
        decision: None,
    };
    parent.defects = vec![
        d("used", 5.0, 100.0),
        d("kept", 90.0, 100.0),
        d("edge", 95.0, 1400.0),
        d("split", 79.9, 10.0),
    ];
    // End: the last 20 m, trimmed to 1420 mm wide.
    let (moved, ids, dropped) = transfer_defects(&parent, 80.0, 20.0, 1420.0);
    assert_eq!(ids, vec!["kept", "edge", "split"]);
    assert_eq!(dropped, vec!["used"]);
    let kept = moved.iter().find(|x| x.id == "kept").unwrap();
    assert!((kept.along_m - 10.0).abs() < 1e-9 && kept.across_mm == 100.0);
    let edge = moved.iter().find(|x| x.id == "edge").unwrap();
    assert!(
        (edge.width_mm - 20.0).abs() < 1e-9,
        "clipped to the trimmed width"
    );
    let split = moved.iter().find(|x| x.id == "split").unwrap();
    assert!(split.along_m.abs() < 1e-9 && (split.length_mm - 100.0).abs() < 1e-6);
}

#[test]
fn returns_need_an_issue_and_every_planned_lay() {
    let p = sample();
    let len = marker0_length(&p);
    let e = err(run(p.clone(), ret("r1", "RF-26-014", 10.0, true, true)));
    assert!(e.contains("not on the cutting table"), "{e}");
    // A second planned Grey lay also counts on RF-26-014.
    let p = new_lay(
        p,
        "L-GREY-2",
        "Grey",
        10,
        vec![RollUse {
            roll_id: "RF-26-014".into(),
            length_m: 10.0 * len,
        }],
    );
    let p = run(p, issue("i1", "RF-26-014", &["L-004"]))
        .unwrap()
        .project;
    assert_eq!(p.records["L-004"].status, "spreading");
    let e = err(run(p.clone(), ret("r1", "RF-26-014", 10.0, true, true)));
    assert!(e.contains("still planned for lay L-GREY-2"), "{e}");
    let e = err(run(p.clone(), issue("i2", "RF-26-014", &["L-GREY-2"])));
    assert!(e.contains("already on the cutting table"), "{e}");
    // Lay statuses must not hide the issue; issue to a cut lay is refused.
    let e = err(run(sample(), issue("i9", "RF-26-001", &["L-001"])));
    assert!(e.contains("already bundled"), "{e}");
    // Waste: the roll closes with no remnant.
    let mut q = p.clone();
    if let Some(Entity::Lay { assigned_rolls, .. }) =
        q.records.get_mut("L-GREY-2").map(|r| &mut r.entity)
    {
        assigned_rolls.clear();
    }
    let e = err(run(q.clone(), ret("r1", "RF-26-014", 0.05, true, true)));
    assert!(e.contains("Enter 0"), "{e}");
    let r = run(q, ret("w1", "RF-26-014", 0.0, false, false)).unwrap();
    assert_eq!(r.project.records["RF-26-014"].status, "consumed");
    assert!(
        r.project.stock.remnants.is_empty()
            || !r.project.stock.remnants.contains_key("RF-26-014-R1")
    );
}

fn third_order(p: Project) -> Project {
    let Entity::Order { fabric_groups, .. } = p.records["order0"].entity.clone() else {
        unreachable!()
    };
    let mut quantities = vec![];
    for (colour, q) in [
        ("Navy", [20, 22, 22, 20, 20]),
        ("Red", [10; 5]),
        ("Grey", [8; 5]),
    ] {
        for (s, n) in ["S", "M", "L", "XL", "XXL"].iter().zip(q) {
            quantities.push(Quantity {
                colour: colour.into(),
                size: (*s).into(),
                quantity: n,
            });
        }
    }
    run_as(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "order2".into(),
            status: "confirmed".into(),
            entity: Entity::Order {
                po_number: "PO-24119".into(),
                buyer_ref: Some("Repeat order (test)".into()),
                delivery_date: "2026-12-01".into(),
                style_id: "tee".into(),
                quantities,
                fabric_groups,
            },
        },
        "admin",
    )
    .unwrap()
    .project
}
fn overcut(
    p: Project,
    id: &str,
    colour: &str,
    size: &str,
    n: u32,
    user: &str,
) -> anyhow::Result<Response> {
    run_as(
        p,
        Command::ApproveOvercut {
            id: id.into(),
            order_id: "order2".into(),
            colour: colour.into(),
            size: size.into(),
            quantity: n,
            reason: "Shade band end pieces for replacements".into(),
            by: String::new(),
        },
        user,
    )
}
fn plan(id: &str) -> PlanColoursInput {
    PlanColoursInput {
        id: id.into(),
        order_id: "order2".into(),
        fabric_group_id: "jersey".into(),
        marker_ids: vec!["marker0".into()],
        max_plies: 60,
        colours: vec![],
        passes: Default::default(),
        use_stock: true,
        dry_run: false,
        end_allowance_mm: None,
    }
}

#[test]
fn three_colours_plan_separately_with_bounded_overcut() {
    let p = third_order(sample());
    // Without approval, Navy cannot reach 22 M/L without cutting extra S/XL/XXL.
    let mut dry = plan("MC-1");
    dry.dry_run = true;
    let r = run_as(p.clone(), Command::PlanColours(dry.clone()), "cutting").unwrap();
    assert_eq!(r.project.revision, p.revision, "dry run saves nothing");
    let navy = &r.data["colours"][0];
    assert_eq!(navy["colour"], "Navy");
    assert_eq!(navy["planned_now"], 100);
    assert_eq!(navy["short"], 4);
    assert!(
        r.data["problems"][0]
            .as_str()
            .unwrap()
            .contains("Navy: 4 garments still need a lay")
    );
    // Approvals are bounded and recorded with who and why.
    let e = err(overcut(p.clone(), "o0", "Navy", "S", 6, "admin"));
    assert!(e.contains("limited to 5"), "{e}");
    let e = err(run_as(
        p.clone(),
        Command::ApproveOvercut {
            id: "o0".into(),
            order_id: "order2".into(),
            colour: "Navy".into(),
            size: "S".into(),
            quantity: 2,
            reason: " ".into(),
            by: String::new(),
        },
        "admin",
    ));
    assert!(e.contains("Write why"), "{e}");
    let mut p = p;
    for (i, s) in ["S", "XL", "XXL"].iter().enumerate() {
        p = overcut(p, &format!("o{i}"), "Navy", s, 2, "manager")
            .unwrap()
            .project;
    }
    assert_eq!(p.stock.overcut.len(), 4, "sample approval + three new");
    assert_eq!(p.stock.overcut.last().unwrap().user, "manager");

    let saved = run_as(p.clone(), Command::PlanColours(plan("MC-1")), "cutting").unwrap();
    let d = &saved.data;
    assert_eq!(d["saved"], true);
    let by = |c: &str| {
        d["colours"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["colour"] == c)
            .unwrap()
            .clone()
    };
    assert_eq!(by("Navy")["planned_now"], 110);
    assert_eq!(by("Navy")["over"], 6);
    assert_eq!(by("Navy")["short"], 0);
    assert_eq!(by("Red")["planned_now"], 50);
    assert_eq!(by("Grey")["planned_now"], 40);
    assert_eq!(d["totals"]["planned_now"], 200);
    assert_eq!(d["totals"]["ordered"], 194);
    let p = saved.project;
    // Separate stock: each lay's cloth is its own colour, one shade, best fit first.
    let navy_lay = &by("Navy")["lays"][0];
    assert_eq!(
        navy_lay["rolls"][0]["roll_id"], "RF-26-004-R1",
        "sample remnant is the smallest fit"
    );
    assert_eq!(by("Red")["lays"][0]["rolls"][0]["roll_id"], "RF-26-009");
    assert_eq!(by("Grey")["lays"][0]["rolls"][0]["roll_id"], "RF-26-014");
    for r in p.records.values() {
        if let Entity::Lay {
            colour,
            assigned_rolls,
            ..
        } = &r.entity
        {
            for a in assigned_rolls {
                match &p.records[&a.roll_id].entity {
                    Entity::Roll { colour: c, .. } => assert_eq!(c, colour),
                    _ => unreachable!(),
                }
            }
        }
    }
    // Ordered / planned reconcile including the approved overcut.
    let rec = reconcile(&p, "order2").unwrap();
    assert_eq!(rec["ok"], true, "{rec}");
    assert_eq!(rec["totals"]["ordered"], 194);
    assert_eq!(rec["totals"]["planned"], 200);
    assert_eq!(rec["totals"]["overcut_planned"], 6);
    assert_eq!(rec["totals"]["approved_overcut"], 6);
    assert_eq!(totals(&p, Some("order2")).unwrap()["planned"], 200);

    // Repeated actions do not double count.
    let again = run_as(p.clone(), Command::PlanColours(plan("MC-1")), "cutting").unwrap();
    assert_eq!(again.project.revision, p.revision);
    assert_eq!(again.data["replay"], true);
    let mut other = plan("MC-1");
    other.max_plies = 40;
    let e = err(run_as(p.clone(), Command::PlanColours(other), "cutting"));
    assert!(e.contains("other choices"), "{e}");
    let next = run_as(p.clone(), Command::PlanColours(plan("MC-2")), "cutting").unwrap();
    assert_eq!(next.data["saved"], false);
    assert_eq!(next.project.revision, p.revision);
    // Fixed passes above the approval are refused with a plain message.
    let mut fixed = plan("MC-3");
    fixed.colours = vec!["Red".into()];
    fixed
        .passes
        .insert("Red".into(), [("marker0".to_string(), 2)].into());
    let e = err(run_as(p.clone(), Command::PlanColours(fixed), "cutting"));
    assert!(
        e.contains("Red S: these passes cut 2, but only 0 more are allowed")
            && e.contains("Approve 2 more overcut"),
        "{e}"
    );
    // A smaller approval than the overcut already planned is refused.
    let e = err(overcut(p.clone(), "o9", "Navy", "S", 1, "manager"));
    assert!(e.contains("already planned"), "{e}");
    // Only an admin can approve overcut on a shared server.
    let cutting = server::LocalUser {
        name: "cut".into(),
        role: server::Role::Cutting,
    };
    assert!(
        server::authorize(
            &cutting,
            &Command::ApproveOvercut {
                id: "o".into(),
                order_id: "order2".into(),
                colour: "Navy".into(),
                size: "S".into(),
                quantity: 1,
                reason: "why".into(),
                by: String::new(),
            }
        )
        .is_err()
    );
}

#[test]
fn single_colour_plan_overcut_needs_approval() {
    let p = third_order(sample());
    let Entity::Marker { result, .. } = p.records["marker0"].entity.clone() else {
        unreachable!()
    };
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    let cmd = |id: &str, passes: u32| Command::SaveProductionPlan {
        id: id.into(),
        order_id: "order2".into(),
        fabric_group_id: "jersey".into(),
        colour: "Red".into(),
        job: job.clone(),
        plan: json!({"format":"beta-marker.cutplan/v2","order_name":"Red","lays":[{"ratio":job.order.as_ref().unwrap().sizes,"plies":passes,"result":result["result"]}]}),
        keep_reason: String::new(),
    };
    let e = err(run_as(p.clone(), cmd("P1", 12), "cutting"));
    assert!(
        e.contains("Red L: this plan cuts 12 more, but only 10 more are allowed")
            || e.contains("this plan cuts 12 more"),
        "{e}"
    );
    let mut q = p;
    for s in ["S", "M", "L", "XL", "XXL"] {
        q = overcut(q, &format!("a{s}"), "Red", s, 2, "manager")
            .unwrap()
            .project;
    }
    let q = run_as(q, cmd("P1", 12), "cutting").unwrap().project;
    let rec = reconcile(&q, "order2").unwrap();
    let red = rec["colours"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["colour"] == "Red")
        .unwrap();
    assert_eq!(red["planned"], 60);
    assert_eq!(red["overcut_planned"], 10);
    assert_eq!(rec["ok"], true);
    let e = err(run_as(q, cmd("P2", 1), "cutting"));
    assert!(e.contains("already planned"), "{e}");
}

#[test]
fn two_tabs_cannot_double_count_on_a_shared_project() {
    let path = std::env::temp_dir().join(format!("beta-stock10-{}.betajob", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let open_sample = Request {
        project: Project::default(),
        command: Command::OpenSample,
        user: "local".into(),
        now: NOW,
    };
    let base = server::request(&path, open_sample).unwrap().project;
    let tab = |project: Project, command: Command| {
        server::request(
            &path,
            Request {
                project,
                command,
                user: "store".into(),
                now: NOW + 1,
            },
        )
    };
    // Tab A issues the roll. Tab B still holds the old revision and is refused: fix14b applies a
    // stale write to the latest project (C14-61), where Rust finds the roll already issued, or the
    // conflict check finds the same roll changed by tab A.
    let refused = |e: &str| {
        e.contains("already on the cutting table")
            || e.contains("already returned")
            || e.contains("after your screen was loaded")
    };
    let a = tab(base.clone(), issue("A-1", "RF-26-009", &["L-003"]))
        .unwrap()
        .project;
    let e = tab(base.clone(), issue("B-1", "RF-26-009", &["L-003"]))
        .unwrap_err()
        .to_string();
    assert!(refused(&e), "{e}");
    // Tab B reloads; the same physical roll still cannot be issued twice.
    let b = server::load(&path).unwrap();
    let e = tab(b.clone(), issue("B-1", "RF-26-009", &["L-003"]))
        .unwrap_err()
        .to_string();
    assert!(e.contains("already on the cutting table"), "{e}");
    // Both tabs return the end: only the first counts.
    let a = tab(a, ret("A-2", "RF-26-009", 100.0, true, true))
        .unwrap()
        .project;
    let e = tab(b, ret("B-2", "RF-26-009", 100.0, true, true))
        .unwrap_err()
        .to_string();
    assert!(refused(&e), "{e}");
    let b = server::load(&path).unwrap();
    let e = tab(b.clone(), ret("B-2", "RF-26-009", 100.0, true, true))
        .unwrap_err()
        .to_string();
    assert!(e.contains("already returned"), "{e}");
    // A retried request after a lost reply is a replay, not a second remnant.
    let replay = tab(b.clone(), ret("A-2", "RF-26-009", 100.0, true, true)).unwrap();
    assert_eq!(replay.project.revision, b.revision);
    assert_eq!(a.revision, b.revision);
    assert_eq!(b.stock.remnants.len(), 5);
    std::fs::remove_file(&path).unwrap();
    let mut journal = path.as_os_str().to_owned();
    journal.push(".journal");
    let _ = std::fs::remove_file(journal);
}

#[test]
fn older_projects_open_without_a_stock_ledger() {
    let text = serde_json::to_string(&Project::default()).unwrap();
    assert!(!text.contains("\"stock\""));
    let p = open(text.as_bytes()).unwrap();
    assert!(p.stock.is_empty());
    // Ticket and list are Rust answers the UI only draws.
    let s = sample();
    let t = ticket(&s, "RF-26-017-R1").unwrap();
    assert_eq!(t["kind"], "remnant");
    assert_eq!(t["parent"], "RF-26-017");
    assert!(t["qr_svg"].as_str().unwrap().starts_with("<svg"));
    assert!(
        t["code"]
            .as_str()
            .unwrap()
            .starts_with("BETA-STOCK|1|RF-26-017-R1|Navy|")
    );
    let l = list(&s).unwrap();
    let held = l["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "RF-26-018-R1")
        .unwrap();
    assert_eq!(held["hold"], "Shade and inspection are not checked.");
    assert_eq!(held["free_m"], 0.0);
}

#[test]
fn plan_all_colours_on_a_repeat_order_makes_one_approved_copy() {
    // fix12: the style's approved marker (order0) copied to the repeat order is approved once,
    // with its source in the audit; every colour uses that one copy, no drafts to approve.
    let mut p = third_order(sample());
    for (i, s) in ["S", "XL", "XXL"].iter().enumerate() {
        p = overcut(p, &format!("o{i}"), "Navy", s, 2, "manager")
            .unwrap()
            .project;
    }
    let before: Vec<String> = p.records.keys().cloned().collect();
    let saved = run_as(p, Command::PlanColours(plan("MC-1")), "cutting").unwrap();
    let p = saved.project;
    let new_markers: Vec<&Record> = p
        .records
        .values()
        .filter(|r| !before.contains(&r.id) && matches!(r.entity, Entity::Marker { .. }))
        .collect();
    assert_eq!(new_markers.len(), 1, "one copy for three colours");
    assert_eq!(new_markers[0].status, "approved");
    assert!(
        p.audit
            .iter()
            .any(|h| h.action.ends_with(":approved-as-copy-of:marker0")),
        "audit names the source"
    );
    for r in p.records.values() {
        if let Entity::Lay { marker_id, .. } = &r.entity
            && !before.contains(&r.id)
        {
            assert_eq!(marker_id, &new_markers[0].id, "{}", r.id);
        }
    }
}
