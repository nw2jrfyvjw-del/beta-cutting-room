//! Round 1.5 fixes (fix15a): cutting room, job database and data safety findings of the fifth
//! review of the 1.0 candidate.
use crate::*;
use serde_json::{Value, json};
use std::time::Instant;

const NOW: u64 = 1_793_700_000_000;
fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "local".into(),
        now: NOW,
    })
}

/// Timing of one change on a big job database (C15-04, C15-05). Not a pass/fail test: run with
/// `BETA_BIG_PROJECT=<file> cargo test -p beta-marker-jobdb --release big_timing -- --ignored --nocapture`.
#[test]
#[ignore]
fn big_timing() {
    let Ok(path) = std::env::var("BETA_BIG_PROJECT") else {
        return;
    };
    let t = Instant::now();
    let text = std::fs::read_to_string(path).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let p: Project = serde_json::from_value(v["job_database"].clone()).unwrap();
    println!("parse {:?} ({} records)", t.elapsed(), p.records.len());
    let t = Instant::now();
    let c = p.clone();
    println!("clone {:?}", t.elapsed());
    drop(c);
    let t = Instant::now();
    let s = serde_json::to_string(&p).unwrap();
    println!("serialize {:?} ({} bytes)", t.elapsed(), s.len());
    let t = Instant::now();
    let _p2: Project = serde_json::from_str(&s).unwrap();
    println!("parse project {:?}", t.elapsed());
    let t = Instant::now();
    validate(&p).unwrap();
    println!("validate {:?}", t.elapsed());
    let mut q = p.clone();
    let t = Instant::now();
    crate::names::migrate(&mut q, NOW).unwrap();
    println!("names::migrate {:?}", t.elapsed());
    let t = Instant::now();
    let before = crate::revisions::statuses_before(&q);
    println!("statuses_before {:?}", t.elapsed());
    let t = Instant::now();
    crate::revisions::track(&mut q, NOW);
    println!("track {:?}", t.elapsed());
    let t = Instant::now();
    crate::revisions::check_stale_use(&q, &before).unwrap();
    println!("check_stale_use {:?}", t.elapsed());
    let t = Instant::now();
    let _ = crate::audit::touched(&p, &q);
    println!("touched {:?}", t.elapsed());
    drop(q);
    let order = p
        .records
        .values()
        .find(|r| matches!(&r.entity, Entity::Order { po_number, .. } if po_number == "PO-30150"))
        .unwrap()
        .id
        .clone();
    let t = Instant::now();
    let r = run(
        p.clone(),
        Command::SetOrderQuantity {
            order_id: order.clone(),
            colour: "Navy".into(),
            size: "S".into(),
            quantity: 199,
        },
    )
    .unwrap();
    println!("set_order_quantity incl. clone {:?}", t.elapsed());
    let t = Instant::now();
    let _ = crate::audit::changes(&p, &r.project);
    println!("audit changes {:?}", t.elapsed());
    let t = Instant::now();
    let _ = run(
        r.project.clone(),
        Command::Overview {
            date: Some("2026-11-12".into()),
        },
    )
    .unwrap();
    println!("overview incl. clone {:?}", t.elapsed());
    let _ = json!({});
}

// ---------- C15-01: one over-order check for every lay step ----------

/// The sample factory with PO-24118 Grey reduced to 1 garment per size: lay L-008 (Grey,
/// planned) now cuts far more than the order needs.
fn over_order_sample() -> (Project, String) {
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
                quantity: 1,
            },
        )
        .unwrap()
        .project;
    }
    let lay = p
        .records
        .values()
        .find(|r| {
            r.status == "planned"
                && matches!(&r.entity, Entity::Lay { colour, .. } if colour == "Grey")
                && crate::corrections::order_of_lay(&p, &r.id)
                    .is_some_and(|(po, _)| po == "PO-24118")
        })
        .expect("a planned Grey lay of PO-24118")
        .id
        .clone();
    (p, lay)
}
fn step(p: Project, lay: &str, status: &str, by: &str, reason: &str) -> anyhow::Result<Project> {
    let entity = p.records[lay].entity.clone();
    Ok(run(
        p,
        Command::Put {
            id: lay.into(),
            status: status.into(),
            entity,
            by: by.into(),
            reason: reason.into(),
        },
    )?
    .project)
}

