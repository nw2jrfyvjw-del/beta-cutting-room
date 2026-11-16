//! Round 1.3 (fix13b): a change in one size makes stale only the markers that cut that
//! size (C13-12), and a lay whose own marker still matches the pattern can start.
use crate::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const NOW: u64 = 1_793_600_000_000;
fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "pattern".into(),
        now: NOW,
    })
}

/// A draft copy of the tee main-fabric marker that cuts only `size`.
fn one_size_marker(p: &mut Project, id: &str, size: &str) {
    let mut r = p.records["marker0"].clone();
    r.id = id.into();
    r.status = "draft".into();
    if let Entity::Marker {
        name,
        result,
        version,
        ..
    } = &mut r.entity
    {
        *name = format!("tee-{size}1");
        *version = 9;
        let job = &mut result["job"];
        let suffix = format!("-{size}");
        job["pieces"]
            .as_array_mut()
            .unwrap()
            .retain(|p| p["id"].as_str().unwrap().ends_with(&suffix));
        job["order"] = json!({ "sizes": { size: 1 } });
    }
    p.records.insert(id.into(), r);
}

/// Put the tee style back with one measurement of one size changed by `mm`.
fn change_one_size(p: Project, size: &str, mm: f64) -> Project {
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
    let sizes = style_file["measurements"][size].as_object_mut().unwrap();
    let key = sizes
        .keys()
        .find(|k| k.contains("chest") || k.contains("bust"))
        .or_else(|| sizes.keys().next())
        .unwrap()
        .clone();
    let v = sizes[&key].as_f64().unwrap();
    sizes.insert(key, json!(v + mm));
    run(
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
    )
    .unwrap()
    .project
}
fn style_file(p: &Project) -> Value {
    match &p.records["tee"].entity {
        Entity::Style { style_file, .. } => style_file.clone(),
        _ => unreachable!(),
    }
}

#[test]
fn a_change_in_size_l_makes_stale_only_markers_that_cut_size_l() {
    let mut p = sample::factory().unwrap();
    one_size_marker(&mut p, "tee-L", "L");
    one_size_marker(&mut p, "tee-XXL", "XXL");
    let p = run(p, Command::Validate).unwrap().project;
    let p = run(
        p,
        Command::ApprovePatternRevision {
            style_id: "tee".into(),
            change_note: "Bulk".into(),
            sample_notes: vec![],
        },
    )
    .unwrap()
    .project;
    assert!(p.stale.is_empty());
    let p = change_one_size(p, "L", 20.);
    // C13-12: before this fix every marker of the style went stale, also XXL-only ones.
    assert!(p.stale.contains_key("tee-L"), "{:?}", p.stale.keys());
    assert!(
        p.stale.contains_key("marker0"),
        "the S-XXL marker cuts size L"
    );
    assert!(
        !p.stale.contains_key("tee-XXL"),
        "an XXL-only marker has no L piece: {:?}",
        p.stale.get("tee-XXL")
    );
    // The rib of the tee is a rectangle from the neck length; the chest does not move it.
    assert!(
        !p.stale.contains_key("marker2"),
        "{:?}",
        p.stale.get("marker2").map(|s| &s.changes)
    );
    // The unchanged marker now matches the new pattern, so a later change compares from here.
    assert_eq!(
        p.pattern_basis["tee-XXL"].pattern_hash,
        revisions::pattern_hash(&style_file(&p))
    );
    // Saved and opened again: the same marks.
    let reopened = open(&save(&p).unwrap()).unwrap();
    assert_eq!(
        reopened.stale.keys().collect::<Vec<_>>(),
        p.stale.keys().collect::<Vec<_>>()
    );
    // A second change in XXL now makes the XXL marker stale.
    let p = change_one_size(p, "XXL", 15.);
    assert!(p.stale.contains_key("tee-XXL"));
}

