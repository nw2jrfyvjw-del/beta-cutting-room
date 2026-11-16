//! Round 1.0: pattern revisions, stale approvals and reviewed history import.
use crate::*;
use beta_marker_floor::floor::FloorState;
use serde_json::{Value, json};

const NOW: u64 = 1_793_500_000_000;
fn run(p: Project, command: Command) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "pattern".into(),
        now: NOW,
    })
}
fn run_at(p: Project, command: Command, now: u64) -> anyhow::Result<Response> {
    execute(Request {
        project: p,
        command,
        user: "pattern".into(),
        now,
    })
}
fn sample() -> Project {
    sample::factory().unwrap()
}
fn json_of(p: &Project) -> Value {
    serde_json::to_value(p).unwrap()
}
fn style_file(p: &Project, id: &str) -> Value {
    match &p.records[id].entity {
        Entity::Style { style_file, .. } => style_file.clone(),
        _ => unreachable!(),
    }
}
/// Put a style with its pattern changed: every measurement of one name grows `mm`.
fn grow_measurement(p: Project, style: &str, mm: f64) -> (Project, String) {
    let r = p.records[style].clone();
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
    let key = style_file["measurements"][&base]
        .as_object()
        .unwrap()
        .keys()
        .find(|k| k.contains("length") || k.contains("chest") || k.contains("bust"))
        .or_else(|| {
            style_file["measurements"][&base]
                .as_object()
                .unwrap()
                .keys()
                .next()
        })
        .unwrap()
        .clone();
    for (_, sizes) in style_file["measurements"].as_object_mut().unwrap() {
        if let Some(v) = sizes.get_mut(&key) {
            *v = json!(v.as_f64().unwrap() + mm);
        }
    }
    let p = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: style.into(),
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
    .project;
    (p, key)
}
fn tee_markers(p: &Project) -> Vec<String> {
    p.records
        .values()
        .filter(|r| {
            matches!(r.entity, Entity::Marker { .. })
                && crate::revisions::style_of(p, &r.id).as_deref() == Some("tee")
        })
        .map(|r| r.id.clone())
        .collect()
}

#[test]
fn approved_revision_snapshots_pattern_measurements_rules_and_notes() {
    // Markers made before the first revision (recorded at the first write) join it when the pattern is the same.
    let p = run(sample(), Command::Validate).unwrap().project;
    let p = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "tee".into(),
            status: "active".into(),
            entity: sample().records["tee"].entity.clone(),
        },
    )
    .unwrap()
    .project;
    assert!(p.pattern_basis.values().all(|b| b.revision_id.is_none()));
    let note = SampleNote {
        date: "2026-11-01".into(),
        size: "M".into(),
        by: "Meena".into(),
        text: "Sewn sample fits.".into(),
        fit_ok: Some(true),
    };
    let r = run(
        p,
        Command::ApprovePatternRevision {
            style_id: "tee".into(),
            change_note: "Approved for bulk".into(),
            sample_notes: vec![note.clone()],
        },
    )
    .unwrap();
    assert_eq!(r.data["number"], 1);
    let p = r.project;
    let rev = &p.records["tee:rev:1"];
    assert_eq!(rev.status, "approved");
    let Entity::PatternRevision {
        measurements,
        grading_rules,
        sample_notes,
        style_file,
        ..
    } = &rev.entity
    else {
        unreachable!()
    };
    assert_eq!(*style_file, style_file_of(&p));
    assert!(measurements.as_object().is_some_and(|m| !m.is_empty()));
    assert!(grading_rules.is_object());
    assert_eq!(sample_notes, &vec![note]);
    // Every marker of the style now remembers revision 1.
    for id in tee_markers(&p) {
        assert_eq!(
            p.pattern_basis[&id].revision_id.as_deref(),
            Some("tee:rev:1"),
            "{id}"
        );
    }
    // Nothing changed: a second approval is refused. Notes are added instead.
    assert!(
        run(
            p.clone(),
            Command::ApprovePatternRevision {
                style_id: "tee".into(),
                change_note: "again".into(),
                sample_notes: vec![]
            }
        )
        .is_err()
    );
    let p = run(
        p,
        Command::AddSampleNote {
            revision_id: "tee:rev:1".into(),
            note: SampleNote {
                date: "2026-11-02".into(),
                size: "L".into(),
                by: "Meena".into(),
                text: "Sleeve 5 mm long".into(),
                fit_ok: Some(false),
            },
        },
    )
    .unwrap()
    .project;
    assert!(p.stale.is_empty(), "notes never make markers stale");
    // Revisions are locked and cannot be deleted.
    let locked = p.records["tee:rev:1"].clone();
    assert!(
        run(
            p.clone(),
            Command::Put {
                by: String::new(),
                reason: String::new(),
                id: "tee:rev:1".into(),
                status: "approved".into(),
                entity: locked.entity
            }
        )
        .is_err()
    );
    assert!(
        run(
            p.clone(),
            Command::Delete {
                id: "tee:rev:1".into()
            }
        )
        .is_err()
    );
    let reopened = open(&save(&p).unwrap()).unwrap();
    assert_eq!(json_of(&reopened), json_of(&p));
}
fn style_file_of(p: &Project) -> Value {
    style_file(p, "tee")
}

