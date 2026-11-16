use super::*;
use serde_json::json;

fn rectangle_job() -> Job {
    serde_json::from_value(json!({
        "format": "beta-marker.job/v1", "name": "Rectangles",
        "fabric": {"width": 100.0},
        "pieces": [{"id": "rect", "name": "Rectangle", "size": "M", "quantity": 1, "mirror_quantity": 0,
            "outline": [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]]}],
        "order": {"sizes": {"M": 1}}
    }))
    .expect("job")
}

#[test]
fn measured_cost_route_keeps_failures_and_only_selects_final_valid_plans() {
    let request = json!({
        "order": order(4, 4), "currency":"INR",
        "offers":[
            {"id":"fits","width_mm":100.0,"price":{"unit":"metre","price":20.0},"lay_cost":1.0},
            {"id":"too-narrow","width_mm":1.0,"price":{"unit":"metre","price":1.0},"lay_cost":0.0},
            {"id":"no-stock","width_mm":100.0,"price":{"unit":"metre","price":0.0},"lay_cost":0.0,"rolls":{"rolls":[]}}
        ],
        "options":{"time_per_marker_s":0.05,"max_candidates":2,"max_refinements":1,"search_nodes":100},
        "finalists":1,"final_time_s":0.05
    });
    let output = cutroom("/api/plan/cost", &serde_json::to_vec(&request).unwrap())
        .unwrap()
        .unwrap();
    let comparison: beta_marker_plan::cost::CostComparison =
        serde_json::from_slice(output.body()).unwrap();
    assert_eq!(comparison.trials.len(), 3);
    assert!(!comparison.trials[1].feasible);
    assert!(!comparison.trials[2].feasible);
    assert!(comparison.trials[2].error.is_some());
    let winner = &comparison.trials[comparison.chosen.expect("a winner")];
    assert!(winner.feasible && winner.final_evaluated);
    assert!(winner.plan.as_ref().unwrap().complete);
    assert!(winner.cost.as_ref().unwrap().total > 0.);
}

#[test]
fn cost_route_rejects_unbounded_interactive_requests() {
    let request =
        json!({"order":order(4,4),"currency":"INR","offers":[],"finalists":1,"final_time_s":8.0});
    let input: beta_marker_plan::cost::CostRequest = serde_json::from_value(request).unwrap();
    assert!(check_cost_comparison(&input).is_err());
}

#[test]
fn cost_comparison_preserves_table_end_and_rejects_unhandled_cut_sections() {
    let mut request: beta_marker_plan::cost::CostRequest = serde_json::from_value(json!({
        "order":order(4,4),"currency":"INR","offers":[{"id":"a","width_mm":100,"price":{"unit":"metre","price":20},"lay_cost":0}],
        "finalists":1,"final_time_s":30
    })).unwrap();
    request
        .order
        .job
        .meta
        .insert("editor_v1".into(), json!({"table_length":25}));
    assert_eq!(
        prepare_cost_comparison(&request)
            .unwrap()
            .order
            .job
            .fabric
            .max_length,
        Some(25.)
    );
    request.order.job.fabric.max_length = Some(20.);
    assert_eq!(
        prepare_cost_comparison(&request)
            .unwrap()
            .order
            .job
            .fabric
            .max_length,
        Some(20.)
    );
    request
        .order
        .job
        .meta
        .insert("editor_v1".into(), json!({"sections":[10.]}));
    assert!(
        prepare_cost_comparison(&request)
            .unwrap_err()
            .to_string()
            .contains("cut sections")
    );
}
fn rectangle_marker() -> MarkerResult {
    serde_json::from_value(json!({
        "format": "beta-marker.result/v1", "job_name": "Rectangles", "width": 100.0,
        "length": 20.0, "piece_area": 200.0, "efficiency": 0.1, "engine": "fixture",
        "seed": 1, "runtime_s": 0.0, "warnings": [],
        "placements": [{"piece_id": "rect", "copy": 0, "mirrored": false, "rotation_deg": 0.0,
            "translate": [0.0, 0.0], "bundle": 0}]
    }))
    .expect("marker")
}
fn order(quantity: u32, max_plies: u32) -> CutOrder {
    CutOrder {
        format: beta_marker_plan::CUT_ORDER_FORMAT.into(),
        name: "Order".into(),
        job: rectangle_job(),
        quantities: [("M".to_string(), quantity)].into(),
        max_plies,
        max_garments_per_marker: 1,
        overcut_pct: 0.0,
    }
}

