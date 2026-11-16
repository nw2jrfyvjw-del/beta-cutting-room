use super::*;

/// The planning rules before fix13a (C13-08): these tests check the search itself.
fn legacy() -> PlanOptions {
    PlanOptions {
        end_allowance_mm: 0.0,
        lay_cost_m: 0.5,
        min_passes_per_lay: 1,
        marker_saving_m: 0.0,
        marker_saving_pct: 0.0,
        ..PlanOptions::default()
    }
}

fn table(rows: &[(&[u32], f64)]) -> Vec<Candidate> {
    rows.iter()
        .map(|(ratio, length)| Candidate {
            ratio: ratio.to_vec(),
            length: *length,
            result: None,
            approved: false,
        })
        .collect()
}

fn totals(c: &[Candidate], actions: &[(usize, u32)], n: usize) -> (Vec<u32>, f64) {
    let mut made = vec![0; n];
    let mut length = 0.0;
    for &(i, p) in actions {
        for (v, r) in made.iter_mut().zip(&c[i].ratio) {
            *v += r * p;
        }
        length += c[i].length * f64::from(p) / 1000.0;
    }
    (made, length)
}

#[test]
fn exact_mixed_ratio_beats_single_sizes_and_splits_plies() {
    let c = table(&[(&[1, 0], 1000.0), (&[0, 1], 1000.0), (&[1, 1], 1500.0)]);
    let opts = PlanOptions {
        search_nodes: 100_000,
        ..Default::default()
    };
    let s = optimizer::solve(&c, &[12, 12], &[12, 12], 5, &opts);
    let (made, length) = totals(&c, &s.actions, 2);
    assert_eq!(made, vec![12, 12]);
    assert_eq!(length, 18.0);
    assert_eq!(s.actions.len(), 3);
    assert!(s.actions.iter().all(|(_, p)| *p <= 5));
    assert!(s.exhausted);
}

#[test]
fn overcut_can_save_fabric_but_never_exceeds_cap() {
    let c = table(&[(&[1], 1000.0), (&[2], 1400.0)]);
    let opts = legacy();
    let exact = optimizer::solve(&c, &[3], &[3], 80, &opts);
    assert_eq!(totals(&c, &exact.actions, 1), (vec![3], 2.4));
    let extra = optimizer::solve(&c, &[3], &[4], 80, &opts);
    assert_eq!(totals(&c, &extra.actions, 1), (vec![4], 2.8));
    // Lay cost makes a single two-ply lay cheaper than two separate markers.
    assert_eq!(extra.actions.len(), 1);
}

#[test]
fn allowance_is_per_end_per_ply_and_lay_cost_changes_choice() {
    let c = table(&[(&[1], 1000.0), (&[2], 2100.0)]);
    let opts = PlanOptions {
        end_allowance_mm: 100.0,
        lay_cost_m: 0.0,
        ..Default::default()
    };
    let s = optimizer::solve(&c, &[4], &[4], 2, &opts);
    assert_eq!(s.actions, vec![(1, 2)]);
    let order = simon_order(false);
    let p = assemble(&order, &opts, &["S".into()], &c, &[(1, 2)], true, vec![]);
    assert!((p.total_fabric_m - 4.6).abs() < 1e-9);
}

#[test]
fn impossible_table_reports_best_partial_and_budget_preserves_feasibility() {
    let c = table(&[(&[1, 0], 1000.0)]);
    let s = optimizer::solve(&c, &[3, 2], &[3, 2], 80, &PlanOptions::default());
    assert_eq!(totals(&c, &s.actions, 2).0, vec![3, 0]);
    let c = table(&[(&[1, 0], 1000.0), (&[0, 1], 1000.0), (&[1, 1], 1800.0)]);
    let s = optimizer::solve(
        &c,
        &[37, 113],
        &[38, 118],
        80,
        &PlanOptions {
            search_nodes: 1,
            ..Default::default()
        },
    );
    let (made, _) = totals(&c, &s.actions, 2);
    assert!(made[0] >= 37 && made[0] <= 38 && made[1] >= 113 && made[1] <= 118);
    assert!(!s.exhausted);
}

