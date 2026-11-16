use crate::*;
use serde_json::json;
fn sample() -> Project {
    sample::factory().unwrap()
}
#[test]
fn quantity_commands_preserve_other_cells_and_use_order_write_permissions() {
    let p = sample();
    let Entity::Order { quantities, .. } = &p.records["order0"].entity else {
        unreachable!()
    };
    let a = quantities[0].clone();
    let b = quantities[1].clone();
    let now = p.records.values().map(|r| r.updated_at).max().unwrap() + 1;
    let command = |q: &Quantity, quantity| Command::SetOrderQuantity {
        order_id: "order0".into(),
        colour: q.colour.clone(),
        size: q.size.clone(),
        quantity,
    };
    let original_revision = p.revision;
    let p = execute(Request {
        project: p,
        command: command(&a, a.quantity + 1),
        user: "qa9".into(),
        now,
    })
    .unwrap()
    .project;
    let p = execute(Request {
        project: p,
        command: command(&b, b.quantity + 1),
        user: "qa9".into(),
        now,
    })
    .unwrap()
    .project;
    let Entity::Order { quantities, .. } = &p.records["order0"].entity else {
        unreachable!()
    };
    assert_eq!(quantities[0].quantity, a.quantity + 1);
    assert_eq!(quantities[1].quantity, b.quantity + 1);
    assert_eq!(p.revision, original_revision + 2);
    let reverted = execute(Request {
        project: p.clone(),
        command: command(&a, a.quantity),
        user: "qa9".into(),
        now,
    })
    .unwrap()
    .project;
    let Entity::Order { quantities, .. } = &reverted.records["order0"].entity else {
        unreachable!()
    };
    assert_eq!(quantities[0].quantity, a.quantity);
    assert_eq!(quantities[1].quantity, b.quantity + 1);
    assert!(
        execute(Request {
            project: p,
            command: Command::SetOrderQuantity {
                order_id: "order0".into(),
                colour: "missing".into(),
                size: a.size.clone(),
                quantity: 1
            },
            user: "qa9".into(),
            now
        })
        .is_err()
    );
    for role in [
        server::Role::Admin,
        server::Role::Pattern,
        server::Role::Marker,
        server::Role::Cutting,
        server::Role::Store,
        server::Role::Viewer,
    ] {
        let allowed = matches!(role, server::Role::Admin);
        let user = server::LocalUser {
            name: "qa9".into(),
            role,
        };
        assert_eq!(
            server::authorize(&user, &command(&a, a.quantity)).is_ok(),
            allowed
        );
        assert!(server::authorize(&user, &Command::Overview { date: None }).is_ok());
    }
}
#[test]
fn quantity_command_is_journaled_as_a_write() {
    let path = std::env::temp_dir().join(format!(
        "beta-qa9-cells-{}-{}.betajob",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let p = sample();
    let now = p.records.values().map(|r| r.updated_at).max().unwrap() + 1;
    let p = server::request(
        &path,
        Request {
            project: Project::default(),
            command: Command::OpenProject {
                json: String::from_utf8(save(&p).unwrap()).unwrap(),
            },
            user: "qa9".into(),
            now,
        },
    )
    .unwrap()
    .project;
    let Entity::Order { quantities, .. } = &p.records["order0"].entity else {
        unreachable!()
    };
    let a = quantities[0].clone();
    let req = Request {
        project: p,
        command: Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: a.colour.clone(),
            size: a.size.clone(),
            quantity: a.quantity + 1,
        },
        user: "qa9".into(),
        now,
    };
    let response = server::request(&path, req.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(server::load(&path).unwrap()).unwrap(),
        serde_json::to_value(response.project).unwrap()
    );
    assert!(server::request(&path, req).is_err());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn overview_matches_order_queries_and_keeps_the_project_unchanged() {
    let p = sample();
    let before = serde_json::to_value(&p).unwrap();
    let reply = execute(Request {
        project: p.clone(),
        command: Command::Overview { date: None },
        user: "qa9".into(),
        now: p.records.values().map(|r| r.updated_at).max().unwrap() + 1,
    })
    .unwrap();
    assert_eq!(serde_json::to_value(reply.project).unwrap(), before);
    assert_eq!(reply.data["totals"], totals(&p, None).unwrap());
    let mut orders = 0;
    let mut expected_ordered = 0_u64;
    for r in p.records.values() {
        if let Entity::Order { quantities, .. } = &r.entity {
            orders += 1;
            expected_ordered += quantities
                .iter()
                .map(|q| u64::from(q.quantity))
                .sum::<u64>();
            assert_eq!(
                reply.data["orders"][&r.id]["rows"],
                progress(&p, &r.id).unwrap()
            );
            assert_eq!(
                reply.data["orders"][&r.id]["totals"],
                totals(&p, Some(&r.id)).unwrap()
            );
        }
    }
    assert_eq!(reply.data["orders"].as_object().unwrap().len(), orders);
    assert_eq!(
        reply.data["totals"]["ordered"].as_u64().unwrap(),
        expected_ordered
    );
    let mut bad = p;
    bad.records.remove("tee");
    assert!(
        execute(Request {
            project: bad,
            command: Command::Overview { date: None },
            user: "qa9".into(),
            now: 0
        })
        .is_err()
    );
}
#[test]
fn sample_consistent_small_deterministic() {
    let p = sample();
    assert_eq!(save(&p).unwrap(), save(&sample()).unwrap());
    assert!(save(&p).unwrap().len() < 1_000_000);
    assert_eq!(
        p.records
            .values()
            .filter(|r| matches!(r.entity, Entity::Roll { .. })
                && !p.stock.remnants.contains_key(&r.id))
            .count(),
        // 30 roll-ledger rolls plus the three PO-24117 rib rolls (int11).
        33
    );
    // stock10: four returned ends, one of them held until checked.
    assert_eq!(p.stock.remnants.len(), 4);
    let a = progress(&p, "order0").unwrap();
    let total = |key: &str| {
        a.as_array()
            .unwrap()
            .iter()
            .map(|v| v[key].as_u64().unwrap())
            .sum::<u64>()
    };
    assert_eq!(total("ordered"), 1800);
    assert_eq!(total("planned"), 1800);
    assert_eq!(total("cut"), 600);
    assert_eq!(total("issued"), 300);
}
#[test]
fn schema_migration_and_future_rejection() {
    let mut v = serde_json::to_value(sample()).unwrap();
    v["schema_version"] = json!(0);
    v.as_object_mut().unwrap().remove("revision");
    assert_eq!(
        open(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .schema_version,
        1
    );
    v["schema_version"] = json!(99);
    assert!(open(&serde_json::to_vec(&v).unwrap()).is_err());
}
#[test]
fn no_orphans() {
    let mut p = sample();
    p.records.remove("tee");
    assert!(validate(&p).is_err());
}
#[test]
fn approval_blocks_cut() {
    let mut p = sample();
    p.records.get_mut("marker0").unwrap().status = "draft".into();
    assert!(validate(&p).is_err());
}
#[test]
fn reject_overallocated_roll() {
    let mut p = sample();
    if let Entity::Roll { roll, .. } = &mut p.records.get_mut("RF-26-001").unwrap().entity {
        roll.measured_length_m = 1.;
    }
    assert!(validate(&p).is_err());
}
#[test]
fn bundle_limit() {
    let mut p = sample();
    if let Entity::Bundle { quantity, .. } = &mut p.records.get_mut("bundle-0-S-0").unwrap().entity
    {
        *quantity = 61;
    }
    assert!(validate(&p).is_err());
}
#[test]
fn floor_limit() {
    let mut p = sample();
    if let Entity::FloorRecord { quantity, .. } =
        &mut p.records.get_mut("issue-bundle-0-S-0").unwrap().entity
    {
        *quantity = 21;
    }
    assert!(validate(&p).is_err());
}
#[test]
fn cut_locked_and_backward_rejected() {
    let p = sample();
    let r = p.records["L-002"].clone();
    let req = Request {
        project: p.clone(),
        command: Command::Put {
            by: String::new(),
            reason: String::new(),
            id: r.id,
            status: "planned".into(),
            entity: r.entity,
        },
        user: "local".into(),
        now: r.updated_at,
    };
    assert!(execute(req).is_err());
    assert!(validate(&p).is_ok());
}
#[test]
fn search_filters() {
    let p = sample();
    assert_eq!(
        search(
            &p,
            &Filter {
                kind: Some("marker".into()),
                status: Some("draft".into()),
                ..Default::default()
            }
        )
        .len(),
        2
    );
    assert!(
        search(
            &p,
            &Filter {
                updated_from: Some(u64::MAX),
                ..Default::default()
            }
        )
        .is_empty()
    );
}
#[test]
fn legacy_roundtrip_style_and_rolls() {
    let p = sample();
    if let Entity::Style { style_file, .. } = &p.records["tee"].entity {
        let r = import::style("copy", &serde_json::to_vec(style_file).unwrap()).unwrap();
        assert_eq!(r.entity.kind(), "style");
    }
    let reg = beta_marker_roll::demo_register();
    assert_eq!(
        import::rolls(&serde_json::to_vec(&reg).unwrap(), "jersey", "Navy")
            .unwrap()
            .len(),
        40
    );
}
#[test]
fn order_templates_parse() {
    for format in ["csv", "xlsx"] {
        let bytes = import::template(format).unwrap();
        let preview = import::preview(&bytes, format, &Default::default()).unwrap();
        assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    }
}
#[test]
fn folded_quantities_count_passes() {
    let mut p = sample();
    if let Entity::Order { fabric_groups, .. } = &mut p.records.get_mut("order0").unwrap().entity {
        fabric_groups[0].lay_type = LayType::Folded;
    }
    if let Entity::MarkerOrder { lay_type, .. } = &mut p.records.get_mut("mo0").unwrap().entity {
        *lay_type = LayType::Folded;
    }
    // Remove bundles before changing the physical production model.
    p.records
        .retain(|_, r| !matches!(r.entity, Entity::Bundle { .. } | Entity::FloorRecord { .. }));
    // A folded production lay must have a genuinely valid folded marker, not
    // the sample's open layout with only its ledger label changed.
    if let Entity::Marker {
        result,
        length_m,
        efficiency,
        ..
    } = &mut p.records.get_mut("marker0").unwrap().entity
    {
        use beta_marker_core::{Layout, Piece, Placement, RotationRule};
        let mut job: beta_marker_core::Job = serde_json::from_value(result["job"].clone()).unwrap();
        let mut layout: beta_marker_core::MarkerResult =
            serde_json::from_value(result["result"].clone()).unwrap();
        job.fabric.layout = Layout::Folded;
        job.fabric.allow_flip = true;
        job.pieces = ["S", "M", "L", "XL", "XXL"]
            .iter()
            .map(|size| Piece {
                id: format!("panel-{size}"),
                name: "Paired panel".into(),
                size: Some((*size).into()),
                outline: vec![[0., 0.], [100., 0.], [100., 100.], [0., 100.]],
                quantity: 2,
                rotation: RotationRule::Flip180,
                ..Default::default()
            })
            .collect();
        let bundles = beta_marker_core::rules::bundle_sizes(&job);
        layout.placements = job
            .pieces
            .iter()
            .enumerate()
            .map(|(i, p)| Placement {
                piece_id: p.id.clone(),
                translate: [5. + i as f64 * 110., 5.],
                bundle: bundles.iter().position(|s| s == &p.size).map(|i| i as u32),
                ..Default::default()
            })
            .collect();
        let m = beta_marker_core::metrics::compute_metrics(&job, &layout.placements);
        layout.length = m.length;
        layout.piece_area = m.piece_area;
        layout.efficiency = m.efficiency;
        layout.useful_piece_area = m.useful_piece_area;
        layout.useful_yield = m.useful_yield;
        layout.surplus_copies = m.surplus_copies;
        assert!(beta_marker_core::validate(&job, &layout).ok);
        *length_m = layout.length / 1000.;
        *efficiency = layout.efficiency;
        *result = json!({"job":job,"result":layout});
    }
    // This count-only fixture replaces the original body layout with a paired panel.
    // Keep the marker order's kit consistent with that replacement.
    if let Entity::MarkerOrder { rules, .. } = &mut p.records.get_mut("mo0").unwrap().entity {
        rules["beta_required_kit"] =
            json!({"pieces":[{"id":"panel","material":"shell","quantity":2,"mirror_quantity":0}]});
    }
    validate(&p).unwrap();
    let a = progress(&p, "order0").unwrap();
    assert_eq!(
        a.as_array()
            .unwrap()
            .iter()
            .map(|v| v["cut"].as_u64().unwrap())
            .sum::<u64>(),
        300
    );
}

#[test]
fn role_matrix() {
    use server::*;
    for (role, write) in [
        (Role::Admin, true),
        (Role::Viewer, false),
        (Role::Store, false),
        (Role::Pattern, true),
        (Role::Marker, false),
        (Role::Cutting, false),
    ] {
        let user = LocalUser {
            name: "operator".into(),
            role,
        };
        let e = sample().records["tee"].entity.clone();
        assert_eq!(
            authorize(
                &user,
                &Command::Put {
                    by: String::new(),
                    reason: String::new(),
                    id: "tee".into(),
                    status: "active".into(),
                    entity: e
                }
            )
            .is_ok(),
            write
        );
        assert!(authorize(&user, &Command::Validate).is_ok());
    }
}
#[test]
fn server_recovers_journal_and_rejects_stale_revision() {
    let path = std::env::temp_dir().join(format!("beta-jobdb-{}.betajob", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let req = Request {
        project: Project::default(),
        command: Command::OpenSample,
        user: "local".into(),
        now: 1793059200000,
    };
    let response = server::request(&path, req.clone()).unwrap();
    assert_eq!(response.project.revision, 1);
    assert!(server::request(&path, req).is_err());
    let mut journal = path.as_os_str().to_owned();
    journal.push(".journal");
    std::fs::write(&journal, save(&response.project).unwrap()).unwrap();
    std::fs::write(&path, b"broken snapshot").unwrap();
    assert_eq!(server::load(&path).unwrap().revision, 1);
    std::fs::remove_file(&journal).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn open_project_is_atomic_and_keeps_revision_monotonic() {
    let p = sample();
    let before = save(&p).unwrap();
    let req = Request {
        project: p.clone(),
        command: Command::OpenProject {
            json: "corrupt".into(),
        },
        user: "local".into(),
        now: 1793059200000,
    };
    assert!(execute(req).is_err());
    assert_eq!(before, save(&p).unwrap());
    let response = execute(Request {
        project: p,
        command: Command::OpenProject {
            json: String::from_utf8(before).unwrap(),
        },
        user: "local".into(),
        now: 1793059200000,
    })
    .unwrap();
    assert_eq!(response.project.revision, 1);
    assert_eq!(
        response.project.audit.last().unwrap().action,
        "open_project"
    );
}
#[test]
fn user_tokens_are_checked_and_names_are_unique() {
    let path = std::env::temp_dir().join(format!("beta-jobdb-users-{}.json", std::process::id()));
    let token = "test-only-not-a-real-secret-0000000000000000";
    std::fs::write(
        &path,
        serde_json::to_vec(&json!({"users":[{"name":"reader","role":"viewer","token":token}]}))
            .unwrap(),
    )
    .unwrap();
    assert!(matches!(
        server::authenticate(&path, token).unwrap().role,
        server::Role::Viewer
    ));
    assert!(server::authenticate(&path, "wrong").is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn component_fabric_does_not_count_garments_twice() {
    let mut p = sample();
    let ratio = [("S".into(), 1)].into_iter().collect();
    for r in [
        sample::record(
            "rib-mo",
            "draft",
            Entity::MarkerOrder {
                order_id: "order0".into(),
                fabric_group_id: "rib0".into(),
                size_ratio: ratio,
                width_mm: 720.,
                lay_type: LayType::Open,
                rules: json!({}),
                quality_preset: "balanced".into(),
            },
        ),
        sample::record(
            "rib-marker",
            "draft",
            Entity::Marker {
                name: "Rib".into(),
                marker_order_id: "rib-mo".into(),
                result: json!(null),
                length_m: 1.,
                efficiency: 0.5,
                version: 1,
            },
        ),
        sample::record(
            "rib-lay",
            "planned",
            Entity::Lay {
                cut_plan_id: "plan0".into(),
                marker_id: "rib-marker".into(),
                plies: 20,
                colour: "Navy".into(),
                assigned_rolls: vec![],
            },
        ),
    ] {
        p.records.insert(r.id.clone(), r);
    }
    validate(&p).unwrap();
    let rows = progress(&p, "order0").unwrap();
    assert_eq!(
        rows.as_array()
            .unwrap()
            .iter()
            .map(|r| r["planned"].as_u64().unwrap())
            .sum::<u64>(),
        1800
    );
}
#[test]
fn archive_preserves_completed_lay_links() {
    let mut p = sample();
    p.records.remove("L-003");
    p.records.remove("L-004");
    p.records.get_mut("marker0").unwrap().status = "archived".into();
    validate(&p).unwrap();
}
#[test]
fn imports_stamp_operator_time_and_audit() {
    let p = sample();
    let mut copy = p.records["tee"].clone();
    copy.id = "imported-style".into();
    let next = import::records(&p, vec![copy], "pattern-master", 1793318400000).unwrap();
    assert_eq!(next.records["imported-style"].created_at, 1793318400000);
    assert_eq!(next.records["imported-style"].user, "pattern-master");
    assert_eq!(next.audit.last().unwrap().action, "import:imported-style");
}

#[test]
fn folded_and_tube_are_not_interchangeable() {
    let mut p = sample();
    if let Entity::Order { fabric_groups, .. } = &mut p.records.get_mut("order0").unwrap().entity {
        let mut tube = fabric_groups[1].clone();
        tube.id = "test-tube".into();
        tube.width_mm = 900.;
        tube.lay_type = LayType::Tube;
        fabric_groups.push(tube);
    }
    let r = sample::record(
        "wrong-mode",
        "draft",
        Entity::MarkerOrder {
            order_id: "order0".into(),
            fabric_group_id: "test-tube".into(),
            size_ratio: [("S".into(), 1)].into_iter().collect(),
            width_mm: 900.,
            lay_type: LayType::Folded,
            rules: json!({}),
            quality_preset: "balanced".into(),
        },
    );
    p.records.insert(r.id.clone(), r);
    assert!(
        validate(&p)
            .unwrap_err()
            .to_string()
            .contains("lay differs")
    );
}

#[test]
fn unavailable_stock_blocks_new_lays_without_breaking_cut_history() {
    for status in ["consumed", "quarantined"] {
        let mut p = sample();
        p.records.get_mut("RF-26-001").unwrap().status = status.into();
        validate(&p).unwrap();
        let length = if let Entity::Marker { length_m, .. } = &p.records["marker0"].entity {
            *length_m
        } else {
            unreachable!()
        };
        let r = sample::record(
            "future-lay",
            "planned",
            Entity::Lay {
                cut_plan_id: "plan0".into(),
                marker_id: "marker0".into(),
                plies: 1,
                colour: "Navy".into(),
                assigned_rolls: vec![RollUse {
                    roll_id: "RF-26-001".into(),
                    length_m: length,
                }],
            },
        );
        p.records.insert(r.id.clone(), r);
        assert!(
            validate(&p)
                .unwrap_err()
                .to_string()
                .contains("unavailable")
        );
    }
}

#[test]
fn order_and_factory_totals_are_calculated_in_rust() {
    let p = sample();
    assert_eq!(
        engine::totals(&p, Some("order0")).unwrap(),
        // PO-24117 has rib lays for every colour (int11); PO-24118 has none (C11-07).
        // int13 (C13-31): one order's totals also give its production stage.
        // fix15a (C15-06): percentages of the order from per-cell counts; fix16c (C16-36): rounded to 0.1 %
        // (300 of 1,800 is 16.7 %), a gap never shown as 100 %.
        json!({"ordered":1800,"planned":1800,"planned_complete":1800,"spread":600,"cut":600,"issued":300,"stage":"cutting",
            "percent":{"planned":100.0,"planned_complete":100.0,"spread":33.3,"cut":33.3,"issued":16.7}})
    );
    assert_eq!(
        engine::totals(&p, None).unwrap(),
        json!({"ordered":3600,"planned":3600,"planned_complete":1800,"spread":1200,"cut":1200,"issued":600,
            "percent":{"planned":100.0,"planned_complete":50.0,"spread":33.3,"cut":33.3,"issued":16.7}})
    );
    assert!(engine::totals(&p, Some("missing")).is_err());
}

fn query(project: Project, command: Command) -> Response {
    execute(Request {
        project,
        command,
        user: "local".into(),
        now: 1793404800000,
    })
    .unwrap()
}
#[test]
fn open_totals_and_statuses_are_rust_rules() {
    let mut p = sample();
    p.records.get_mut("order1").unwrap().status = "complete".into();
    let data = query(
        p.clone(),
        Command::Totals {
            order_id: None,
            open_only: true,
        },
    )
    .data;
    assert_eq!(data["ordered"], 1800);
    assert_eq!(
        query(
            p.clone(),
            Command::Totals {
                order_id: None,
                open_only: false
            }
        )
        .data["ordered"],
        3600
    );
    assert_eq!(
        query(
            p,
            Command::Statuses {
                kind: "order".into()
            }
        )
        .data,
        // fix14a (C14-04): "cancelled" is set only by cancel_order.
        json!([
            "draft",
            "confirmed",
            "in_production",
            "complete",
            "archived",
            "cancelled"
        ])
    );
    assert!(engine::statuses("unknown").is_err());
}
#[test]
fn marker_versions_span_ratios_for_the_same_name_and_fabric() {
    let mut p = sample();
    let Entity::Marker { name, .. } = &p.records["marker0"].entity else {
        unreachable!()
    };
    let name = name.clone();
    let mut copy = p.records["marker0"].clone();
    copy.id = "version2".into();
    copy.status = "draft".into();
    if let Entity::Marker { version, .. } = &mut copy.entity {
        *version = 7;
    }
    p.records.insert(copy.id.clone(), copy);
    assert_eq!(
        query(
            p,
            Command::NextVersion {
                order_id: "order0".into(),
                fabric_group_id: "jersey".into(),
                name
            }
        )
        .data,
        8
    );
}
#[test]
fn approval_checks_geometry_and_saved_measurements() {
    let p = sample();
    for fault in ["missing", "overlap", "defect", "measurements", "ratio"] {
        let mut entity = p.records["marker0"].entity.clone();
        if let Entity::Marker {
            result, length_m, ..
        } = &mut entity
        {
            match fault {
                "missing" => {
                    result["result"]["placements"].as_array_mut().unwrap().pop();
                }
                "overlap" => {
                    let job: beta_marker_core::Job =
                        serde_json::from_value(result["job"].clone()).unwrap();
                    let mut layout: beta_marker_core::MarkerResult =
                        serde_json::from_value(result["result"].clone()).unwrap();
                    let bounds = |pl: &beta_marker_core::Placement| {
                        let piece = job.pieces.iter().find(|p| p.id == pl.piece_id).unwrap();
                        beta_marker_core::geometry::bbox(&beta_marker_core::rules::placed_outline(
                            piece, pl,
                        ))
                        .unwrap()
                    };
                    let a = bounds(&layout.placements[0]);
                    let b = bounds(&layout.placements[1]);
                    layout.placements[1].translate[0] += (a[0] + a[2] - b[0] - b[2]) / 2.;
                    layout.placements[1].translate[1] += (a[1] + a[3] - b[1] - b[3]) / 2.;
                    assert!(
                        beta_marker_core::validate(&job, &layout)
                            .errors
                            .iter()
                            .any(|e| e.code == "overlap")
                    );
                    result["result"] = serde_json::to_value(layout).unwrap();
                }
                "defect" => {
                    result["job"]["fabric"]["defects"] =
                        json!([{"id":"hole","polygon":[[0,0],[10000,0],[10000,1750],[0,1750]]}])
                }
                "measurements" => *length_m += 1.,
                _ => result["job"]["order"]["sizes"]["S"] = json!(9),
            }
        }
        let err = execute(Request {
            project: p.clone(),
            command: Command::Put {
                by: String::new(),
                reason: String::new(),
                id: "bad-marker".into(),
                status: "approved".into(),
                entity,
            },
            user: "local".into(),
            now: 1793404800000,
        })
        .unwrap_err();
        assert!(
            err.to_string().contains("Cannot approve marker"),
            "{fault}: {err}"
        );
    }
    let entity = p.records["marker0"].entity.clone();
    query(
        p,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "checked-copy".into(),
            status: "approved".into(),
            entity,
        },
    );
}

#[test]
fn alerts_use_delivery_dates_and_measured_short_rolls() {
    let data = query(
        sample(),
        Command::Alerts {
            date: "2026-10-30".into(),
        },
    )
    .data;
    let rows = data.as_array().unwrap();
    assert!(rows.iter().any(|r| r["orderId"] == "order0"));
    assert!(
        rows.iter()
            .any(|r| r["text"].as_str().unwrap().contains("short roll"))
    );
    assert!(engine::alerts(&sample(), "2026-02-30").is_err());
}

#[test]
fn sample_markers_are_checked_nested_production_layouts() {
    let p = sample();
    for id in ["marker0", "marker1", "marker2", "marker3"] {
        let Entity::Marker {
            result, efficiency, ..
        } = &p.records[id].entity
        else {
            unreachable!()
        };
        assert!(*efficiency >= 0.78, "{id}: {efficiency}");
        assert!(result["result"]["runtime_s"].as_f64().unwrap() > 0.);
        let job = serde_json::from_value(result["job"].clone()).unwrap();
        let result = serde_json::from_value(result["result"].clone()).unwrap();
        assert!(beta_marker_core::validate(&job, &result).ok);
    }
    for r in p.records.values() {
        if let Entity::Lay {
            assigned_rolls,
            marker_id,
            plies,
            ..
        } = &r.entity
        {
            let Entity::Marker { length_m, .. } = &p.records[marker_id].entity else {
                unreachable!()
            };
            assert!(
                (assigned_rolls.iter().map(|r| r.length_m).sum::<f64>()
                    - length_m * f64::from(*plies))
                .abs()
                    < 1e-6
            );
        }
    }
}

fn production_fixture() -> (
    Project,
    beta_marker_core::Job,
    beta_marker_core::MarkerResult,
) {
    let mut p = sample();
    p.records
        .retain(|_, r| !["lay", "bundle", "floor_record", "cut_plan"].contains(&r.entity.kind()));
    let Entity::Marker { result, .. } = &p.records["marker0"].entity else {
        unreachable!()
    };
    let job = serde_json::from_value(result["job"].clone()).unwrap();
    let layout = serde_json::from_value(result["result"].clone()).unwrap();
    (p, job, layout)
}
fn production_plan_command(
    job: &beta_marker_core::Job,
    layout: &beta_marker_core::MarkerResult,
) -> Command {
    Command::SaveProductionPlan {
        id: "production-plan".into(),
        order_id: "order0".into(),
        fabric_group_id: "jersey".into(),
        colour: "Navy".into(),
        job: job.clone(),
        plan: json!({"format":"beta-marker.cutplan/v2","order_name":"Production","planned":{},"lays":[{"ratio":job.order.as_ref().unwrap().sizes,"plies":2,"result":layout}]}),
        keep_reason: String::new(),
    }
}
#[test]
fn production_plan_is_atomic_checked_and_replay_safe() {
    let (p, job, layout) = production_fixture();
    let Entity::Order {
        fabric_groups,
        quantities,
        ..
    } = &p.records["order0"].entity
    else {
        unreachable!()
    };
    let group = fabric_groups[0].id.clone();
    let colour = quantities[0].colour.clone();
    let mut cmd = production_plan_command(&job, &layout);
    if let Command::SaveProductionPlan {
        fabric_group_id,
        colour: c,
        ..
    } = &mut cmd
    {
        *fabric_group_id = group;
        *c = colour;
    }
    let run = |p, command| {
        execute(Request {
            project: p,
            command,
            user: "cutting".into(),
            now: 1793400000000,
        })
    };
    let saved = run(p.clone(), cmd.clone()).unwrap().project;
    assert_eq!(totals(&saved, Some("order0")).unwrap()["planned"], 10);
    let replay = run(saved.clone(), cmd.clone()).unwrap().project;
    assert_eq!(
        serde_json::to_value(saved).unwrap(),
        serde_json::to_value(replay).unwrap()
    );
    if let Command::SaveProductionPlan { plan, .. } = &mut cmd {
        plan["lays"][0]["result"]["placements"] = json!([]);
    }
    assert!(run(p.clone(), cmd).is_err());
    assert_eq!(totals(&p, Some("order0")).unwrap()["planned"], 0);
}
#[test]
fn old_floor_migrates_once_without_guessing_garment_counts() {
    let state = beta_marker_floor::floor::FloorState {
        register: serde_json::from_str(include_str!(
            "../../../packages/marker-wasm/test/fixtures/cutting-room.json"
        ))
        .map(|v: serde_json::Value| serde_json::from_value(v["register"].clone()).unwrap())
        .unwrap(),
        ..Default::default()
    };
    let p = execute(Request {
        project: Project::default(),
        command: Command::MigrateFloor {
            state: state.clone(),
        },
        user: "local".into(),
        now: 1,
    })
    .unwrap()
    .project;
    assert!(p.floor.is_some());
    assert!(p.records.is_empty());
    let reopened = open(&save(&p).unwrap()).unwrap();
    assert!(reopened.floor.is_some());
    assert!(
        execute(Request {
            project: reopened,
            command: Command::MigrateFloor { state },
            user: "local".into(),
            now: 2
        })
        .is_err()
    );
}

#[test]
fn production_floor_counts_complete_kits_and_freezes_actuals() {
    let (mut p, job, mut layout) = production_fixture();
    layout.efficiency += 1e-10;
    let Entity::Order {
        fabric_groups,
        quantities,
        ..
    } = &p.records["order0"].entity
    else {
        unreachable!()
    };
    let group = fabric_groups[0].id.clone();
    let colour = quantities[0].colour.clone();
    let mut cmd = production_plan_command(&job, &layout);
    if let Command::SaveProductionPlan {
        fabric_group_id,
        colour: c,
        ..
    } = &mut cmd
    {
        *fabric_group_id = group.clone();
        *c = colour.clone();
    }
    let run = |p, command| {
        execute(Request {
            project: p,
            command,
            user: "cutting".into(),
            now: 1793400000000,
        })
    };
    p = run(p, cmd).unwrap().project;
    let roll_id=p.records.values().find(|r|matches!(&r.entity,Entity::Roll{fabric_group_id,colour:c,..} if fabric_group_id==&group && c==&colour)).unwrap().id.clone();
    let mut roll = if let Entity::Roll { roll, .. } = &p.records[&roll_id].entity {
        roll.clone()
    } else {
        unreachable!()
    };
    roll.shrinkage.length_pct = 0.;
    roll.shrinkage.width_pct = 0.;
    roll.defects.clear();
    if let Entity::Roll { roll: r, .. } = &mut p.records.get_mut(&roll_id).unwrap().entity {
        *r = roll.clone();
    }
    p = run(
        p,
        Command::Floor {
            floor_op: "sync_register".into(),
            data: json!({"rolls":[roll]}),
        },
    )
    .unwrap()
    .project;
    p=run(p,Command::Floor{floor_op:"prepare".into(),data:json!({"id":"FLOOR-1","order":"order0","colour":colour,"date":"2026-10-30","table":"T1","job":job,"marker":layout,"plies":2,"end_allowance_mm":0,"roll_ids":[roll_id],"pieces_per_bundle":20})}).unwrap().project;
    assert_eq!(totals(&p, Some("order0")).unwrap()["planned"], 10);
    let used = p.floor.as_ref().unwrap().lays[0].spread.total_used_m;
    let actuals = json!({"plies":1,"rolls":[{"roll_id":roll_id,"issued_m":used,"returned_m":used/2.}],"note":"One pass short"});
    for status in ["spread", "cut", "bundled"] {
        p=run(p,Command::Floor{floor_op:"advance".into(),data:json!({"id":"FLOOR-1","status":status,"date":"2026-10-30","operator":"Asha","note":"Measured","actuals":if status=="spread"{actuals.clone()}else{serde_json::Value::Null}})}).unwrap().project;
    }
    let totals = totals(&p, Some("order0")).unwrap();
    // fix13a (C13-10): one pass short, so 5 garments are planned and 5 are not in a lay.
    assert_eq!(totals["planned"], 5);
    assert_eq!(totals["spread"], 5);
    assert_eq!(totals["cut"], 5);
    assert_eq!(totals["issued"], 0);
    let bundles = p.floor.as_ref().unwrap().lays[0].bundles.clone();
    for b in &bundles {
        let payload = beta_marker_floor::tickets::ScanPayload::bundle(b)
            .unwrap()
            .encode()
            .unwrap();
        let cmd = Command::Floor {
            floor_op: "issue".into(),
            data: json!({"payload":payload,"event_id":format!("ISSUE-{}",b.number),"date":"2026-10-30","line":"L1","operator":"Asha"}),
        };
        p = run(p, cmd.clone()).unwrap().project;
        let before = crate::totals(&p, Some("order0")).unwrap();
        p = run(p, cmd).unwrap().project;
        assert_eq!(before, crate::totals(&p, Some("order0")).unwrap());
    }
    assert_eq!(crate::totals(&p, Some("order0")).unwrap()["issued"], 5);
    let reopened = open(&save(&p).unwrap()).unwrap();
    assert_eq!(
        crate::totals(&reopened, Some("order0")).unwrap()["issued"],
        5
    );
}

#[test]
fn standalone_floor_is_kept_in_the_project_without_inventing_an_order() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../packages/marker-wasm/test/fixtures/cutting-room.json"
    ))
    .unwrap();
    let mut stock: beta_marker_roll::RollRegister =
        serde_json::from_value(fixture["register"].clone()).unwrap();
    stock.rolls[0].defects.clear();
    stock.rolls[0].usable_width_mm = 100.;
    let run = |p, op: &str, data| {
        execute(Request {
            project: p,
            command: Command::Floor {
                floor_op: op.into(),
                data,
            },
            user: "local".into(),
            now: 1793400000000,
        })
    };
    let p = run(Project::default(), "sync_register", json!(stock))
        .unwrap()
        .project;
    let p=run(p,"prepare",json!({"id":"OLD-FLOW","order":"MANUAL-PO","colour":"Blue","date":"2026-10-30","table":"T1","job":fixture["job"],"marker":fixture["result"],"plies":2,"end_allowance_mm":10,"roll_ids":["R1"],"pieces_per_bundle":20})).unwrap().project;
    assert!(p.records.is_empty());
    assert_eq!(p.floor.as_ref().unwrap().lays.len(), 1);
    let reopened = open(&save(&p).unwrap()).unwrap();
    assert_eq!(reopened.floor.unwrap().lays[0].order, "MANUAL-PO");
}