#[test]
fn known_markers_replace_the_engine_and_stale_ones_are_renested() {
    let marker = rectangle_marker();
    assert!(beta_marker_core::validate(&rectangle_job(), &marker).ok);
    let input = PlanRequest {
        order: order(7, 5),
        options: PlanOptions {
            time_per_marker_s: 0.1,
            ..Default::default()
        },
        markers: vec![KnownMarker {
            approved: false,
            name: String::new(),
            ratio: [("M".to_string(), 1)].into(),
            result: marker.clone(),
        }],
    };
    let mut never = |_: &Job, _: &beta_marker_nest::NestOptions| -> Result<MarkerResult> {
        panic!("a known marker must not be nested again")
    };
    let mut checkpoints = 0;
    let made = plan(&input, &mut never, |_| {
        checkpoints += 1;
        Ok(())
    })
    .expect("plan");
    assert!(made.complete && checkpoints > 0);
    assert_eq!(made.planned["M"], 7);
    assert!(
        made.lays
            .iter()
            .all(|l| l.passes <= 5 && l.plies == l.passes)
    );
    assert_eq!(known_markers(&made)[0].result.placements, marker.placements);
    // A marker that fails validation for this job is nested again.
    let mut stale = input;
    stale.markers[0].result.placements[0].translate = [0.0, 95.0]; // off the fabric width
    let mut calls = 0;
    let mut engine = |_: &Job, _: &beta_marker_nest::NestOptions| -> Result<MarkerResult> {
        calls += 1;
        Ok(rectangle_marker())
    };
    plan(&stale, &mut engine, |_| Ok(())).expect("plan");
    assert!(calls > 0);
}

#[test]
fn plan_input_errors_match_every_transport() {
    let input = PlanRequest {
        order: order(0, 5),
        options: PlanOptions::default(),
        markers: vec![],
    };
    assert!(
        check_plan(&input)
            .unwrap_err()
            .starts_with("Plan needs positive quantities")
    );
    let mut overflow = order(3, 5);
    overflow.job.pieces[0].quantity = u32::MAX;
    overflow.job.order = Some(beta_marker_core::Order {
        sizes: [("M".to_string(), 2)].into(),
    });
    let input = PlanRequest {
        order: overflow,
        options: PlanOptions::default(),
        markers: vec![],
    };
    assert_eq!(
        check_plan(&input).unwrap_err(),
        "Required copy count exceeds u32"
    );
}

#[test]
fn cutroom_routes_answer_json_and_pdf() {
    assert!(cutroom("/api/plan", b"{}").is_none());
    let register = beta_marker_roll::demo_register();
    let inspected = cutroom(
        "/api/roll/inspect",
        json!({"register": register}).to_string().as_bytes(),
    )
    .expect("route")
    .expect("inspect");
    let value: serde_json::Value = serde_json::from_slice(inspected.body()).unwrap();
    assert!(value["inspection"].is_object() || value["inspection"].is_array());
    let lay = physical_lay(PhysicalLayRequest {
        job: rectangle_job(),
        result: rectangle_marker(),
        id: "L1".into(),
        order: "PO-1".into(),
        colour: "Blue".into(),
        plies: vec![PlyRun {
            first: 1,
            last: 4,
            shade_group: "A".into(),
        }],
    })
    .expect("lay");
    let Output::Json(bundles) = cutroom(
        "/api/cutroom/bundles",
        json!({"lay": lay}).to_string().as_bytes(),
    )
    .unwrap()
    .unwrap() else {
        panic!("bundles are JSON")
    };
    let bundles: serde_json::Value = serde_json::from_slice(&bundles).unwrap();
    let tickets = cutroom(
        "/api/cutroom/tickets",
        json!({"bundles": bundles}).to_string().as_bytes(),
    )
    .unwrap()
    .unwrap();
    let Output::File { mime, body, .. } = tickets else {
        panic!("tickets are a file")
    };
    assert_eq!(mime, "application/pdf");
    assert!(body.starts_with(b"%PDF"));
    let error = cutroom("/api/cutroom/tickets", br#"{"bundles":[],"paper":"a3"}"#)
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("Paper must be"));
}