#[test]
fn small_tables_match_independent_exhaustive_dynamic_program() {
    // DP adds one ply at a time with max_plies=1, so its objective is exact.
    for lay_cost in [0.0, 0.7] {
        let c = table(&[
            (&[1, 0], 900.0),
            (&[0, 1], 1100.0),
            (&[1, 1], 1550.0),
            (&[2, 1], 2400.0),
        ]);
        let opts = PlanOptions {
            lay_cost_m: lay_cost,
            search_nodes: 100_000,
            ..Default::default()
        };
        for a in 1..=5 {
            for b in 1..=5 {
                let mut dp = vec![vec![f64::INFINITY; 7]; 7];
                dp[0][0] = 0.0;
                for x in 0..=a + 1 {
                    for y in 0..=b + 1 {
                        for row in &c {
                            let nx = x + row.ratio[0] as usize;
                            let ny = y + row.ratio[1] as usize;
                            if nx <= a + 1 && ny <= b + 1 {
                                dp[nx][ny] =
                                    dp[nx][ny].min(dp[x][y] + row.length / 1000.0 + lay_cost);
                            }
                        }
                    }
                }
                let expected = (a..=a + 1)
                    .flat_map(|x| (b..=b + 1).map(move |y| (x, y)))
                    .map(|(x, y)| dp[x][y])
                    .fold(f64::INFINITY, f64::min);
                let s = optimizer::solve(
                    &c,
                    &[a as u32, b as u32],
                    &[(a + 1) as u32, (b + 1) as u32],
                    1,
                    &opts,
                );
                let actual = s
                    .actions
                    .iter()
                    .map(|(i, p)| c[*i].length / 1000.0 * f64::from(*p) + lay_cost)
                    .sum::<f64>();
                assert!(
                    (actual - expected).abs() < 1e-8,
                    "{a},{b}: {actual} != {expected}"
                );
                assert!(s.exhausted);
            }
        }
    }
}

#[test]
fn bounded_search_keeps_every_feasible_single_ratio_incumbent() {
    let c = table(&[
        (&[1, 1], 2000.0),
        (&[3, 1], 3000.0),
        (&[1, 0], 1000.0),
        (&[0, 1], 5000.0),
    ]);
    let opts = PlanOptions {
        search_nodes: 1,
        ..legacy()
    };
    let s = optimizer::solve(&c, &[10, 10], &[10, 10], 2, &opts);
    let (made, length) = totals(&c, &s.actions, 2);
    assert_eq!(made, vec![10, 10]);
    assert!(length + opts.lay_cost_m * s.actions.len() as f64 <= 22.5);
}

fn simon_order(awkward: bool) -> CutOrder {
    let job: Job = serde_json::from_str(include_str!(
        "../../../testdata/open/freesewing/simon-ratio.job.json"
    ))
    .expect("MIT test fixture");
    CutOrder {
        format: CUT_ORDER_FORMAT.into(),
        name: if awkward {
            "Simon awkward"
        } else {
            "Simon 1200"
        }
        .into(),
        job,
        quantities: ["S", "M", "L", "XL"]
            .into_iter()
            .zip(if awkward {
                [37, 113, 96, 41]
            } else {
                [200, 400, 400, 200]
            })
            .map(|(s, q)| (s.into(), q))
            .collect(),
        max_plies: 80,
        max_garments_per_marker: 6,
        overcut_pct: if awkward { 5.0 } else { 0.0 },
    }
}

#[test]
fn examples_generate_ratios_and_reject_invalid_orders() {
    let mut order = simon_order(true);
    let opts = PlanOptions::default();
    validate_input(&order, &opts).expect("valid order");
    let sizes: Vec<_> = order.quantities.keys().cloned().collect();
    let (c, _) = generate(&order, &opts, &sizes, &[1000; 4]).expect("ratios");
    assert!(c.iter().all(|c| c.ratio.iter().sum::<u32>() <= 6));
    for i in 0..4 {
        assert!(
            c.iter()
                .any(|c| c.ratio[i] == 1 && c.ratio.iter().sum::<u32>() == 1)
        );
    }
    let unique: std::collections::BTreeSet<_> = c.iter().map(|c| c.ratio.clone()).collect();
    assert_eq!(unique.len(), c.len());
    order.quantities.insert("missing".into(), 1);
    assert!(validate_input(&order, &opts).is_err());
    order = simon_order(false);
    order.overcut_pct = f64::NAN;
    assert!(plan(&order, &opts).is_err());
}

