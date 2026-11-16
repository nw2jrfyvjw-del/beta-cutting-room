//! Round 1.3 integration (int13): leftovers of the third review closed after the fix13a and
//! fix13b merges.
//! - C13-21: progress and "Overcut and totals" list sizes in garment order.
//! - C13-31: an order with cut lays has a production stage; its own status stays as set.
//! - C13-19: an overcut approval names a person, never "local".
//! - JOB-API.md lists every command (roll_add_defect and roll_defect_decision were missing).
use crate::*;
use serde_json::Value;

const NOW: u64 = 1_793_700_000_000;
fn run_as(p: Project, command: Command, user: &str) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: user.into(),
        now: NOW,
    })
}
fn sample() -> Project {
    sample::factory().unwrap()
}
fn first_order(p: &Project) -> String {
    p.records
        .values()
        .find(|r| matches!(r.entity, Entity::Order { .. }))
        .unwrap()
        .id
        .clone()
}
fn size_keys(rows: &Value, colour: &str) -> Vec<String> {
    rows.as_array()
        .unwrap()
        .iter()
        .filter(|r| r["colour"] == colour)
        .map(|r| r["size"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn int13_c13_21_progress_and_reconcile_list_sizes_in_garment_order() {
    let mut p = sample();
    let id = first_order(&p);
    // Give the order sizes whose alphabetical order is wrong: 3XL, L, M, S, XL, XXL.
    let colour = match &mut p.records.get_mut(&id).unwrap().entity {
        Entity::Order { quantities, .. } => {
            let colour = quantities[0].colour.clone();
            quantities.retain(|q| q.colour != colour);
            for (size, n) in [
                ("3XL", 4),
                ("XXL", 5),
                ("L", 6),
                ("S", 7),
                ("XL", 8),
                ("M", 9),
            ] {
                quantities.push(Quantity {
                    colour: colour.clone(),
                    size: size.into(),
                    quantity: n,
                });
            }
            colour
        }
        _ => unreachable!(),
    };
    let want = ["S", "M", "L", "XL", "XXL", "3XL"];
    let rows = crate::progress(&p, &id).unwrap();
    assert_eq!(size_keys(&rows, &colour), want, "{rows}");
    let rec = crate::stock::reconcile(&p, &id).unwrap();
    assert_eq!(size_keys(&rec["rows"], &colour), want, "{rec}");
    // The colours keep the order's own order (the first colour typed first).
    let colours: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["colour"].as_str().unwrap())
        .collect();
    let mut seen: Vec<&str> = vec![];
    for c in colours {
        if seen.last() != Some(&c) {
            assert!(!seen.contains(&c), "colour {c} split across the rows");
            seen.push(c);
        }
    }
}

#[test]
fn int13_c13_31_orders_with_cut_lays_have_a_production_stage_and_keep_their_own_status() {
    let p = sample();
    let overview = crate::engine::overview(&p).unwrap();
    let mut seen_cutting = false;
    for r in p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Order { .. }))
    {
        let stage = overview["orders"][&r.id]["stage"].as_str().unwrap();
        let totals = crate::totals(&p, Some(&r.id)).unwrap();
        assert_eq!(totals["stage"], stage, "totals and overview agree");
        let lays: Vec<&str> = p
            .records
            .values()
            .filter_map(|l| match &l.entity {
                Entity::Lay { cut_plan_id, .. }
                    if matches!(&p.records.get(cut_plan_id).map(|c| &c.entity), Some(Entity::CutPlan { order_id, .. }) if order_id == &r.id) =>
                {
                    Some(l.status.as_str())
                }
                _ => None,
            })
            .collect();
        if lays
            .iter()
            .any(|s| ["spreading", "spread", "cut", "bundled"].contains(s))
        {
            assert!(
                ["cutting", "cut", "sent_to_sewing"].contains(&stage),
                "{}: lays {lays:?} but stage {stage}",
                r.id
            );
            seen_cutting = true;
        } else if lays.is_empty() {
            assert_eq!(stage, "not_planned", "{}", r.id);
        }
        // The stage never changes the status people set.
        assert!(
            crate::engine::statuses("order")
                .unwrap()
                .contains(&r.status.as_str()),
            "{}",
            r.status
        );
    }
    assert!(seen_cutting, "the sample has an order in the cutting room");
    // A draft order with cut lays still reads draft as its own status, but not as its stage.
    let mut q = p.clone();
    let id = q
        .records
        .values()
        .find(|r| overview["orders"][&r.id]["stage"] == "cutting")
        .map(|r| r.id.clone())
        .unwrap();
    q.records.get_mut(&id).unwrap().status = "draft".into();
    assert_eq!(
        crate::engine::overview(&q).unwrap()["orders"][&id]["stage"],
        "cutting"
    );
    assert_eq!(q.records[&id].status, "draft");
    // No lays at all: not planned.
    let mut empty = p.clone();
    empty
        .records
        .retain(|_, r| !["lay", "bundle", "floor_record", "cut_plan"].contains(&r.entity.kind()));
    empty.floor_links.clear();
    assert_eq!(
        crate::totals(&empty, Some(&id)).unwrap()["stage"],
        "not_planned"
    );
}

