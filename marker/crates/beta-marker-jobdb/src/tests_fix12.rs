//! Round 1.2 fixes (fix12): first style and order from scratch (C12-01), human lay and marker
//! names (C12-02), planner markers stay drafts (C12-06), alerts (C12-04, C12-23).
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

fn tee_doc(name: &str) -> Value {
    use beta_pattern_core::blocks::{self, BlockKind, Create};
    let doc = blocks::create(&Create {
        name: Some(name.into()),
        block: Some(BlockKind::TShirt),
        chart: Some(blocks::size_chart("indian_adult").unwrap()),
        ..Default::default()
    })
    .unwrap();
    serde_json::to_value(doc).unwrap()
}

fn main_fabric() -> FabricGroup {
    serde_json::from_value(
        json!({"id":"shell","name":"Main fabric","width_mm":1524.0,"gsm":180.0,
        "lay_type":"open","price":0.0,"price_unit":"per_m"}),
    )
    .unwrap()
}

#[test]
fn a_style_from_make_a_style_lets_a_new_user_make_the_first_order() {
    let empty = Project::default();
    let saved = run(
        empty,
        Command::SaveStyle {
            id: None,
            name: "First style".into(),
            style_file: Some(tee_doc("First style")),
            job: None,
            fabrics: vec![main_fabric()],
        },
    )
    .unwrap();
    assert_eq!(saved.data["id"], "first-style");
    assert_eq!(saved.data["created"], true);
    let p = saved.project;
    let Entity::Style {
        name,
        piece_ids,
        size_chart,
        ..
    } = &p.records["first-style"].entity
    else {
        panic!("no style")
    };
    assert_eq!(name, "First style");
    assert!(piece_ids.len() >= 3, "{piece_ids:?}");
    assert!(size_chart["sizes"].as_array().unwrap().len() >= 3);
    assert_eq!(size_chart["fabrics"][0]["width_mm"], 1524.0);
    // The same style again changes nothing; a changed pattern updates it in place.
    let again = run(
        p.clone(),
        Command::SaveStyle {
            id: Some("first-style".into()),
            name: "First style".into(),
            style_file: Some(tee_doc("First style")),
            job: None,
            fabrics: vec![main_fabric()],
        },
    )
    .unwrap();
    assert_eq!(again.data["changed"], false);
    assert_eq!(again.project.revision, p.revision);
    // The first order of the new style saves.
    let order = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "PO-2401".into(),
            status: "draft".into(),
            entity: Entity::Order {
                po_number: "PO-2401".into(),
                buyer_ref: Some("First buyer".into()),
                delivery_date: "2026-12-01".into(),
                style_id: "first-style".into(),
                quantities: vec![Quantity {
                    colour: "Black".into(),
                    size: "M".into(),
                    quantity: 0,
                }],
                fabric_groups: vec![main_fabric()],
            },
        },
    );
    assert!(order.is_ok(), "{order:?}");
}

#[test]
fn a_style_from_a_dxf_or_photo_marker_and_plain_refusals() {
    let p = sample::factory().unwrap();
    let Entity::Marker { result, .. } = &p.records["marker1"].entity else {
        unreachable!()
    };
    let mut job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
    job.name = "Imported polo".into();
    let r = run(
        Project::default(),
        Command::SaveStyle {
            id: None,
            name: String::new(),
            style_file: None,
            job: Some(job),
            fabrics: vec![],
        },
    )
    .unwrap();
    let Entity::Style {
        name, size_chart, ..
    } = &r.project.records["imported-polo"].entity
    else {
        panic!()
    };
    assert_eq!(name, "Imported polo");
    assert_eq!(size_chart["sizes"], json!(["S", "M", "L", "XL", "XXL"]));
    let no_name = run(
        Project::default(),
        Command::SaveStyle {
            id: None,
            name: " ".into(),
            style_file: Some(tee_doc("")),
            job: None,
            fabrics: vec![],
        },
    )
    .unwrap_err()
    .to_string();
    assert_eq!(no_name, "Give the style a name.");
    let nothing = run(
        Project::default(),
        Command::SaveStyle {
            id: None,
            name: "X".into(),
            style_file: None,
            job: None,
            fabrics: vec![],
        },
    )
    .unwrap_err()
    .to_string();
    assert!(nothing.contains("pattern"), "{nothing}");
    // An id of another record is refused in words.
    let taken = run(
        p,
        Command::SaveStyle {
            id: Some("order1".into()),
            name: "X".into(),
            style_file: Some(tee_doc("X")),
            job: None,
            fabrics: vec![],
        },
    )
    .unwrap_err()
    .to_string();
    assert!(taken.contains("already used"), "{taken}");
}

