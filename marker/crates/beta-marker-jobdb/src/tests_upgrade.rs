//! fix14b: files and browser data made by BETA 0.8.0 and 0.9 open in 1.0 (C14-16, C14-59).
//! The fixtures in testdata/upgrade were made by those builds (see its README).
use crate::*;
use serde_json::{Value, json};
use std::io::Read;

const NOW: u64 = 1_794_441_600_000;

fn fixture(name: &str) -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/upgrade/");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(format!("{path}{name}")).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}
fn orders(p: &Project) -> Vec<String> {
    let mut v: Vec<String> = p
        .records
        .values()
        .filter_map(|r| match &r.entity {
            Entity::Order { po_number, .. } => Some(po_number.clone()),
            _ => None,
        })
        .collect();
    v.sort();
    v
}
fn navy_s(p: &Project) -> u32 {
    let Entity::Order { quantities, .. } = &p.records["order0"].entity else {
        unreachable!()
    };
    quantities
        .iter()
        .find(|q| q.colour == "Navy" && q.size == "S")
        .unwrap()
        .quantity
}
fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "local".into(),
        now: NOW,
    })
}

#[test]
fn v0_9_project_file_opens_with_its_orders_and_the_typed_quantity() {
    let file = fixture("v0.9-project-file.json.gz");
    assert_eq!(file["format"], "beta-cutting-room.backup/v1");
    let p = open(file.to_string().as_bytes()).unwrap();
    assert_eq!(orders(&p), ["PO-24117", "PO-24118", "PO-UPG-09"]);
    assert_eq!(navy_s(&p), 137);
    // File > Open project file in 1.0 (and open_project on a server, C14-62).
    let r = run(
        Project::default(),
        Command::OpenProject {
            json: file.to_string(),
        },
    )
    .unwrap();
    assert_eq!(orders(&r.project), ["PO-24117", "PO-24118", "PO-UPG-09"]);
    let o = run(r.project, Command::Overview { date: None }).unwrap();
    assert!(o.data["orders"]["order0"]["rows"].is_array());
}

#[test]
fn v0_9_browser_database_starts_in_1_0_without_changes() {
    let storage = fixture("v0.9-browser-storage.json.gz");
    let snapshot = storage["indexeddb"]["beta-jobdb"]["stores"]["project"]["snapshot"].clone();
    let p: Project = serde_json::from_value(snapshot).unwrap();
    let revision = p.revision;
    // What the app does at start: validate (with the overview) through the Rust engine.
    let r = run(
        p,
        Command::Overview {
            date: Some("2026-11-12".into()),
        },
    )
    .unwrap();
    assert_eq!(r.project.revision, revision);
    assert_eq!(orders(&r.project), ["PO-24117", "PO-24118", "PO-UPG-09"]);
    assert_eq!(navy_s(&r.project), 137);
    assert!(r.data["alerts"].is_array());
    // And the first change made in 1.0 is saved on top of it.
    let r = run(
        r.project,
        Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Navy".into(),
            size: "S".into(),
            quantity: 140,
        },
    )
    .unwrap();
    assert_eq!(navy_s(&r.project), 140);
    assert!(r.project.revision > revision);
}

