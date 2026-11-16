//! int13: Shop planning quality. With a table limit the planner put one garment in each
//! marker (7 T-shirts on a 3 m table: 7 lays, 5.59 m). A tailor lays several garments in a
//! marker up to the table length; the planner must offer such ratios and choose them.
use super::*;
use beta_marker_core::{Fabric, JOB_FORMAT, Piece, Placement, RESULT_FORMAT};

const SIZES: [&str; 5] = ["S", "M", "L", "XL", "XXL"];
/// One garment = one 900 x 450 mm piece; two fit side by side on 1000 mm cloth.
fn order(table_mm: f64) -> CutOrder {
    CutOrder {
        format: CUT_ORDER_FORMAT.into(),
        name: "seven garments".into(),
        job: Job {
            format: JOB_FORMAT.into(),
            name: "garments".into(),
            fabric: Fabric {
                width: 1000.0,
                max_length: Some(table_mm),
                ..Default::default()
            },
            pieces: SIZES
                .iter()
                .map(|s| Piece {
                    id: format!("body-{s}"),
                    name: "body".into(),
                    quantity: 1,
                    size: Some((*s).into()),
                    outline: vec![[0.0, 0.0], [900.0, 0.0], [900.0, 450.0], [0.0, 450.0]],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        },
        quantities: BTreeMap::from([
            ("S".into(), 1),
            ("M".into(), 2),
            ("L".into(), 2),
            ("XL".into(), 1),
            ("XXL".into(), 1),
        ]),
        max_plies: 1,
        max_garments_per_marker: 6,
        overcut_pct: 0.0,
    }
}
/// A deterministic "nester": garments two across, in size order, 10 mm apart.
fn grid(job: &Job, _: &beta_marker_nest::NestOptions) -> Result<MarkerResult> {
    let sizes = &job.order.as_ref().expect("ratio").sizes;
    let mut placements = vec![];
    let mut k = 0_u32;
    for s in SIZES {
        for copy in 0..sizes.get(s).copied().unwrap_or(0) {
            placements.push(Placement {
                piece_id: format!("body-{s}"),
                copy,
                bundle: Some(k),
                translate: [
                    1.0 + 910.0 * f64::from(k / 2),
                    1.0 + 460.0 * f64::from(k % 2),
                ],
                ..Default::default()
            });
            k += 1;
        }
    }
    let m = beta_marker_core::compute_metrics(job, &placements);
    Ok(MarkerResult {
        search: None,
        format: RESULT_FORMAT.into(),
        job_name: job.name.clone(),
        width: job.fabric.width,
        length: m.length,
        piece_area: m.piece_area,
        efficiency: m.efficiency,
        useful_piece_area: m.useful_piece_area,
        useful_yield: m.useful_yield,
        surplus_copies: m.surplus_copies,
        placements,
        engine: "synthetic grid".into(),
        seed: Some(42),
        runtime_s: 0.0,
        warnings: Vec::new(),
    })
}
fn run(order: &CutOrder, opts: &PlanOptions) -> CutPlan {
    plan_ratios_with_engine(order, opts, &[], |_| Ok(()), &mut grid).expect("plan")
}

#[test]
fn int13_a_short_table_gets_several_garments_per_marker() {
    // 2 m table: up to four garments (two rows of two, 1.82 m) fit; one garment is 0.91 m.
    let order = order(2000.0);
    let shop = PlanOptions {
        time_per_marker_s: 0.01,
        final_time_s: 0.0,
        max_refinements: 8,
        ..PlanOptions::shop()
    };
    // The old Shop request (factory defaults, 8 ratios) is checked too: the table rule is
    // in the planner, not in the options.
    let old_request = PlanOptions {
        time_per_marker_s: 0.01,
        final_time_s: 0.0,
        max_refinements: 8,
        max_candidates: 8,
        ..PlanOptions::default()
    };
    for (opts, most_lays) in [(shop, 3), (old_request, 4)] {
        let plan = run(&order, &opts);
        assert!(plan.complete, "{:?}", plan.warnings);
        assert!(
            plan.lays.iter().all(|l| l.marker_length_mm <= 2000.0),
            "every marker fits the table"
        );
        // One garment per marker: 7 lays, 7 x 0.95 = 6.65 m. Several per marker: 2-3 lays
        // (4 + 3 garments: 3.72 m). With only 8 ratios (3 mixed places, all of 4 garments) the
        // old request cannot write "3 garments" and keeps singles for the rest: 4 lays.
        assert!(
            plan.lays.len() <= most_lays,
            "{} lays: {:?}",
            plan.lays.len(),
            plan.lays.iter().map(|l| &l.ratio).collect::<Vec<_>>()
        );
        assert!(
            plan.total_fabric_m <= if most_lays == 3 { 3.9 } else { 4.7 },
            "{} m",
            plan.total_fabric_m
        );
        assert!(
            plan.lays.iter().any(|l| l.ratio.values().sum::<u32>() >= 3),
            "a marker with three or more garments"
        );
    }
}

#[test]
fn int13_ratios_too_long_for_the_table_are_not_offered() {
    let order = order(2000.0);
    let opts = PlanOptions::shop();
    let sizes: Vec<String> = SIZES.iter().map(|s| (*s).to_string()).collect();
    let (c, _) = generate(&order, &opts, &sizes, &[1, 2, 2, 1, 1]).expect("ratios");
    // Estimated length = garments x 405 000 mm2 / (1000 mm x 0.75): five or more garments
    // (2.7 m) cannot fit 2 m even with the slack; every single size stays.
    assert!(
        c.iter().all(|c| c.ratio.iter().sum::<u32>() <= 4),
        "{:?}",
        c.iter().map(|c| c.ratio.clone()).collect::<Vec<_>>()
    );
    for i in 0..5 {
        assert!(
            c.iter()
                .any(|c| c.ratio[i] == 1 && c.ratio.iter().sum::<u32>() == 1)
        );
    }
    // Without a table every ratio up to the marker limit is offered.
    let mut free = order.clone();
    free.job.fabric.max_length = None;
    let (c, _) = generate(&free, &opts, &sizes, &[1, 2, 2, 1, 1]).expect("ratios");
    assert!(c.iter().any(|c| c.ratio.iter().sum::<u32>() == 6));
}

#[test]
fn int13_shop_defaults_are_the_ones_the_shop_sends() {
    // apps/web/src/plan-defaults.ts mirrors `defaults::shop`; the Shop's plan request uses it.
    let ts = include_str!("../../../apps/web/src/plan-defaults.ts");
    let value = |name: &str| -> f64 {
        let line = ts
            .lines()
            .find(|l| l.contains(&format!("export const {name} =")))
            .unwrap_or_else(|| panic!("{name} missing in plan-defaults.ts"));
        line.split('=')
            .nth(1)
            .unwrap()
            .trim()
            .trim_end_matches(';')
            .trim()
            .parse()
            .unwrap()
    };
    let s = PlanOptions::shop();
    assert_eq!(value("SHOP_LAY_COST_M"), s.lay_cost_m);
    assert_eq!(
        value("SHOP_MIN_PASSES_PER_LAY"),
        f64::from(s.min_passes_per_lay)
    );
    assert_eq!(value("SHOP_MARKER_SAVING_M"), s.marker_saving_m);
    assert_eq!(value("SHOP_MARKER_SAVING_PCT"), s.marker_saving_pct);
    assert_eq!(value("SHOP_MAX_CANDIDATES"), s.max_candidates as f64);
    let logic = include_str!("../../../apps/web/src/shop/logic.ts");
    for name in [
        "SHOP_LAY_COST_M",
        "SHOP_MIN_PASSES_PER_LAY",
        "SHOP_MARKER_SAVING_M",
        "SHOP_MARKER_SAVING_PCT",
        "SHOP_MAX_CANDIDATES",
    ] {
        assert!(
            logic.contains(name),
            "the Shop plan request does not send {name}"
        );
    }
    // A factory plan keeps the factory defaults.
    assert_eq!(PlanOptions::default().lay_cost_m, defaults::LAY_COST_M);
}