#[test]
fn zero_order_and_partial_balance_are_explicit() -> Result<()> {
    let mut order = simon_order(false);
    order.quantities.values_mut().for_each(|q| *q = 0);
    let p = plan(&order, &PlanOptions::default())?;
    assert!(p.complete && p.lays.is_empty());
    assert_eq!(p.total_fabric_m, 0.0);
    order = simon_order(false);
    let c = table(&[(&[1], 1000.0)]);
    let p = assemble(
        &order,
        &PlanOptions::default(),
        &["S".into()],
        &c,
        &[(0, 80)],
        true,
        vec![],
    );
    assert!(!p.complete);
    assert_eq!(p.planned["S"], 80);
    assert_eq!(p.shortfall["S"], 120);
    assert_eq!(p.shortfall["M"], 400);
    Ok(())
}

#[test]
#[ignore = "real Simon nests; writes measurement artifacts under BETA_DATA_DIR"]
fn simon_real_plans() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("BETA_DATA_DIR")?).join("marker-bench/plan");
    std::fs::create_dir_all(&root)?;
    let baseline_started = Instant::now();
    let baseline_job = simon_order(false).job;
    let baseline = beta_marker_match::nest_with_rules(
        &baseline_job,
        &beta_marker_nest::NestOptions {
            time_limit_s: 0.3,
            workers: Some(2),
            seed: Some(42),
            ..Default::default()
        },
    )?;
    assert!(beta_marker_core::validate(&baseline_job, &baseline).ok);
    let baseline_runtime = baseline_started.elapsed().as_secs_f64();
    std::fs::write(
        root.join("naive.result.json"),
        serde_json::to_vec_pretty(&baseline)?,
    )?;
    for awkward in [false, true] {
        let order = simon_order(awkward);
        let opts = PlanOptions {
            time_per_marker_s: 0.3,
            max_refinements: 10,
            search_nodes: 5000,
            ..Default::default()
        };
        let p = plan(&order, &opts)?;
        assert!(p.complete, "{:?}", p.warnings);
        for lay in &p.lays {
            assert!(lay.plies <= 80 && lay.ratio.values().sum::<u32>() <= 6);
            let mut job = order.job.clone();
            job.order = Some(Order {
                sizes: lay.ratio.clone(),
            });
            assert!(beta_marker_core::validate(&job, lay.result.as_ref().expect("real marker")).ok);
        }
        for (s, n) in &p.planned {
            assert!(
                *n >= order.quantities[s]
                    && *n
                        <= (f64::from(order.quantities[s]) * (1.0 + order.overcut_pct / 100.0))
                            .floor() as u32
            );
        }
        let stem = if awkward {
            "simon-awkward"
        } else {
            "simon-1200"
        };
        let naive_ratio = BTreeMap::from([
            ("S".to_string(), 1u32),
            ("M".to_string(), 2),
            ("L".to_string(), 2),
            ("XL".to_string(), 1),
        ]);
        let naive_total_plies = order
            .quantities
            .iter()
            .map(|(s, q)| q.div_ceil(naive_ratio[s]))
            .max()
            .unwrap_or(0);
        let naive_planned: BTreeMap<_, _> = naive_ratio
            .iter()
            .map(|(s, n)| (s.clone(), n * naive_total_plies))
            .collect();
        let naive_valid = naive_planned.iter().all(|(s, n)| {
            *n <= (f64::from(order.quantities[s]) * (1.0 + order.overcut_pct / 100.0)).floor()
                as u32
        });
        let naive_fabric = baseline.length / 1000.0 * f64::from(naive_total_plies);
        let naive = serde_json::json!({"ratio":naive_ratio,"total_plies":naive_total_plies,"lays":naive_total_plies.div_ceil(order.max_plies),"planned":naive_planned,"within_overcut":naive_valid,"marker_length_mm":baseline.length,"efficiency":baseline.efficiency,"total_fabric_m":naive_fabric,"runtime_s":baseline_runtime});
        std::fs::write(
            root.join(format!("{stem}.naive.json")),
            serde_json::to_vec_pretty(&naive)?,
        )?;
        std::fs::write(
            root.join(format!("{stem}.cutorder.json")),
            serde_json::to_vec_pretty(&order)?,
        )?;
        std::fs::write(
            root.join(format!("{stem}.cutplan.json")),
            serde_json::to_vec_pretty(&p)?,
        )?;
        println!(
            "{stem}: {:.3} m, {} lays, {:.3} s; planned {:?}",
            p.total_fabric_m,
            p.lays.len(),
            p.runtime_s,
            p.planned
        );
        println!(
            "naive: {naive_fabric:.3}m; valid overcut: {naive_valid}; marker runtime {baseline_runtime:.3}s"
        );
        for (i, l) in p.lays.iter().enumerate() {
            println!(
                "{} {:?} x{} {:.3}m {:.2}% {:.3}m",
                i + 1,
                l.ratio,
                l.plies,
                l.marker_length_mm / 1000.0,
                l.efficiency * 100.0,
                l.fabric_m
            );
        }
    }
    Ok(())
}