#[test]
fn c15_01_order_screen_steps_refuse_an_over_order_lay_without_a_named_decision() {
    let (p, lay) = over_order_sample();
    // Rust's own surplus says the lay is over the order.
    let s = crate::corrections::surplus(&p, "order1").unwrap();
    assert!(s.lays.iter().any(|l| l.lay == lay), "{s:?}");
    // Start spreading as a plain put (the order screen button, or the API): refused.
    let e = step(p.clone(), &lay, "spreading", "", "")
        .unwrap_err()
        .to_string();
    assert!(e.contains("over the order") && e.contains(&lay), "{e}");
    assert!(e.contains("name of the person"), "{e}");
    // A name without a reason is still refused (the reason is what the history needs).
    let e = step(p.clone(), &lay, "spreading", "Meena", "")
        .unwrap_err()
        .to_string();
    assert!(e.contains("over the order"), "{e}");
    // With a name and a reason: accepted, and the decision is in the lay's history.
    let p = step(
        p,
        &lay,
        "spreading",
        "Meena (production manager)",
        "Buyer takes spares",
    )
    .unwrap();
    assert_eq!(p.records[&lay].status, "spreading");
    let h = &p.records[&lay].history;
    assert!(
        h.iter()
            .any(|x| x.action.starts_with("over order accepted: ")
                && x.action
                    .contains("by Meena (production manager): Buyer takes spares")),
        "{h:?}"
    );
    // Later steps of the same accepted lay need no new decision.
    let p = step(p, &lay, "spread", "", "").unwrap();
    let p = step(p, &lay, "cut", "", "").unwrap();
    assert_eq!(p.records[&lay].status, "cut");
}

#[test]
fn c15_01_record_spread_and_cut_are_checked_too() {
    // A lay started before the order was reduced: Record spread is refused afterwards.
    let mut p = sample::factory().unwrap();
    let lay = p
        .records
        .values()
        .find(|r| {
            r.status == "planned"
                && matches!(&r.entity, Entity::Lay { colour, .. } if colour == "Grey")
                && crate::corrections::order_of_lay(&p, &r.id)
                    .is_some_and(|(po, _)| po == "PO-24118")
        })
        .unwrap()
        .id
        .clone();
    p = step(p, &lay, "spreading", "", "").unwrap();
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
                quantity: 1,
            },
        )
        .unwrap()
        .project;
    }
    let e = step(p.clone(), &lay, "spread", "", "")
        .unwrap_err()
        .to_string();
    assert!(e.contains("over the order"), "{e}");
    let p = step(p, &lay, "spread", "Ravi", "Already on the table").unwrap();
    assert_eq!(p.records[&lay].status, "spread");
}

#[test]
fn c15_01_issuing_a_roll_to_an_over_order_lay_is_checked() {
    let (p, lay) = over_order_sample();
    let roll = match &p.records[&lay].entity {
        Entity::Lay { assigned_rolls, .. } => assigned_rolls[0].roll_id.clone(),
        _ => unreachable!(),
    };
    let issue = |p: Project, by: &str, reason: &str| {
        run(
            p,
            Command::StockIssue {
                id: "issue-c15-01".into(),
                roll_id: roll.clone(),
                lay_ids: vec![lay.clone()],
                by: by.into(),
                reason: reason.into(),
            },
        )
    };
    let e = issue(p.clone(), "", "").unwrap_err().to_string();
    assert!(e.contains("over the order"), "{e}");
    let p = issue(p, "Meena", "Buyer takes spares").unwrap().project;
    assert_eq!(p.records[&lay].status, "spreading");
}

