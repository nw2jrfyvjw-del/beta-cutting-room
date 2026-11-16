//! fix14b regression tests: the shared job database on a server (C14-01 server side, C14-18,
//! C14-19, C14-20, C14-61, C14-62, C14-63). Each test fails on 6a83463.
use crate::server::*;
use crate::*;
use serde_json::json;

fn sample() -> Project {
    sample::factory().unwrap()
}
fn now_after(p: &Project) -> u64 {
    p.records.values().map(|r| r.updated_at).max().unwrap() + 1
}
fn temp(name: &str) -> std::path::PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("beta-fix14b-{name}-{}-{n}", std::process::id()))
}
fn cleanup(path: &std::path::Path) {
    for suffix in ["", ".journal", ".sessions", ".tmp"] {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        let _ = std::fs::remove_file(std::path::PathBuf::from(p));
    }
}
const TOKEN_A: &str = "3f9a6c1d8e2b7f4a0c5d9e1b6a2f8c3d7e0b4a9f1c6d2e8b5a3f7c0d4e9b1a6f";

#[test]
fn pbkdf2_matches_the_rfc_7914_vectors() {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    assert_eq!(
        hex(&pbkdf2_sha256(b"passwd", b"salt", 1)),
        "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc"
    );
    assert_eq!(
        hex(&pbkdf2_sha256(b"Password", b"NaCl", 80_000)),
        "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56"
    );
    let stored = hash_password("cutting room 7", 1_000).unwrap();
    assert!(stored.starts_with("pbkdf2-sha256$1000$"));
    assert!(verify_password("cutting room 7", &stored));
    assert!(!verify_password("cutting room 8", &stored));
    assert!(!stored.contains("cutting"));
}

