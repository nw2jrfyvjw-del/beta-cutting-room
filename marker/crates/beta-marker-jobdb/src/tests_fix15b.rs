//! fix15b regression tests: the shared server under many people, lost replies, changes instead
//! of the whole project, sign-in hardening and users-file recovery (C15-02, C15-03, C15-04,
//! C15-09, C15-13, C15-14, C15-15, C15-19). Each test fails on 378e388. (C15-08 is fix15a's
//! e52dc16.)
use crate::server::*;
use crate::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn sample() -> Project {
    sample::factory().unwrap()
}
fn now_after(p: &Project) -> u64 {
    p.records.values().map(|r| r.updated_at).max().unwrap() + 1
}
fn temp(name: &str) -> PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("beta-fix15b-{name}-{}-{n}", std::process::id()))
}
fn cleanup(path: &Path) {
    for suffix in ["", ".journal", ".sessions", ".signins", ".changes", ".tmp"] {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(p));
    }
}
/// A shared job file with the sample factory, opened by Asha.
fn shared(name: &str) -> (PathBuf, Project, u64) {
    let path = temp(name);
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
    (path, opened, now)
}
fn qty(colour: &str, size: &str, n: u32) -> Command {
    Command::SetOrderQuantity {
        order_id: "order0".into(),
        colour: colour.into(),
        size: size.into(),
        quantity: n,
    }
}
fn cells(p: &Project) -> Vec<Quantity> {
    match &p.records["order0"].entity {
        Entity::Order { quantities, .. } => quantities.clone(),
        _ => unreachable!(),
    }
}
fn opts(request: &str, client: &str, admin: bool) -> RunOptions {
    RunOptions {
        request_id: request.into(),
        client: client.into(),
        admin,
    }
}
/// Apply a delta to a project the way the app does (shared-db.ts applyDelta).
fn apply(mut p: Value, d: &Value) -> Option<Value> {
    if p["revision"] != d["from"] {
        return None;
    }
    for (id, r) in d["records"].as_object().unwrap() {
        if r.is_null() {
            p["records"].as_object_mut().unwrap().remove(id);
        } else {
            p["records"][id] = r.clone();
        }
    }
    for (name, v) in d["parts"].as_object().unwrap() {
        if v.is_null() {
            p.as_object_mut().unwrap().remove(name);
        } else {
            p[name] = v.clone();
        }
    }
    if let Some(from) = d["audit_from"].as_u64() {
        let audit = p["audit"].as_array().cloned().unwrap_or_default();
        if from as usize != audit.len() {
            return None;
        }
        let mut all = audit;
        all.extend(d["audit"].as_array().unwrap().iter().cloned());
        p["audit"] = Value::Array(all);
    }
    p["revision"] = d["to"].clone();
    Some(p)
}
/// Compare two projects as the app holds them (absent and empty parts are the same).
fn same_project(a: &Value, b: &Value) {
    let norm = |v: &Value| -> Value {
        let mut v = v.clone();
        let o = v.as_object_mut().unwrap();
        o.retain(|_, x| {
            !(x.is_null()
                || x.as_object().is_some_and(|m| m.is_empty())
                || x.as_array().is_some_and(|a| a.is_empty()))
        });
        v
    };
    let (a, b) = (norm(a), norm(b));
    for k in a.as_object().unwrap().keys() {
        assert_eq!(a[k], b[k], "part {k}");
    }
    assert_eq!(
        a.as_object().unwrap().keys().collect::<Vec<_>>(),
        b.as_object().unwrap().keys().collect::<Vec<_>>()
    );
}