#[test]
fn c15_01_a_lay_that_fits_the_order_needs_no_decision() {
    let mut p = sample::factory().unwrap();
    let lay = p
        .records
        .values()
        .find(|r| {
            r.status == "planned"
                && matches!(&r.entity, Entity::Lay { colour, .. } if colour == "Grey")
                && crate::corrections::order_of_lay(&p, &r.id)
                    .is_some_and(|(po, _)| po == "PO-24118")
        })
        .unwrap()
        .id
        .clone();
    for s in ["spreading", "spread", "cut"] {
        p = step(p, &lay, s, "", "").unwrap();
    }
    assert!(
        !p.records[&lay]
            .history
            .iter()
            .any(|h| h.action.starts_with("over order accepted"))
    );
}

// ---------- C15-06: never round a gap up to 100 %, alert on garments in no lay ----------

#[test]
fn c15_06_percent_never_rounds_up_and_counts_per_cell() {
    assert_eq!(crate::engine::percent_share(1800, 1803), 99.8);
    assert_eq!(crate::engine::percent_share(1803, 1803), 100.0);
    assert_eq!(crate::engine::percent_share(2000, 1803), 100.0);
    assert_eq!(crate::engine::percent_share(1, 3), 33.3);
    assert_eq!(crate::engine::percent_share(5, 0), 0.0);
    // fix16c (C16-36): normal rounding otherwise; only "almost all" and "almost none" are held.
    assert_eq!(crate::engine::percent_share(300, 1800), 16.7);
    assert_eq!(crate::engine::percent_share(2, 3), 66.7);
    assert_eq!(crate::engine::percent_share(1, 8), 12.5);
    assert_eq!(crate::engine::percent_share(17_999, 18_000), 99.9);
    assert_eq!(crate::engine::percent_share(1, 100_000), 0.1);
    assert_eq!(crate::engine::percent_share(0, 100_000), 0.0);
    // Sample PO-24117: Red S 120 -> 123.
    let p = run(
        sample::factory().unwrap(),
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Red".into(),
            size: "S".into(),
            quantity: 123,
        },
    )
    .unwrap()
    .project;
    let t = totals(&p, Some("order0")).unwrap();
    assert_eq!(t["ordered"], 1803, "{t}");
    assert_eq!(t["planned"], 1800, "{t}");
    assert_eq!(t["percent"]["planned"], 99.8, "{t}");
    assert_eq!(t["not_in_lay"], 3, "{t}");
    // The overview (Home, order screen) says the same.
    let o = crate::engine::overview(&p).unwrap();
    assert_eq!(o["orders"]["order0"]["totals"]["percent"]["planned"], 99.8);
    // Home has an alert that names the cell, whatever the delivery date.
    let a = crate::engine::alerts(&p, "2026-11-12").unwrap();
    let text: Vec<&str> = a
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["text"].as_str())
        .collect();
    assert!(
        text.iter()
            .any(|t| t.starts_with("PO-24117: 3 garments are not in any lay (Red S 3)")),
        "{text:?}"
    );
}

#[test]
fn c15_06_surplus_in_one_cell_does_not_fill_another_cells_gap() {
    // C15-01's end state: Grey cut far above its order while Red is not cut at all.
    let (p, lay) = over_order_sample();
    let p = step(p, &lay, "spreading", "Meena", "Buyer takes spares").unwrap();
    let p = step(p, &lay, "spread", "", "").unwrap();
    let p = step(p, &lay, "cut", "", "").unwrap();
    let t = totals(&p, Some("order1")).unwrap();
    let ordered = t["ordered"].as_u64().unwrap();
    let cut = t["cut"].as_u64().unwrap();
    // Per-cell: the Grey surplus counts only up to Grey's 5 ordered garments.
    let rows = progress(&p, "order1").unwrap();
    let capped: u64 = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r["cut"]
                .as_u64()
                .unwrap()
                .min(r["ordered"].as_u64().unwrap())
        })
        .sum();
    assert!(capped < ordered, "{rows}");
    assert_eq!(
        t["percent"]["cut"],
        crate::engine::percent_share(capped, ordered),
        "{t}"
    );
    assert!(t["percent"]["cut"].as_f64().unwrap() < 100.0, "{t}");
    let _ = cut;
}

