//! Round 1.0 integration (int10): stock writes (stock10) pass the pattern checks of revisions (revise10).
use crate::stock::*;
use crate::*;
use serde_json::json;

const NOW: u64 = 1_793_600_000_000;
fn run_as(p: Project, command: Command, user: &str) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: user.into(),
        now: NOW,
    })
}
fn approve_tee(p: Project) -> Project {
    run_as(
        p,
        Command::ApprovePatternRevision {
            style_id: "tee".into(),
            change_note: "Bulk pattern".into(),
            sample_notes: vec![],
        },
        "pattern",
    )
    .unwrap()
    .project
}
/// Put the tee style with every value of one measurement 8 mm longer.
fn change_tee(p: Project) -> Project {
    let r = p.records["tee"].clone();
    let Entity::Style {
        name,
        mut style_file,
        piece_ids,
        size_chart,
    } = r.entity
    else {
        unreachable!()
    };
    let base = style_file["base_size"].as_str().unwrap().to_string();
    // A measurement that moves the tee's body pieces in every size (fix13b, C13-12: a change
    // that moves no cut piece no longer makes markers stale).
    let key = style_file["measurements"][&base]
        .as_object()
        .unwrap()
        .keys()
        .find(|k| k.contains("chest") || k.contains("bust"))
        .unwrap()
        .clone();
    for (_, sizes) in style_file["measurements"].as_object_mut().unwrap() {
        if let Some(v) = sizes.get_mut(&key) {
            *v = json!(v.as_f64().unwrap() + 8.0);
        }
    }
    run_as(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "tee".into(),
            status: r.status,
            entity: Entity::Style {
                name,
                style_file,
                piece_ids,
                size_chart,
            },
        },
        "pattern",
    )
    .unwrap()
    .project
}
/// A planned Red lay of marker0 with best-fit stock.
fn planned_lay_with_stock(p: Project) -> Project {
    let p = run_as(
        p,
        Command::Put {
            // fix16a (C16-01): Red is fully planned; a lay made by a record write needs a decision.
            by: "Test lead".into(),
            reason: "extra test lay above the order".into(),
            id: "L-INT".into(),
            status: "planned".into(),
            entity: Entity::Lay {
                cut_plan_id: "plan0".into(),
                marker_id: "marker0".into(),
                plies: 10,
                colour: "Red".into(),
                assigned_rolls: vec![],
            },
        },
        "cutting",
    )
    .unwrap()
    .project;
    let s = suggest(&p, "L-INT").unwrap();
    let allocations: Vec<RollUse> = serde_json::from_value(s["allocations"].clone()).unwrap();
    assert!(!allocations.is_empty(), "{s}");
    run_as(
        p,
        Command::StockAllocate {
            id: "int-a1".into(),
            lay_id: "L-INT".into(),
            allocations,
        },
        "store",
    )
    .unwrap()
    .project
}
fn first_roll(p: &Project, lay: &str) -> String {
    match &p.records[lay].entity {
        Entity::Lay { assigned_rolls, .. } => assigned_rolls[0].roll_id.clone(),
        _ => unreachable!(),
    }
}

#[test]
fn stock_issue_cannot_start_a_lay_of_a_stale_marker() {
    let p = planned_lay_with_stock(approve_tee(sample::factory().unwrap()));
    let roll = first_roll(&p, "L-INT");
    // Control: with the current pattern the issue starts the lay. fix15a (C15-01): L-INT is an
    // extra lay on top of the sample's own Red lays, so it starts only with a named decision.
    let ok = run_as(
        p.clone(),
        Command::StockIssue {
            by: "Asha".into(),
            reason: "Extra lay for this test".into(),
            id: "int-i1".into(),
            roll_id: roll.clone(),
            lay_ids: vec!["L-INT".into()],
        },
        "store",
    )
    .unwrap();
    assert_eq!(ok.project.records["L-INT"].status, "spreading");
    // After a pattern change marker0 is stale: the same issue is refused and nothing changes.
    let p = change_tee(p);
    assert!(p.stale.contains_key("marker0"), "marker0 should be stale");
    let e = run_as(
        p.clone(),
        Command::StockIssue {
            by: "Asha".into(),
            reason: "Extra lay for this test".into(),
            id: "int-i1".into(),
            roll_id: roll,
            lay_ids: vec!["L-INT".into()],
        },
        "store",
    )
    .unwrap_err();
    assert!(e.to_string().contains("cannot start"), "{e}");
    assert_eq!(p.records["L-INT"].status, "planned");
}

#[test]
fn colour_plans_record_their_pattern_and_refuse_stale_markers() {
    let p = sample::factory().unwrap();
    let Entity::Order { fabric_groups, .. } = p.records["order0"].entity.clone() else {
        unreachable!()
    };
    let mut quantities = vec![];
    for colour in ["Navy", "Red"] {
        for s in ["S", "M", "L", "XL", "XXL"] {
            quantities.push(Quantity {
                colour: colour.into(),
                size: s.into(),
                quantity: 10,
            });
        }
    }
    let p = run_as(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "order-int".into(),
            status: "confirmed".into(),
            entity: Entity::Order {
                po_number: "PO-INT-1".into(),
                buyer_ref: None,
                delivery_date: "2026-12-01".into(),
                style_id: "tee".into(),
                quantities,
                fabric_groups,
            },
        },
        "admin",
    )
    .unwrap()
    .project;
    let input = |id: &str| PlanColoursInput {
        id: id.into(),
        order_id: "order-int".into(),
        fabric_group_id: "jersey".into(),
        marker_ids: vec!["marker0".into()],
        max_plies: 60,
        colours: vec![],
        passes: Default::default(),
        use_stock: false,
        dry_run: false,
        end_allowance_mm: None,
    };
    let before: Vec<String> = p.records.keys().cloned().collect();
    let saved = run_as(p.clone(), Command::PlanColours(input("int-mc1")), "cutting").unwrap();
    let made: Vec<&Record> = saved
        .project
        .records
        .values()
        .filter(|r| {
            !before.contains(&r.id)
                && matches!(r.entity, Entity::Marker { .. } | Entity::CutPlan { .. })
        })
        .collect();
    assert!(!made.is_empty(), "plan_colours made no marker or plan");
    for r in made {
        assert!(
            saved.project.pattern_basis.contains_key(&r.id),
            "{} has no pattern basis",
            r.id
        );
    }
    // After a pattern change the approved marker0 is stale: a colour plan from its layout is refused.
    let p = change_tee(p);
    assert!(p.stale.contains_key("marker0"));
    let e = run_as(p, Command::PlanColours(input("int-mc2")), "cutting").unwrap_err();
    assert!(
        e.to_string().to_lowercase().contains("stale") || e.to_string().contains("pattern"),
        "{e}"
    );
}