#[test]
fn pattern_change_marks_markers_and_plans_stale_with_a_plain_reason() {
    let p = run(
        sample(),
        Command::ApprovePatternRevision {
            style_id: "tee".into(),
            change_note: "Bulk".into(),
            sample_notes: vec![],
        },
    )
    .unwrap()
    .project;
    let markers = tee_markers(&p);
    assert!(!markers.is_empty());
    let polo_marker = p
        .records
        .values()
        .find(|r| {
            matches!(r.entity, Entity::Marker { .. })
                && crate::revisions::style_of(&p, &r.id).as_deref() == Some("polo")
        })
        .unwrap()
        .id
        .clone();
    let (p, key) = grow_measurement(p, "tee", 12.);
    // fix13b (C13-12): only markers that cut a moved piece go stale. The tee's main-fabric
    // markers do; the rib marker (a band sized from the neck) stays usable when only the
    // body changes.
    let rib: Vec<&String> = markers
        .iter()
        .filter(|id| !p.stale.contains_key(*id))
        .collect();
    assert!(
        rib.iter().all(|id| *id == "marker2"),
        "only the rib marker may stay current: {rib:?}"
    );
    assert!(p.stale.contains_key("marker0"));
    for id in markers.iter().filter(|id| p.stale.contains_key(*id)) {
        let s = &p.stale[id];
        assert!(
            s.reason.contains("changed after this marker was made"),
            "{}",
            s.reason
        );
        assert!(s.reason.contains("revision 1"), "{}", s.reason);
        assert!(
            s.changes
                .iter()
                .any(|c| c.contains(&key) && c.contains("+12.0 mm")),
            "{:?}",
            s.changes
        );
        assert!(
            p.records[id]
                .history
                .iter()
                .any(|h| h.action == "stale:pattern_changed")
        );
    }
    assert!(
        !p.stale.contains_key(&polo_marker),
        "another style's markers stay valid"
    );
    // Compare: working copy against revision 1, in millimetres.
    let diff = run(
        p.clone(),
        Command::CompareRevisions {
            style_id: "tee".into(),
            from: None,
            to: None,
        },
    )
    .unwrap()
    .data;
    assert_eq!(diff["from"], "Revision 1");
    assert_eq!(diff["to"], "Working copy");
    assert_eq!(diff["geometry_changed"], true);
    assert!(
        diff["measurements"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| (m["delta_mm"].as_f64().unwrap() - 12.).abs() < 1e-9)
    );
    assert!(diff["max_shift_mm"].as_f64().unwrap() > 1.0, "{diff}");
    assert!(
        diff["summary"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s.as_str().unwrap().contains("cut line moves up to")),
        "{diff}"
    );
    // A stale marker cannot be plotted or cut, and its old layout cannot be reused.
    let m = &markers[0];
    let r = p.records[m].clone();
    let err = run(
        p.clone(),
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: m.clone(),
            status: if r.status == "approved" {
                "plotted".into()
            } else {
                "approved".into()
            },
            entity: r.entity.clone(),
        },
    )
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("cannot be approved, plotted or cut"),
        "{err}"
    );
    let Entity::Marker { result, .. } = &r.entity else {
        unreachable!()
    };
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    let Entity::MarkerOrder {
        order_id,
        fabric_group_id,
        ..
    } = &p.records[match &r.entity {
        Entity::Marker {
            marker_order_id, ..
        } => marker_order_id,
        _ => unreachable!(),
    }]
    .entity
    else {
        unreachable!()
    };
    let colour = match &p.records[order_id].entity {
        Entity::Order { quantities, .. } => quantities[0].colour.clone(),
        _ => unreachable!(),
    };
    let mut q = p.clone();
    q.records
        .retain(|_, r| !["lay", "bundle", "floor_record"].contains(&r.entity.kind()));
    let reuse = Command::SaveProductionPlan {
        id: "reuse".into(),
        order_id: order_id.clone(),
        fabric_group_id: fabric_group_id.clone(),
        colour,
        job: job.clone(),
        plan: json!({"format":"beta-marker.cutplan/v2","order_name":"Reuse","planned":{},"lays":[{"ratio":job.order.as_ref().unwrap().sizes,"plies":2,"result":result["result"]}]}),
        keep_reason: String::new(),
    };
    let err = run(q, reuse).unwrap_err();
    assert!(err.to_string().contains("stale marker"), "{err}");
    // Approve revision 2: revision 1 is superseded; stale marks stay (an old approval is never reused).
    let r2 = run(
        p.clone(),
        Command::ApprovePatternRevision {
            style_id: "tee".into(),
            change_note: format!("{key} +12 mm after fit"),
            sample_notes: vec![],
        },
    )
    .unwrap();
    let p2 = r2.project;
    assert_eq!(p2.records["tee:rev:1"].status, "superseded");
    assert_eq!(p2.records["tee:rev:2"].status, "approved");
    assert!(
        r2.data["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c.as_str().unwrap().contains("+12.0 mm"))
    );
    // The rib marker cuts no moved piece (fix13b, C13-12); every other tee marker stays stale.
    for id in markers.iter().filter(|id| *id != "marker2") {
        assert!(p2.stale.contains_key(id));
    }
    let h = run(
        p2.clone(),
        Command::RevisionHistory {
            style_id: "tee".into(),
        },
    )
    .unwrap()
    .data;
    assert_eq!(h["revisions"].as_array().unwrap().len(), 2);
    assert_eq!(h["working"]["matches_revision"], 2);
    assert_eq!(
        h["stale_count"].as_u64().unwrap() as usize,
        p2.stale.values().filter(|s| s.style_id == "tee").count()
    );
    let between = run(
        p2.clone(),
        Command::CompareRevisions {
            style_id: "tee".into(),
            from: Some("tee:rev:1".into()),
            to: Some("tee:rev:2".into()),
        },
    )
    .unwrap()
    .data;
    assert_eq!(between["geometry_changed"], true);
    // A new marker made now depends on revision 2 and is not stale.
    let new_marker = Entity::Marker {
        name: "TS new".into(),
        marker_order_id: match &r.entity {
            Entity::Marker {
                marker_order_id, ..
            } => marker_order_id.clone(),
            _ => unreachable!(),
        },
        result: json!({}),
        length_m: 1.0,
        efficiency: 0.8,
        version: 9,
    };
    let p3 = run(
        p2,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "new-marker".into(),
            status: "draft".into(),
            entity: new_marker,
        },
    )
    .unwrap()
    .project;
    assert_eq!(
        p3.pattern_basis["new-marker"].revision_id.as_deref(),
        Some("tee:rev:2")
    );
    assert!(!p3.stale.contains_key("new-marker"));
    let reopened = open(&save(&p3).unwrap()).unwrap();
    assert_eq!(reopened.stale.len(), p3.stale.len());
}