fn polo(p: &Project) -> (beta_marker_core::Job, Value) {
    let Entity::Marker { result, .. } = &p.records["marker1"].entity else {
        unreachable!()
    };
    (
        serde_json::from_value(result["job"].clone()).unwrap(),
        result["result"].clone(),
    )
}

/// Order 240 more Grey, then plan two lays: one with the approved marker unchanged, one with a
/// new layout (the approved layout moved 1 mm) that the planner made.
fn plan_two_lays(p: Project, id: &str) -> anyhow::Result<Response> {
    let mut p = p;
    if let Some(Record {
        entity: Entity::Order { quantities, .. },
        ..
    }) = p.records.get_mut("order1")
    {
        for q in quantities.iter_mut().filter(|q| q.colour == "Grey") {
            q.quantity += 240;
        }
    }
    let (job, layout) = polo(&p);
    let ratio = job.order.as_ref().unwrap().sizes.clone();
    let mut moved = layout.clone();
    for pl in moved["placements"].as_array_mut().unwrap() {
        let x = pl["translate"][0].as_f64().unwrap();
        pl["translate"][0] = json!(x + 1.0);
    }
    let mut moved_length = moved["length"].as_f64().unwrap();
    moved_length += 1.0;
    moved["length"] = json!(moved_length);
    let length_m = layout["length"].as_f64().unwrap() / 1000.0;
    let lay = |result: &Value, len: f64| {
        json!({"ratio": ratio, "plies": 120, "passes": 120, "marker_length_mm": len * 1000.0,
        "efficiency": 0.86, "fabric_m": len * 120.0, "result": result})
    };
    let quantities: Value = ratio
        .keys()
        .map(|s| (s.clone(), json!(240)))
        .collect::<serde_json::Map<_, _>>()
        .into();
    run(
        p,
        Command::SaveProductionPlan {
            id: id.into(),
            order_id: "order1".into(),
            fabric_group_id: "pique".into(),
            colour: "Grey".into(),
            job,
            plan: json!({"format": "beta-marker.cutplan/v2", "order_name": "PO-24118 Grey",
                "options": {"end_allowance_mm": 0.0}, "ordered": quantities, "planned": quantities,
                "total_fabric_m": length_m * 240.0 + 0.12,
                "lays": [lay(&layout, length_m), lay(&moved, moved_length / 1000.0)]}),
            keep_reason: "test".into(),
        },
    )
}

#[test]
fn plan_lays_get_factory_numbers_and_planner_markers_stay_drafts() {
    let p = sample::factory().unwrap();
    let next = names::next_lay_number(&p);
    assert_eq!(next, 12, "sample uses L-001 to L-011");
    let r = plan_two_lays(p, "plan-0b6f3c84-29a1-4d16-9a0e-5d1c2e3f4a5b").unwrap();
    assert_eq!(r.data["lays"], json!(["L-012", "L-013"]));
    let p = r.project;
    let lay = |id: &str| match &p.records[id].entity {
        Entity::Lay { marker_id, .. } => marker_id.clone(),
        _ => unreachable!(),
    };
    // The first lay uses the approved marker itself, not a copy.
    assert_eq!(lay("L-012"), "marker1");
    assert_eq!(r.data["approved_markers_used"], json!(["pique-SXXL-175"]));
    // The second lay's marker is new: a draft named by the naming rule.
    let new_marker = lay("L-013");
    let m = &p.records[&new_marker];
    assert_eq!(m.status, "draft");
    let Entity::Marker { name, version, .. } = &m.entity else {
        unreachable!()
    };
    assert_eq!(name, "pique-S1-M1-L1-XL1-XXL1-175cm");
    assert_eq!(*version, 1);
    assert!(
        !p.records.keys().any(|id| id.contains(":lay:")),
        "no database-key lay names"
    );
    // A lay with a draft marker cannot start; approving the marker lets it start.
    let start = |p: Project, id: &str| {
        let e = p.records[id].entity.clone();
        run(
            p,
            Command::Put {
                by: String::new(),
                reason: String::new(),
                id: id.into(),
                status: "spreading".into(),
                entity: e,
            },
        )
    };
    let e = start(p.clone(), "L-013").unwrap_err().to_string();
    assert!(
        e.contains("pique-S1-M1-L1-XL1-XXL1-175cm version 1, which is still a draft"),
        "{e}"
    );
    // L-012 uses the approved marker: it is refused only for its missing rolls, not for the marker.
    let ok = start(p.clone(), "L-012");
    assert!(
        ok.as_ref()
            .err()
            .is_none_or(|e| !e.to_string().contains("draft")),
        "{:?}",
        ok.err()
    );
    let entity = p.records[&new_marker].entity.clone();
    let approved = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: new_marker,
            status: "approved".into(),
            entity,
        },
    )
    .unwrap()
    .project;
    let ok = start(approved, "L-013");
    assert!(
        ok.as_ref()
            .err()
            .is_none_or(|e| !e.to_string().contains("draft")),
        "{:?}",
        ok.err()
    );
}