#[test]
fn c14_16_an_0_8_file_with_widths_ten_times_too_large_is_named_and_corrected() {
    let file = fixture("v0.8.0-project-file.json.gz");
    // Before: the file is refused with the roll and the field named, never "damaged".
    let e = format!("{:#}", open(file.to_string().as_bytes()).unwrap_err());
    assert!(e.contains("UPR-1") && e.contains("usable width"), "{e}");
    let preview_error = run(
        Project::default(),
        Command::MigrationPreview {
            source: file.clone(),
            mapping: Default::default(),
            file_name: "v08.json".into(),
        },
    )
    .unwrap_err();
    let text = format!("{preview_error:#}");
    assert!(
        !text.contains("damaged") && text.contains("UPR-1"),
        "{text}"
    );
    // The repair BETA offers ("Use 155 cm?").
    let mut fixed = file.clone();
    let repairs = crate::migration::legacy_widths(&mut fixed, true);
    assert_eq!(
        repairs
            .iter()
            .map(|r| (r.roll.as_str(), r.width_mm, r.suggested_mm))
            .collect::<Vec<_>>(),
        [
            ("UPR-1", 15500.0, 1550.0),
            ("UPR-2", 15500.0, 1550.0),
            ("UPR-3", 15500.0, 1550.0)
        ]
    );
    assert!(crate::migration::legacy_widths(&mut fixed.clone(), false).is_empty());
    let p = open(fixed.to_string().as_bytes()).unwrap();
    let floor = p.floor.as_ref().unwrap();
    assert_eq!(floor.lays[0].id, "UP08-LAY4");
    assert!(
        floor
            .register
            .rolls
            .iter()
            .all(|r| r.usable_width_mm == 1550.0)
    );
    // C14-59: the history import of the corrected file keeps the lay's own name.
    let mapping: crate::migration::Mapping = serde_json::from_value(json!({
        "fabric": {"name": "Poplin 08", "gsm": 120, "price": 0, "price_unit": "per_m"},
        "accept_uncounted_kits": true
    }))
    .unwrap();
    let pv = run(
        Project::default(),
        Command::MigrationPreview {
            source: fixed.clone(),
            mapping: mapping.clone(),
            file_name: "Work from BETA 0.8".into(),
        },
    )
    .unwrap()
    .data;
    assert_eq!(pv["can_commit"], true, "{:#}", pv["blocking"]);
    // Rolls no lay used are named in the report (they used to vanish without a word).
    let skipped: Vec<&str> = pv["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "roll" && i["action"] == "skip")
        .map(|i| i["source"].as_str().unwrap())
        .collect();
    let used = fixed_rolls_used(&fixed);
    assert_eq!((skipped.len(), used), (2, 1), "{skipped:?}");
    let c = run(
        Project::default(),
        Command::MigrationCommit {
            source: fixed,
            mapping,
            file_name: "Work from BETA 0.8".into(),
            preview_key: pv["key"].as_str().unwrap().into(),
        },
    )
    .unwrap()
    .project;
    // Reviewed history remains readable, but its old marker cannot start new work.
    let mut future = c.clone();
    let mut lay = c.records["UP08-LAY4"].clone();
    lay.id = "NEW-LEGACY-LAY".into();
    lay.status = "planned".into();
    if let Entity::Lay { assigned_rolls, .. } = &mut lay.entity {
        assigned_rolls.clear();
    }
    future.records.insert(lay.id.clone(), lay);
    assert!(
        crate::guard::check_changes(&c, &future, crate::guard::Source::Command)
            .unwrap_err()
            .to_string()
            .contains("reviewed history only")
    );
    assert_eq!(orders(&c), ["PO-UP08"]);
    assert!(
        matches!(
            c.records.get("UP08-LAY4").map(|r| &r.entity),
            Some(Entity::Lay { .. })
        ),
        "{:?}",
        c.records.keys().collect::<Vec<_>>()
    );
}

/// Rolls the 0.8 lays used (they are imported with the lay).
fn fixed_rolls_used(file: &Value) -> usize {
    let floor: Value =
        serde_json::from_str(file["local"]["beta-floor-v1"].as_str().unwrap()).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    for l in floor["lays"].as_array().unwrap() {
        for r in l["actuals"]["rolls"].as_array().into_iter().flatten() {
            if r["issued_m"].as_f64().unwrap_or(0.0) > 0.0 {
                ids.insert(r["roll_id"].as_str().unwrap().to_string());
            }
        }
    }
    ids.len()
}

#[test]
fn widths_that_are_already_right_are_left_alone() {
    let mut v = json!({"register": {"rolls": [{"id": "R1", "usable_width_mm": 1550.0}, {"id": "R2", "usable_width_mm": 5000.0}, {"id": "R3", "usable_width_mm": 60000.0}]}});
    assert!(crate::migration::legacy_widths(&mut v, true).is_empty());
    assert_eq!(v["register"]["rolls"][2]["usable_width_mm"], 60000.0);
}