#[test]
fn c15_04_answers_and_polls_carry_only_what_changed_and_rebuild_the_server_copy() {
    let (path, opened, now) = shared("delta.betajob");
    let start = serde_json::to_value(&opened).unwrap();
    let base = opened.revision;
    let c = cells(&opened);
    // Asha changes a cell; the answer is small and holds the order only.
    let (_, r) = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, c[0].quantity + 3),
        base,
        "Asha",
        now + 1,
        &opts("req-0001-asha", "page-asha-1", true),
    )
    .unwrap();
    let d = r.delta.expect("a delta");
    assert_eq!(d["records"].as_object().unwrap().len(), 1, "{d}");
    assert!(d["records"]["order0"].is_object());
    assert!(serde_json::to_vec(&d).unwrap().len() < 20_000);
    // A store user changes a roll; a viewer polling from the first revision gets both changes
    // and no audit; an admin gets the audit entries too.
    let roll = opened
        .records
        .values()
        .find(|r| {
            matches!(r.entity, Entity::Roll { .. })
                && crate::rolls::started_lays(&opened, &r.id).is_empty()
        })
        .unwrap()
        .clone();
    let mut entity = roll.entity.clone();
    if let Entity::Roll { roll, .. } = &mut entity {
        roll.measured_length_m -= 1.0;
    }
    run_with(
        &path,
        Command::Put {
            id: roll.id.clone(),
            status: roll.status.clone(),
            entity,
            by: String::new(),
            reason: String::new(),
        },
        r.revision,
        "Sunil",
        now + 2,
        &opts("req-0002-sunil", "page-sunil-1", false),
    )
    .unwrap();
    let latest = serde_json::to_value(load(&path).unwrap()).unwrap();
    let Changes::Delta(rev, viewer) = changes(&path, base, false).unwrap() else {
        panic!("a delta for the viewer");
    };
    assert_eq!(rev, latest["revision"].as_u64().unwrap());
    assert!(viewer["audit"].as_array().unwrap().is_empty() && viewer["audit_from"].is_null());
    let mut without_audit = latest.clone();
    without_audit["audit"] = json!([]);
    let mut start_viewer = start.clone();
    start_viewer["audit"] = json!([]);
    same_project(&apply(start_viewer, &viewer).unwrap(), &without_audit);
    let Changes::Delta(_, admin) = changes(&path, base, true).unwrap() else {
        panic!("a delta for the admin");
    };
    assert_eq!(admin["audit"].as_array().unwrap().len(), 2);
    same_project(&apply(start.clone(), &admin).unwrap(), &latest);
    assert!(matches!(
        changes(&path, rev, true).unwrap(),
        Changes::Unchanged(_)
    ));
    // C15-13: the whole project for a viewer has no audit log; for an admin it has.
    let (_, bytes) = project_bytes(&path, false).unwrap();
    let viewer_copy: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(viewer_copy["audit"], json!([]));
    let (_, bytes) = project_bytes(&path, true).unwrap();
    let admin_copy: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(!admin_copy["audit"].as_array().unwrap().is_empty());
    // A restart: the change log comes back from <job>.changes, so pages still get deltas.
    forget_memory(&path, None);
    let Changes::Delta(_, again) = changes(&path, base, true).unwrap() else {
        panic!("a delta after a restart");
    };
    same_project(&apply(start.clone(), &again).unwrap(), &latest);
    // A whole-project write (open the sample) cannot be a delta: the page loads the project.
    run(&path, Command::OpenSample, rev, "Asha", now + 3).unwrap();
    assert!(matches!(
        changes(&path, base, true).unwrap(),
        Changes::Whole(_)
    ));
    cleanup(&path);
}