#[test]
fn stale_marker_blocks_a_planned_lay_from_starting() {
    let mut p = sample();
    // Use the first lay and mark it planned so the start transition is tested.
    let lay = p.records.values().find(|r| matches!(&r.entity, Entity::Lay { marker_id, .. } if crate::revisions::style_of(&p, marker_id).as_deref() == Some("tee"))).unwrap().id.clone();
    p.records
        .retain(|_, r| !matches!(&r.entity, Entity::Bundle { lay_id, .. } if *lay_id == lay));
    p.records
        .retain(|_, r| !matches!(r.entity, Entity::FloorRecord { .. }) || p_has_bundle(r));
    let p = clean_floor(p);
    let mut p = p;
    p.records.get_mut(&lay).unwrap().status = "planned".into();
    let p = run(p, Command::Validate)
        .map(|r| r.project)
        .unwrap_or_else(|_| unreachable!());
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
    let (p, _) = grow_measurement(p, "tee", 8.);
    let r = p.records[&lay].clone();
    let err = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: lay,
            status: "spreading".into(),
            entity: r.entity,
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("This lay cannot start"), "{err}");
}
fn p_has_bundle(_r: &Record) -> bool {
    true
}
/// Remove floor records whose bundle is gone.
fn clean_floor(mut p: Project) -> Project {
    let bundles: std::collections::BTreeSet<String> = p
        .records
        .values()
        .filter(|r| r.entity.kind() == "bundle")
        .map(|r| r.id.clone())
        .collect();
    p.records.retain(|_, r| !matches!(&r.entity, Entity::FloorRecord { bundle_id, .. } if !bundles.contains(bundle_id)));
    p
}