#[test]
fn c15_01_the_over_tag_stays_until_the_lay_is_cut() {
    let (p, lay) = over_order_sample();
    let p = step(p, &lay, "spreading", "Meena", "Buyer takes spares").unwrap();
    let p = step(p, &lay, "spread", "", "").unwrap();
    let s = crate::corrections::surplus(&p, "order1").unwrap();
    let l = s
        .lays
        .iter()
        .find(|l| l.lay == lay)
        .expect("spread lay still tagged");
    assert!(l.accepted >= l.over, "{l:?}");
    assert!(l.decision.contains("by Meena: Buyer takes spares"), "{l:?}");
    let p = step(p, &lay, "cut", "", "").unwrap();
    let s = crate::corrections::surplus(&p, "order1").unwrap();
    assert!(!s.lays.iter().any(|l| l.lay == lay), "{s:?}");
    assert!(
        s.over > 0,
        "the garments over the order stay counted: {s:?}"
    );
}

// ---------- C15-07: a clock that was ahead and was put right never freezes records ----------

fn run_at(p: Project, command: Command, now: u64) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "local".into(),
        now,
    })
}
fn qty(p: Project, size: &str, n: u32, now: u64) -> anyhow::Result<Project> {
    Ok(run_at(
        p,
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Navy".into(),
            size: size.into(),
            quantity: n,
        },
        now,
    )?
    .project)
}

#[test]
fn c15_07_a_clock_one_year_or_ten_minutes_behind_still_saves() {
    const YEAR: u64 = 365 * 86_400_000;
    for behind in [YEAR, 10 * 60_000] {
        // The PC clock was ahead by `behind` when Navy S was changed ...
        let p = qty(sample::factory().unwrap(), "S", 130, NOW + behind).unwrap();
        let ahead = p.records["order0"].updated_at;
        assert_eq!(ahead, NOW + behind);
        // ... then the clock was put right: the next change is saved, not refused.
        let p = qty(p, "S", 125, NOW).unwrap();
        let r = &p.records["order0"];
        assert_eq!(
            r.updated_at,
            ahead + 1,
            "recorded just after the last change"
        );
        let Entity::Order { quantities, .. } = &r.entity else {
            unreachable!()
        };
        assert_eq!(
            quantities
                .iter()
                .find(|q| q.colour == "Navy" && q.size == "S")
                .unwrap()
                .quantity,
            125
        );
        // The history says why the time is later than the clock.
        let note = r
            .history
            .iter()
            .find(|h| h.action.starts_with("clock: "))
            .unwrap_or_else(|| panic!("{:?}", r.history));
        let words = if behind == YEAR {
            "365 days"
        } else {
            "10 minutes"
        };
        assert!(note.action.contains(words), "{}", note.action);
        assert!(!note.action.contains("precedes"));
        validate(&p).unwrap();
        // And the record keeps working.
        let p = qty(p, "S", 126, NOW + 1000).unwrap();
        validate(&p).unwrap();
    }
}

