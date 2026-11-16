//! Round 1.4 fixes (fix14a): cutting room findings of the fourth review.
//! C14-03 an order reduced after planning; C14-04 cancel lay, cancel order, withdraw approval;
//! C14-06 one draft per layout; C14-08 shrinkage tolerance; C14-10 lost bundle and void;
//! C14-13 floor dashboard after a short spread.
use crate::corrections::{CancelLay, CancelOrder, ShortenLay, WithdrawApproval};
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
fn floor(p: Project, op: &str, data: Value) -> anyhow::Result<Response> {
    run(
        p,
        Command::Floor {
            floor_op: op.into(),
            data,
        },
    )
}

/// The sample order PO-24117 without lays and without its approved marker, and one saved
/// plan for Navy with one lay per entry of `plies` (all with the sample layout S-XXL x1).
struct Fx {
    p: Project,
    job: beta_marker_core::Job,
    layout: beta_marker_core::MarkerResult,
    lays: Vec<String>,
    rolls: Vec<String>,
    draft_markers: usize,
}
fn fixture(plies: &[u32]) -> Fx {
    let mut p = sample::factory().unwrap();
    p.records
        .retain(|_, r| !["lay", "bundle", "floor_record", "cut_plan"].contains(&r.entity.kind()));
    let Entity::Marker { result, .. } = &p.records["marker0"].entity else {
        unreachable!()
    };
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    let layout: beta_marker_core::MarkerResult =
        serde_json::from_value(result["result"].clone()).unwrap();
    // No approved marker of this layout: the plan makes its own draft (C14-06). The sample's own
    // plans keep approved copies of marker0 too: remove every marker of PO-24117's main fabric.
    let mut main: Vec<String> = p
        .records
        .values()
        .filter(|r| match &r.entity {
            Entity::Marker {
                marker_order_id, ..
            } => matches!(p.records.get(marker_order_id).map(|m| &m.entity),
                Some(Entity::MarkerOrder { order_id, fabric_group_id, .. }) if order_id == "order0" && fabric_group_id == "jersey"),
            _ => false,
        })
        .map(|r| r.id.clone())
        .collect();
    main.sort();
    for id in main {
        p.records.remove(&id);
    }
    let lays: Vec<Value> = plies
        .iter()
        .map(|n| json!({"ratio": job.order.as_ref().unwrap().sizes, "plies": n, "result": layout}))
        .collect();
    let r = run(
        p,
        Command::SaveProductionPlan {
            id: "plan-navy".into(),
            order_id: "order0".into(),
            fabric_group_id: "jersey".into(),
            colour: "Navy".into(),
            job: job.clone(),
            plan: json!({"format":"beta-marker.cutplan/v2","order_name":"Navy","planned":{},"lays":lays}),
            keep_reason: String::new(),
        },
    )
    .unwrap();
    let draft_markers = r.data["draft_markers"].as_array().unwrap().len();
    let lays: Vec<String> = r.data["lays"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let mut p = r.project;
    let mut rolls: Vec<String> = p
        .records
        .values()
        .filter(|r| {
            r.status == "available"
                && matches!(&r.entity, Entity::Roll { fabric_group_id, colour, .. } if fabric_group_id == "jersey" && colour == "Navy")
        })
        .map(|r| r.id.clone())
        .collect();
    rolls.sort();
    for id in &rolls {
        if let Entity::Roll { roll, .. } = &mut p.records.get_mut(id).unwrap().entity {
            roll.shrinkage = Default::default();
            roll.defects.clear();
        }
    }
    Fx {
        p,
        job,
        layout,
        lays,
        rolls,
        draft_markers,
    }
}
fn marker_of(p: &Project, lay: &str) -> String {
    match &p.records[lay].entity {
        Entity::Lay { marker_id, .. } => marker_id.clone(),
        _ => unreachable!(),
    }
}
fn approve(p: Project, marker: &str) -> Project {
    let entity = p.records[marker].entity.clone();
    run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: marker.into(),
            status: "approved".into(),
            entity,
        },
    )
    .unwrap()
    .project
}
fn set_qty(mut p: Project, size: &str, n: u32) -> Project {
    p = run(
        p,
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Navy".into(),
            size: size.into(),
            quantity: n,
        },
    )
    .unwrap()
    .project;
    p
}
const SIZES: [&str; 5] = ["S", "M", "L", "XL", "XXL"];
fn the_roll(p: &Project, id: &str) -> beta_marker_roll::Roll {
    match &p.records[id].entity {
        Entity::Roll { roll, .. } => roll.clone(),
        _ => unreachable!(),
    }
}
/// Prepare one floor lay of `passes` passes on `roll` (the floor links it to the planned lay
/// with the same passes).
fn prepare(
    f: &Fx,
    p: Project,
    floor_id: &str,
    passes: u32,
    roll: &str,
    extra: Value,
) -> anyhow::Result<Response> {
    let r = the_roll(&p, roll);
    let p = floor(p, "sync_register", json!({"rolls":[r]}))?.project;
    let mut data = json!({"id":floor_id,"order":"order0","colour":"Navy","date":"2026-11-12","table":"T1",
        "job":f.job,"marker":f.layout,"plies":passes,"end_allowance_mm":0,"roll_ids":[roll],"pieces_per_bundle":20});
    if let Value::Object(m) = extra {
        for (k, v) in m {
            data[k] = v;
        }
    }
    floor(p, "prepare", data)
}
fn spread(p: Project, floor_id: &str, passes: u32, note: &str) -> anyhow::Result<Response> {
    let l = p
        .floor
        .as_ref()
        .unwrap()
        .lays
        .iter()
        .find(|l| l.id == floor_id)
        .unwrap()
        .clone();
    let rolls: Vec<Value> = l
        .spread
        .rolls
        .iter()
        .filter(|r| r.opened)
        .map(|r| json!({"roll_id": r.roll_id, "issued_m": r.used_m, "returned_m": 0.0}))
        .collect();
    floor(
        p,
        "advance",
        json!({"id":floor_id,"status":"spread","date":"2026-11-12","operator":"Asha","note":note,
        "actuals":{"plies":passes,"rolls":rolls,"note":note}}),
    )
}
fn advance(p: Project, floor_id: &str, status: &str) -> anyhow::Result<Response> {
    floor(
        p,
        "advance",
        json!({"id":floor_id,"status":status,"date":"2026-11-12","operator":"Asha","note":""}),
    )
}
fn row(p: &Project, size: &str) -> Value {
    progress(p, "order0")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["colour"] == "Navy" && r["size"] == size)
        .unwrap()
        .clone()
}
fn alerts_text(p: &Project) -> Vec<String> {
    crate::engine::alerts(p, "2026-11-12")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["text"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn c14_06_one_draft_marker_per_layout_in_a_plan() {
    let f = fixture(&[6, 4, 2]);
    // Three lays of one ratio and layout: one draft marker, shared by the three lays.
    assert_eq!(f.draft_markers, 1);
    let m = marker_of(&f.p, &f.lays[0]);
    assert!(f.lays.iter().all(|l| marker_of(&f.p, l) == m));
    let drafts =
        f.p.records
            .values()
            .filter(|r| r.id.starts_with("plan-navy:marker:") && r.status == "draft")
            .count();
    assert_eq!(drafts, 1);
    // A second plan of the same layout reuses the same draft (no "version 2" of the same marker).
    let r = run(
        f.p,
        Command::SaveProductionPlan {
            id: "plan-navy-2".into(),
            order_id: "order0".into(),
            fabric_group_id: "jersey".into(),
            colour: "Navy".into(),
            job: f.job.clone(),
            plan: json!({"format":"beta-marker.cutplan/v2","order_name":"Navy","planned":{},
                "lays":[{"ratio": f.job.order.as_ref().unwrap().sizes, "plies": 3, "result": f.layout}]}),
            keep_reason: String::new(),
        },
    )
    .unwrap();
    assert_eq!(r.data["draft_markers"].as_array().unwrap().len(), 0);
    let lay = r.data["lays"][0].as_str().unwrap();
    assert_eq!(marker_of(&r.project, lay), m);
}

#[test]
fn c14_03_a_reduced_order_shows_over_planned_lays_and_the_floor_refuses_them() {
    let f = fixture(&[6, 4, 2]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    // 12 of each Navy size planned; the order is corrected to 6 of each.
    for s in SIZES {
        p = set_qty(p, s, 6);
    }
    let t = totals(&p, Some("order0")).unwrap();
    assert_eq!(t["over_planned"], 30, "{t}");
    let over = crate::engine::overview(&p).unwrap();
    let surplus = &over["orders"]["order0"]["surplus"];
    assert_eq!(surplus["over"], 30);
    let whole: Vec<&str> = surplus["lays"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["whole"] == true)
        .map(|l| l["lay"].as_str().unwrap())
        .collect();
    // The latest planned lays first: the 2-pass and the 4-pass lays are not needed.
    assert_eq!(whole, vec![f.lays[2].as_str(), f.lays[1].as_str()]);
    // Home shows it as an alert that names the lays.
    let alerts = alerts_text(&p);
    let line = alerts
        .iter()
        .find(|a| a.contains("over the order"))
        .unwrap_or_else(|| panic!("{alerts:?}"));
    assert!(
        line.contains(&f.lays[1]) && line.contains(&f.lays[2]),
        "{line}"
    );
    assert!(line.contains("Navy is planned 30 garments over"), "{line}");
    // The floor prepares the needed lay ...
    p = prepare(&f, p, "FLOOR-1", 6, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    assert_eq!(p.records[&f.lays[0]].status, "spreading");
    // ... and refuses a lay the order no longer needs, with the reason.
    let e = prepare(&f, p.clone(), "FLOOR-3", 2, &f.rolls[1], json!({}))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("over the order") && e.contains(&f.lays[2]),
        "{e}"
    );
    assert!(e.contains("needs only 0 more"), "{e}");
    // A person may accept it: the name and reason go in the lay's history.
    let p = prepare(
        &f,
        p,
        "FLOOR-3",
        2,
        &f.rolls[1],
        json!({"over_order": {"by": "Meena (production manager)", "reason": "Buyer asked for 10 spare pieces"}}),
    )
    .unwrap()
    .project;
    let h = &p.records[&f.lays[2]].history;
    assert!(
        h.iter().any(|x| x
            .action
            .starts_with("over order accepted: 10 garments by Meena")),
        "{h:?}"
    );
    // The order screen never says 100 % for more than ordered: planned stays the real number.
    assert_eq!(row(&p, "M")["planned"], 12);
}

#[test]
fn c14_03_a_short_spread_alert_does_not_call_an_over_planned_size_short() {
    let f = fixture(&[6, 4, 2]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    // Only M is corrected down (12 planned, 6 ordered).
    p = set_qty(p, "M", 6);
    p = prepare(&f, p, "FLOOR-1", 6, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    // One pass of the 6 is not spread.
    p = spread(p, "FLOOR-1", 5, "Roll ended early").unwrap().project;
    let alerts = alerts_text(&p);
    let short = alerts
        .iter()
        .find(|a| a.contains("was spread with 5 of 6 passes"))
        .unwrap_or_else(|| panic!("{alerts:?}"));
    assert!(short.contains("4 garments short"), "{short}");
    assert!(!short.contains(" M"), "{short}");
    // C14-13: the floor dashboard compares measured use with the plan for the 5 passes spread.
    let d = p.floor.as_ref().unwrap().dashboard("2026-11-12").unwrap();
    let l = &p.floor.as_ref().unwrap().lays[0];
    assert_eq!(d.short_passes, 1);
    assert_eq!(d.short_lays, 1);
    assert!(
        (d.measured_plan_m - l.spread.total_used_m * 5.0 / 6.0).abs() < 1e-9,
        "{d:?}"
    );
    assert!((d.short_plan_m - l.spread.total_used_m / 6.0).abs() < 1e-9);
    // The measured use is the whole issue: the variance is not counted as fabric saved.
    assert!(d.variance_m > 0.0, "{d:?}");
}

#[test]
fn c14_04_cancel_a_planned_a_prepared_and_a_spread_lay() {
    let f = fixture(&[6, 4, 2]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    // A name is needed when the app has no signed-in user.
    let e = run(
        p.clone(),
        Command::CancelLay(CancelLay {
            lay_id: f.lays[1].clone(),
            reason: "Order reduced".into(),
            by: String::new(),
        }),
    )
    .unwrap_err();
    assert!(e.to_string().contains("Write the name"), "{e}");
    // Planned: cancelled, its garments leave the plan.
    p = run(
        p,
        Command::CancelLay(CancelLay {
            lay_id: f.lays[1].clone(),
            reason: "Order reduced".into(),
            by: "Ravi".into(),
        }),
    )
    .unwrap()
    .project;
    assert_eq!(p.records[&f.lays[1]].status, "cancelled");
    assert_eq!(row(&p, "M")["planned"], 8);
    assert!(
        p.records[&f.lays[1]]
            .history
            .last()
            .unwrap()
            .action
            .contains("cancelled (was planned) by Ravi: Order reduced")
    );
    // A cancelled lay cannot change or start again.
    let entity = p.records[&f.lays[1]].entity.clone();
    let e = run(
        p.clone(),
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: f.lays[1].clone(),
            status: "planned".into(),
            entity,
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("cancelled"), "{e}");
    // Prepared on the floor: the floor lay and its roll reservation go.
    p = prepare(&f, p, "FLOOR-1", 6, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    let r = run(
        p,
        Command::CancelLay(CancelLay {
            lay_id: f.lays[0].clone(),
            reason: "Wrong roll colour".into(),
            by: "Ravi".into(),
        }),
    )
    .unwrap();
    assert_eq!(r.data["was"], "spreading");
    p = r.project;
    assert!(p.floor.as_ref().unwrap().lays.is_empty());
    assert!(p.floor_links.is_empty());
    // The roll is free again: a new floor lay may take it.
    p = prepare(&f, p, "FLOOR-3", 2, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    // Spread: the cloth it used stays used; the garments leave the order's counts.
    p = spread(p, "FLOOR-3", 2, "").unwrap().project;
    assert_eq!(row(&p, "M")["spread"], 2);
    let r = run(
        p,
        Command::CancelLay(CancelLay {
            lay_id: f.lays[2].clone(),
            reason: "Shade differs from the first lay".into(),
            by: "Ravi".into(),
        }),
    )
    .unwrap();
    assert_eq!(r.data["was"], "spread");
    assert!(r.data["cloth_used_m"].as_f64().unwrap() > 0.0);
    let p = r.project;
    assert_eq!(row(&p, "M")["spread"], 0);
    assert_eq!(row(&p, "M")["planned"], 0);
    // The floor keeps the measured spread (consumption) but refuses to cut the lay.
    assert_eq!(p.floor.as_ref().unwrap().lays.len(), 1);
    let e = advance(p.clone(), "FLOOR-3", "cut").unwrap_err();
    assert!(e.to_string().contains("was cancelled"), "{e}");
    // Saved and reopened, the project still validates.
    assert!(validate(&open(&save(&p).unwrap()).unwrap()).is_ok());
}

#[test]
fn c14_04_a_cut_lay_cannot_be_cancelled_and_a_planned_lay_can_be_shortened() {
    let f = fixture(&[6, 4]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    p = prepare(&f, p, "FLOOR-1", 6, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    p = spread(p, "FLOOR-1", 6, "").unwrap().project;
    p = advance(p, "FLOOR-1", "cut").unwrap().project;
    let e = run(
        p.clone(),
        Command::CancelLay(CancelLay {
            lay_id: f.lays[0].clone(),
            reason: "Not needed".into(),
            by: "Ravi".into(),
        }),
    )
    .unwrap_err();
    assert!(e.to_string().contains("already cut"), "{e}");
    assert!(
        e.to_string().contains("Correct actual plies") && e.to_string().contains("Correct cut lay"),
        "{e}"
    );
    assert!(!e.to_string().contains("approved overcut"), "{e}");
    // Shorten the planned 4-pass lay to 2 passes.
    let r = run(
        p,
        Command::ShortenLay(ShortenLay {
            reverse_cut: false,
            lay_id: f.lays[1].clone(),
            plies: 2,
            reason: "Order reduced by 2 per size".into(),
            by: "Ravi".into(),
        }),
    )
    .unwrap();
    assert_eq!(r.data["plies_before"], 4);
    assert_eq!(row(&r.project, "S")["planned"], 8);
    let corrected = run(
        r.project,
        Command::ShortenLay(ShortenLay {
            reverse_cut: false,
            lay_id: f.lays[0].clone(),
            plies: 2,
            reason: "x".repeat(5),
            by: "Ravi".into(),
        }),
    )
    .unwrap();
    assert_eq!(row(&corrected.project, "M")["cut"], 2);
}

#[test]
fn c14_04_cancel_an_order_half_way_keeps_what_was_cut() {
    let f = fixture(&[6, 4, 2]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    p = prepare(&f, p, "FLOOR-1", 6, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    p = spread(p, "FLOOR-1", 6, "").unwrap().project;
    p = advance(p, "FLOOR-1", "cut").unwrap().project;
    // The order status menu cannot cancel: Cancel order asks for the reason.
    let order = p.records["order0"].entity.clone();
    let e = run(
        p.clone(),
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "order0".into(),
            status: "cancelled".into(),
            entity: order,
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("Cancel order"), "{e}");
    let r = run(
        p,
        Command::CancelOrder(CancelOrder {
            order_id: "order0".into(),
            reason: "Buyer cancelled the season".into(),
            by: "Owner".into(),
        }),
    )
    .unwrap();
    assert_eq!(r.data["lays_cancelled"].as_array().unwrap().len(), 2);
    assert_eq!(r.data["lays_kept"][0]["status"], "cut");
    let p = r.project;
    assert_eq!(p.records["order0"].status, "cancelled");
    assert_eq!(p.records[&f.lays[0]].status, "cut");
    assert_eq!(p.records[&f.lays[1]].status, "cancelled");
    // What was cut stays in the order's history.
    assert_eq!(row(&p, "M")["cut"], 6);
    // A cancelled order leaves the alerts and the open totals, and cannot be changed.
    assert!(!alerts_text(&p).iter().any(|a| a.starts_with("PO-24117")));
    let open_cut = crate::engine::totals_filtered(&p, None, true).unwrap()["cut"]
        .as_u64()
        .unwrap();
    let all_cut = totals(&p, None).unwrap()["cut"].as_u64().unwrap();
    assert_eq!(all_cut - open_cut, 30);
    let e = run(
        p.clone(),
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Navy".into(),
            size: "M".into(),
            quantity: 1,
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("is cancelled"), "{e}");
    assert!(validate(&open(&save(&p).unwrap()).unwrap()).is_ok());
}

#[test]
fn c14_04_withdraw_a_marker_approval_blocks_lays_not_yet_spread() {
    let f = fixture(&[6, 4]);
    let m = marker_of(&f.p, &f.lays[0]);
    let mut p = approve(f.p.clone(), &m);
    p = prepare(&f, p, "FLOOR-1", 6, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    let r = run(
        p,
        Command::WithdrawApproval(WithdrawApproval {
            marker_id: m.clone(),
            reason: "Grain line of the sleeve is wrong".into(),
            by: "Pattern master".into(),
        }),
    )
    .unwrap();
    assert_eq!(r.data["lays_blocked"].as_array().unwrap().len(), 2);
    let p = r.project;
    assert_eq!(p.records[&m].status, "draft");
    // The prepared lay cannot be spread, and the planned lay cannot be prepared.
    let e = spread(p.clone(), "FLOOR-1", 6, "").unwrap_err().to_string();
    assert!(e.contains("approval withdrawn"), "{e}");
    assert!(e.contains("Grain line"), "{e}");
    let e = prepare(&f, p.clone(), "FLOOR-2", 4, &f.rolls[1], json!({}))
        .unwrap_err()
        .to_string();
    assert!(e.contains("approval withdrawn"), "{e}");
    // A cut plan never reuses the withdrawn marker quietly as its draft.
    assert!(validate(&open(&save(&p).unwrap()).unwrap()).is_ok());
    // Approved again, the lay is spread.
    let p = approve(p, &m);
    assert!(spread(p, "FLOOR-1", 6, "").is_ok());
}

#[test]
fn c14_10_a_lost_bundle_is_one_record_and_a_mistake_can_be_taken_back() {
    let f = fixture(&[2]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    p = prepare(&f, p, "FLOOR-1", 2, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    p = spread(p, "FLOOR-1", 2, "").unwrap().project;
    p = advance(p, "FLOOR-1", "cut").unwrap().project;
    let pieces = p.floor.as_ref().unwrap().lays[0].bundles[0].stickers.len();
    let r = floor(
        p,
        "damage_bundle",
        json!({"lay":"FLOOR-1","id":"lost-1","bundle":1,"reason":"Bundle lost"}),
    )
    .unwrap();
    assert_eq!(r.data["data"]["added"], pieces);
    let p = r.project;
    assert_eq!(p.floor.as_ref().unwrap().lays[0].damage.len(), pieces);
    // A record typed by mistake is taken back, with the reason in the audit.
    let p = floor(
        p,
        "void_damage",
        json!({"lay":"FLOOR-1","id":"lost-1-1","reason":"This piece was found"}),
    )
    .unwrap()
    .project;
    assert_eq!(p.floor.as_ref().unwrap().lays[0].damage.len(), pieces - 1);
    assert!(
        p.audit
            .last()
            .unwrap()
            .action
            .contains("floor:void_damage: This piece was found")
    );
    // Scheduled pieces: the job is taken back and its other pieces are open again.
    let p = floor(p, "schedule", json!({"lay":"FLOOR-1","batch":"RC-1"}))
        .unwrap()
        .project;
    let r = floor(
        p,
        "void_damage",
        json!({"lay":"FLOOR-1","id":"lost-1-2","reason":"Typed the wrong bundle"}),
    )
    .unwrap();
    assert_eq!(
        r.data["data"]["reopened"].as_array().unwrap().len(),
        pieces - 2
    );
    assert!(r.project.floor.as_ref().unwrap().lays[0].recuts.is_empty());
}

#[test]
fn c14_08_a_little_shrinkage_is_within_tolerance_and_more_names_the_screen() {
    let f = fixture(&[2]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    let roll = f.rolls[0].clone();
    if let Entity::Roll { roll, .. } = &mut p.records.get_mut(&roll).unwrap().entity {
        roll.shrinkage.length_pct = 0.4;
        roll.shrinkage.width_pct = 0.3;
    }
    assert!(prepare(&f, p.clone(), "FLOOR-1", 2, &roll, json!({})).is_ok());
    if let Entity::Roll { roll, .. } = &mut p.records.get_mut(&roll).unwrap().entity {
        roll.shrinkage.length_pct = 1.5;
        roll.shrinkage.width_pct = 0.5;
    }
    let e = prepare(&f, p, "FLOOR-1", 2, &roll, json!({}))
        .unwrap_err()
        .to_string();
    assert!(e.contains("shrinks 1.5 % in length"), "{e}");
    assert!(
        e.contains("Make a style › Lay › Fabric shrinkage, or the Marker editor's Fabric tab"),
        "{e}"
    );
}

#[test]
fn c14_41_a_repeat_order_of_the_same_style_plans_with_the_style_markers() {
    let p = sample::factory().unwrap();
    // PO-W2: the same style (tee) and fabric group as PO-24117, no markers of its own.
    let Entity::Order {
        style_id,
        fabric_groups,
        ..
    } = p.records["order0"].entity.clone()
    else {
        unreachable!()
    };
    let p = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "order-w2".into(),
            status: "confirmed".into(),
            entity: Entity::Order {
                po_number: "PO-W2".into(),
                buyer_ref: None,
                delivery_date: "2026-12-01".into(),
                style_id,
                quantities: SIZES
                    .iter()
                    .map(|s| Quantity {
                        colour: "Navy".into(),
                        size: (*s).into(),
                        quantity: 13,
                    })
                    .collect(),
                fabric_groups,
            },
        },
    )
    .unwrap()
    .project;
    let offered = crate::approved::plan_markers(&p, "order-w2", "jersey").unwrap();
    let markers = offered["markers"].as_array().unwrap();
    let from: Vec<&str> = markers
        .iter()
        .filter_map(|m| m["from_order"].as_str())
        .collect();
    assert!(
        !markers.is_empty() && from.contains(&"PO-24117"),
        "{offered}"
    );
    // Planning with the style's marker saves an approved copy for PO-W2 (no draft to approve).
    let Entity::Marker { result, .. } = &p.records["marker0"].entity else {
        unreachable!()
    };
    let result = result.clone();
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    let r = run(
        p,
        Command::SaveProductionPlan {
            id: "plan-w2".into(),
            order_id: "order-w2".into(),
            fabric_group_id: "jersey".into(),
            colour: "Navy".into(),
            job: job.clone(),
            plan: json!({"format":"beta-marker.cutplan/v2","order_name":"PO-W2","planned":{},
                "lays":[{"ratio": job.order.as_ref().unwrap().sizes, "plies": 13, "result": result["result"]}]}),
            keep_reason: String::new(),
        },
    )
    .unwrap();
    assert_eq!(
        r.data["draft_markers"].as_array().unwrap().len(),
        0,
        "{}",
        r.data
    );
    let lay = r.data["lays"][0].as_str().unwrap();
    assert_eq!(
        r.project.records[&marker_of(&r.project, lay)].status,
        "approved"
    );
}

#[test]
fn c17_02_floor_cut_corrections_keep_actuals_tickets_and_stock_consistent() {
    let f = fixture(&[4]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    p = prepare(&f, p, "FLOOR-1", 4, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    p = spread(p, "FLOOR-1", 4, "Measured").unwrap().project;
    p = advance(p, "FLOOR-1", "cut").unwrap().project;
    let used = p.floor.as_ref().unwrap().lays[0]
        .actuals
        .as_ref()
        .unwrap()
        .rolls
        .clone();
    let command = |reverse_cut| {
        Command::ShortenLay(ShortenLay {
            lay_id: f.lays[0].clone(),
            plies: 2,
            reverse_cut,
            by: "Asha".into(),
            reason: "Two passes recorded by mistake".into(),
        })
    };
    p = run(p, command(false)).unwrap().project;
    p.floor.as_ref().unwrap().validate().unwrap();
    let l = &p.floor.as_ref().unwrap().lays[0];
    assert_eq!(l.actuals.as_ref().unwrap().plies, 2);
    assert_eq!(l.actuals.as_ref().unwrap().rolls, used);
    assert!(l.bundles.iter().all(|b| b.plies[1] <= 2));
    assert_eq!(row(&p, "M")["cut"], 2);
    let restored = run(
        p.clone(),
        Command::ShortenLay(ShortenLay {
            lay_id: f.lays[0].clone(),
            plies: 4,
            reverse_cut: false,
            by: "Asha".into(),
            reason: "The first count was correct".into(),
        }),
    )
    .unwrap()
    .project;
    restored.floor.as_ref().unwrap().validate().unwrap();
    assert_eq!(row(&restored, "M")["cut"], 4);
    p = run(p, command(true)).unwrap().project;
    p.floor.as_ref().unwrap().validate().unwrap();
    assert_eq!(row(&p, "M")["cut"], 0);
    assert_eq!(
        p.floor.as_ref().unwrap().lays[0].status,
        beta_marker_floor::floor::LayStatus::Spread
    );
    p = advance(p, "FLOOR-1", "cut").unwrap().project;
    p = advance(p, "FLOOR-1", "bundled").unwrap().project;
    let reversed = run(p.clone(), command(true)).unwrap().project;
    reversed.floor.as_ref().unwrap().validate().unwrap();
    assert_eq!(reversed.records[&f.lays[0]].status, "spread");
    let qr = serde_json::to_string(
        &beta_marker_floor::tickets::ScanPayload::bundle(
            &p.floor.as_ref().unwrap().lays[0].bundles[0],
        )
        .unwrap(),
    )
    .unwrap();
    p = floor(p, "issue", json!({"payload":qr,"event_id":"issue-1","date":"2026-11-12","line":"LINE-1","operator":"Asha"})).unwrap().project;
    assert!(run(p, command(true)).is_err());
}

#[test]
fn c19_void_ticket_scan_reconciles_kits_and_allows_reasoned_count_correction() {
    let f = fixture(&[4]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    p = prepare(&f, p, "VOID-FLOOR", 4, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    p = spread(p, "VOID-FLOOR", 4, "Measured").unwrap().project;
    p = advance(p, "VOID-FLOOR", "cut").unwrap().project;
    p = advance(p, "VOID-FLOOR", "bundled").unwrap().project;
    let tickets = p.floor.as_ref().unwrap().lays[0].bundles.clone();
    for b in &tickets {
        let payload = beta_marker_floor::tickets::ScanPayload::bundle(b)
            .unwrap()
            .encode()
            .unwrap();
        p = floor(p,"issue",json!({"payload":payload,"event_id":format!("SCAN-{}",b.number),"date":"2026-11-12","line":"L1","operator":"Asha"})).unwrap().project;
    }
    assert_eq!(row(&p, "M")["issued"], 4);
    let b = tickets.iter().find(|b| b.size == "M").unwrap();
    let id = format!("SCAN-{}", b.number);
    let void = |event_id: &str, reason: &str| json!({"event_id":event_id,"date":"2026-11-12","by":"Asha","reason":reason});
    assert!(floor(p.clone(), "void_issue", void(&id, "")).is_err());
    let sewn_bundle = p
        .records
        .values()
        .find_map(|r| match &r.entity {
            Entity::Bundle { size, lay_id, .. } if size == "M" && lay_id == &f.lays[0] => {
                Some(r.id.clone())
            }
            _ => None,
        })
        .unwrap();
    p = run(
        p,
        Command::Put {
            id: "SEWN-PROOF".into(),
            status: "recorded".into(),
            entity: Entity::FloorRecord {
                bundle_id: sewn_bundle,
                stage: "sewn".into(),
                quantity: 1,
                date: "2026-11-12".into(),
                legacy_record: None,
            },
            by: String::new(),
            reason: String::new(),
        },
    )
    .unwrap()
    .project;
    assert!(
        floor(p.clone(), "void_issue", void(&id, "Wrong ticket scanned"))
            .unwrap_err()
            .to_string()
            .contains("Sewing exceeds")
    );
    assert!(
        p.floor
            .as_ref()
            .unwrap()
            .issues
            .iter()
            .find(|i| i.event_id == id)
            .unwrap()
            .voided_by
            .is_none()
    );
    p = floor(p,"correct_event",json!({"id":"SEWN-PROOF","quantity":0,"date":"2026-11-12","by":"Asha","reason":"Sewing receipt entered by mistake"})).unwrap().project;
    let stock = serde_json::to_value(&p.stock).unwrap();
    p = floor(p, "void_issue", void(&id, "Wrong ticket scanned"))
        .unwrap()
        .project;
    assert_eq!(row(&p, "M")["issued"], 0);
    assert_eq!(row(&p, "M")["cut"], 4);
    assert_eq!(serde_json::to_value(&p.stock).unwrap(), stock);
    assert!(
        p.floor
            .as_ref()
            .unwrap()
            .issues
            .iter()
            .any(|i| i.event_id == id && i.voided_by.is_some())
    );
    let payload = beta_marker_floor::tickets::ScanPayload::bundle(b)
        .unwrap()
        .encode()
        .unwrap();
    assert!(floor(p.clone(),"issue",json!({"payload":payload,"event_id":id,"date":"2026-11-12","line":"L1","operator":"Asha"})).is_err());
    p = floor(p,"issue",json!({"payload":payload,"event_id":"FRESH-SCAN","date":"2026-11-12","line":"L1","operator":"Asha"})).unwrap().project;
    assert_eq!(row(&p, "M")["issued"], 4);
    let active: Vec<_> = p
        .floor
        .as_ref()
        .unwrap()
        .issues
        .iter()
        .filter(|i| i.voided_by.is_none())
        .map(|i| i.event_id.clone())
        .collect();
    for id in active {
        p = floor(p, "void_issue", void(&id, "Ticket quantity entered wrong"))
            .unwrap()
            .project;
    }
    p = run(
        p,
        Command::ShortenLay(ShortenLay {
            lay_id: f.lays[0].clone(),
            plies: 2,
            reverse_cut: false,
            by: "Asha".into(),
            reason: "Only two passes were cut".into(),
        }),
    )
    .unwrap()
    .project;
    assert_eq!(row(&p, "M")["cut"], 2);
    assert_eq!(row(&p, "M")["issued"], 0);
    p.floor.as_ref().unwrap().validate().unwrap();
    assert!(
        p.audit
            .iter()
            .any(|a| a.action.contains("original=") && a.action.contains("Wrong ticket"))
    );
}

#[test]
fn c19_file_cannot_unlink_short_spread_actuals_to_raise_past_cut_counts() {
    let f = fixture(&[4]);
    let mut p = approve(f.p.clone(), &marker_of(&f.p, &f.lays[0]));
    p = prepare(&f, p, "SHORT-FLOOR", 4, &f.rolls[0], json!({}))
        .unwrap()
        .project;
    p = spread(p, "SHORT-FLOOR", 2, "Only two passes spread")
        .unwrap()
        .project;
    p = advance(p, "SHORT-FLOOR", "cut").unwrap().project;
    assert_eq!(row(&p, "M")["cut"], 2);
    let mut file = p.clone();
    file.floor_links.clear();
    let error = run(
        p,
        Command::OpenProject {
            json: serde_json::to_string(&file).unwrap(),
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("floor link"), "{error}");
}