#[test]
fn a_lay_with_a_current_marker_starts_even_when_its_plan_is_stale() {
    let mut p = sample::factory().unwrap();
    one_size_marker(&mut p, "tee-XXL", "XXL");
    let p = run(p, Command::Validate).unwrap().project;
    let p = run(
        p,
        Command::ApprovePatternRevision {
            style_id: "tee".into(),
            change_note: "Bulk".into(),
            sample_notes: vec![],
        },
    )
    .unwrap()
    .project;
    let mut p = change_one_size(p, "L", 20.);
    let lay = p
        .records
        .values()
        .find(|r| matches!(&r.entity, Entity::Lay { marker_id, .. } if marker_id == "marker0"))
        .unwrap()
        .id
        .clone();
    let Entity::Lay { cut_plan_id, .. } = &p.records[&lay].entity else {
        unreachable!()
    };
    assert!(
        p.stale.contains_key(cut_plan_id),
        "the plan uses the S-XXL marker"
    );
    // Every record as it was, with this lay still planned; then the lay starts.
    let mut before: BTreeMap<String, String> = revisions::statuses_before(&p);
    before.insert(lay.clone(), "planned".into());
    p.records.get_mut(&lay).unwrap().status = "spreading".into();
    // Its own marker cuts L: blocked.
    let err = revisions::check_stale_use(&p, &before).unwrap_err();
    assert!(err.to_string().contains("This lay cannot start"), "{err}");
    // The same lay on the XXL-only marker: its pieces did not change, so it can start.
    if let Entity::Lay { marker_id, .. } = &mut p.records.get_mut(&lay).unwrap().entity {
        *marker_id = "tee-XXL".into();
    }
    revisions::check_stale_use(&p, &before).unwrap();
}

#[test]
fn a_change_that_moves_every_size_still_makes_every_marker_stale() {
    let p = sample::factory().unwrap();
    let p = run(
        p,
        Command::ApprovePatternRevision {
            style_id: "tee".into(),
            change_note: "Bulk".into(),
            sample_notes: vec![],
        },
    )
    .unwrap()
    .project;
    let mut p = p;
    for size in ["S", "M", "L", "XL", "XXL"] {
        p = change_one_size(p, size, 10.);
    }
    for id in ["marker0", "draft0"] {
        assert!(p.stale.contains_key(id), "{id}");
    }
    let moved = revisions::affected(&json!({"format": "other"}), &json!({"format": "other2"}));
    assert!(
        moved.all,
        "a file that is not a BETA pattern counts as a change to every piece"
    );
}

// ---------------- C13-14: history import of BETA's own backups ----------------