#[test]
fn c15_07_every_write_path_accepts_a_clock_behind_the_record() {
    const YEAR: u64 = 365 * 86_400_000;
    let (p, lay) = over_order_sample();
    // A lay touched with the clock a year ahead.
    let entity = p.records[&lay].entity.clone();
    let p = run_at(
        p,
        Command::Put {
            id: lay.clone(),
            status: "spreading".into(),
            entity,
            by: "Meena".into(),
            reason: "Buyer takes spares".into(),
        },
        NOW + YEAR,
    )
    .unwrap()
    .project;
    // Corrections (history note), cancel with the clock put right.
    let r = run_at(
        p.clone(),
        Command::CancelLay(crate::corrections::CancelLay {
            lay_id: lay.clone(),
            reason: "Order reduced".into(),
            by: "Meena".into(),
        }),
        NOW,
    )
    .unwrap();
    assert_eq!(r.project.records[&lay].status, "cancelled");
    validate(&r.project).unwrap();
    // A roll correction (rolls.rs) with the clock put right.
    let roll = r
        .project
        .records
        .values()
        .find(|x| matches!(x.entity, Entity::Roll { .. }))
        .unwrap()
        .id
        .clone();
    let p = run_at(
        r.project,
        Command::CorrectRoll {
            measured_length_m: None,
            usable_width_mm: None,
            roll_id: roll.clone(),
            lot: Some("LOT-AHEAD".into()),
            dye_lot: None,
            shade_group: None,
            reason: "Lot typed wrong".into(),
        },
        NOW + YEAR,
    )
    .unwrap()
    .project;
    let p = run_at(
        p,
        Command::CorrectRoll {
            measured_length_m: None,
            usable_width_mm: None,
            roll_id: roll.clone(),
            lot: Some("LOT-RIGHT".into()),
            dye_lot: None,
            shade_group: None,
            reason: "Lot typed wrong again".into(),
        },
        NOW,
    )
    .unwrap()
    .project;
    validate(&p).unwrap();
    assert!(
        p.records[&roll]
            .history
            .iter()
            .any(|h| h.action.starts_with("clock: "))
    );
}

// ---------- C15-08: a roll in a started lay keeps its measured length and width ----------

#[test]
fn c15_08_a_put_cannot_add_cloth_to_a_roll_in_a_started_lay() {
    let p = sample::factory().unwrap();
    // RF-26-001 is used by lay L-001 (bundled) in the sample.
    let roll_id = "RF-26-001".to_string();
    assert!(!crate::rolls::started_lays(&p, &roll_id).is_empty());
    let free = |p: &Project| -> f64 {
        crate::stock::list(p).unwrap()["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["id"] == "RF-26-001")
            .map(|r| r["free_m"].as_f64().unwrap_or(0.0))
            .sum()
    };
    let before = free(&p);
    let record = p.records[&roll_id].clone();
    let mut entity = record.entity.clone();
    if let Entity::Roll { roll, .. } = &mut entity {
        roll.measured_length_m += 500.0;
    }
    let e = execute(Request {
        project: p.clone(),
        command: Command::Put {
            by: String::new(),
            reason: String::new(),
            id: roll_id.clone(),
            status: record.status.clone(),
            entity: entity.clone(),
        },
        user: "Sunil".into(),
        now: NOW,
    })
    .unwrap_err()
    .to_string();
    assert!(
        e.contains("measured length and width are locked") && e.contains("Correct roll details"),
        "{e}"
    );
    // The width too.
    let mut wider = record.entity.clone();
    if let Entity::Roll { roll, .. } = &mut wider {
        roll.usable_width_mm += 100.0;
    }
    assert!(
        execute(Request {
            project: p.clone(),
            command: Command::Put {
                by: String::new(),
                reason: String::new(),
                id: roll_id.clone(),
                status: record.status.clone(),
                entity: wider,
            },
            user: "Sunil".into(),
            now: NOW,
        })
        .is_err()
    );
    assert_eq!(free(&p), before);
    // An admin corrects it with a reason; old and new values are in the audit.
    let old_m = match &record.entity {
        Entity::Roll { roll, .. } => roll.measured_length_m,
        _ => unreachable!(),
    };
    let fixed = execute(Request {
        project: p.clone(),
        command: Command::CorrectRoll {
            roll_id: roll_id.clone(),
            lot: None,
            dye_lot: None,
            shade_group: None,
            measured_length_m: Some(old_m + 1.0),
            usable_width_mm: None,
            reason: "Measured again: 1 m more".into(),
        },
        user: "Asha".into(),
        now: NOW,
    })
    .unwrap()
    .project;
    let h = fixed.audit.last().unwrap();
    assert!(h.action.contains("Measured again"), "{h:?}");
    assert!(
        h.changes
            .iter()
            .any(|c| c.field.contains("measured length")),
        "{:?}",
        h.changes
    );
    // Not a nonsense value.
    assert!(
        execute(Request {
            project: p,
            command: Command::CorrectRoll {
                roll_id,
                lot: None,
                dye_lot: None,
                shade_group: None,
                measured_length_m: Some(-3.0),
                usable_width_mm: None,
                reason: "Wrong".into(),
            },
            user: "Asha".into(),
            now: NOW,
        })
        .is_err()
    );
}

// ---------- C15-04 / C15-05: a change moves only what it changed ----------

fn json_of(p: &Project) -> Value {
    serde_json::to_value(p).unwrap()
}

#[test]
fn c15_04_a_quantity_change_is_one_record_and_one_audit_entry() {
    // The first write after opening the sample also records the pattern of its markers
    // (revisions::track); the change after it is the one to measure.
    let before = run(
        sample::factory().unwrap(),
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Navy".into(),
            size: "M".into(),
            quantity: 120,
        },
    )
    .unwrap()
    .project;
    let after = run(
        before.clone(),
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Navy".into(),
            size: "S".into(),
            quantity: 121,
        },
    )
    .unwrap()
    .project;
    // Records the command did not touch are the same shared records (no copy).
    let untouched = before
        .records
        .keys()
        .filter(|k| k.as_str() != "order0")
        .all(|k| before.records.same(&after.records, k));
    assert!(untouched);
    let d = crate::delta::diff(&before, &after);
    assert_eq!(d.from, before.revision);
    assert_eq!(d.to, after.revision);
    assert_eq!(d.records.keys().collect::<Vec<_>>(), vec!["order0"]);
    assert!(d.parts.is_empty(), "{:?}", d.parts.keys());
    assert_eq!(d.audit_from, before.audit.len());
    assert_eq!(d.audit.len(), 1);
    // Small on the wire: far less than the project.
    let size = serde_json::to_vec(&d).unwrap().len();
    let whole = serde_json::to_vec(&after).unwrap().len();
    assert!(size * 20 < whole, "delta {size} bytes, project {whole}");
    // Applying the delta to the old copy gives exactly the new project.
    let mut copy = before.clone();
    crate::delta::apply(&mut copy, &d).unwrap();
    assert_eq!(json_of(&copy), json_of(&after));
    // A delta made from another revision is refused.
    let mut stale = after.clone();
    assert!(crate::delta::apply(&mut stale, &d).is_err());
}