// ---------------- History import ----------------

fn floor(state: FloorState, op: &str, data: Value) -> FloorState {
    beta_marker_floor::api::execute(beta_marker_floor::api::Request {
        op: op.into(),
        state,
        data,
    })
    .unwrap_or_else(|e| panic!("{op}: {e:#}"))
    .state
}
/// An old 0.8-style floor backup: order lines, one roll, a lay cut, bundled and half issued,
/// and one damaged part that was never replaced.
fn old_backup(lays: usize) -> (FloorState, beta_marker_core::Job) {
    let p = sample();
    let Entity::Marker { result, .. } = &p.records["marker0"].entity else {
        unreachable!()
    };
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    let layout: beta_marker_core::MarkerResult =
        serde_json::from_value(result["result"].clone()).unwrap();
    let mut s = FloorState::default();
    for size in job.order.as_ref().unwrap().sizes.keys() {
        s.orders.push(beta_marker_floor::intake::OrderLine {
            external_id: format!("OLD-{size}"),
            purchase_order: "PO-OLD-7".into(),
            buyer: "Old buyer".into(),
            style: "TS-101".into(),
            colour: "Navy".into(),
            size: size.clone(),
            quantity: 40,
            due_date: "2026-09-30".into(),
        });
    }
    let base = p
        .records
        .values()
        .find_map(|r| match &r.entity {
            Entity::Roll { roll, .. } => Some(roll.clone()),
            _ => None,
        })
        .unwrap();
    let rolls: Vec<_> = (0..lays)
        .map(|n| {
            let mut roll = base.clone();
            roll.id = format!("OLD-R{}", n + 1);
            roll.measured_length_m = 80.;
            roll.ticket_length_m = 80.;
            roll.usable_width_mm = job.fabric.width.max(roll.usable_width_mm);
            roll.defects.clear();
            roll.shrinkage.length_pct = 0.;
            roll.shrinkage.width_pct = 0.;
            roll
        })
        .collect();
    s = floor(s, "sync_register", json!({"rolls":rolls}));
    for n in 0..lays {
        let id = format!("OLD-LAY-{}", n + 1);
        s = floor(
            s,
            "prepare",
            json!({"id":id,"order":"PO-OLD-7","colour":"Navy","date":"2026-09-10","table":"T1","job":job,"marker":layout,"plies":2,"end_allowance_mm":0,"roll_ids":[format!("OLD-R{}", n + 1)],"pieces_per_bundle":20}),
        );
        let used = s
            .lays
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .spread
            .total_used_m;
        let actuals = json!({"plies":2,"rolls":[{"roll_id":format!("OLD-R{}", n + 1),"issued_m":used,"returned_m":0.0}],"note":"Measured"});
        for status in ["spread", "cut", "bundled"] {
            s = floor(
                s,
                "advance",
                json!({"id":id,"status":status,"date":"2026-09-11","operator":"Ravi","note":"","actuals":if status == "spread" { actuals.clone() } else { Value::Null }}),
            );
        }
        let lay = s.lays.iter().find(|l| l.id == id).unwrap().clone();
        let half = lay.bundles.len() / 2;
        for b in &lay.bundles[..half] {
            let payload = beta_marker_floor::tickets::ScanPayload::bundle(b)
                .unwrap()
                .encode()
                .unwrap();
            s = floor(
                s,
                "issue",
                json!({"payload":payload,"event_id":format!("{id}-ISSUE-{}",b.number),"date":"2026-09-12","line":"L1","operator":"Ravi"}),
            );
        }
        if n == 0 {
            let b = lay.bundles.last().unwrap();
            s = floor(
                s,
                "damage",
                json!({"lay":id,"id":"DMG-1","bundle":b.number,"piece":b.stickers[0].piece,"reason":"Hole"}),
            );
        }
    }
    (s, job)
}
fn fabric() -> migration::Mapping {
    migration::Mapping {
        fabric: Some(migration::NewFabric {
            name: "Jersey (old)".into(),
            gsm: 180.,
            price: 0.,
            price_unit: PriceUnit::PerM,
            width_mm: None,
            lay_type: None,
        }),
        ..Default::default()
    }
}
fn preview(p: &Project, source: &Value, mapping: &migration::Mapping) -> Value {
    run(
        p.clone(),
        Command::MigrationPreview {
            source: source.clone(),
            mapping: mapping.clone(),
            file_name: "beta-floor-v1.json".into(),
        },
    )
    .unwrap()
    .data
}
fn commit(
    p: &Project,
    source: &Value,
    mapping: &migration::Mapping,
    key: &str,
) -> anyhow::Result<Response> {
    run_at(
        p.clone(),
        Command::MigrationCommit {
            source: source.clone(),
            mapping: mapping.clone(),
            file_name: "beta-floor-v1.json".into(),
            preview_key: key.into(),
        },
        NOW + 1000,
    )
}
fn order_totals(p: &Project, po: &str) -> Value {
    let id = p
        .records
        .values()
        .find(|r| matches!(&r.entity, Entity::Order { po_number, .. } if po_number == po))
        .unwrap()
        .id
        .clone();
    totals(p, Some(&id)).unwrap()
}