#[test]
fn c15_03_a_resent_request_is_answered_not_saved_twice_and_never_blames_the_same_person() {
    let (path, opened, now) = shared("resend.betajob");
    let base = opened.revision;
    let c = cells(&opened);
    let o = opts("lost-reply-0001", "page-asha-2", true);
    let (_, first) = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 133),
        base,
        "Asha",
        now + 1,
        &o,
    )
    .unwrap();
    // The answer was lost; the page sends the same request again, still on its old revision.
    let (_, again) = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 133),
        base,
        "Asha",
        now + 2,
        &o,
    )
    .unwrap();
    assert!(again.repeat && !first.repeat);
    assert_eq!(again.revision, first.revision, "saved once");
    assert!(again.delta.unwrap()["records"]["order0"].is_object());
    assert_eq!(
        request_status(&path, "lost-reply-0001", "Asha")
            .unwrap()
            .unwrap()
            .0,
        first.revision
    );
    assert!(
        request_status(&path, "lost-reply-0001", "Ravi")
            .unwrap()
            .is_none()
    );
    assert!(!request_running("lost-reply-0001", "Asha"));
    // The same page types the cell again while it still shows the old revision: its own earlier
    // write never conflicts with it.
    let (_, third) = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 134),
        base,
        "Asha",
        now + 3,
        &opts("lost-reply-0002", "page-asha-2", true),
    )
    .unwrap();
    assert_eq!(cells(&load(&path).unwrap())[0].quantity, 134);
    // The same person on another screen (another page id) is "you", never named as someone else.
    let e = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 140),
        base,
        "Asha",
        now + 4,
        &opts("lost-reply-0003", "page-asha-tab2", true),
    )
    .unwrap_err()
    .to_string();
    assert!(
        e.starts_with("You changed order") && !e.contains("Asha changed"),
        "{e}"
    );
    // Someone else is named.
    let e = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 141),
        third.revision - 1,
        "Ravi",
        now + 5,
        &opts("lost-reply-0004", "page-ravi-1", true),
    )
    .unwrap_err()
    .to_string();
    assert!(e.starts_with("Asha changed order"), "{e}");
    assert!(
        run_with(
            &path,
            Command::Validate,
            base,
            "Asha",
            now,
            &opts("bad id!", "", true)
        )
        .is_err()
    );
    cleanup(&path);
}

#[test]
fn c15_14_two_people_in_different_cells_of_one_order_both_save() {
    let (path, opened, now) = shared("cells.betajob");
    let base = opened.revision;
    let c = cells(&opened);
    run(
        &path,
        qty(&c[0].colour, &c[0].size, c[0].quantity + 1),
        base,
        "Asha",
        now + 1,
    )
    .unwrap();
    // Ravi, still on the old revision, types another cell: merged, both kept.
    run(
        &path,
        qty(&c[1].colour, &c[1].size, c[1].quantity + 2),
        base,
        "Ravi",
        now + 2,
    )
    .unwrap();
    let saved = cells(&load(&path).unwrap());
    assert_eq!(saved[0].quantity, c[0].quantity + 1);
    assert_eq!(saved[1].quantity, c[1].quantity + 2);
    // The same cell is refused and names the cell.
    let e = run(
        &path,
        qty(&c[0].colour, &c[0].size, 9),
        base,
        "Ravi",
        now + 3,
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains(&format!("{} {}", c[0].colour, c[0].size)), "{e}");
    // A change of the whole order (its header) still clashes with a cell edit made since.
    let mut order = load(&path).unwrap().records["order0"].clone();
    let head = order.clone();
    if let Entity::Order { delivery_date, .. } = &mut order.entity {
        *delivery_date = "2026-12-31".into();
    }
    let e = run(
        &path,
        Command::Put {
            id: "order0".into(),
            status: head.status.clone(),
            entity: order.entity,
            by: String::new(),
            reason: String::new(),
        },
        base,
        "Ravi",
        now + 4,
    )
    .unwrap_err();
    assert!(e.downcast_ref::<Conflict>().is_some());
    cleanup(&path);
}

#[test]
fn c15_09_password_rule_refuses_common_and_weak_passwords_and_keeps_script_passwords() {
    for weak in [
        "12345678",
        "password",
        "aaaaaaaa",
        "Password1",
        "p@ssw0rd",
        "qwerty123",
        "abcdefgh",
        "87654321",
        "iloveyou",
        "Welcome@123",
        "asha2026",
        "Asha@123",
        "11111111!",
        "admin123",
        "india@123",
    ] {
        assert!(check_password("Asha", weak).is_err(), "{weak} accepted");
    }
    let e = check_password("Asha", "12345678").unwrap_err().to_string();
    assert!(
        e.contains("not only digits") && e.contains("common password"),
        "{e}"
    );
    for good in [
        "asha-cutting-2026",
        "cutting-room-2026",
        "kiran-cutting-26",
        "steel scissors",
        "Kiran cuts 2026",
        "mallory-2026x",
        "mallory-pass-1",
        "vee-viewer-2026",
        "blue-thread-collar",
    ] {
        assert!(check_password("Asha", good).is_ok(), "{good} refused");
    }
}