#[test]
fn c15_04_deltas_carry_removed_records_and_changed_parts() {
    // A floor action changes the floor part and lay records; open_sample replaces everything.
    let empty = Project::default();
    let p = run(empty.clone(), Command::OpenSample).unwrap().project;
    let d = crate::delta::diff(&empty, &p);
    let mut copy = empty.clone();
    crate::delta::apply(&mut copy, &d).unwrap();
    assert_eq!(json_of(&copy), json_of(&p));
    // Cancel a lay (records + stock), then compare again.
    let (q, lay) = over_order_sample();
    let r = run(
        q.clone(),
        Command::CancelLay(crate::corrections::CancelLay {
            lay_id: lay.clone(),
            reason: "Order reduced".into(),
            by: "Meena".into(),
        }),
    )
    .unwrap()
    .project;
    let d = crate::delta::diff(&q, &r);
    assert!(d.records.contains_key(&lay));
    let mut copy = q.clone();
    crate::delta::apply(&mut copy, &d).unwrap();
    assert_eq!(json_of(&copy), json_of(&r));
    // Delta JSON: removed records are null (the shared server's shape).
    let mut gone = r.clone();
    let id = gone
        .records
        .values()
        .find(|x| x.status == "draft")
        .map(|x| x.id.clone());
    if let Some(id) = id {
        let after = run(gone.clone(), Command::Delete { id: id.clone() })
            .unwrap()
            .project;
        let d = crate::delta::diff(&gone, &after);
        let v = serde_json::to_value(&d).unwrap();
        assert!(v["records"][&id].is_null(), "{v}");
        crate::delta::apply(&mut gone, &d).unwrap();
        assert!(!gone.records.contains_key(&id));
    }
}