#[test]
fn old_uuid_lay_and_marker_names_are_migrated_everywhere() {
    let p = sample::factory().unwrap();
    let saved = plan_two_lays(p, "plan-0b6f3c84-29a1-4d16-9a0e-5d1c2e3f4a5b")
        .unwrap()
        .project;
    // Make the old shape: lay ids `<plan>:lay:<n>` and marker names `<plan>-<n>`.
    let mut v = serde_json::to_value(&saved).unwrap();
    let text = serde_json::to_string(&v)
        .unwrap()
        .replace("L-012", "plan-0b6f3c84-29a1-4d16-9a0e-5d1c2e3f4a5b:lay:0")
        .replace("L-013", "plan-0b6f3c84-29a1-4d16-9a0e-5d1c2e3f4a5b:lay:1")
        .replace(
            "\"pique-S1-M1-L1-XL1-XXL1-175cm\"",
            "\"plan-0b6f3c84-29a1-4d16-9a0e-5d1c2e3f4a5b-2\"",
        );
    v = serde_json::from_str(&text).unwrap();
    let old: Project = serde_json::from_value(v).unwrap();
    assert!(
        old.records
            .contains_key("plan-0b6f3c84-29a1-4d16-9a0e-5d1c2e3f4a5b:lay:1")
    );
    let bytes = serde_json::to_vec(&old).unwrap();
    let opened = open(&bytes).unwrap();
    assert!(opened.records.contains_key("L-012"));
    assert!(opened.records.contains_key("L-013"));
    // Every reference follows, also inside longer strings (the audit trail).
    assert!(
        opened
            .audit
            .iter()
            .any(|h| h.action == "production:L-013:planned")
    );
    assert!(!serde_json::to_string(&opened).unwrap().contains(":lay:"));
    let names: Vec<&String> = opened
        .records
        .values()
        .filter_map(|r| match &r.entity {
            Entity::Marker { name, .. } => Some(name),
            _ => None,
        })
        .collect();
    assert!(names.iter().all(|n| !n.starts_with("plan-")), "{names:?}");
    // Any command on an old browser project renames too, and only once.
    let r = run(old, Command::Validate).unwrap();
    assert!(r.project.records.contains_key("L-013"));
    let again = run(r.project.clone(), Command::Validate).unwrap();
    assert_eq!(again.project.revision, r.project.revision);
}

#[test]
fn names_follow_the_naming_rule() {
    use names::*;
    assert_eq!(
        fabric_code("Single jersey 180 GSM, 100% cotton"),
        "single-jersey"
    );
    assert_eq!(fabric_code("1x1 rib 240 GSM"), "1x1-rib");
    assert_eq!(fabric_code("Pique 220gsm"), "pique");
    assert_eq!(fabric_code("Denim 12 oz"), "denim");
    let ratio: Ratio = [("XL", 2), ("S", 1), ("M", 2), ("L", 2), ("XXL", 1)]
        .iter()
        .map(|(s, n)| (s.to_string(), *n))
        .collect();
    assert_eq!(
        marker_name("Pique 220 GSM", &ratio, 1750.0),
        "pique-S1-M2-L2-XL2-XXL1-175cm"
    );
    assert_eq!(width_text(1524.0), "152.4cm");
    assert_eq!(lay_id(12), "L-012");
}