#[test]
fn history_import_previews_kits_and_commits_once() {
    let (state, job) = old_backup(1);
    let source = serde_json::to_value(&state).unwrap();
    let p = sample();
    // Without fabric facts and kit confirmation the preview lists what blocks the commit.
    let v = preview(&p, &source, &Default::default());
    assert_eq!(v["source_kind"], "floor_backup");
    assert_eq!(v["can_commit"], false);
    assert!(
        v["blocking"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b.as_str().unwrap().contains("GSM"))
    );
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "style" && i["action"] == "link" && i["target"] == "tee"),
        "{v:#}"
    );
    let mut mapping = fabric();
    let v = preview(&p, &source, &mapping);
    let ratio_total: u32 = job.order.as_ref().unwrap().sizes.values().sum();
    let garments = ratio_total * 2;
    assert_eq!(v["counts"]["uncounted_kits"], 1, "{:#}", v["kits"]);
    assert_eq!(v["counts"]["garments"], garments - 1);
    assert!(
        v["counts"]["physical_parts"].as_u64().unwrap() > u64::from(garments),
        "parts are not garments"
    );
    assert!(
        v["blocking"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b.as_str().unwrap().contains("incomplete or unclear"))
    );
    assert!(v["kits"].as_array().unwrap().iter().any(|k| {
        k["incomplete"] == 1
            && k["notes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n.as_str().unwrap().contains("missing or damaged"))
    }));
    mapping.accept_uncounted_kits = true;
    let v = preview(&p, &source, &mapping);
    assert_eq!(v["can_commit"], true, "{:#}", v["blocking"]);
    let key = v["key"].as_str().unwrap().to_string();
    // A wrong key (stale preview) changes nothing.
    assert!(commit(&p, &source, &mapping, "old-key").is_err());
    let before = json_of(&p);
    let r = commit(&p, &source, &mapping, &key).unwrap();
    assert_eq!(json_of(&p), before, "the input project is never changed");
    let q = r.project;
    let t = order_totals(&q, "PO-OLD-7");
    assert_eq!(
        t["ordered"],
        u64::from(40 * job.order.as_ref().unwrap().sizes.len() as u32)
    );
    assert_eq!(t["planned"], u64::from(garments));
    assert_eq!(t["cut"], u64::from(garments));
    let issued = t["issued"].as_u64().unwrap();
    assert!(issued > 0 && issued < u64::from(garments));
    // fix14b: imported lays keep their own names; their bundles are the imported bundles.
    let kits = q
        .records
        .values()
        .filter(|r| {
            matches!(&r.entity, Entity::Bundle { .. }) && q.imports[0].record_ids.contains(&r.id)
        })
        .count();
    assert_eq!(kits as u32, garments - 1, "the damaged kit is not counted");
    // The original backup is kept unchanged.
    assert_eq!(q.imports.len(), 1);
    assert_eq!(q.imports[0].source, source);
    assert_eq!(q.imports[0].source_kind, "floor_backup");
    // Importing the same backup again changes nothing.
    let again = preview(&q, &source, &mapping);
    assert!(again["already_imported"].is_object());
    assert_eq!(again["can_commit"], false);
    let r2 = commit(&q, &source, &mapping, again["key"].as_str().unwrap()).unwrap();
    assert_eq!(json_of(&r2.project), json_of(&q));
    assert_eq!(r2.data["added"], 0);
    // The same production in a re-saved file (new fingerprint) adds nothing either.
    let wrapped = json!({"state": source});
    let v = preview(&q, &wrapped, &mapping);
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "lay")
            .all(|i| i["action"] == "already"),
        "{:#}",
        v["items"]
    );
    assert_eq!(v["can_commit"], false);
    assert!(commit(&q, &wrapped, &mapping, v["key"].as_str().unwrap()).is_err());
    assert_eq!(order_totals(&q, "PO-OLD-7"), t);
    // A later backup with one more lay adds only that lay.
    let (later, _) = old_backup(2);
    let later = serde_json::to_value(&later).unwrap();
    let v = preview(&q, &later, &mapping);
    assert_eq!(v["can_commit"], true, "{:#}", v["blocking"]);
    let q2 = commit(&q, &later, &mapping, v["key"].as_str().unwrap())
        .unwrap()
        .project;
    assert_eq!(
        order_totals(&q2, "PO-OLD-7")["planned"],
        u64::from(garments * 2)
    );
    let reopened = open(&save(&q2).unwrap()).unwrap();
    assert_eq!(
        order_totals(&reopened, "PO-OLD-7"),
        order_totals(&q2, "PO-OLD-7")
    );
    assert_eq!(reopened.imports.len(), 2);
}