#[test]
fn c15_05_a_session_keeps_the_project_and_returns_only_changes() {
    let (mut s, upgrades) =
        crate::session::Session::open(sample::factory().unwrap(), "local", NOW).unwrap();
    assert!(upgrades.is_none());
    let rev = s.project().revision;
    // A read changes nothing.
    let (data, d) = s
        .request(
            Command::Totals {
                order_id: Some("order0".into()),
                open_only: false,
            },
            "local",
            NOW,
        )
        .unwrap();
    assert!(d.is_none());
    assert_eq!(data["ordered"], 1800);
    // A refused write leaves the project as it was.
    assert!(
        s.request(
            Command::SetOrderQuantity {
                order_id: "order0".into(),
                colour: "Navy".into(),
                size: "No such size".into(),
                quantity: 1,
            },
            "local",
            NOW,
        )
        .is_err()
    );
    assert_eq!(s.project().revision, rev);
    // A write returns its delta and keeps the new project.
    let (_, d) = s
        .request(
            Command::SetOrderQuantity {
                order_id: "order0".into(),
                colour: "Navy".into(),
                size: "S".into(),
                quantity: 119,
            },
            "local",
            NOW,
        )
        .unwrap();
    let d = d.expect("a change");
    assert_eq!(d.from, rev);
    assert_eq!(s.project().revision, d.to);
    // The WASM entry points speak JSON with the same shapes.
    let out = crate::session_load(
        &serde_json::to_string(
            &json!({"project": sample::factory().unwrap(), "user": "local", "now": NOW}),
        )
        .unwrap(),
    )
    .unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(v["delta"].is_null() && v["revision"].is_u64(), "{v}");
    let out = crate::session_request(
        &serde_json::to_string(&json!({"command": {"op": "set_order_quantity", "order_id": "order0", "colour": "Navy", "size": "M", "quantity": 118}, "user": "local", "now": NOW}))
            .unwrap(),
    )
    .unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(v["delta"]["records"]["order0"].is_object(), "{v}");
}

// ---------- C15-22: plain words per case ----------

#[test]
fn c15_22_shortening_a_lay_that_is_not_planned_says_why_in_plain_words() {
    let (p, lay) = over_order_sample();
    let shorten = |p: Project| {
        run(
            p,
            Command::ShortenLay(crate::corrections::ShortenLay {
                reverse_cut: false,
                lay_id: lay.clone(),
                plies: 2,
                reason: "Order reduced".into(),
                by: "Meena".into(),
            }),
        )
        .unwrap_err()
        .to_string()
    };
    let spreading = step(p.clone(), &lay, "spreading", "Meena", "Buyer takes spares").unwrap();
    let e = shorten(spreading);
    assert!(
        e.contains("already on the cutting table (being spread)"),
        "{e}"
    );
    assert!(!e.contains("is spreading:"), "{e}");
    let cancelled = run(
        p,
        Command::CancelLay(crate::corrections::CancelLay {
            lay_id: lay.clone(),
            reason: "Order reduced".into(),
            by: "Meena".into(),
        }),
    )
    .unwrap()
    .project;
    let e = shorten(cancelled);
    assert!(e.contains("is cancelled, so it cannot be shortened"), "{e}");
    assert!(!e.contains("cancel it instead"), "{e}");
}

