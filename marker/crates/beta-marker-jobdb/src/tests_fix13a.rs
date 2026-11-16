//! Round 1.3 fixes (fix13a): cutting room findings of the third review.
//! C13-02 returned ends keep the roll's free cloth; C13-04 flaw decisions and skip at spreading;
//! C13-09 observations are appended in Rust; C13-11 width tolerance; C13-23 failed rolls.
use crate::stock::ReturnInput;
use crate::*;
use serde_json::{Value, json};

const NOW: u64 = 1_793_700_000_000;
fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "local".into(),
        now: NOW,
    })
}
fn sample() -> Project {
    sample::factory().unwrap()
}
fn ret(id: &str, roll: &str, length_m: f64) -> Command {
    Command::StockReturn(ReturnInput {
        id: id.into(),
        roll_id: roll.into(),
        remnant_id: None,
        length_m,
        width_mm: None,
        start_m: None,
        shade_verified: true,
        shade_group: None,
        inspected: true,
        new_defects: vec![],
        note: String::new(),
    })
}
fn floor(p: Project, op: &str, data: Value) -> anyhow::Result<Response> {
    run(
        p,
        Command::Floor {
            floor_op: op.into(),
            data,
        },
    )
}
fn stock_row(p: &Project, id: &str) -> Value {
    crate::stock::list(p).unwrap()["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap()
        .clone()
}
fn free_total(p: &Project, group: &str, colour: &str) -> f64 {
    crate::stock::list(p).unwrap()["free"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["fabric_group_id"] == group && f["colour"] == colour)
        .map_or(0.0, |f| f["free_m"].as_f64().unwrap())
}

/// The sample order without lays, a saved production plan of one 2-pass lay, and one clean
/// roll of the plan's fabric and colour in the floor register.
struct Fixture {
    p: Project,
    job: beta_marker_core::Job,
    layout: beta_marker_core::MarkerResult,
    group: String,
    colour: String,
    roll_id: String,
}
fn fixture() -> Fixture {
    let mut p = sample();
    p.records
        .retain(|_, r| !["lay", "bundle", "floor_record", "cut_plan"].contains(&r.entity.kind()));
    let Entity::Marker { result, .. } = &p.records["marker0"].entity else {
        unreachable!()
    };
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    let mut layout: beta_marker_core::MarkerResult =
        serde_json::from_value(result["result"].clone()).unwrap();
    layout.efficiency += 1e-10;
    let Entity::Order {
        fabric_groups,
        quantities,
        ..
    } = &p.records["order0"].entity
    else {
        unreachable!()
    };
    let group = fabric_groups[0].id.clone();
    let colour = quantities[0].colour.clone();
    p = run(
        p,
        Command::SaveProductionPlan {
            id: "production-plan".into(),
            order_id: "order0".into(),
            fabric_group_id: group.clone(),
            colour: colour.clone(),
            job: job.clone(),
            plan: json!({"format":"beta-marker.cutplan/v2","order_name":"Production","planned":{},"lays":[{"ratio":job.order.as_ref().unwrap().sizes,"plies":2,"result":layout}]}),
            keep_reason: String::new(),
        },
    )
    .unwrap()
    .project;
    let roll_id = p
        .records
        .values()
        .find(|r| {
            r.status == "available"
                && matches!(&r.entity, Entity::Roll { fabric_group_id, colour: c, .. } if fabric_group_id == &group && c == &colour)
        })
        .unwrap()
        .id
        .clone();
    if let Entity::Roll { roll, .. } = &mut p.records.get_mut(&roll_id).unwrap().entity {
        roll.shrinkage.length_pct = 0.;
        roll.shrinkage.width_pct = 0.;
        roll.defects.clear();
    }
    Fixture {
        p,
        job,
        layout,
        group,
        colour,
        roll_id,
    }
}
fn the_roll(p: &Project, id: &str) -> beta_marker_roll::Roll {
    match &p.records[id].entity {
        Entity::Roll { roll, .. } => roll.clone(),
        _ => unreachable!(),
    }
}
fn prepare(f: &Fixture, p: Project) -> anyhow::Result<Response> {
    let roll = the_roll(&p, &f.roll_id);
    let p = floor(p, "sync_register", json!({"rolls":[roll]}))?.project;
    floor(
        p,
        "prepare",
        json!({"id":"FLOOR-1","order":"order0","colour":f.colour,"date":"2026-11-11","table":"T1",
        "job":f.job,"marker":f.layout,"plies":2,"end_allowance_mm":0,"roll_ids":[f.roll_id],"pieces_per_bundle":20}),
    )
}

#[test]
fn c13_02_a_returned_end_keeps_the_cloth_still_on_the_roll() {
    let f = fixture();
    let measured = the_roll(&f.p, &f.roll_id).measured_length_m;
    let before = free_total(&f.p, &f.group, &f.colour);
    let p = prepare(&f, f.p.clone()).unwrap().project;
    let planned = p.floor.as_ref().unwrap().lays[0].spread.total_used_m;
    // Before the spread is measured, an end cannot be returned (the floor still holds the roll).
    let early = run(p.clone(), ret("ret-early", &f.roll_id, 1.0)).unwrap_err();
    assert!(
        early.to_string().contains("has not recorded its spread"),
        "{early}"
    );
    // The floor measures: issued 0.6 m more than planned, 0.4 m of reusable end bits back.
    let issued = planned + 0.6;
    let actuals = json!({"plies":2,"rolls":[{"roll_id":f.roll_id,"issued_m":issued,"returned_m":0.4}],"note":""});
    let p = floor(
        p,
        "advance",
        json!({"id":"FLOOR-1","status":"spread","date":"2026-11-11","operator":"Asha","note":"","actuals":actuals}),
    )
    .unwrap()
    .project;
    let used = issued - 0.4;
    let row = stock_row(&p, &f.roll_id);
    assert!(
        (row["max_end_m"].as_f64().unwrap() - (measured - used)).abs() < 1e-6,
        "{row}"
    );
    assert!((row["used_m"].as_f64().unwrap() - used).abs() < 1e-6);
    // C13-23: free cloth uses the floor's measured use, not the plan.
    assert!((free_total(&p, &f.group, &f.colour) - (before - used)).abs() < 1e-6);
    // Receive the 0.4 m end bits: the roll stays open with the cloth still on it.
    let r = run(p, ret("ret-bits", &f.roll_id, 0.4)).unwrap();
    assert_eq!(r.data["roll_closed"], false, "{}", r.data);
    let left = measured - issued;
    assert!((r.data["left_on_roll_m"].as_f64().unwrap() - left).abs() < 1e-6);
    let p = r.project;
    assert_ne!(p.records[&f.roll_id].status, "consumed");
    // Nothing vanished: free cloth = before - used (bits are a remnant, the rest is on the roll).
    assert!((free_total(&p, &f.group, &f.colour) - (before - used)).abs() < 1e-6);
    let row = stock_row(&p, &f.roll_id);
    assert!(
        (row["max_end_m"].as_f64().unwrap() - left).abs() < 1e-6,
        "{row}"
    );
    // The floor keeps the opened roll: a new lay cannot take it; its rest comes back as an end.
    // Receiving the rest closes the roll, and the cloth is still all there.
    let too_long = run(p.clone(), ret("ret-long", &f.roll_id, left + 0.5)).unwrap_err();
    assert!(
        too_long.to_string().contains("already received"),
        "{too_long}"
    );
    let r = run(p, ret("ret-rest", &f.roll_id, left)).unwrap();
    assert_eq!(r.data["roll_closed"], true);
    let p = r.project;
    assert_eq!(p.records[&f.roll_id].status, "consumed");
    assert!((free_total(&p, &f.group, &f.colour) - (before - used)).abs() < 1e-6);
    assert_eq!(p.stock.remnants.len() - f.p.stock.remnants.len(), 2);
    // Two ends never overlap on the parent roll.
    let mut ends: Vec<_> = p
        .stock
        .remnants
        .values()
        .filter(|r| r.parent_roll_id == f.roll_id)
        .map(|r| (r.start_m, r.start_m + r.length_m))
        .collect();
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(ends[0].1 <= ends[1].0 + 1e-9, "{ends:?}");
    // Saved and reopened, the project still validates.
    let reopened = open(&save(&p).unwrap()).unwrap();
    assert!(validate(&reopened).is_ok());
}

#[test]
fn c13_02_a_stock_issued_roll_still_closes_with_its_one_end() {
    // stock10 behaviour is kept: a roll issued whole from stock comes back as one end.
    let p = sample();
    // The planned lay whose roll keeps the most cloth after it.
    let (lay_id, roll_id) = p
        .records
        .values()
        .filter(|r| r.status == "planned")
        .filter_map(|r| match &r.entity {
            Entity::Lay { assigned_rolls, .. } if assigned_rolls.len() == 1 => {
                Some((r.id.clone(), assigned_rolls[0].roll_id.clone()))
            }
            _ => None,
        })
        .max_by(|a, b| {
            let left = |id: &str| stock_row(&p, id)["max_end_m"].as_f64().unwrap_or(0.0);
            left(&a.1).total_cmp(&left(&b.1))
        })
        .unwrap();
    let p = run(
        p,
        Command::StockIssue {
            by: String::new(),
            reason: String::new(),
            id: "iss-1".into(),
            roll_id: roll_id.clone(),
            lay_ids: vec![lay_id],
        },
    )
    .unwrap()
    .project;
    let left = stock_row(&p, &roll_id)["max_end_m"].as_f64().unwrap();
    assert!(left > 0.2, "{left}");
    let r = run(p, ret("ret-1", &roll_id, left / 2.0)).unwrap();
    assert_eq!(r.data["roll_closed"], true);
    assert_eq!(r.project.records[&roll_id].status, "consumed");
}

fn slub(id: &str, along: f64, points: u8) -> beta_marker_roll::RollDefect {
    serde_json::from_value(json!({"id":id,"along_m":along,"across_mm":300.0,"length_mm":40.0,"width_mm":10.0,"points":points,"defect_type":"slub"}))
        .unwrap()
}

#[test]
fn c13_04_a_passing_roll_with_a_flaw_in_the_lay_is_spread_around_the_flaw() {
    let f = fixture();
    let mut p = f.p.clone();
    // A 1-point slub inside the first pass: the roll passes inspection.
    let pass_m = f.layout.length / 1000.0;
    let at = pass_m * 0.5;
    p = run(
        p,
        Command::RollAddDefect(crate::rolls::AddDefect {
            roll_id: f.roll_id.clone(),
            defect: slub("", at, 1),
        }),
    )
    .unwrap()
    .project;
    let roll = the_roll(&p, &f.roll_id);
    assert_eq!(roll.defects[0].id, "D1");
    assert!(crate::stock::inspection_passed(&roll));
    // Not decided (cut_around by default): the floor cuts it out at spreading, never refuses.
    let r = prepare(&f, p.clone()).unwrap();
    let lay = &r.project.floor.as_ref().unwrap().lays[0];
    let spread = &lay.spread.lays[0];
    assert_eq!(spread.allocated_plies, 2);
    assert_eq!(spread.skips.len(), 1, "{:?}", spread.skips);
    let skip = &spread.skips[0];
    assert_eq!(skip.defect_ids, vec!["D1".to_string()]);
    assert!(skip.from_m.abs() < 1e-9);
    assert!((skip.to_m - (at + 0.04 + beta_marker_roll::SKIP_MARGIN_M)).abs() < 1e-9);
    // The lost cloth is planned: the lay's roll use includes it.
    let planned = lay
        .spread
        .rolls
        .iter()
        .find(|b| b.roll_id == f.roll_id)
        .unwrap()
        .used_m;
    assert!(
        (planned - (2.0 * pass_m + skip.lost_m)).abs() < 1e-6,
        "{planned}"
    );
    assert!((lay.spread.defect_skip_waste_m - skip.lost_m).abs() < 1e-9);
    // No pass lies over the flaw.
    for seg in &spread.segments {
        assert!(seg.roll_start_m >= skip.to_m - 1e-9 || seg.roll_start_m + seg.length_m <= at);
    }
    // Accepting the flaw (recorded) spreads straight over it with no loss.
    let p = run(
        p,
        Command::RollDefectDecision(crate::rolls::DefectDecisionInput {
            roll_id: f.roll_id.clone(),
            defect_id: "D1".into(),
            action: beta_marker_roll::DefectAction::Ignore,
            by: "Quality: R. Shah".into(),
            date: "2026-11-11".into(),
            note: "Buyer accepts 1-point slubs".into(),
        }),
    )
    .unwrap()
    .project;
    let d = the_roll(&p, &f.roll_id).defects[0].clone();
    assert_eq!(d.action, beta_marker_roll::DefectAction::Ignore);
    assert_eq!(d.decision.as_ref().unwrap().by, "Quality: R. Shah");
    assert!(
        p.audit
            .iter()
            .any(|a| a.action.starts_with("rolls:defect_accepted:D1"))
    );
    let r = prepare(&f, p).unwrap();
    let spread = &r.project.floor.as_ref().unwrap().lays[0].spread;
    assert!(spread.lays[0].skips.is_empty());
    assert_eq!(spread.defect_skip_waste_m, 0.0);
    // Once prepared, the roll's flaws are frozen with the lay.
    let frozen = run(
        r.project,
        Command::RollDefectDecision(crate::rolls::DefectDecisionInput {
            roll_id: f.roll_id.clone(),
            defect_id: "D1".into(),
            action: beta_marker_roll::DefectAction::CutOut,
            by: String::new(),
            date: "2026-11-11".into(),
            note: String::new(),
        }),
    )
    .unwrap_err();
    assert!(
        frozen.to_string().contains("prepared on the cutting floor"),
        "{frozen}"
    );
}

#[test]
fn c13_09_quick_observations_are_appended_and_never_overwrite_each_other() {
    let f = fixture();
    let mut p = f.p.clone();
    // 18 four-point holes typed one after another: every one is kept, IDs D1..D18.
    for n in 0..18 {
        let mut d = slub("", 1.0 + f64::from(n) * 3.0, 4);
        d.defect_type = "hole".into();
        let r = run(
            p,
            Command::RollAddDefect(crate::rolls::AddDefect {
                roll_id: f.roll_id.clone(),
                defect: d,
            }),
        )
        .unwrap();
        assert_eq!(r.data["observations"], n + 1);
        p = r.project;
    }
    let roll = the_roll(&p, &f.roll_id);
    assert_eq!(roll.defects.len(), 18);
    assert_eq!(roll.defects[17].id, "D18");
    // A typed duplicate ID is refused in words, nothing is lost.
    let dup = run(
        p,
        Command::RollAddDefect(crate::rolls::AddDefect {
            roll_id: f.roll_id.clone(),
            defect: slub("D3", 9.0, 1),
        }),
    )
    .unwrap_err();
    assert!(dup.to_string().contains("already on roll"), "{dup}");
}

#[test]
fn c13_11_a_roll_typed_at_the_shown_width_is_wide_enough() {
    // 58 inch = 1473.2 mm, shown as 147.3 cm; a roll typed 147.3 cm is 1473 mm.
    assert!(beta_marker_roll::wide_enough(1473.0, 1473.2));
    assert!(!beta_marker_roll::wide_enough(1472.0, 1473.2));
    let mut p = sample();
    let id = p
        .records
        .values()
        .find(|r| r.status == "available" && r.entity.kind() == "roll")
        .unwrap()
        .id
        .clone();
    let width = if let Entity::Roll { roll, .. } = &mut p.records.get_mut(&id).unwrap().entity {
        roll.usable_width_mm -= 0.2;
        roll.usable_width_mm + 0.2
    } else {
        unreachable!()
    };
    let reply = crate::rolls::register(
        &p,
        &crate::rolls::RegisterQuery {
            min_width_mm: Some(width),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        reply["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == id.as_str())
    );
}

#[test]
fn c13_23_a_roll_that_failed_inspection_is_not_free_stock() {
    let f = fixture();
    let before = free_total(&f.p, &f.group, &f.colour);
    let measured = the_roll(&f.p, &f.roll_id).measured_length_m;
    let mut p = f.p.clone();
    // Enough 4-point holes to fail the 40 points per 100 square yards limit.
    for n in 0..60 {
        let mut d = slub("", 0.5 + f64::from(n) * 1.0, 4);
        d.defect_type = "hole".into();
        p = run(
            p,
            Command::RollAddDefect(crate::rolls::AddDefect {
                roll_id: f.roll_id.clone(),
                defect: d,
            }),
        )
        .unwrap()
        .project;
    }
    assert!(!crate::stock::inspection_passed(&the_roll(&p, &f.roll_id)));
    let row = stock_row(&p, &f.roll_id);
    assert_eq!(row["inspection_failed"], true);
    assert_eq!(row["free_m"], 0.0);
    let used = crate::stock::list(&f.p).unwrap()["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == f.roll_id.as_str())
        .unwrap()["free_m"]
        .as_f64()
        .unwrap();
    assert!((free_total(&p, &f.group, &f.colour) - (before - used)).abs() < 1e-6);
    let summary = crate::stock::list(&p).unwrap()["free"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["fabric_group_id"] == f.group.as_str() && x["colour"] == f.colour.as_str())
        .unwrap()
        .clone();
    assert!(summary["failed_m"].as_f64().unwrap() > 0.0);
    let _ = measured;
}

#[test]
fn c13_10_a_short_spread_shows_garments_not_in_a_lay_and_an_alert() {
    let f = fixture();
    let p = prepare(&f, f.p.clone()).unwrap().project;
    let ratio: u64 = f
        .job
        .order
        .as_ref()
        .unwrap()
        .sizes
        .values()
        .map(|q| u64::from(*q))
        .sum();
    let ordered = totals(&p, Some("order0")).unwrap()["ordered"]
        .as_u64()
        .unwrap();
    let planned_full = totals(&p, Some("order0")).unwrap()["planned"]
        .as_u64()
        .unwrap();
    let used = p.floor.as_ref().unwrap().lays[0].spread.total_used_m;
    // One pass of two is spread (with a note), then cut.
    let actuals = json!({"plies":1,"rolls":[{"roll_id":f.roll_id,"issued_m":used,"returned_m":used/2.}],"note":"One pass short: roll end"});
    let mut p = floor(
        p,
        "advance",
        json!({"id":"FLOOR-1","status":"spread","date":"2026-11-11","operator":"Asha","note":"","actuals":actuals}),
    )
    .unwrap()
    .project;
    p = floor(
        p,
        "advance",
        json!({"id":"FLOOR-1","status":"cut","date":"2026-11-11","operator":"Asha","note":"","actuals":null}),
    )
    .unwrap()
    .project;
    let t = totals(&p, Some("order0")).unwrap();
    assert_eq!(t["planned"].as_u64().unwrap(), planned_full - ratio, "{t}");
    assert_eq!(t["cut"].as_u64().unwrap(), ratio);
    assert!(t["planned"].as_u64().unwrap() < ordered);
    // Home alert names the lay, the passes and the garments short.
    let alerts = engine::alerts(&p, "2026-11-11").unwrap();
    let text: Vec<String> = alerts
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["text"].as_str().unwrap().to_string())
        .collect();
    let lay_id = p.floor_links["FLOOR-1"].clone();
    let short = text
        .iter()
        .find(|t| t.contains(&format!("lay {lay_id} was spread with 1 of 2 passes")))
        .unwrap_or_else(|| panic!("{text:?}"));
    assert!(short.contains(&format!("{ratio} garment")), "{short}");
    assert_eq!(
        alerts
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["text"].as_str().unwrap() == short)
            .unwrap()["level"],
        "bad"
    );
    // Overcut and totals says it too.
    let r = crate::stock::reconcile(&p, "order0").unwrap();
    assert_eq!(r["ok"], false);
    assert!(
        r["problems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x.as_str().unwrap().contains("spread with 1 of 2 passes"))
    );
    // Plan all colours sees the same: the missing garments are not counted as planned.
    let Entity::Order { fabric_groups, .. } = &p.records["order0"].entity else {
        unreachable!()
    };
    let input = crate::stock::PlanColoursInput {
        id: "mc-short".into(),
        order_id: "order0".into(),
        fabric_group_id: fabric_groups[0].id.clone(),
        marker_ids: vec!["marker0".into()],
        max_plies: 60,
        colours: vec![f.colour.clone()],
        passes: Default::default(),
        use_stock: false,
        dry_run: true,
        end_allowance_mm: None,
    };
    let planned_now = totals(&p, Some("order0")).unwrap()["planned"]
        .as_u64()
        .unwrap();
    let r = run(p, Command::PlanColours(input)).unwrap();
    let before: u64 = r.data["colours"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["planned_before"].as_u64().unwrap())
        .sum();
    assert_eq!(
        before, planned_now,
        "the short lay counts its spread passes"
    );
}

#[test]
fn c13_20_overcut_is_25_percent_rounded_down_and_at_least_one() {
    use crate::stock::overcut_limit;
    assert_eq!(overcut_limit(1), 1);
    assert_eq!(overcut_limit(4), 1);
    assert_eq!(
        overcut_limit(5),
        1,
        "25 % of 5 is 1.25: one garment, not two (40 %)"
    );
    assert_eq!(overcut_limit(7), 1);
    assert_eq!(overcut_limit(8), 2);
    assert_eq!(overcut_limit(97), 24);
    assert_eq!(overcut_limit(100), 25);
}

#[test]
fn c13_15_marker_names_separate_sizes() {
    let ratio: Ratio = [
        ("S", 1),
        ("M", 1),
        ("L", 1),
        ("XL", 1),
        ("XXL", 1),
        ("3XL", 1),
    ]
    .into_iter()
    .map(|(s, n)| (s.to_string(), n))
    .collect();
    let name = crate::names::marker_name("Main fabric", &ratio, 1473.2);
    assert_eq!(name, "main-fabric-S1-M1-L1-XL1-XXL1-3XL1-147.3cm");
    assert!(!name.contains("XXL13XL"));
}

#[test]
fn c13_07_plan_all_colours_takes_up_to_eight_markers_with_the_same_choice() {
    use crate::stock::{solve, solve_many};
    let score = |need: &[u64], ratios: &[Vec<u64>], lens: &[f64], x: &[u64]| {
        let mut made = vec![0u64; need.len()];
        for (r, v) in ratios.iter().zip(x) {
            for (m, q) in made.iter_mut().zip(r) {
                *m += q * v;
            }
        }
        let cover: u64 = made.iter().zip(need).map(|(m, n)| *m.min(n)).sum();
        let fabric: f64 = x.iter().zip(lens).map(|(v, l)| *v as f64 * l).sum();
        (cover, (fabric * 1e6).round() as i64, x.iter().sum::<u64>())
    };
    // Same answer as the exhaustive search on small menus.
    let menus: Vec<(Vec<Vec<u64>>, Vec<f64>)> = vec![
        (
            vec![vec![1, 2, 2, 1], vec![1, 0, 0, 0], vec![0, 1, 1, 1]],
            vec![7.5, 1.3, 4.1],
        ),
        (
            vec![vec![2, 1, 0, 0], vec![0, 1, 2, 1], vec![1, 1, 1, 1]],
            vec![4.0, 5.2, 5.0],
        ),
    ];
    let need = vec![31, 60, 70, 41];
    let cap = vec![31, 62, 70, 41];
    for (ratios, lens) in &menus {
        let a = solve(&need, &cap, ratios, lens).unwrap();
        let b = solve_many(&need, &cap, ratios, lens);
        assert_eq!(
            score(&need, ratios, lens, &a),
            score(&need, ratios, lens, &b)
        );
    }
    // Seven approved markers (what Make cut plan made for Navy/White) plan the whole colour.
    // (An exact cover exists: 37, 14, 23, 0, 4, 18, 23 passes.)
    let ratios = vec![
        vec![1, 1, 1, 1, 1, 1],
        vec![1, 3, 1, 1, 0, 0],
        vec![0, 0, 2, 2, 1, 0],
        vec![0, 1, 1, 0, 1, 1],
        vec![1, 0, 0, 0, 0, 0],
        vec![0, 1, 0, 0, 0, 0],
        vec![0, 0, 1, 0, 0, 0],
    ];
    let lens = vec![7.25, 6.6, 6.1, 4.9, 1.2, 1.3, 1.35];
    let need = vec![55, 97, 120, 97, 60, 37];
    let x = solve_many(&need, &need, &ratios, &lens);
    let (cover, _, _) = score(&need, &ratios, &lens, &x);
    assert_eq!(cover, need.iter().sum::<u64>(), "{x:?}");
}

#[test]
fn c13_07_plan_all_colours_adds_the_end_allowance() {
    let p = sample();
    let Entity::Marker { length_m, .. } = &p.records["marker0"].entity else {
        unreachable!()
    };
    let len = *length_m;
    let Entity::Order {
        fabric_groups,
        quantities,
        ..
    } = &p.records["order0"].entity
    else {
        unreachable!()
    };
    let input = crate::stock::PlanColoursInput {
        id: "mc-end".into(),
        order_id: "order0".into(),
        fabric_group_id: fabric_groups[0].id.clone(),
        marker_ids: vec!["marker0".into()],
        max_plies: 60,
        colours: vec![quantities[0].colour.clone()],
        passes: Default::default(),
        use_stock: false,
        dry_run: true,
        end_allowance_mm: None,
    };
    let r = run(p, Command::PlanColours(input)).unwrap();
    let colour = &r.data["colours"][0];
    for lay in colour["lays"].as_array().unwrap() {
        let passes = lay["passes"].as_f64().unwrap();
        let fabric = lay["fabric_m"].as_f64().unwrap();
        assert!((fabric - (len + 0.04) * passes).abs() < 1e-6, "{lay}");
    }
}