#[test]
fn spread_markers_take_passes_and_the_older_plies_name() {
    let register = beta_marker_roll::demo_register();
    for key in ["passes", "plies"] {
        let body = json!({"register": register, "markers": [{"id": "L1", "job": rectangle_job(),
            "result": rectangle_marker(), key: 3, "end_allowance_mm": 10.0}]});
        let out = cutroom("/api/roll/spread", body.to_string().as_bytes())
            .unwrap()
            .expect("spread");
        let plan: SpreadingPlan = serde_json::from_slice(out.body()).unwrap();
        assert_eq!(plan.lays[0].lay.plies, 3);
        assert!((plan.lays[0].lay.marker_length_m - 0.04).abs() < 1e-12);
    }
}

#[test]
fn plt_import_needs_a_width() {
    assert!(
        import_plt(b"IN;", None)
            .unwrap_err()
            .contains("positive fabric width")
    );
    assert!(import_plt(b"IN;", Some("-1")).is_err());
}
#[test]
fn production_report_routes_reuse_validated_writers() {
    use beta_marker_cutroom::production as p;
    let input = PlanRequest {
        order: order(7, 5),
        options: PlanOptions::default(),
        markers: vec![KnownMarker {
            approved: false,
            name: String::new(),
            ratio: [("M".to_string(), 1)].into(),
            result: rectangle_marker(),
        }],
    };
    let mut never = |_: &Job, _: &beta_marker_nest::NestOptions| -> Result<MarkerResult> {
        panic!("known marker")
    };
    let made = plan(&input, &mut never, |_| Ok(())).unwrap();
    let report:p::ReportInput=serde_json::from_value(json!({"meta":{"po":"PO42","style":"Polo","colour":"Blue","fabric":"Cotton"},"job":rectangle_job(),"plan":made,"gsm":180,"currency":"INR","price_per_m":100,"lay_cost":5,"purchase_wastage_pct":3})).unwrap();
    let prepared = production_report(&report).unwrap();
    assert_eq!(prepared.marker_efficiency, Some(0.1));
    let mut weighted = report.plan.clone();
    let mut first = weighted.lays[0].clone();
    first.plies = 1;
    first.passes = 1;
    let mut second = first.clone();
    second.plies = 3;
    second.passes = 3;
    second.ratio.insert("M".into(), 2);
    let r = second.result.as_mut().unwrap();
    let mut extra = r.placements[0].clone();
    extra.copy = 1;
    extra.bundle = Some(1);
    extra.translate = [0., 10.];
    r.placements.push(extra);
    let mut j = report.job.clone();
    j.order = Some(beta_marker_core::Order {
        sizes: second.ratio.clone(),
    });
    let m = beta_marker_core::compute_metrics(&j, &r.placements);
    r.length = m.length;
    r.efficiency = m.efficiency;
    r.piece_area = m.piece_area;
    r.useful_piece_area = m.useful_piece_area;
    r.useful_yield = m.useful_yield;
    r.surplus_copies = m.surplus_copies;
    weighted.lays = vec![first, second];
    assert!(
        (beta_marker_plan::cost::marker_efficiency(&report.job, &weighted)
            .unwrap()
            .unwrap()
            - 0.175)
            .abs()
            < 1e-12
    );

    let pack = prepared.pack;
    let body = serde_json::to_vec(&report).unwrap();
    assert_eq!(
        cutroom("/api/production/report/pdf", &body)
            .unwrap()
            .unwrap()
            .body(),
        p::pdf(&pack).unwrap()
    );
    assert_eq!(
        cutroom("/api/production/report/xlsx", &body)
            .unwrap()
            .unwrap()
            .body(),
        beta_marker_export::canonical_xlsx(&p::xlsx(&pack).unwrap()).unwrap()
    );
    let csv = cutroom("/api/production/report/csv", &body)
        .unwrap()
        .unwrap();
    let csv: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(csv.body()).unwrap();
    assert_eq!(csv, p::csv_files(&pack));
    assert!(cutroom("/api/production/report", b"{}").unwrap().is_err());
}

const POLO_SIZES: [&str; 5] = ["S", "M", "L", "XL", "XXL"];

/// One 300 x 100 mm body per size on 500 mm fabric: a stand-in for the polo order.
fn polo_job() -> Job {
    let pieces: Vec<_> = POLO_SIZES
        .iter()
        .map(|s| json!({"id": format!("body-{s}"), "name": "Body", "size": s, "quantity": 1, "mirror_quantity": 0,
            "outline": [[0.0, 0.0], [300.0, 0.0], [300.0, 100.0], [0.0, 100.0]]}))
        .collect();
    serde_json::from_value(json!({
        "format": "beta-marker.job/v1", "name": "Polo", "fabric": {"width": 500.0},
        "pieces": pieces, "order": {"sizes": {"S": 1}}
    }))
    .expect("job")
}