#[test]
fn c15_05_a_page_copy_rebuilt_from_deltas_matches_the_session_after_a_pattern_change() {
    // The browser keeps a copy made from the deltas; a later put of a record from that copy must
    // see the same entity as the session (revise flow: approve, change the pattern, plot).
    let (mut s, _) =
        crate::session::Session::open(sample::factory().unwrap(), "local", NOW).unwrap();
    let mut page: Value = serde_json::to_value(s.project()).unwrap();
    let follow = |s: &mut crate::session::Session, page: &mut Value, c: Command| {
        let (_, d) = s.request(c, "local", NOW).unwrap();
        if let Some(d) = d {
            let mut p: Project = serde_json::from_value(page.clone()).unwrap();
            crate::delta::apply(
                &mut p,
                &serde_json::from_value(serde_json::to_value(&d).unwrap()).unwrap(),
            )
            .unwrap();
            *page = serde_json::to_value(&p).unwrap();
        }
    };
    follow(
        &mut s,
        &mut page,
        Command::ApprovePatternRevision {
            style_id: "tee".into(),
            change_note: "Bulk".into(),
            sample_notes: vec![],
        },
    );
    let mut style = page["records"]["tee"].clone();
    let file = &mut style["data"]["style_file"];
    let base = file["base_size"].as_str().unwrap().to_string();
    let name = file["measurements"][&base]
        .as_object()
        .unwrap()
        .keys()
        .find(|k| k.contains("length"))
        .unwrap()
        .clone();
    for (_, m) in file["measurements"].as_object_mut().unwrap() {
        if let Some(v) = m.get_mut(&name) {
            *v = json!(v.as_f64().unwrap() + 12.0);
        }
    }
    let entity: Entity =
        serde_json::from_value(json!({"kind": "style", "data": style["data"]})).unwrap();
    follow(
        &mut s,
        &mut page,
        Command::Put {
            id: "tee".into(),
            status: style["status"].as_str().unwrap().into(),
            entity,
            by: String::new(),
            reason: String::new(),
        },
    );
    let session_json = serde_json::to_value(s.project()).unwrap();
    for (id, r) in session_json["records"].as_object().unwrap() {
        assert_eq!(
            &page["records"][id], r,
            "record {id} differs between page and session"
        );
    }
    assert_eq!(page["stale"], session_json["stale"]);
    // Plotting a stale approved marker is refused for being stale (revise flow).
    let stale_marker = page["stale"]
        .as_object()
        .unwrap()
        .keys()
        .find(|k| {
            page["records"][k.as_str()]["kind"] == "marker"
                && page["records"][k.as_str()]["status"] == "approved"
        })
        .unwrap()
        .clone();
    let r = &page["records"][&stale_marker];
    let entity: Entity =
        serde_json::from_value(json!({"kind": r["kind"], "data": r["data"]})).unwrap();
    let e = s
        .request(
            Command::Put {
                id: stale_marker.clone(),
                status: "plotted".into(),
                entity,
                by: String::new(),
                reason: String::new(),
            },
            "local",
            NOW,
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("cannot be approved, plotted or cut"), "{e}");
}

#[test]
fn c15_05_a_record_back_from_the_browser_with_integer_numbers_is_not_a_change() {
    // Rust writes 2.0; JavaScript sends it back as 2. An approved marker put back unchanged
    // (only its status moves) must not count as a change of the locked layout.
    assert!(crate::engine::same_json(
        &json!({"a": [2.0, 1.5]}),
        &json!({"a": [2, 1.5]})
    ));
    assert!(!crate::engine::same_json(
        &json!({"a": 2.0}),
        &json!({"a": 2.5})
    ));
    let (mut s, _) =
        crate::session::Session::open(sample::factory().unwrap(), "local", NOW).unwrap();
    let marker = s
        .project()
        .records
        .values()
        .find(|r| r.status == "approved" && matches!(r.entity, Entity::Marker { .. }))
        .unwrap()
        .clone();
    // The browser's form of the record: numbers through JavaScript (whole floats lose ".0").
    let text = serde_json::to_string(&marker.entity)
        .unwrap()
        .replace(".0,", ",")
        .replace(".0]", "]")
        .replace(".0}", "}");
    let entity: Entity = serde_json::from_str(&text).unwrap();
    s.request(
        Command::Put {
            id: marker.id.clone(),
            status: "plotted".into(),
            entity,
            by: String::new(),
            reason: String::new(),
        },
        "local",
        NOW,
    )
    .unwrap();
    assert_eq!(s.project().records[&marker.id].status, "plotted");
}