#[test]
fn history_import_rejects_ambiguous_mappings() {
    let (state, _) = old_backup(1);
    let source = serde_json::to_value(&state).unwrap();
    let mut mapping = fabric();
    mapping.accept_uncounted_kits = true;
    // Two styles start with the old style number: the reviewer must choose.
    let mut p = sample();
    let mut copy = p.records["tee"].clone();
    copy.id = "tee-b".into();
    if let Entity::Style { name, .. } = &mut copy.entity {
        *name = "TS-101 Crew neck tee (B)".into();
    }
    p.records.insert(copy.id.clone(), copy);
    let v = preview(&p, &source, &mapping);
    assert_eq!(v["can_commit"], false);
    let item = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "style")
        .unwrap();
    assert_eq!(item["action"], "review");
    assert!(
        item["choices"]
            .as_array()
            .unwrap()
            .contains(&json!("tee-b"))
    );
    assert!(commit(&p, &source, &mapping, v["key"].as_str().unwrap()).is_err());
    mapping.styles.insert("TS-101".into(), "tee".into());
    let v = preview(&p, &source, &mapping);
    assert_eq!(v["can_commit"], true, "{:#}", v["blocking"]);
    // An existing order with the same PO but another style is never merged silently.
    let mut p2 = sample();
    let mut order = p2.records["order0"].clone();
    order.id = "order-old-7".into();
    if let Entity::Order {
        po_number,
        style_id,
        ..
    } = &mut order.entity
    {
        *po_number = "PO-OLD-7".into();
        *style_id = "polo".into();
    }
    p2.records.insert(order.id.clone(), order);
    let v = preview(&p2, &source, &mapping);
    let item = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "order")
        .unwrap();
    assert_eq!(item["action"], "review", "{item}");
    assert_eq!(v["can_commit"], false);
    // A PO whose lines name two styles cannot be mapped automatically.
    let mut mixed = state.clone();
    mixed.orders[0].style = "PL-204".into();
    let v = preview(&sample(), &serde_json::to_value(&mixed).unwrap(), &mapping);
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "order"
                && i["action"] == "review"
                && i["message"].as_str().unwrap().contains("2 styles")),
        "{:#}",
        v["items"]
    );
    // Skipping the PO is an explicit, valid choice: nothing is imported for it.
    mapping.orders.insert("PO-OLD-7".into(), "skip".into());
    let v = preview(&sample(), &serde_json::to_value(&mixed).unwrap(), &mapping);
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "lay")
            .all(|i| i["action"] == "skip")
    );
}

