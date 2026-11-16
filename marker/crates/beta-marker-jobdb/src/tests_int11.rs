//! int11 (round 1.1): the sample factory is believable end to end.
use crate::*;
use serde_json::{Value, json};

fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "cutting".into(),
        now: 1793400000000,
    })
}

/// PO-24117 has a rib lay for every colour, so "Planned (every fabric)" is the whole order
/// next to Cut 600, and the rib does not count twice.
#[test]
fn sample_po_24117_is_planned_for_every_fabric() {
    let p = sample::factory().unwrap();
    let t = totals(&p, Some("order0")).unwrap();
    assert_eq!(t["ordered"], 1800, "{t}");
    assert_eq!(t["planned"], 1800, "{t}");
    assert_eq!(t["planned_complete"], 1800, "{t}");
    assert_eq!(t["cut"], 600, "{t}");
    assert!(crate::engine::fabric_gaps(&p, "order0").unwrap().is_empty());
    // PO-24118 still shows the missing-rib alert.
    assert!(!crate::engine::fabric_gaps(&p, "order1").unwrap().is_empty());
}

/// The planned sample lay L-004 (PO-24117 Grey) can be prepared on the floor with its own
/// marker and rolls: no shrinkage refusal.
#[test]
fn sample_lay_l004_can_be_prepared_on_the_floor() {
    let p = sample::factory().unwrap();
    let Entity::Lay {
        marker_id,
        plies,
        colour,
        assigned_rolls,
        ..
    } = p.records["L-004"].entity.clone()
    else {
        unreachable!()
    };
    assert_eq!(p.records["L-004"].status, "planned");
    let Entity::Marker { result, .. } = &p.records[&marker_id].entity else {
        unreachable!()
    };
    let (job, layout) = (result["job"].clone(), result["result"].clone());
    let rolls: Vec<Value> = assigned_rolls
        .iter()
        .map(|a| match &p.records[&a.roll_id].entity {
            Entity::Roll { roll, .. } => serde_json::to_value(roll).unwrap(),
            _ => unreachable!(),
        })
        .collect();
    let roll_ids: Vec<&str> = assigned_rolls.iter().map(|a| a.roll_id.as_str()).collect();
    let p = run(
        p,
        Command::Floor {
            floor_op: "sync_register".into(),
            data: json!({ "rolls": rolls }),
        },
    )
    .unwrap()
    .project;
    let prepared = run(
        p,
        Command::Floor {
            floor_op: "prepare".into(),
            data: json!({"id":"L-004","order":"order0","colour":colour,"date":"2026-10-30",
                "table":"T1","job":job,"marker":layout,"plies":plies,"end_allowance_mm":0,
                "roll_ids":roll_ids,"pieces_per_bundle":20}),
        },
    );
    let p = prepared.map_err(|e| format!("{e:#}")).unwrap().project;
    assert_eq!(p.floor.as_ref().unwrap().lays.len(), 1);
}