#[test]
fn alerts_say_late_in_screen_dates_and_name_every_colour() {
    let p = sample::factory().unwrap();
    let r = run(
        p,
        Command::Alerts {
            date: "2026-11-11".into(),
        },
    )
    .unwrap();
    let texts: Vec<&str> = r
        .data
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["text"].as_str().unwrap())
        .collect();
    assert!(
        texts.iter().any(|t| t.starts_with("PO-24117: delivery is ")
            && t.contains(" late (due ")
            && t.contains(" Nov 2026)")),
        "{texts:?}"
    );
    assert!(texts.iter().all(|t| !t.contains("2026-11-")), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.contains("no lay yet for Navy, Red and Grey")),
        "{texts:?}"
    );
    assert_eq!(engine::date_text("2026-11-02"), "2 Nov 2026");
    assert!(texts[0].contains("late"), "late delivery first: {texts:?}");
    assert!(
        texts.iter().any(|t| t.contains("1,800 garments")),
        "{texts:?}"
    );
}

#[test]
fn sample_markers_carry_the_current_piece_labels() {
    // C12-07: every sample marker label uses the 1.0 wording, the same rule as the Style flow.
    let p = sample::factory().unwrap();
    let mut seen = 0;
    for r in p.records.values() {
        let Entity::Marker { result, .. } = &r.entity else {
            continue;
        };
        let Some(pieces) = result["job"]["pieces"].as_array() else {
            continue;
        };
        for piece in pieces {
            for mark in piece["marks"].as_array().into_iter().flatten() {
                let Some(text) = mark["text"].as_str().filter(|_| mark["kind"] == "text") else {
                    continue;
                };
                seen += 1;
                assert!(
                    !text.contains("+ 0 mirrored") && !text.contains("fabric shell"),
                    "{text}"
                );
                assert_eq!(
                    text,
                    beta_pattern_core::evaluate::piece_label_text(
                        piece["name"].as_str().unwrap(),
                        piece["size"].as_str().unwrap(),
                        piece["quantity"].as_u64().unwrap() as u32,
                        piece["mirror_quantity"].as_u64().unwrap() as u32,
                        piece["material"].as_str(),
                        None,
                    )
                );
            }
        }
    }
    assert!(seen > 40, "{seen} labels");
}