#[test]
fn history_import_rolls_back_when_validation_or_the_final_write_fails() {
    let (state, _) = old_backup(1);
    let source = serde_json::to_value(&state).unwrap();
    let mut mapping = fabric();
    mapping.accept_uncounted_kits = true;
    let p = sample();
    let key = preview(&p, &source, &mapping)["key"]
        .as_str()
        .unwrap()
        .to_string();
    let before = json_of(&p);
    // The final write fails: the error is returned and nothing changes.
    let err = migration::commit_with(
        &p,
        &source,
        &mapping,
        "beta-floor-v1.json",
        &key,
        "admin",
        NOW,
        |_| anyhow::bail!("disk full"),
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Nothing was changed") && err.to_string().contains("disk full"),
        "{err}"
    );
    assert_eq!(json_of(&p), before);
    // Final validation fails: the old lay used a roll that this project has already
    // allocated to its own lays. The preview cannot see the total; validation can.
    let mut used: std::collections::BTreeMap<String, f64> = Default::default();
    for r in p.records.values() {
        if let Entity::Lay { assigned_rolls, .. } = &r.entity {
            for a in assigned_rolls {
                *used.entry(a.roll_id.clone()).or_default() += a.length_m;
            }
        }
    }
    let Entity::Marker {
        result,
        marker_order_id,
        ..
    } = &p.records["marker0"].entity
    else {
        unreachable!()
    };
    let job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    let layout: beta_marker_core::MarkerResult =
        serde_json::from_value(result["result"].clone()).unwrap();
    let (order_id, fabric_group_id) = match &p.records[marker_order_id].entity {
        Entity::MarkerOrder {
            order_id,
            fabric_group_id,
            ..
        } => (order_id.clone(), fabric_group_id.clone()),
        _ => unreachable!(),
    };
    let (roll_id, roll, colour) = p
        .records
        .values()
        .find_map(|r| match &r.entity {
            Entity::Roll {
                roll,
                fabric_group_id: g,
                colour,
            } if *g == fabric_group_id
                && roll.defects.is_empty()
                && used.get(&r.id).is_some_and(|u| *u > layout.length / 1000.) =>
            {
                Some((r.id.clone(), roll.clone(), colour.clone()))
            }
            _ => None,
        })
        .expect("a used roll without defects");
    // Floor refuses rolls that need shrinkage compensation; use a tested 0 % roll here.
    let mut roll = roll;
    roll.shrinkage.length_pct = 0.;
    roll.shrinkage.width_pct = 0.;
    let mut p = p;
    if let Entity::Roll { roll: r, .. } = &mut p.records.get_mut(&roll_id).unwrap().entity {
        *r = roll.clone();
    }
    let before = json_of(&p);
    let free = roll.measured_length_m - used[&roll_id];
    let passes = ((free / (layout.length / 1000.)).floor() as u32 + 1).max(1);
    let po = match &p.records[&order_id].entity {
        Entity::Order { po_number, .. } => po_number.clone(),
        _ => unreachable!(),
    };
    let mut s = FloorState::default();
    s = floor(s, "sync_register", json!({"rolls":[roll]}));
    s = floor(
        s,
        "prepare",
        json!({"id":"OLD-OVER","order":po,"colour":colour,"date":"2026-09-10","table":"T1","job":job,"marker":layout,"plies":passes,"end_allowance_mm":0,"roll_ids":[roll_id],"pieces_per_bundle":20}),
    );
    let src = serde_json::to_value(&s).unwrap();
    mapping.orders.insert(po.clone(), order_id.clone());
    let v = preview(&p, &src, &mapping);
    assert_eq!(v["can_commit"], true, "{:#}", v["blocking"]);
    let err = run(
        p.clone(),
        Command::MigrationCommit {
            source: src,
            mapping,
            file_name: "old.json".into(),
            preview_key: v["key"].as_str().unwrap().into(),
        },
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Nothing was changed")
            && err.to_string().contains("over allocated"),
        "{err}"
    );
    assert_eq!(json_of(&p), before);
}

#[test]
fn project_backup_merges_once_and_keeps_original_history() {
    let old = sample();
    let source = serde_json::to_value(&old).unwrap();
    // Into an empty project: everything is new.
    let v = run(
        Project::default(),
        Command::MigrationPreview {
            source: source.clone(),
            mapping: Default::default(),
            file_name: "factory.betajob".into(),
        },
    )
    .unwrap()
    .data;
    assert_eq!(v["source_kind"], "project_backup");
    assert_eq!(v["can_commit"], true, "{:#}", v["blocking"]);
    let p = run(
        Project::default(),
        Command::MigrationCommit {
            source: source.clone(),
            mapping: Default::default(),
            file_name: "factory.betajob".into(),
            preview_key: v["key"].as_str().unwrap().into(),
        },
    )
    .unwrap()
    .project;
    assert_eq!(totals(&p, None).unwrap(), totals(&old, None).unwrap());
    let r = &p.records["order0"];
    assert!(r.history.len() >= 2 && r.history.last().unwrap().action.starts_with("import:"));
    // Into the same project: nothing new, totals unchanged.
    let v = run(
        old.clone(),
        Command::MigrationPreview {
            source: source.clone(),
            mapping: Default::default(),
            file_name: "factory.betajob".into(),
        },
    )
    .unwrap()
    .data;
    assert_eq!(v["can_commit"], false);
    assert_eq!(
        v["counts"]["already"].as_u64().unwrap() as usize,
        old.records.len()
    );
}