#[test]
fn folded_lays_count_plies_as_layers_and_passes_as_lengths() {
    // One meaning of "ply": a fabric layer. A folded pass lays two plies.
    let mut order = simon_order(false);
    order.job.fabric.layout = beta_marker_core::Layout::Folded;
    order.max_plies = 41;
    assert_eq!(order.plies_per_pass(), 2);
    assert_eq!(
        order.max_passes(),
        20,
        "odd ply limits round down to whole passes"
    );
    let opts = PlanOptions {
        end_allowance_mm: 10.0,
        ..Default::default()
    };
    let c = table(&[(&[1], 1000.0)]);
    let p = assemble(&order, &opts, &["S".into()], &c, &[(0, 20)], true, vec![]);
    let lay = &p.lays[0];
    assert_eq!((lay.passes, lay.plies), (20, 40));
    assert_eq!(p.planned["S"], 20, "garments are ratio x passes");
    assert!(
        (lay.fabric_m - 20.4).abs() < 1e-9,
        "fabric is length x passes"
    );
    // A v1 order counted passes in max_plies; it keeps that meaning.
    order.format = CUT_ORDER_FORMAT_V1.into();
    assert_eq!(order.max_passes(), 41);
    // Folded fabric cannot make a lay of one ply.
    order.format = CUT_ORDER_FORMAT.into();
    order.max_plies = 1;
    let error = validate_input(&order, &opts).expect_err("one ply on folded fabric");
    assert!(error.to_string().contains("two plies"));
    // Open fabric: plies and passes are the same number.
    order.job.fabric.layout = beta_marker_core::Layout::Open;
    assert_eq!(order.max_passes(), 1);
}

#[test]
fn v1_plan_lays_read_their_plies_as_passes() {
    let v1 = r#"{"ratio":{"M":2},"plies":12,"marker_length_mm":1000.0,"efficiency":0.8,"fabric_m":12.0}"#;
    let lay: Lay = serde_json::from_str(v1).expect("v1 lay");
    assert_eq!((lay.plies, lay.passes), (12, 12));
    let v2 = r#"{"ratio":{"M":2},"plies":24,"passes":12,"marker_length_mm":1000.0,"efficiency":0.8,"fabric_m":12.0}"#;
    let lay: Lay = serde_json::from_str(v2).expect("v2 lay");
    assert_eq!((lay.plies, lay.passes), (24, 12));
    let round_trip: Lay = serde_json::from_str(&serde_json::to_string(&lay).unwrap()).unwrap();
    assert_eq!((round_trip.plies, round_trip.passes), (24, 12));
}