/// A users file with two people, hashed with few rounds so the test is quick.
fn users_file(name: &str) -> PathBuf {
    let path = temp(name);
    let users = json!({"users": [
        {"name": "Asha", "role": "admin", "password": hash_password("asha-cutting-2026", 1000).unwrap()},
        {"name": "Kiran", "role": "cutting", "password": hash_password("kiran-cutting-26", 1000).unwrap()},
    ]});
    std::fs::write(&path, serde_json::to_vec(&users).unwrap()).unwrap();
    path
}

#[test]
fn c15_09_lockout_is_per_computer_cannot_be_renewed_and_never_keeps_the_admin_out() {
    let path = users_file("users-lock.json");
    let attacker = "192.168.1.66";
    let admin_pc = "192.168.1.10";
    // The admin signed in on their own PC before.
    sign_in_from(&path, "Asha", "asha-cutting-2026", admin_pc, true).unwrap();
    for _ in 0..5 {
        let e = sign_in_from(&path, "Asha", "guess", attacker, true).unwrap_err();
        assert!(e.to_string().contains("Wrong user name or password"));
    }
    // The name is paused on the attacker's PC only.
    let e = sign_in_from(&path, "Asha", "asha-cutting-2026", attacker, true).unwrap_err();
    assert_eq!(e.downcast_ref::<Refused>().map(|r| r.status), Some(429));
    sign_in_from(&path, "Asha", "asha-cutting-2026", admin_pc, true)
        .expect("the admin signs in on their own PC");
    sign_in_from(&path, "Asha", "asha-cutting-2026", "192.168.1.11", true)
        .expect("and on another PC");
    // Many wrong passwords from many computers: the name then signs in only where it did before.
    for i in 0..30 {
        let _ = sign_in_from(
            &path,
            "Asha",
            "guess",
            &format!("10.0.{}.{}", i / 4, i),
            true,
        );
    }
    let e = sign_in_from(&path, "Asha", "asha-cutting-2026", "10.9.9.9", true).unwrap_err();
    assert!(
        e.to_string().contains("computer where it signed in before"),
        "{e}"
    );
    sign_in_from(&path, "Asha", "asha-cutting-2026", admin_pc, true)
        .expect("a known PC still works");
    // One computer guessing names: after 20 wrong sign-ins it waits, for every name.
    let flood = "192.168.1.99";
    for i in 0..20 {
        let _ = sign_in_from(&path, &format!("nobody{i}"), "guess", flood, true);
    }
    let e = sign_in_from(&path, "Kiran", "kiran-cutting-26", flood, true).unwrap_err();
    assert!(e.to_string().contains("from this computer"), "{e}");
    sign_in_from(&path, "Kiran", "kiran-cutting-26", "192.168.1.12", true)
        .expect("other computers are not affected");
    cleanup(&path);
}