fn polo_result(placements: Vec<serde_json::Value>, length: f64) -> MarkerResult {
    serde_json::from_value(json!({
        "format": "beta-marker.result/v1", "job_name": "Polo", "width": 500.0,
        "length": length, "piece_area": 30000.0 * placements.len() as f64, "efficiency": 0.5, "engine": "fixture",
        "seed": 1, "runtime_s": 0.0, "warnings": [], "placements": placements
    }))
    .expect("marker")
}

/// The approved marker: S:1 M:1 L:1 XL:1 XXL:1 stacked across the width, 300 mm long.
fn approved_polo_marker() -> MarkerResult {
    let placements = POLO_SIZES
        .iter()
        .enumerate()
        .map(|(i, s)| json!({"piece_id": format!("body-{s}"), "copy": 0, "mirrored": false, "rotation_deg": 0.0,
            "translate": [0.0, 100.0 * i as f64], "bundle": i}))
        .collect();
    polo_result(placements, 300.0)
}

/// A poor engine: every garment in a row along the length (300 mm per garment).
fn row_engine(job: &Job, _: &beta_marker_nest::NestOptions) -> Result<MarkerResult> {
    let mut placements = Vec::new();
    let sizes = &job.order.as_ref().unwrap().sizes;
    // Bundles are numbered in size order (S, M, L, XL, XXL), not alphabetical order.
    for size in POLO_SIZES {
        for copy in 0..sizes.get(size).copied().unwrap_or(0) {
            let garment = placements.len();
            let x = 300.0 * garment as f64;
            placements.push(
                json!({"piece_id": format!("body-{size}"), "copy": copy, "mirrored": false,
                "rotation_deg": 0.0, "translate": [x, 0.0], "bundle": garment}),
            );
        }
    }
    let length = 300.0 * placements.len() as f64;
    Ok(polo_result(placements, length))
}

fn polo_request(approved: Vec<KnownMarker>) -> PlanRequest {
    PlanRequest {
        order: CutOrder {
            format: beta_marker_plan::CUT_ORDER_FORMAT.into(),
            name: "PO-24119 Black".into(),
            job: polo_job(),
            quantities: POLO_SIZES.iter().map(|s| (s.to_string(), 2000)).collect(),
            max_plies: 50,
            max_garments_per_marker: 4,
            overcut_pct: 0.0,
        },
        options: PlanOptions {
            time_per_marker_s: 0.05,
            // These checks count marker metres only (fix13a made 20 mm the default allowance).
            end_allowance_mm: 0.0,
            ..Default::default()
        },
        markers: approved,
    }
}

fn approved_known(result: MarkerResult) -> KnownMarker {
    KnownMarker {
        approved: true,
        name: "pique-SXXL-175".into(),
        ratio: POLO_SIZES.iter().map(|s| (s.to_string(), 1)).collect(),
        result,
    }
}

#[test]
fn ten_thousand_polos_use_the_approved_five_garment_marker() {
    let marker = approved_polo_marker();
    let mut job = polo_job();
    job.order = Some(beta_marker_core::Order {
        sizes: POLO_SIZES.iter().map(|s| (s.to_string(), 1)).collect(),
    });
    let report = beta_marker_core::validate(&job, &marker);
    assert!(report.ok, "{:?}", report.errors);

    // Before (C11-65): the approved marker is not offered, so the 4-garment limit wins.
    let before = plan(&polo_request(vec![]), &mut row_engine, |_| Ok(())).expect("plan");
    assert!(before.complete);
    assert!(before.approved.is_none());
    assert!(
        before
            .lays
            .iter()
            .all(|l| l.ratio.values().sum::<u32>() <= 4)
    );

    // After: the approved marker is a candidate and the plan never needs more fabric.
    let after = plan(
        &polo_request(vec![approved_known(marker.clone())]),
        &mut row_engine,
        |_| Ok(()),
    )
    .expect("plan");
    assert!(after.complete);
    assert_eq!(after.planned.values().sum::<u32>(), 10_000);
    let check = after.approved.as_ref().expect("approved check");
    assert_eq!(check.markers, ["pique-SXXL-175"]);
    assert_eq!(check.used, ["pique-SXXL-175"]);
    // 2,000 passes x 0.300 m, in 40 lays of 50 plies.
    assert!((check.alone_fabric_m.unwrap() - 600.0).abs() < 1e-6);
    assert_eq!(check.alone_lays, Some(40));
    assert!(
        (after.total_fabric_m - 600.0).abs() < 1e-6,
        "{}",
        after.total_fabric_m
    );
    assert!(after.total_fabric_m < before.total_fabric_m);
    assert!(after.lays.iter().all(|l| l.plies <= 50));
    assert!(check.note.contains("600.00 m"), "{}", check.note);
}