fn empty() -> Project {
    open(br#"{"schema_version":1,"revision":0,"name":"Empty","records":{}}"#).unwrap()
}
fn preview(p: &Project, source: &Value, mapping: &migration::Mapping) -> migration::Preview {
    migration::preview(p, source, mapping, "backup.json").unwrap()
}
fn new_count(v: &migration::Preview, kind: &str) -> u64 {
    v.counts["new"][kind].as_u64().unwrap_or(0)
}

#[test]
fn a_project_file_imports_its_job_database() {
    // File > Save project file: browser work plus the job database under job_database.
    let db = serde_json::to_value(sample::factory().unwrap()).unwrap();
    let file = json!({
        "format": "beta-cutting-room.backup/v1", "saved_at": "2026-11-11T10:00:00Z",
        "local": {"beta-style-v1": "{}"}, "records": {}, "job_database": db,
    });
    let target = empty();
    let mapping = migration::Mapping::default();
    let v = preview(&target, &file, &mapping);
    assert_eq!(v.source_kind, "project_backup");
    assert!(new_count(&v, "order") >= 2, "{}", v.counts);
    assert!(new_count(&v, "lay") >= 8, "{}", v.counts);
    assert!(v.can_commit, "{:?}", v.blocking);
    let (next, data) = migration::commit(
        &target,
        &file,
        &mapping,
        "backup.json",
        &v.key,
        "office",
        NOW,
    )
    .unwrap();
    assert!(data["added"].as_u64().unwrap() > 20, "{data}");
    // The batch keeps the job database, not the browser's drafts.
    let batch = next.imports.last().unwrap();
    assert!(batch.source.get("job_database").is_none());
    assert!(batch.source.get("records").is_some());
    // The same file again adds nothing.
    let again = preview(&next, &file, &mapping);
    assert!(again.already_imported.is_some());
}

#[test]
fn a_job_database_with_a_floor_ledger_is_read_as_a_job_database() {
    // C13-14: a .betajob with floor records was taken for an old floor backup and imported
    // nothing ("The backup has lays for this PO but no order lines").
    let mut db = sample::factory().unwrap();
    db.floor = Some(beta_marker_floor::floor::FloorState::default());
    let source = serde_json::to_value(&db).unwrap();
    let v = preview(&empty(), &source, &migration::Mapping::default());
    assert_eq!(v.source_kind, "project_backup");
    assert!(new_count(&v, "order") >= 2, "{}", v.counts);
    assert!(
        !v.blocking.iter().any(|b| b.contains("no order lines")),
        "{:?}",
        v.blocking
    );
}

#[test]
fn another_factorys_lays_get_free_lay_numbers_with_their_bundles() {
    // A second factory: every record id differs, but its lays are numbered L-001 ... too.
    let here = sample::factory().unwrap();
    let mut v = serde_json::to_value(&here).unwrap();
    let ids: std::collections::BTreeSet<String> = here
        .records
        .values()
        .filter(|r| !matches!(r.entity, Entity::Lay { .. }))
        .map(|r| r.id.clone())
        .collect();
    fn walk(v: &mut Value, ids: &std::collections::BTreeSet<String>) {
        match v {
            Value::String(s) if ids.contains(s.as_str()) => *s = format!("x-{s}"),
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, ids)),
            Value::Object(o) => {
                let keys: Vec<String> = o.keys().cloned().collect();
                for k in keys {
                    let mut x = o.remove(&k).unwrap();
                    walk(&mut x, ids);
                    let k = if ids.contains(&k) {
                        format!("x-{k}")
                    } else {
                        k
                    };
                    o.insert(k, x);
                }
            }
            _ => {}
        }
    }
    walk(&mut v, &ids);
    let other: Project = serde_json::from_value(v).unwrap();
    let source = serde_json::to_value(&other).unwrap();
    let lays_here = here
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Lay { .. }))
        .count();
    let mut mapping = migration::Mapping::default();
    for r in other.records.values() {
        if let Entity::Order { po_number, .. } = &r.entity {
            mapping.orders.insert(po_number.clone(), "new".into());
        }
    }
    let p = preview(&here, &source, &mapping);
    assert!(p.can_commit, "{:?}", p.blocking);
    assert_eq!(new_count(&p, "lay") as usize, lays_here, "{}", p.counts);
    assert!(
        p.items
            .iter()
            .any(|i| i.message.contains("is used in this project")),
        "the reviewer sees the new lay numbers"
    );
    let (next, _) = migration::commit(
        &here,
        &source,
        &mapping,
        "other.betajob",
        &p.key,
        "office",
        NOW,
    )
    .unwrap();
    let lays: Vec<&Record> = next
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Lay { .. }))
        .collect();
    assert_eq!(lays.len(), 2 * lays_here);
    // Every imported bundle points at an imported lay of the other factory's plans.
    for r in next.records.values() {
        if let Entity::Bundle { lay_id, .. } = &r.entity
            && r.id.starts_with("x-")
        {
            let Entity::Lay { cut_plan_id, .. } = &next.records[lay_id].entity else {
                panic!("{lay_id}")
            };
            assert!(cut_plan_id.starts_with("x-"), "{} -> {lay_id}", r.id);
        }
    }
}

#[test]
fn a_file_that_is_not_a_backup_is_refused_with_a_plain_reason() {
    let err = migration::preview(
        &empty(),
        &json!({"hello": 1}),
        &Default::default(),
        "x.json",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("not a BETA backup"), "{err}");
    let err = migration::preview(
        &empty(),
        &json!({"format": "beta-cutting-room.backup/v1", "local": {}, "records": {}}),
        &Default::default(),
        "p.json",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("no production history"), "{err}");
}