#[test]
fn c15_02_password_hashing_runs_outside_the_lock_so_signed_in_people_keep_working() {
    let path = temp("users-flood.json");
    // Real-strength hashes: each sign-in takes a measurable time.
    let users = json!({"users": [
        {"name": "Asha", "role": "admin", "password": hash_password("asha-cutting-2026", PASSWORD_ITERATIONS).unwrap()},
    ]});
    std::fs::write(&path, serde_json::to_vec(&users).unwrap()).unwrap();
    let (token, _) = sign_in_from(&path, "Asha", "asha-cutting-2026", "10.1.1.1", true).unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let workers: Vec<_> = (0..4)
        .map(|w| {
            let (path, stop) = (path.clone(), std::sync::Arc::clone(&stop));
            std::thread::spawn(move || {
                let mut n = 0;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = sign_in_from(
                        &path,
                        &format!("made-up-{w}-{n}"),
                        "guess-1234",
                        &format!("172.16.{w}.{}", n % 200),
                        true,
                    );
                    n += 1;
                }
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(100));
    let mut slowest = Duration::ZERO;
    for _ in 0..50 {
        let t = Instant::now();
        authenticate(&path, &token).unwrap();
        slowest = slowest.max(t.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for w in workers {
        w.join().unwrap();
    }
    assert!(slowest < Duration::from_millis(100), "{slowest:?}");
    cleanup(&path);
}

#[test]
fn c15_09_sessions_end_on_password_change_hand_edits_and_a_clock_that_was_ahead() {
    let path = users_file("users-sessions.json");
    let asha = LocalUser {
        name: "Asha".into(),
        role: Role::Admin,
    };
    let (t1, _) = sign_in_from(&path, "Asha", "asha-cutting-2026", "10.0.0.1", true).unwrap();
    let (t2, _) = sign_in_from(&path, "Asha", "asha-cutting-2026", "10.0.0.2", false).unwrap();
    // Their own password change: the old password is checked, other sign-ins end, they get a new one.
    assert!(
        change_own_password(&path, &asha, "wrong", "new-thread-2026", &t1, "10.0.0.1").is_err()
    );
    assert!(
        change_own_password(
            &path,
            &asha,
            "asha-cutting-2026",
            "password1",
            &t1,
            "10.0.0.1"
        )
        .is_err()
    );
    let t3 = change_own_password(
        &path,
        &asha,
        "asha-cutting-2026",
        "new-thread-2026",
        &t1,
        "10.0.0.1",
    )
    .unwrap();
    assert!(authenticate(&path, &t1).is_err() && authenticate(&path, &t2).is_err());
    assert_eq!(authenticate(&path, &t3).unwrap(), asha);
    assert!(sign_in_from(&path, "Asha", "asha-cutting-2026", "10.0.0.3", true).is_err());
    // A hand edit of Kiran's password hash ends Kiran's sign-ins, not Asha's.
    let (k, _) = sign_in_from(&path, "Kiran", "kiran-cutting-26", "10.0.0.4", true).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let mut file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["users"][1]["password"] = json!(hash_password("other-thread-26", 1000).unwrap());
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    assert!(authenticate(&path, &k).is_err());
    assert!(authenticate(&path, &t3).is_ok());
    // A session stamped while the clock was a year ahead ends once the clock is right.
    let mut sessions = path.as_os_str().to_owned();
    sessions.push(".sessions");
    let sessions = PathBuf::from(sessions);
    let mut list: Vec<Value> = serde_json::from_slice(&std::fs::read(&sessions).unwrap()).unwrap();
    let year = 365 * 24 * 3_600_000u64;
    for s in &mut list {
        s["expires"] = json!(s["expires"].as_u64().unwrap() + year);
    }
    std::fs::write(&sessions, serde_json::to_vec(&list).unwrap()).unwrap();
    forget_memory(Path::new(""), Some(&path));
    assert!(
        authenticate(&path, &t3).is_err(),
        "a session from a clock a year ahead"
    );
    cleanup(&path);
}

#[test]
fn c15_15_recovery_code_when_no_admin_can_sign_in_and_two_admins_are_told() {
    let path = users_file("users-recovery.json");
    let mut file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["users"][0]["disabled"] = json!(true);
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let info = start(&path).unwrap();
    assert!(info.recovery && info.setup_code.is_some(), "{info:?}");
    assert_eq!(setup_kind(&path).unwrap(), Some("recovery"));
    let code = info.setup_code.unwrap();
    assert!(
        setup_from(
            &path,
            "WRONG-CODE-0000",
            "Asha",
            "new-thread-2026",
            "10.0.0.1",
            true
        )
        .is_err()
    );
    let (token, user, words) =
        setup_from(&path, &code, "Asha", "new-thread-2026", "10.0.0.1", true).unwrap();
    assert_eq!(user.role, Role::Admin);
    assert!(
        words.contains("recovery") && words.contains("Asha"),
        "{words}"
    );
    assert_eq!(authenticate(&path, &token).unwrap().name, "Asha");
    assert_eq!(setup_kind(&path).unwrap(), None);
    // Two admins change Kiran's role from the same list: the second is told and nothing is lost.
    let asha = LocalUser {
        name: "Asha".into(),
        role: Role::Admin,
    };
    let seen = users_state(&path).unwrap().revision;
    change_users_at(
        &path,
        &asha,
        UserChange::Role {
            name: "Kiran".into(),
            role: Role::Store,
        },
        Some(&seen),
    )
    .unwrap();
    let e = change_users_at(
        &path,
        &asha,
        UserChange::Role {
            name: "Kiran".into(),
            role: Role::Viewer,
        },
        Some(&seen),
    )
    .unwrap_err();
    assert!(e.downcast_ref::<Conflict>().is_some(), "{e}");
    assert!(
        users_state(&path)
            .unwrap()
            .users
            .iter()
            .any(|u| u.name == "Kiran" && u.role == Role::Store)
    );
    // A broken hand edit is shown to admins, not only in the server window.
    std::thread::sleep(Duration::from_millis(20));
    let mut file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["users"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "Plain", "role": "admin", "password": "plain-text-password"}));
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let problem = users_state(&path).unwrap().problem.unwrap_or_default();
    assert!(
        problem.contains("Plain") && problem.contains("not a hash"),
        "{problem}"
    );
    assert!(!problem.contains("Server ›"), "{problem}");
    cleanup(&path);
}

#[test]
fn c15_19_each_audit_entry_of_a_command_holds_the_changes_of_its_own_record() {
    let p = sample();
    let now = now_after(&p);
    let order = p
        .records
        .values()
        .find(|r| matches!(r.entity, Entity::Order { .. }) && r.status != "cancelled")
        .unwrap()
        .id
        .clone();
    let r = execute(Request {
        project: p.clone(),
        command: serde_json::from_value(json!({"op": "cancel_order", "order_id": order, "by": "Asha", "reason": "Buyer cancelled the order"})).unwrap(),
        user: "Asha".into(),
        now,
    })
    .unwrap();
    let added = &r.project.audit[p.audit.len()..];
    let entry = added
        .iter()
        .find(|h| h.action.starts_with(&format!("{order}:")))
        .expect("the order's own entry");
    assert!(
        entry
            .changes
            .iter()
            .any(|c| c.record == order && c.field == "status"),
        "{entry:?}"
    );
    const { assert!(crate::audit::MAX_CHANGES >= 200) };
}

#[test]
fn c15_04_a_write_appends_a_journal_line_and_a_restart_rebuilds_the_same_project() {
    let (path, opened, now) = shared("journal.betajob");
    let size = std::fs::metadata(&path).unwrap().len();
    let mut rev = opened.revision;
    let c = cells(&opened);
    for k in 0..5u32 {
        let r = run(
            &path,
            qty(&c[0].colour, &c[0].size, 200 + k),
            rev,
            "Asha",
            now + 1 + u64::from(k),
        )
        .unwrap();
        rev = r.project.revision;
    }
    let mut wal = path.as_os_str().to_owned();
    wal.push(".wal");
    let wal = PathBuf::from(wal);
    // The job file was not written whole for each change; the journal holds them.
    assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
    let text = std::fs::read_to_string(&wal).unwrap();
    assert_eq!(
        text.lines().count(),
        6,
        "a head line and five changes: {}",
        &text[..text.len().min(600)]
    );
    let in_memory = serde_json::to_value(load(&path).unwrap()).unwrap();
    forget_memory(&path, None);
    let reloaded = load(&path).unwrap();
    assert_eq!(reloaded.revision, rev);
    assert_eq!(cells(&reloaded)[0].quantity, 204);
    assert_eq!(serde_json::to_value(&reloaded).unwrap(), in_memory);
    // A crash while a line was written leaves half a line: that write was never answered.
    let mut f = std::fs::OpenOptions::new().append(true).open(&wal).unwrap();
    std::io::Write::write_all(&mut f, b"{\"from\": 99, \"to\"").unwrap();
    drop(f);
    forget_memory(&path, None);
    assert_eq!(load(&path).unwrap().revision, rev);
    // fix16b (C16-11): a job file replaced by hand with another version (a backup from another
    // day) beside a journal of five confirmed changes is no longer read as if nothing were
    // missing: loading it names the problem (and the server start names the repair command).
    let mut copy = opened.clone();
    copy.name = "Restored by hand".into();
    copy.revision += 100;
    std::fs::write(&path, save(&copy).unwrap()).unwrap();
    forget_memory(&path, None);
    let refused = load(&path).unwrap_err().to_string();
    assert!(refused.contains("does not belong"), "{refused}");
    let _ = c;
    cleanup(&path);
}