// fix13a (C13-08): fewer tiny lays and no new marker for a tiny saving.
#[test]
fn c13_08_passes_are_split_evenly_and_lays_respect_the_fewest_passes() {
    let c = table(&[(&[1], 1000.0)]);
    let opts = PlanOptions::default();
    assert_eq!(opts.min_passes_per_lay, defaults::MIN_PASSES_PER_LAY);
    // 103 garments, at most 50 passes a lay: 35 + 34 + 34, never 50 + 50 + 3.
    let s = optimizer::solve(&c, &[103], &[103], 50, &opts);
    let mut passes: Vec<u32> = s.actions.iter().map(|(_, p)| *p).collect();
    passes.sort_unstable();
    assert_eq!(passes, vec![34, 34, 35]);
    // Without the rule (min 1) the old split is still possible.
    let old = PlanOptions {
        min_passes_per_lay: 1,
        ..PlanOptions::default()
    };
    let s = optimizer::solve(&c, &[103], &[103], 50, &old);
    assert_eq!(totals(&c, &s.actions, 1).0, vec![103]);
}

#[test]
fn c13_08_a_new_marker_that_saves_too_little_is_left_out() {
    // S 5, M 4 with up to one extra M allowed. "S1 M1" ×4 + a new "S1" ×1 saves 0.9 m
    // against "S1 M1" ×5 (one M over), but needs one more marker and one more lay.
    let c = table(&[(&[1, 1], 2000.0), (&[1, 0], 900.0)]);
    let opts = PlanOptions {
        lay_cost_m: 0.2,
        search_nodes: 100_000,
        ..PlanOptions::default()
    };
    let plain = optimizer::solve(&c, &[5, 4], &[5, 5], 50, &opts);
    assert!(
        plain.actions.iter().any(|(i, _)| *i == 1),
        "{:?}",
        plain.actions
    );
    let mut warnings = vec![];
    let kept = optimizer::drop_small_markers(
        &c,
        &[5, 4],
        &[5, 5],
        50,
        &opts,
        plain,
        |i| format!("{:?}", c[i].ratio),
        &mut warnings,
    );
    assert_eq!(kept.actions, vec![(0, 5)]);
    assert!(warnings[0].contains("was not made"), "{warnings:?}");
    // An approved marker is never left out, and a saving above the limit keeps the marker.
    let mut approved = c.clone();
    approved[1].approved = true;
    let plain = optimizer::solve(&approved, &[5, 4], &[5, 5], 50, &opts);
    let kept = optimizer::drop_small_markers(
        &approved,
        &[5, 4],
        &[5, 5],
        50,
        &opts,
        plain,
        |_| String::new(),
        &mut vec![],
    );
    assert!(kept.actions.iter().any(|(i, _)| *i == 1));
    let generous = PlanOptions {
        marker_saving_m: 0.5,
        marker_saving_pct: 0.0,
        ..opts.clone()
    };
    let plain = optimizer::solve(&c, &[5, 4], &[5, 5], 50, &generous);
    let kept = optimizer::drop_small_markers(
        &c,
        &[5, 4],
        &[5, 5],
        50,
        &generous,
        plain,
        |_| String::new(),
        &mut vec![],
    );
    assert!(kept.actions.iter().any(|(i, _)| *i == 1));
}

#[test]
fn c13_08_the_app_shows_the_same_defaults_the_engine_uses() {
    // The browser form reads apps/web/src/plan-defaults.ts; the CLI reads `defaults`.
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
    let d = PlanOptions::default();
    assert_eq!(value("END_ALLOWANCE_MM"), d.end_allowance_mm);
    // "Plan all colours" in the job database uses the same end allowance.
    let jobdb = include_str!("../../beta-marker-jobdb/src/stock.rs");
    assert!(jobdb.contains(&format!(
        "pub const END_ALLOWANCE_MM: f64 = {:.1};",
        d.end_allowance_mm
    )));
    assert_eq!(value("LAY_COST_M"), d.lay_cost_m);
    assert_eq!(value("MIN_PASSES_PER_LAY"), f64::from(d.min_passes_per_lay));
    assert_eq!(value("MARKER_SAVING_M"), d.marker_saving_m);
    assert_eq!(value("MARKER_SAVING_PCT"), d.marker_saving_pct);
}