#[test]
fn approved_marker_that_does_not_fit_is_reported_plainly() {
    let mut off = approved_polo_marker();
    off.placements[4].translate = [0.0, 450.0]; // past the 500 mm fabric width
    let made = plan(
        &polo_request(vec![approved_known(off)]),
        &mut row_engine,
        |_| Ok(()),
    )
    .expect("plan");
    assert!(made.complete);
    let check = made.approved.as_ref().expect("approved check");
    assert!(check.used.is_empty());
    assert!(check.alone_fabric_m.is_none());
    assert!(
        check.not_used[0].starts_with("pique-SXXL-175: its layout does not match"),
        "{:?}",
        check.not_used
    );
    assert!(
        check.note.starts_with("Approved marker not used alone"),
        "{}",
        check.note
    );

    // A marker with a size the plan does not cut says so.
    let mut request = polo_request(vec![approved_known(approved_polo_marker())]);
    request.order.quantities.remove("XXL");
    let made = plan(&request, &mut row_engine, |_| Ok(())).expect("plan");
    let check = made.approved.as_ref().unwrap();
    assert!(
        check.not_used[0].contains("size XXL"),
        "{:?}",
        check.not_used
    );
}

#[test]
fn a_better_mix_is_kept_and_its_saving_is_shown() {
    // An engine that is better than the approved marker for every ratio.
    let mut good = |job: &Job, o: &beta_marker_nest::NestOptions| -> Result<MarkerResult> {
        let mut r = row_engine(job, o)?;
        let n = r.placements.len();
        for (i, p) in r.placements.iter_mut().enumerate() {
            p.translate = [300.0 * (i / 5) as f64, 100.0 * (i % 5) as f64];
        }
        r.length = 300.0 * n.div_ceil(5) as f64;
        Ok(r)
    };
    let mut slow = approved_polo_marker();
    // Same pieces, but the approved marker wastes 300 mm at the end.
    slow.placements[0].translate = [300.0, 0.0];
    slow.length = 600.0;
    // The approved marker cuts this order exactly; ask the planner to look for a better mix.
    let mut request = polo_request(vec![approved_known(slow)]);
    request.options.search_beyond_exact_cover = true;
    let made = plan(&request, &mut good, |_| Ok(())).expect("plan");
    let check = made.approved.as_ref().unwrap();
    assert!(made.complete);
    assert!((check.alone_fabric_m.unwrap() - 1200.0).abs() < 1e-6);
    assert!(
        made.total_fabric_m < 1200.0,
        "{} {:?}",
        made.total_fabric_m,
        made.warnings
    );
    assert!(check.saving_m.unwrap() > 0.0);
    assert!(check.note.contains("saves"), "{}", check.note);
}

#[test]
fn an_exact_approved_marker_cover_nests_nothing_more() {
    // C12-24: the rib plan that the approved marker covers exactly took 112 s; now no other ratio
    // is nested and the plan is the approved marker alone.
    let mut calls = 0;
    let mut counting = |job: &Job, o: &beta_marker_nest::NestOptions| {
        calls += 1;
        row_engine(job, o)
    };
    let made = plan(
        &polo_request(vec![approved_known(approved_polo_marker())]),
        &mut counting,
        |_| Ok(()),
    )
    .expect("plan");
    assert_eq!(calls, 0, "no extra nesting");
    assert!(made.complete);
    assert_eq!(made.planned.values().sum::<u32>(), 10_000);
    assert!((made.total_fabric_m - 600.0).abs() < 1e-6);
    assert!(
        made.warnings
            .iter()
            .any(|w| w.contains("cuts the order exactly")),
        "{:?}",
        made.warnings
    );
}