#[test]
fn c14_18_a_bad_users_file_names_the_entry_and_a_bad_edit_keeps_the_last_good_list() {
    let path = temp("users-bad.json");
    let good = json!({"users":[{"name":"Asha","role":"admin","token":TOKEN_A}]});
    let bad = json!({"users":[{"name":"Asha","role":"admin","token":TOKEN_A},{"name":"New Tailor","role":"cutting","token":"short-token-123"}]});
    std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
    let e = format!("{:#}", start(&path).unwrap_err());
    assert!(
        e.contains("entry 2") && e.contains("New Tailor") && e.contains("at least 32"),
        "{e}"
    );
    // A good file starts; a bad edit while running keeps the admin signed in (no lock-out).
    std::fs::write(&path, serde_json::to_vec(&good).unwrap()).unwrap();
    let info = start(&path).unwrap();
    assert_eq!(
        (info.users, info.admins, info.setup_code.is_none()),
        (1, 1, true)
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
    let admin = authenticate(&path, TOKEN_A).unwrap();
    assert_eq!((admin.name.as_str(), admin.role), ("Asha", Role::Admin));
    assert!(authenticate(&path, "short-token-123").is_err());
    // Duplicate names and placeholder tokens are named too.
    let dup = Users {
        users: vec![
            serde_json::from_value(json!({"name":"Kiran","role":"cutting","token":TOKEN_A}))
                .unwrap(),
            serde_json::from_value(json!({"name":"kiran","role":"store","password":hash_password("long enough", 1000).unwrap()})).unwrap(),
        ],
    };
    let e = check_users(&dup).unwrap_err().to_string();
    assert!(e.contains("entry 2") && e.contains("same name"), "{e}");
    cleanup(&path);
}

#[test]
fn c14_01_first_run_setup_sign_in_sessions_and_users() {
    let path = temp("users-setup.json");
    let job = temp("job.betajob");
    // No users file: setup is open with a printed code.
    let info = start(&path).unwrap();
    let code = info.setup_code.clone().expect("setup code");
    assert!(setup_needed(&path).unwrap());
    assert!(
        setup(&path, "WRONG-CODE-0000", "Asha", "steel scissors")
            .unwrap_err()
            .to_string()
            .contains("not the setup code")
    );
    assert!(setup(&path, &code, "Asha", "short").is_err());
    let (token, admin) = setup(&path, &code.to_lowercase(), "Asha", "steel scissors").unwrap();
    assert_eq!(admin.role, Role::Admin);
    assert!(!setup_needed(&path).unwrap());
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(file.contains("pbkdf2-sha256$") && !file.contains("steel scissors"));
    assert!(setup(&path, &code, "Mallory", "steel scissors").is_err());
    assert_eq!(authenticate(&path, &token).unwrap(), admin);
    // The admin adds people; at least one admin stays.
    for (name, role) in [
        ("Kiran", Role::Cutting),
        ("Sunil", Role::Store),
        ("Vimal", Role::Viewer),
    ] {
        change_users(
            &path,
            &admin,
            UserChange::Add {
                name: name.into(),
                role,
                password: format!("{name} password 1"),
            },
        )
        .unwrap();
    }
    let e = change_users(
        &path,
        &admin,
        UserChange::Role {
            name: "Asha".into(),
            role: Role::Viewer,
        },
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("at least one admin"), "{e}");
    let kiran = LocalUser {
        name: "Kiran".into(),
        role: Role::Cutting,
    };
    assert!(
        change_users(
            &path,
            &kiran,
            UserChange::Remove {
                name: "Asha".into()
            }
        )
        .is_err()
    );
    // Sign-in with a password; wrong passwords lock the name for a minute.
    let (kt, k) = sign_in(&path, "kiran", "Kiran password 1").unwrap();
    assert_eq!(k, kiran);
    assert_eq!(authenticate(&path, &kt).unwrap(), kiran);
    for _ in 0..5 {
        assert!(
            sign_in(&path, "Sunil", "guess")
                .unwrap_err()
                .to_string()
                .contains("Wrong user name or password")
        );
    }
    assert!(
        sign_in(&path, "Sunil", "Sunil password 1")
            .unwrap_err()
            .to_string()
            .contains("Wait one minute")
    );
    // A stopped user's sign-ins end at once; sign-out ends one sign-in.
    change_users(
        &path,
        &admin,
        UserChange::Disable {
            name: "Kiran".into(),
        },
    )
    .unwrap();
    assert!(authenticate(&path, &kt).is_err());
    assert!(sign_in(&path, "Kiran", "Kiran password 1").is_err());
    sign_out(&path, &token).unwrap();
    assert!(authenticate(&path, &token).is_err());
    let views = list_users(&path).unwrap();
    assert_eq!(views.len(), 4);
    assert!(
        serde_json::to_string(&views)
            .unwrap()
            .find("pbkdf2")
            .is_none()
    );
    cleanup(&path);
    cleanup(&job);
}

#[test]
fn c14_01_the_role_table_gives_the_app_a_reason_for_every_refusal() {
    let viewer = permissions(Role::Viewer);
    assert!(
        viewer
            .as_object()
            .unwrap()
            .values()
            .all(|p| p["allowed"] == false)
    );
    assert!(
        viewer["set_order_quantity"]["reason"]
            .as_str()
            .unwrap()
            .contains("Viewer")
    );
    let cutting = permissions(Role::Cutting);
    assert_eq!(cutting["floor"]["allowed"], true);
    assert_eq!(cutting["put:lay"]["allowed"], true);
    assert_eq!(cutting["put:order"]["allowed"], false);
    assert_eq!(
        cutting["set_order_quantity"]["reason"],
        "Your role (Cutting) cannot change orders. Ask an admin."
    );
    assert_eq!(permissions(Role::Store)["receive_rolls"]["allowed"], true);
    assert_eq!(permissions(Role::Store)["correct_roll"]["allowed"], false);
    assert!(
        permissions(Role::Admin)
            .as_object()
            .unwrap()
            .values()
            .all(|p| p["allowed"] == true)
    );
    // A command nobody gave a rule to is for admins only.
    assert!(!op_allowed(Role::Cutting, "a_command_added_later", None));
    assert!(op_allowed(Role::Admin, "a_command_added_later", None));
}

#[test]
fn c14_19_the_signed_in_user_and_today_are_recorded() {
    let sunil = LocalUser {
        name: "Sunil".into(),
        role: Role::Store,
    };
    let now = 1_794_441_600_000; // 2026-11-12 (UTC)
    let decision = |by: &str, date: &str| {
        Command::RollDefectDecision(crate::rolls::DefectDecisionInput {
            roll_id: "RF-26-002".into(),
            defect_id: "D1".into(),
            action: beta_marker_roll::DefectAction::Ignore,
            by: by.into(),
            date: date.into(),
            note: "small slub".into(),
        })
    };
    let mut c = decision("QA Manager Meena", "2026-11-12");
    bind_identity(&mut c, &sunil, now).unwrap();
    let Command::RollDefectDecision(d) = &c else {
        unreachable!()
    };
    assert_eq!(d.by, "Sunil");
    assert_eq!(d.note, "On behalf of QA Manager Meena. small slub");
    let mut old = decision("", "2026-01-01");
    assert!(
        bind_identity(&mut old, &sunil, now)
            .unwrap_err()
            .to_string()
            .contains("must be today")
    );
    // Local time zones one day ahead or behind UTC are today too.
    for date in ["2026-11-11", "2026-11-13"] {
        bind_identity(&mut decision("", date), &sunil, now).unwrap();
    }
    let asha = LocalUser {
        name: "Asha".into(),
        role: Role::Admin,
    };
    let mut overcut = Command::ApproveOvercut {
        id: "oc".into(),
        order_id: "order0".into(),
        colour: "Navy".into(),
        size: "S".into(),
        quantity: 2,
        reason: "re-cut".into(),
        by: "Kiran Cutting".into(),
    };
    bind_identity(&mut overcut, &asha, now).unwrap();
    let Command::ApproveOvercut { by, reason, .. } = overcut else {
        unreachable!()
    };
    assert_eq!(
        (by.as_str(), reason.as_str()),
        ("Asha", "On behalf of Kiran Cutting. re-cut")
    );
}

fn order_cell(p: &Project, colour: &str, size: &str) -> u32 {
    let Entity::Order { quantities, .. } = &p.records["order0"].entity else {
        unreachable!()
    };
    quantities
        .iter()
        .find(|q| q.colour == colour && q.size == size)
        .unwrap()
        .quantity
}

#[test]
fn c14_20_and_c14_61_several_users_at_once_keep_every_update_and_say_what_changed() {
    let path = temp("shared.betajob");
    let p = sample();
    let now = now_after(&p);
    let opened = run(
        &path,
        Command::OpenProject {
            json: String::from_utf8(save(&p).unwrap()).unwrap(),
        },
        0,
        "Asha",
        now,
    )
    .unwrap()
    .project;
    let Entity::Order { quantities, .. } = &opened.records["order0"].entity else {
        unreachable!()
    };
    let (a, b) = (quantities[0].clone(), quantities[1].clone());
    let base = opened.revision;
    let qty = |q: &Quantity, n: u32| Command::SetOrderQuantity {
        order_id: "order0".into(),
        colour: q.colour.clone(),
        size: q.size.clone(),
        quantity: n,
    };
    // Admin changes one cell.
    let r1 = run(&path, qty(&a, a.quantity + 5), base, "Asha", now + 1).unwrap();
    // A store user on the old revision changes an unrelated roll: accepted (C14-61).
    let roll_id = opened
        .records
        .values()
        .find(|r| {
            matches!(r.entity, Entity::Roll { .. })
                && r.status == "available"
                && crate::rolls::started_lays(&opened, &r.id).is_empty()
        })
        .unwrap()
        .id
        .clone();
    let mut roll = opened.records[&roll_id].clone();
    if let Entity::Roll { roll, .. } = &mut roll.entity {
        roll.measured_length_m -= 0.5;
    }
    let r2 = run(
        &path,
        Command::Put {
            by: String::new(),
            reason: String::new(),
            id: roll_id.clone(),
            status: roll.status.clone(),
            entity: roll.entity.clone(),
        },
        base,
        "Sunil",
        now + 2,
    )
    .unwrap();
    assert_eq!(r2.project.revision, r1.project.revision + 1);
    // A second admin on the old revision edits the cell Asha changed: refused, with who and what.
    let e = run(&path, qty(&a, a.quantity + 7), base, "Ravi", now + 3).unwrap_err();
    assert!(e.downcast_ref::<Conflict>().is_some());
    let text = e.to_string();
    assert!(
        text.contains("Asha changed order") && text.contains("was not saved"),
        "{text}"
    );
    // C15-14: another cell of the same order, also on the old revision, merges.
    let r3 = run(&path, qty(&b, b.quantity + 1), base, "Ravi", now + 4).unwrap();
    assert_eq!(r3.project.revision, r2.project.revision + 1);
    let saved = load(&path).unwrap();
    assert_eq!(saved.revision, r3.project.revision);
    assert_eq!(order_cell(&saved, &a.colour, &a.size), a.quantity + 5);
    assert_eq!(order_cell(&saved, &b.colour, &b.size), b.quantity + 1);
    let Entity::Roll { roll: kept, .. } = &saved.records[&roll_id].entity else {
        unreachable!()
    };
    assert!(
        (kept.measured_length_m
            - match &opened.records[&roll_id].entity {
                Entity::Roll { roll, .. } => roll.measured_length_m - 0.5,
                _ => unreachable!(),
            })
        .abs()
            < 1e-9
    );
    // C14-20: the audit says who changed which field, from what to what.
    let tail = &saved.audit[saved.audit.len() - 3..];
    assert_eq!(
        tail.iter().map(|h| h.user.as_str()).collect::<Vec<_>>(),
        ["Asha", "Sunil", "Ravi"]
    );
    let first = &tail[0].changes;
    assert!(
        first.iter().any(|c| c.record == "order0"
            && c.field == format!("quantity {} {}", a.colour, a.size)
            && c.old == a.quantity.to_string()
            && c.new == (a.quantity + 5).to_string()),
        "{first:?}"
    );
    assert!(
        tail[1]
            .changes
            .iter()
            .any(|c| c.record == roll_id && c.field == "measured length m"),
        "{:?}",
        tail[1].changes
    );
    cleanup(&path);
}

#[test]
fn c14_20_an_order_header_change_records_old_and_new_values() {
    let p = sample();
    let now = now_after(&p);
    let mut order = p.records["order0"].clone();
    if let Entity::Order { delivery_date, .. } = &mut order.entity {
        *delivery_date = "2026-12-24".into();
    }
    let before = match &p.records["order0"].entity {
        Entity::Order { delivery_date, .. } => delivery_date.clone(),
        _ => unreachable!(),
    };
    let r = execute(Request {
        project: p,
        command: Command::Put {
            by: String::new(),
            reason: String::new(),
            id: "order0".into(),
            status: order.status.clone(),
            entity: order.entity,
        },
        user: "Asha".into(),
        now,
    })
    .unwrap();
    let h = r.project.audit.last().unwrap();
    assert_eq!(
        h.changes,
        vec![Change {
            record: "order0".into(),
            field: "delivery date".into(),
            old: before,
            new: "2026-12-24".into()
        }]
    );
}

#[test]
fn c14_63_a_cut_roll_keeps_its_dye_lot_unless_an_admin_corrects_it_with_a_reason() {
    let p = sample();
    let now = now_after(&p);
    let (roll_id, lays) = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Roll { .. }))
        .map(|r| (r.id.clone(), crate::rolls::started_lays(&p, &r.id)))
        .find(|(_, l)| !l.is_empty())
        .expect("a roll in a started lay");
    let mut record = p.records[&roll_id].clone();
    if let Entity::Roll { roll, .. } = &mut record.entity {
        roll.dye_lot = "CHANGED-LATER".into();
        roll.shade_group = "Navy-Z".into();
    }
    let e = execute(Request {
        project: p.clone(),
        command: Command::Put {
            by: String::new(),
            reason: String::new(),
            id: roll_id.clone(),
            status: record.status.clone(),
            entity: record.entity.clone(),
        },
        user: "Sunil".into(),
        now,
    })
    .unwrap_err()
    .to_string();
    assert!(
        e.contains(&lays[0]) && e.contains("locked") && e.contains("Correct roll details"),
        "{e}"
    );
    let old_dye = match &p.records[&roll_id].entity {
        Entity::Roll { roll, .. } => roll.dye_lot.clone(),
        _ => unreachable!(),
    };
    let fixed = execute(Request {
        project: p.clone(),
        command: Command::CorrectRoll {
            measured_length_m: None,
            usable_width_mm: None,
            roll_id: roll_id.clone(),
            lot: None,
            dye_lot: Some("DL-7".into()),
            shade_group: None,
            reason: "Typed from the wrong ticket".into(),
        },
        user: "Asha".into(),
        now,
    })
    .unwrap()
    .project;
    let h = fixed.audit.last().unwrap();
    assert!(h.action.contains("Typed from the wrong ticket"));
    assert!(
        h.changes
            .iter()
            .any(|c| c.field == "dye lot" && c.old == old_dye && c.new == "DL-7")
    );
    assert!(
        execute(Request {
            project: p,
            command: Command::CorrectRoll {
                measured_length_m: None,
                usable_width_mm: None,
                roll_id,
                lot: None,
                dye_lot: Some("DL-8".into()),
                shade_group: None,
                reason: " ".into(),
            },
            user: "Asha".into(),
            now,
        })
        .is_err()
    );
    // On a server only an admin may correct.
    let store = LocalUser {
        name: "Sunil".into(),
        role: Role::Store,
    };
    assert!(
        authorize(
            &store,
            &Command::CorrectRoll {
                measured_length_m: None,
                usable_width_mm: None,
                roll_id: "x".into(),
                lot: None,
                dye_lot: None,
                shade_group: None,
                reason: "x".into()
            }
        )
        .is_err()
    );
}

#[test]
fn c14_62_open_project_takes_the_apps_own_project_file() {
    let p = sample();
    let wrapper = json!({"format": "beta-cutting-room.backup/v1", "saved_at": "2026-11-11T10:00:00Z", "local": {}, "records": {}, "job_database": p});
    let r = execute(Request {
        project: Project::default(),
        command: Command::OpenProject {
            json: wrapper.to_string(),
        },
        user: "Asha".into(),
        now: now_after(&p),
    })
    .unwrap();
    assert_eq!(r.project.records.len(), p.records.len());
    let none = json!({"format": "beta-cutting-room.backup/v1", "local": {}, "records": {}});
    assert!(
        open(none.to_string().as_bytes())
            .unwrap_err()
            .to_string()
            .contains("no job database")
    );
}