/// fix14a (C14-49): a small last lay of one marker is split evenly when the fewest-passes rule
/// asks for it; the passes (garments and fabric) stay the same and there are never more lays.
#[test]
fn c14_49_lays_of_one_marker_are_split_evenly_not_60_60_2() {
    let split = optimizer::even_passes(vec![(0, 60), (1, 10), (0, 60), (0, 2)], 60, 3);
    let zero: Vec<u32> = split
        .iter()
        .filter(|(i, _)| *i == 0)
        .map(|(_, p)| *p)
        .collect();
    assert_eq!(zero, vec![41, 41, 40]);
    assert!(split.contains(&(1, 10)));
    // Already fine, or no rule: unchanged (same order).
    let fine = vec![(0, 40), (1, 2), (0, 40)];
    assert_eq!(optimizer::even_passes(fine.clone(), 60, 1), fine);
    assert_eq!(
        optimizer::even_passes(vec![(0, 40), (0, 40)], 60, 3),
        vec![(0, 40), (0, 40)]
    );
    // A marker cut only 2 passes in total keeps its 2 passes (an exact cut needs them).
    assert_eq!(optimizer::even_passes(vec![(2, 2)], 60, 3), vec![(2, 2)]);
}

/// fix14a (C14-43): planner notes in plain words.
#[test]
fn c14_43_planner_notes_are_plain_words() {
    let mut r = std::collections::BTreeMap::new();
    r.insert("XL".to_string(), 1_u32);
    r.insert("S".to_string(), 2_u32);
    assert_eq!(super::ratio_words(&r), "S 2, XL 1");
    assert!(!super::SEARCH_LIMIT_NOTE.contains("optimality"));
}

/// fix16c (C16-03): on striped fabric every pass of a cut plan takes whole stripe repeats, as the lay sheet and the
/// floor do, so the plan's fabric total includes the alignment.
#[test]
fn c16_03_striped_plan_counts_whole_repeats_per_pass() -> Result<()> {
    let mut order = simon_order(false);
    order.job.fabric.repeat = Some(beta_marker_core::Repeat {
        period_x: Some(25.0),
        ..Default::default()
    });
    // The planner takes the repeat from the order's fabric.
    let mut zero = order.clone();
    zero.quantities.values_mut().for_each(|q| *q = 0);
    assert_eq!(
        plan(&zero, &PlanOptions::default())?
            .options
            .stripe_repeat_mm,
        Some(25.0)
    );
    // 1013 mm + 2 x 20 mm = 1053 mm becomes 43 repeats = 1075 mm per pass.
    let opts = PlanOptions {
        end_allowance_mm: 20.0,
        stripe_repeat_mm: Some(25.0),
        ..PlanOptions::default()
    };
    assert!((opts.pass_mm(1013.0) - 1075.0).abs() < 1e-9);
    assert!(
        (opts.pass_mm(1010.0) - 1050.0).abs() < 1e-9,
        "a whole number of repeats stays as it is"
    );
    let plain = PlanOptions {
        stripe_repeat_mm: None,
        ..opts.clone()
    };
    assert!((plain.pass_mm(1013.0) - 1053.0).abs() < 1e-9);
    order.quantities = [("S".to_string(), 10u32)].into_iter().collect();
    let c = table(&[(&[1], 1013.0)]);
    let p = assemble(
        &order,
        &opts,
        &["S".to_string()],
        &c,
        &[(0, 10)],
        true,
        vec![],
    );
    assert_eq!(p.lays.len(), 1);
    assert!(
        (p.lays[0].fabric_m - 10.75).abs() < 1e-9,
        "{}",
        p.lays[0].fabric_m
    );
    assert!((p.total_fabric_m - 10.75).abs() < 1e-9);
    Ok(())
}