#[test]
fn floor_import_makes_job_orders_and_lay_rolls_are_filtered() {
    // C12-10: the Cutting floor's order import writes job-database orders (style by code or name)
    // with the style's fabrics; the lay's roll list holds only its colour, fabric and width.
    let p = run(
        Project::default(),
        Command::SaveStyle {
            id: None,
            name: "First style".into(),
            style_file: Some(tee_doc("First style")),
            job: None,
            fabrics: vec![main_fabric()],
        },
    )
    .unwrap()
    .project;
    let line = |id: &str, size: &str, n: u32| beta_marker_floor::intake::OrderLine {
        external_id: id.into(),
        purchase_order: "PO-77".into(),
        buyer: "Buyer".into(),
        style: "first style".into(),
        colour: "Black".into(),
        size: size.into(),
        quantity: n,
        due_date: "2026-12-20".into(),
    };
    let r = run(
        p,
        Command::ImportOrders {
            lines: vec![line("1", "M", 30), line("2", "L", 40)],
            fabric_groups: vec![],
        },
    )
    .unwrap();
    assert_eq!(r.data["orders"], json!(["PO-77"]));
    let order = r
        .project
        .records
        .values()
        .find(|x| matches!(&x.entity, Entity::Order { po_number, .. } if po_number == "PO-77"))
        .unwrap();
    let Entity::Order {
        style_id,
        fabric_groups,
        ..
    } = &order.entity
    else {
        unreachable!()
    };
    assert_eq!(style_id, "first-style");
    assert_eq!(fabric_groups[0].width_mm, 1524.0);
    let again = run(
        r.project.clone(),
        Command::ImportOrders {
            lines: vec![line("3", "S", 1)],
            fabric_groups: vec![],
        },
    )
    .unwrap_err()
    .to_string();
    assert!(again.contains("already in the job database"), "{again}");
    let unknown = run(
        r.project,
        Command::ImportOrders {
            lines: vec![beta_marker_floor::intake::OrderLine {
                style: "Nope".into(),
                purchase_order: "PO-78".into(),
                ..line("4", "S", 1)
            }],
            fabric_groups: vec![],
        },
    )
    .unwrap_err()
    .to_string();
    assert!(
        unknown.contains("Style Nope is not in the job database")
            && unknown.contains("First style"),
        "{unknown}"
    );

    // Rolls for a lay: colour, fabric group and width filter.
    let sample = sample::factory().unwrap();
    let reg = |q: Value| {
        run(
            sample.clone(),
            Command::RollRegister(serde_json::from_value(q).unwrap()),
        )
        .unwrap()
        .data
    };
    let all = reg(json!({"order_id": "order1"}));
    let wide = reg(
        json!({"order_id": "order1", "colour": "Navy", "fabric_group_id": "pique",
        "min_width_mm": 1700.0, "available_only": true}),
    );
    let rows = wide["rows"].as_array().unwrap();
    assert!(!rows.is_empty());
    assert!(rows.len() < all["rows"].as_array().unwrap().len());
    assert!(rows.iter().all(|r| r["colour"] == "Navy"
        && r["fabric_group_id"] == "pique"
        && r["status"] == "available"));
    assert!(
        wide["register"]["rolls"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["usable_width_mm"].as_f64().unwrap() >= 1700.0)
    );
}

#[test]
fn sample_facts_match_the_docs() {
    // C12-08: the owner's guide and JOB-DATABASE.md quote these numbers; keep them true.
    let p = sample::factory().unwrap();
    let count = |kind: &str| {
        p.records
            .values()
            .filter(|r| r.entity.kind() == kind)
            .count()
    };
    let approved = p
        .records
        .values()
        .filter(|r| r.entity.kind() == "marker" && r.status == "approved")
        .count();
    let t = totals(&p, None).unwrap();
    let facts = format!(
        "orders {} styles {} markers {} approved {} lays {} rolls {} bundles {} ordered {} planned {} cut {} issued {}",
        count("order"),
        count("style"),
        count("marker"),
        approved,
        count("lay"),
        count("roll"),
        count("bundle"),
        t["ordered"],
        t["planned"],
        t["cut"],
        t["issued"]
    );
    eprintln!("{facts}");
    assert_eq!(
        facts,
        "orders 2 styles 2 markers 6 approved 4 lays 11 rolls 37 bundles 60 ordered 3600 planned 3600 cut 1200 issued 600"
    );
}

#[test]
fn a_new_style_rib_counts_before_it_has_a_marker() {
    // Last pass: an order made from a Make-a-style T-shirt has a Rib fabric group; garments are
    // not complete until the rib is in a lay, even before a rib marker exists.
    let rib: FabricGroup = serde_json::from_value(json!({"id":"rib","name":"Rib","width_mm":850.0,
        "gsm":240.0,"lay_type":"open","price":0.0,"price_unit":"per_m"}))
    .unwrap();
    let p = run(
        Project::default(),
        Command::SaveStyle {
            id: None,
            name: "Crew tee".into(),
            style_file: Some(tee_doc("Crew tee")),
            job: None,
            fabrics: vec![main_fabric(), rib.clone()],
        },
    )
    .unwrap()
    .project;
    let p = run(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "PO-1".into(),
            status: "draft".into(),
            entity: Entity::Order {
                po_number: "PO-1".into(),
                buyer_ref: None,
                delivery_date: "2026-12-20".into(),
                style_id: "crew-tee".into(),
                quantities: vec![Quantity {
                    colour: "Black".into(),
                    size: "M".into(),
                    quantity: 10,
                }],
                fabric_groups: vec![main_fabric(), rib],
            },
        },
    )
    .unwrap()
    .project;
    let rows = progress(&p, "PO-1").unwrap();
    assert!(rows[0]["planned_by_group"].get("rib").is_some(), "{rows}");
}