#[test]
fn c17_11_one_striped_lay_agrees_in_all_six_consumption_paths() {
    use beta_marker_jobdb::{Entity, LayType};
    let mut job = rectangle_job();
    job.fabric.repeat = Some(beta_marker_core::Repeat {
        period_x: Some(37.0),
        ..Default::default()
    });
    let marker = rectangle_marker();
    let expected = 74.0 * 7.0 / 1000.0; // ceil((20 + 40) / 37) * 37 * seven passes
    let eq = |actual: f64| assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    let mut input = PlanRequest {
        order: order(7, 7),
        options: PlanOptions::default(),
        markers: vec![KnownMarker {
            approved: false,
            name: "stripe".into(),
            ratio: [("M".into(), 1)].into(),
            result: marker.clone(),
        }],
    };
    input.order.job = job.clone();
    input.order.max_garments_per_marker = 1;
    let mut never = |_: &Job, _: &beta_marker_nest::NestOptions| -> Result<MarkerResult> {
        panic!("known marker")
    };
    let made = plan(&input, &mut never, |_| Ok(())).unwrap();
    eq(made.total_fabric_m);
    let mut project = beta_marker_jobdb::sample::factory().unwrap();
    if let Entity::Marker {
        result, length_m, ..
    } = &mut project.records.get_mut("marker1").unwrap().entity
    {
        *result = json!({"job":job,"result":marker});
        *length_m = 0.020;
    }
    if let Entity::MarkerOrder {
        size_ratio,
        lay_type,
        ..
    } = &mut project.records.get_mut("mo1").unwrap().entity
    {
        *size_ratio = [("M".into(), 1)].into();
        *lay_type = LayType::Open;
    }
    if let Entity::Lay { plies, .. } = &mut project.records.get_mut("L-008").unwrap().entity {
        *plies = 7;
    }
    eq(
        beta_marker_jobdb::stock::suggest(&project, "L-008").unwrap()["need_m"]
            .as_f64()
            .unwrap(),
    );
    let mut register = beta_marker_roll::demo_register();
    register.rolls.truncate(1);
    register.rolls[0].defects.clear();
    register.rolls[0].shrinkage.length_pct = 0.0;
    register.rolls[0].shrinkage.width_pct = 0.0;
    register.rolls[0].usable_width_mm = 100.0;
    register.rolls[0].measured_length_m = 10.0;
    register.rolls[0].ticket_length_m = 10.0;
    let out = cutroom(
        "/api/roll/spread",
        &serde_json::to_vec(&json!({"register": register,
        "markers":[{"id":"stripe","job":job,"result":marker,"passes":7,"end_allowance_mm":20.0}]}))
        .unwrap(),
    )
    .unwrap()
    .unwrap();
    let spread: SpreadingPlan = serde_json::from_slice(out.body()).unwrap();
    eq(spread.total_used_m);
    let roll_id = register.rolls[0].id.clone();
    let mut floor = beta_marker_floor::floor::FloorState {
        register,
        ..Default::default()
    };
    floor
        .prepare(beta_marker_floor::floor::Prepare {
            id: "stripe".into(),
            order: "PO1".into(),
            colour: "Blue".into(),
            date: "2026-11-13".into(),
            table: "T1".into(),
            job: job.clone(),
            marker: marker.clone(),
            plies: 7,
            end_allowance_mm: 20.0,
            roll_ids: vec![roll_id],
            splice_zones: vec![],
            splice_overlap_m: 0.0,
            pieces_per_bundle: 20,
        })
        .unwrap();
    eq(floor.lays[0].spread.total_used_m);
    let html =
        String::from_utf8(beta_marker_floor::sheets::lay_html(&floor.lays[0]).unwrap()).unwrap();
    assert!(html.contains("Each pass is 0.074 m"), "{html}");
    let sheet = beta_marker_floor::sheets::machine(&floor.lays[0]).unwrap();
    eq(sheet.rows.iter().map(|r| r.length_m).sum());
    let report: beta_marker_cutroom::production::ReportInput = serde_json::from_value(json!({
        "meta":{"po":"PO1","style":"Rectangles","colour":"Blue","fabric":"Stripe"},"job":job,"plan":made,
        "gsm":180,"currency":"INR","price_per_m":100,"lay_cost":0,"purchase_wastage_pct":0})).unwrap();
    eq(production_report(&report).unwrap().pack.costing.consumed_m);
}