fn approve(id: &str, by: &str) -> Command {
    Command::ApproveOvercut {
        id: id.into(),
        order_id: "order1".into(),
        colour: "Navy".into(),
        size: "M".into(),
        quantity: 3,
        reason: "Buyer asked for size-set samples".into(),
        by: by.into(),
    }
}

#[test]
fn int13_c13_19_overcut_approval_names_a_person() {
    let p = sample();
    // The app without a sign-in is the user "local": it must say who approves.
    let e = run_as(p.clone(), approve("oc-a", "  "), "local")
        .err()
        .unwrap()
        .to_string();
    assert!(e.contains("Write the name"), "{e}");
    let e = run_as(p.clone(), approve("oc-a", &"x".repeat(81)), "local")
        .err()
        .unwrap()
        .to_string();
    assert!(e.contains("at most 80"), "{e}");
    let r = run_as(p.clone(), approve("oc-a", " Asha (cutting) "), "local").unwrap();
    let a = r.project.stock.overcut.last().unwrap();
    assert_eq!(
        (a.by.as_str(), a.user.as_str()),
        ("Asha (cutting)", "local")
    );
    // A signed-in server user is named by the sign-in.
    let r = run_as(p, approve("oc-b", ""), "cutting-manager").unwrap();
    let a = r.project.stock.overcut.last().unwrap();
    assert_eq!((a.by.as_str(), a.user.as_str()), ("", "cutting-manager"));
    // Older files without `by` still read.
    let old: crate::stock::OvercutApproval = serde_json::from_value(serde_json::json!({
        "id": "o", "order_id": "order1", "colour": "Navy", "size": "M", "quantity": 1,
        "reason": "why", "user": "local", "at": 1
    }))
    .unwrap();
    assert!(old.by.is_empty());
}

/// snake_case of a Rust variant name: "RollAddDefect" -> "roll_add_defect".
fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn int13_job_api_lists_every_command() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let model = std::fs::read_to_string(format!("{dir}/src/model.rs")).unwrap();
    let docs = std::fs::read_to_string(format!("{dir}/../../docs/JOB-API.md")).unwrap();
    let start = model.find("pub enum Command {").unwrap();
    let end = start + model[start..].find("\n}").unwrap();
    let mut ops = vec![];
    for line in model[start..end].lines().skip(1) {
        let t = line.trim_start();
        // Variants sit at four spaces; their fields deeper.
        if line.len() - t.len() != 4 {
            continue;
        }
        let name: String = t
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            ops.push(snake(&name));
        }
    }
    assert!(ops.len() >= 39, "{ops:?}");
    for op in ["roll_add_defect", "roll_defect_decision"] {
        assert!(ops.contains(&op.to_string()), "{op}");
    }
    let missing: Vec<&String> = ops
        .iter()
        .filter(|op| !docs.contains(&format!("| `{op}` |")))
        .collect();
    assert!(missing.is_empty(), "JOB-API.md does not list: {missing:?}");
}