#[test]
fn server_roles_cover_revision_and_import_commands() {
    use crate::server::{LocalUser, Role, authorize};
    let user = |role| LocalUser {
        name: "u".into(),
        role,
    };
    let approve = Command::ApprovePatternRevision {
        style_id: "tee".into(),
        change_note: "x".into(),
        sample_notes: vec![],
    };
    assert!(authorize(&user(Role::Pattern), &approve).is_ok());
    assert!(authorize(&user(Role::Cutting), &approve).is_err());
    let import = Command::MigrationCommit {
        source: json!({}),
        mapping: Default::default(),
        file_name: String::new(),
        preview_key: String::new(),
    };
    assert!(authorize(&user(Role::Admin), &import).is_ok());
    assert!(authorize(&user(Role::Store), &import).is_err());
    assert!(
        authorize(
            &user(Role::Viewer),
            &Command::RevisionHistory {
                style_id: "tee".into()
            }
        )
        .is_ok()
    );
    assert!(
        approve.is_write()
            && import.is_write()
            && !Command::RevisionHistory {
                style_id: "x".into()
            }
            .is_write()
    );
}

#[test]
fn a_current_marker_can_be_saved_again_as_a_new_draft() {
    let p = sample();
    let r = p.records["marker0"].clone();
    let Entity::Marker {
        marker_order_id,
        result,
        length_m,
        efficiency,
        ..
    } = r.entity
    else {
        unreachable!()
    };
    let entity = Entity::Marker {
        name: "jersey-trial".into(),
        marker_order_id,
        result,
        length_m,
        efficiency,
        version: 1,
    };
    let p = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "trial".into(),
            status: "draft".into(),
            entity: entity.clone(),
        },
    )
    .unwrap()
    .project;
    let p = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "trial".into(),
            status: "approved".into(),
            entity,
        },
    )
    .unwrap()
    .project;
    assert_eq!(p.records["trial"].status, "approved");
}

#[test]
fn pattern_hash_ignores_how_numbers_are_written() {
    // A browser writes 1500.0 as 1500. That must not make every marker stale.
    let p = sample();
    let file = style_file(&p, "tee");
    let browser: Value = serde_json::from_str(
        &serde_json::to_string(&file)
            .unwrap()
            .replace(".0,", ",")
            .replace(".0}", "}")
            .replace(".0]", "]"),
    )
    .unwrap();
    assert_ne!(
        serde_json::to_string(&browser).unwrap(),
        serde_json::to_string(&file).unwrap()
    );
    assert_eq!(
        crate::revisions::pattern_hash(&browser),
        crate::revisions::pattern_hash(&file)
    );
    let mut moved = file.clone();
    let base = moved["base_size"].as_str().unwrap().to_string();
    let key = moved["measurements"][&base]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    moved["measurements"][&base][&key] =
        json!(moved["measurements"][&base][&key].as_f64().unwrap() + 0.5);
    assert_ne!(
        crate::revisions::pattern_hash(&moved),
        crate::revisions::pattern_hash(&file)
    );
}

#[test]
fn c19_wrong_line_correction_keeps_ticket_quantity_and_original_scan() {
    let (state, _) = old_backup(1);
    let scan = state.issues[0].clone();
    let p = Project {
        floor: Some(state),
        ..Default::default()
    };
    let command = |reason: &str| Command::Floor {
        floor_op: "correct_issue_line".into(),
        data: json!({"event_id":scan.event_id,"line":"L2","by":"Asha","reason":reason}),
    };
    assert!(run(p.clone(), command("")).is_err());
    let p = run(p, command("scanned wrong line")).unwrap().project;
    let corrected = &p.floor.as_ref().unwrap().issues[0];
    assert_eq!(corrected.line, "L2");
    assert_eq!(corrected.payload, scan.payload);
    assert_eq!(corrected.event_id, scan.event_id);
    assert!(
        p.audit
            .iter()
            .any(|a| a.action.contains("before=") && a.action.contains("scanned wrong line"))
    );
}
