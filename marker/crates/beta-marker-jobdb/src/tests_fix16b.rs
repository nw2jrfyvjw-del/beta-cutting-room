//! fix16b regression tests: the shared server's change journal, start checks, lock, full disk,
//! backups and the consistency check (C16-09, C16-10, C16-11). Each test fails on 0306425.
use crate::server::*;
use crate::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn sample() -> Project {
    sample::factory().unwrap()
}
fn now_after(p: &Project) -> u64 {
    p.records.values().map(|r| r.updated_at).max().unwrap() + 1
}
fn temp_dir(name: &str) -> PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("beta-fix16b-{name}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn with(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}
fn wal(path: &Path) -> PathBuf {
    with(path, ".wal")
}
/// What a crash and a restart leave: the files only.
fn crash(path: &Path) {
    forget_memory(path, None);
}
fn done(dir: &Path, path: &Path) {
    forget_memory(path, None);
    let _ = std::fs::remove_dir_all(dir);
}
/// A shared job file with the sample factory, opened by Asha, in its own folder.
fn shared(name: &str) -> (PathBuf, PathBuf, Project, u64) {
    let dir = temp_dir(name);
    let path = dir.join("factory.betajob");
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
    (dir, path, opened, now)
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
fn opts(request: &str) -> RunOptions {
    RunOptions {
        request_id: request.into(),
        client: "page-asha-0001".into(),
        admin: true,
    }
}

#[test]
fn c18_compact_whole_log_keeps_stale_barrier_and_request_identity_after_restart() {
    let dir = temp_dir("compact-whole-log");
    let path = dir.join("factory.betajob");
    let p = sample();
    let now = now_after(&p);
    let json = String::from_utf8(save(&p).unwrap()).unwrap();
    let import = || Command::OpenProject { json: json.clone() };
    let options = opts("whole-import-0001");
    let (_, saved) = run_with(&path, import(), 0, "Asha", now, &options).unwrap();
    let log: Value =
        serde_json::from_slice(&std::fs::read(with(&path, ".changes")).unwrap()).unwrap();
    let entry = log["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["request"] == "whole-import-0001")
        .unwrap();
    assert_eq!(entry["whole"], true);
    assert!(entry["keys"].as_array().unwrap().is_empty());
    for restart in [false, true] {
        if restart {
            crash(&path);
            open_job(&path, OpenMode::Serve).unwrap();
        }
        assert!(
            request_status(&path, "whole-import-0001", "Asha")
                .unwrap()
                .is_some()
        );
        let (_, repeated) = run_with(&path, import(), 0, "Asha", now + 1, &options).unwrap();
        assert!(repeated.repeat);
        assert_eq!(repeated.revision, saved.revision);
        let c = cells(&p);
        let error = run_with(
            &path,
            qty(&c[0].colour, &c[0].size, 1900),
            0,
            "Someone else",
            now + 2,
            &opts("stale-before-import"),
        )
        .unwrap_err();
        assert!(error.downcast_ref::<Conflict>().is_some(), "{error:#}");
    }
    let c = cells(&p);
    let (_, changed) = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 1900),
        saved.revision,
        "Asha",
        now + 3,
        &opts("fresh-after-import"),
    )
    .unwrap();
    assert_eq!(changed.revision, saved.revision + 1);
    done(&dir, &path);
}
/// Set cell `k` of order0 to `n` on the latest revision; the new revision.
fn set(path: &Path, k: usize, n: u32, now: u64) -> u64 {
    let c = cells(&sample());
    let base = revision(path).unwrap()["revision"].as_u64().unwrap();
    let (_, reply) = run_with(
        path,
        qty(&c[k].colour, &c[k].size, n),
        base,
        "Asha",
        now,
        &opts(&format!("req-{k}-{n}-{now}")),
    )
    .unwrap();
    reply.revision
}
fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(wal(path))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn c16_11_a_torn_last_line_is_cut_at_start_so_a_second_crash_keeps_every_confirmed_change() {
    let (dir, path, _, now) = shared("torn");
    for k in 0..5 {
        set(&path, k, 101 + k as u32, now + 1 + k as u64);
    }
    crash(&path);
    // A crash while the next line was written leaves part of it, with no newline.
    let last = lines(&path).pop().unwrap();
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(wal(&path))
        .unwrap();
    std::io::Write::write_all(&mut f, &last.as_bytes()[..last.len() / 2]).unwrap();
    drop(f);
    let start = open_job(&path, OpenMode::Serve).unwrap();
    assert!(
        start.lines.iter().any(|l| l.contains("part-written")),
        "{start:?}"
    );
    let mut rev = 0;
    for k in 0..3 {
        rev = set(&path, k, 201 + k as u32, now + 10 + k as u64);
    }
    // The second crash within the minute (C16-11 W1).
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    let p = load(&path).unwrap();
    assert_eq!(p.revision, rev);
    let c = cells(&p);
    assert_eq!(
        (
            c[0].quantity,
            c[1].quantity,
            c[2].quantity,
            c[3].quantity,
            c[4].quantity
        ),
        (201, 202, 203, 104, 105)
    );
    done(&dir, &path);
}

#[test]
fn c16_11_a_damaged_line_stops_the_start_and_repair_keeps_what_reads_and_tells_the_admin() {
    let (dir, path, opened, now) = shared("damaged");
    for k in 0..6 {
        set(&path, k, 301 + k as u32, now + 1 + k as u64);
    }
    crash(&path);
    let mut all = lines(&path);
    // Line 0 is the head; one character of the third change is damaged.
    all[3] = all[3].replacen("\"to\"", "\"t0\"", 1);
    std::fs::write(wal(&path), all.join("\n") + "\n").unwrap();
    let refused = open_job(&path, OpenMode::Serve).unwrap_err().to_string();
    assert!(refused.contains("cannot be read from line 4"), "{refused}");
    assert!(refused.contains("beta-marker jobdb repair"), "{refused}");
    // A page's first request says the same, never a silently short job database.
    crash(&path);
    assert!(
        load(&path)
            .unwrap_err()
            .to_string()
            .contains("cannot be read")
    );
    let (ok, report) = check_job(&path).unwrap();
    assert!(!ok, "{report:?}");
    crash(&path);
    let repaired = open_job(&path, OpenMode::Repair).unwrap();
    let problem = repaired.problem.clone().unwrap();
    assert!(problem.contains("4 confirmed changes"), "{problem}");
    assert_eq!(start_problem(&path).as_deref(), Some(problem.as_str()));
    let p = load(&path).unwrap();
    let c = cells(&p);
    assert_eq!((c[0].quantity, c[1].quantity), (301, 302));
    assert_eq!(c[2].quantity, cells(&opened)[2].quantity);
    assert!(p.audit.last().unwrap().action.starts_with("journal repair"));
    let aside: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.contains(".before-replace-") && name.ends_with(".wal")
        })
        .collect();
    assert_eq!(aside.len(), 1, "the damaged journal is kept aside");
    // Work goes on with a new journal.
    let rev = set(&path, 2, 399, now + 50);
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    assert_eq!(load(&path).unwrap().revision, rev);
    done(&dir, &path);
}

#[test]
fn c16_11_a_job_file_and_journal_copied_at_different_times_replay_or_are_refused_never_short() {
    let (dir, path, _, now) = shared("pair");
    for k in 0..4 {
        set(&path, k, 401 + k as u32, now + 1 + k as u64);
    }
    // A copy of the job file taken while the journal holds four changes...
    let job_copy = std::fs::read(&path).unwrap();
    let mut rev = 0;
    for k in 0..3 {
        rev = set(&path, k, 501 + k as u32, now + 10 + k as u64);
    }
    // ...and the journal copied later, with no fold in between: the pair replays every change.
    let wal_copy = std::fs::read(wal(&path)).unwrap();
    let r1 = temp_dir("pair-r1");
    let p1 = r1.join("factory.betajob");
    std::fs::write(&p1, &job_copy).unwrap();
    std::fs::write(wal(&p1), &wal_copy).unwrap();
    std::fs::copy(with(&path, ".confirmed"), with(&p1, ".confirmed")).unwrap();
    let start = open_job(&p1, OpenMode::Serve).unwrap();
    assert_eq!(load(&p1).unwrap().revision, rev, "{start:?}");
    assert_eq!(cells(&load(&p1).unwrap())[0].quantity, 501);
    done(&r1, &p1);
    // The job file was copied (four changes), then the server folded the journal into the job
    // file and wrote three more lines; the journal is copied now (C16-11 W4).
    fold_now(&path).unwrap();
    for k in 0..3 {
        rev = set(&path, k, 601 + k as u32, now + 20 + k as u64);
    }
    let first_job = job_copy;
    let r2 = temp_dir("pair-r2");
    let p2 = r2.join("factory.betajob");
    std::fs::write(&p2, &first_job).unwrap();
    std::fs::copy(wal(&path), wal(&p2)).unwrap();
    std::fs::copy(with(&path, ".confirmed"), with(&p2, ".confirmed")).unwrap();
    let refused = open_job(&p2, OpenMode::Serve).unwrap_err().to_string();
    // The confirmation sidecar now refuses this mismatched pair before the older
    // journal-fit explanation. Both routes must refuse and name the repair command.
    assert!(
        refused.contains("server did not start") && refused.contains("jobdb repair"),
        "{refused}"
    );
    assert!(
        refused.contains("confirmed changes are missing")
            || refused.contains("are in neither file"),
        "{refused}"
    );
    crash(&p2);
    assert!(!check_job(&p2).unwrap().0);
    // A backup made by the command is one whole file with every change.
    let b = backup_files(&path).unwrap();
    assert_eq!(b.revision, rev);
    let r3 = temp_dir("pair-r3");
    let p3 = r3.join("factory.betajob");
    let bk = r3.join("backup.betajob");
    write_backup(&b, &bk).unwrap();
    let said = restore(&bk, &p3).unwrap();
    assert!(said[0].contains(&format!("revision {rev}")), "{said:?}");
    open_job(&p3, OpenMode::Serve).unwrap();
    assert_eq!(cells(&load(&p3).unwrap())[2].quantity, 603);
    done(&r2, &p2);
    done(&r3, &p3);
    done(&dir, &path);
}

#[test]
fn c16_11_a_crash_while_the_job_file_is_written_whole_loses_nothing_and_says_so() {
    let (dir, path, _, now) = shared("foldcrash");
    let mut rev = 0;
    for k in 0..5 {
        rev = set(&path, k, 701 + k as u32, now + 1 + k as u64);
    }
    // This legacy hook now stops after the complete replacement transaction.
    // The checkpoint matrix separately interrupts every intermediate step.
    CRASH_AFTER_PERSIST.lock().unwrap().insert(path.clone());
    assert!(fold_now(&path).is_err());
    crash(&path);
    assert!(!wal(&path).exists());
    // A part-written temporary job file from an earlier crash is ignored.
    std::fs::write(with(&path, ".tmp"), b"{\"schema_vers").unwrap();
    let start = open_job(&path, OpenMode::Serve).unwrap();
    assert!(
        start
            .lines
            .iter()
            .any(|l| l.contains(&format!("revision {rev}"))),
        "{start:?}"
    );
    assert!(!wal(&path).exists());
    assert_eq!(load(&path).unwrap().revision, rev);
    assert_eq!(cells(&load(&path).unwrap())[4].quantity, 705);
    done(&dir, &path);
}

#[test]
fn c16_10_a_request_saved_just_before_a_crash_is_answered_after_the_restart_not_saved_twice() {
    let (dir, path, opened, now) = shared("request");
    let c = cells(&opened);
    // Another page writes first, so the resend's base is behind the latest revision.
    set(&path, 3, 77, now + 1);
    let base = opened.revision;
    let (_, first) = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 133),
        base,
        "Asha",
        now + 2,
        &opts("lost-answer-0001"),
    )
    .unwrap();
    // The crash came between the journal line and the change log (`.changes`).
    let _ = std::fs::remove_file(with(&path, ".changes"));
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    let (latest, again) = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 133),
        base,
        "Asha",
        now + 3,
        &opts("lost-answer-0001"),
    )
    .unwrap();
    assert!(again.repeat, "the resend is recognised");
    assert_eq!(latest.revision, first.revision, "nothing saved twice");
    assert_eq!(
        request_status(&path, "lost-answer-0001", "Asha")
            .unwrap()
            .unwrap()
            .0,
        first.revision
    );
    // A whole-file write: the process stopped right after the job file was in place.
    let rev = load(&path).unwrap().revision;
    CRASH_AFTER_PERSIST.lock().unwrap().insert(path.clone());
    let sample_json = String::from_utf8(save(&sample()).unwrap()).unwrap();
    assert!(
        run_with(
            &path,
            Command::OpenProject {
                json: sample_json.clone()
            },
            rev,
            "Asha",
            now + 4,
            &opts("whole-file-0001"),
        )
        .is_err()
    );
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    assert_eq!(
        load(&path).unwrap().revision,
        rev + 1,
        "the job file holds it"
    );
    let (_, resent) = run_with(
        &path,
        Command::OpenProject { json: sample_json },
        rev,
        "Asha",
        now + 5,
        &opts("whole-file-0001"),
    )
    .unwrap();
    assert!(resent.repeat);
    assert_eq!(load(&path).unwrap().revision, rev + 1);
    // A request that never reached the disk is unknown, and its resend is saved once.
    FAIL_WRITE.lock().unwrap().insert(wal(&path), (0, 1));
    let latest = load(&path).unwrap();
    let c = cells(&latest);
    let failed = run_with(
        &path,
        qty(&c[1].colour, &c[1].size, 144),
        latest.revision,
        "Asha",
        now + 6,
        &opts("never-saved-0001"),
    );
    let _ = failed;
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    assert!(
        request_status(&path, "never-saved-0001", "Asha")
            .unwrap()
            .is_none()
    );
    done(&dir, &path);
}

#[test]
fn c16_11_a_full_disk_cuts_the_journal_back_and_the_change_is_not_saved() {
    let (dir, path, _, now) = shared("full");
    set(&path, 0, 801, now + 1);
    let before = std::fs::metadata(wal(&path)).unwrap().len();
    let rev = load(&path).unwrap().revision;
    FAIL_WRITE.lock().unwrap().insert(wal(&path), (100, 1));
    let latest = load(&path).unwrap();
    let c = cells(&latest);
    let err = run_with(
        &path,
        qty(&c[1].colour, &c[1].size, 802),
        latest.revision,
        "Asha",
        now + 2,
        &opts("full-disk-0001"),
    )
    .unwrap_err();
    assert!(err.downcast_ref::<Storage>().is_some(), "{err:#}");
    assert!(err.to_string().contains("disk is full"), "{err:#}");
    assert_eq!(std::fs::metadata(wal(&path)).unwrap().len(), before);
    assert_eq!(load(&path).unwrap().revision, rev);
    // The disk has room again: the next change is saved, and a restart reads every line.
    let rev = set(&path, 1, 803, now + 3);
    // The whole job file cannot be written (a full disk during the minute's fold): the journal
    // keeps the changes and the server goes on.
    FAIL_WRITE
        .lock()
        .unwrap()
        .insert(with(&path, ".tmp"), (10, 1));
    assert!(fold_now(&path).is_err());
    assert!(
        !with(&path, ".tmp").exists(),
        "no part-written copy fills the disk"
    );
    let rev2 = set(&path, 2, 804, now + 4);
    assert_eq!(rev2, rev + 1);
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    let p = load(&path).unwrap();
    assert_eq!(p.revision, rev2);
    let c = cells(&p);
    assert_eq!(
        (c[0].quantity, c[1].quantity, c[2].quantity),
        (801, 803, 804)
    );
    done(&dir, &path);
}

#[test]
fn c16_11_a_second_server_on_the_same_job_file_is_refused() {
    let (dir, path, _, _) = shared("lock");
    open_job(&path, OpenMode::Serve).unwrap();
    let err = lock_job(&path).unwrap_err().to_string();
    assert!(err.contains("Another BETA server"), "{err}");
    // A restore needs the service stopped.
    let b = backup(&path).unwrap();
    let bk = dir.join("b.betajob");
    write_backup(&b, &bk).unwrap();
    let err = restore(&bk, &path).unwrap_err().to_string();
    assert!(err.contains("Stop the BETA service"), "{err}");
    forget_memory(&path, None);
    assert!(lock_job(&path).is_ok(), "the lock ends with its process");
    done(&dir, &path);
}

/// A journal far longer than normal (the whole file could not be written for a while): the start
/// reads it, writes the job file whole at once, and the next start is quick.
#[test]
fn c16_11_a_long_journal_is_read_and_written_whole_at_start() {
    let (dir, path, _, now) = shared("long");
    // Every try to write the whole job file fails meanwhile.
    FAIL_WRITE
        .lock()
        .unwrap()
        .insert(with(&path, ".tmp"), (0, usize::MAX));
    let n = 1200;
    let mut rev = 0;
    for i in 0..n {
        rev = set(&path, i % 5, 1000 + i as u32, now + 1 + i as u64);
    }
    FAIL_WRITE.lock().unwrap().remove(&with(&path, ".tmp"));
    assert!(lines(&path).len() > n, "every change is in the journal");
    crash(&path);
    let t = Instant::now();
    let start = open_job(&path, OpenMode::Serve).unwrap();
    let first = t.elapsed();
    assert!(!wal(&path).exists(), "written whole at start: {start:?}");
    assert_eq!(load(&path).unwrap().revision, rev);
    crash(&path);
    let t = Instant::now();
    open_job(&path, OpenMode::Serve).unwrap();
    let second = t.elapsed();
    eprintln!("long journal: {n} lines read in {first:?}; next start {second:?}");
    assert!(first.as_secs() < 30, "{first:?}");
    done(&dir, &path);
}

#[test]
fn c16_11_backups_made_while_people_write_are_whole_and_consistent() {
    let (dir, path, _, now) = shared("backup");
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeMap::new()));
    let writer = {
        let (path, stop, seen) = (path.clone(), stop.clone(), seen.clone());
        std::thread::spawn(move || {
            let mut i = 0u32;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let rev = set(&path, (i % 5) as usize, 900 + i, now + 1 + u64::from(i));
                let p = load(&path).unwrap();
                seen.lock()
                    .unwrap()
                    .insert(rev, serde_json::to_value(cells(&p)).unwrap());
                if i % 7 == 6 {
                    fold_now(&path).unwrap();
                }
                i += 1;
            }
        })
    };
    let mut checked = 0;
    for _ in 0..30 {
        for b in [backup_files(&path).unwrap(), backup(&path).unwrap()] {
            let p = open(&b.bytes).unwrap();
            assert_eq!(p.revision, b.revision);
            // Wait until the writer has noted that revision, then compare.
            let mut want = None;
            for _ in 0..200 {
                want = seen.lock().unwrap().get(&b.revision).cloned();
                if want.is_some() || b.revision < 3 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            if let Some(want) = want {
                assert_eq!(serde_json::to_value(cells(&p)).unwrap(), want);
                checked += 1;
            }
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    writer.join().unwrap();
    assert!(checked > 20, "{checked}");
    done(&dir, &path);
}

#[test]
fn c16_09_every_delta_carries_a_check_the_page_can_verify() {
    let (dir, path, opened, now) = shared("check");
    let c = cells(&opened);
    let (_, reply) = run_with(
        &path,
        qty(&c[0].colour, &c[0].size, 55),
        opened.revision,
        "Asha",
        now + 1,
        &opts("check-0001"),
    )
    .unwrap();
    let d = reply.delta.unwrap();
    let check = &d["check"];
    assert_eq!(check["revision"], reply.revision);
    let records = d["records"].as_object().unwrap();
    assert_eq!(
        check["records"].as_str().unwrap(),
        crate::check::records(records.iter())
    );
    let state = revision(&path).unwrap()["state"].clone();
    assert_eq!(check["state"], state);
    // A record that differs on the page gives another hash.
    let mut page: serde_json::Map<String, Value> = records.clone();
    page["order0"]["data"]["quantities"][0]["quantity"] = 56.into();
    assert_ne!(
        check["records"].as_str().unwrap(),
        crate::check::records(page.iter())
    );
    done(&dir, &path);
}

#[test]
fn c16_25_wrong_sign_ins_on_a_shared_pc_do_not_keep_its_regular_people_out_and_an_admin_can_clear_them()
 {
    let dir = temp_dir("signin");
    let path = dir.join("users.json");
    let users = serde_json::json!({"users": [
        {"name": "Asha", "role": "admin", "password": hash_password("asha-cutting-2026", 1000).unwrap()},
        {"name": "Ravi", "role": "cutting", "password": hash_password("ravi-collar-2026", 1000).unwrap()},
        {"name": "Kiran", "role": "cutting", "password": hash_password("kiran-cutting-26", 1000).unwrap()},
    ]});
    std::fs::write(&path, serde_json::to_vec(&users).unwrap()).unwrap();
    let shared_pc = "192.168.1.40";
    // Ravi works on the cutting-room PC every day.
    sign_in_from(&path, "Ravi", "ravi-collar-2026", shared_pc, true).unwrap();
    // Someone types 20 made-up names there (srv6-signin G3).
    for i in 0..20 {
        let _ = sign_in_from(&path, &format!("helper{i}"), "guess", shared_pc, true);
    }
    assert_eq!(users_state(&path).unwrap().paused.0, 1);
    sign_in_from(&path, "Ravi", "ravi-collar-2026", shared_pc, true)
        .expect("a regular of this PC still signs in");
    // A name that never signed in there waits, and is told an admin can clear it.
    let e = sign_in_from(&path, "Kiran", "kiran-cutting-26", shared_pc, true).unwrap_err();
    assert!(e.to_string().contains("Clear sign-in pauses"), "{e}");
    let asha = LocalUser {
        name: "Asha".into(),
        role: Role::Admin,
    };
    let said = change_users_at(&path, &asha, UserChange::ClearPauses, None).unwrap();
    assert!(
        said.contains("cleared the sign-in pauses (1 computer"),
        "{said}"
    );
    assert_eq!(users_state(&path).unwrap().paused, (0, 0));
    sign_in_from(&path, "Kiran", "kiran-cutting-26", shared_pc, true)
        .expect("after the admin cleared the pause");
    // Only an admin may clear it.
    let ravi = LocalUser {
        name: "Ravi".into(),
        role: Role::Cutting,
    };
    assert!(change_users_at(&path, &ravi, UserChange::ClearPauses, None).is_err());
    forget_memory(&dir.join("job.betajob"), Some(&path));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn c16_26_a_clock_far_ahead_is_reported_at_once_and_a_right_clock_keeps_its_real_time_in_the_history()
 {
    const DAY: u64 = 86_400_000;
    let p = sample();
    let last = now_after(&p);
    let overview = |now: u64| {
        execute(Request {
            project: p.clone(),
            command: Command::Overview { date: None },
            user: "local".into(),
            now,
        })
        .unwrap()
        .data["clock"]
            .clone()
    };
    // A clock a year ahead is reported before the first change is dated with it.
    let days = overview(last + 365 * DAY)["ahead_days"].as_u64().unwrap();
    assert!((360..=365).contains(&days), "{days}");
    // A weekend or a short break is no warning.
    assert_eq!(overview(last + 3 * DAY)["ahead_days"], 0);
    // A change made with the clock a year ahead, then one with the right clock: the second keeps
    // the time its clock said in the history line.
    let c = cells(&p);
    let ahead = execute(Request {
        project: p.clone(),
        command: qty(&c[0].colour, &c[0].size, 130),
        user: "local".into(),
        now: last + 365 * DAY,
    })
    .unwrap()
    .project;
    let right = execute(Request {
        project: ahead,
        command: qty(&c[0].colour, &c[0].size, 125),
        user: "local".into(),
        now: last + 1000,
    })
    .unwrap()
    .project;
    let note = right.records["order0"]
        .history
        .iter()
        .rev()
        .find(|h| h.action.starts_with("clock: "))
        .unwrap()
        .action
        .clone();
    assert!(note.contains("364 days before the last change"), "{note}");
    assert!(note.contains("made at 2026-"), "{note}");
    validate(&right).unwrap();
}

/// Start-up times with very long journals, for SELF-HOSTING.md. Not run by default:
/// `cargo test -p beta-marker-jobdb -- --ignored long_journal_timing --nocapture`, with
/// BETA_TIMING_N (default 400,2000,10000) and BETA_TIMING_PROJECT (a project file; default the
/// sample factory).
#[test]
#[ignore]
fn c16_11_long_journal_timing() {
    let ns: Vec<usize> = std::env::var("BETA_TIMING_N")
        .unwrap_or_else(|_| "400,2000,10000".into())
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    let base = match std::env::var("BETA_TIMING_PROJECT") {
        Ok(f) => open(&std::fs::read(f).unwrap()).unwrap(),
        Err(_) => sample(),
    };
    // Every cell of every open order, in turn, as a day's work spreads over the orders.
    let cells: Vec<(String, String, String)> = base
        .records
        .values()
        .filter(|r| r.status != "cancelled")
        .flat_map(|r| match &r.entity {
            Entity::Order { quantities, .. } => quantities
                .iter()
                .map(|q| (r.id.clone(), q.colour.clone(), q.size.clone()))
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    for n in ns {
        let dir = temp_dir("timing");
        let path = dir.join("factory.betajob");
        let commands = (0..n).map(|i| {
            let (o, c, s) = &cells[i % cells.len()];
            Command::SetOrderQuantity {
                order_id: o.clone(),
                colour: c.clone(),
                size: s.clone(),
                quantity: 100 + (i % 900) as u32,
            }
        });
        let t = Instant::now();
        let rev = write_journal_for_test(&path, &base, commands, "Asha", now_after(&base)).unwrap();
        let made = t.elapsed();
        let bytes = std::fs::metadata(wal(&path)).unwrap().len();
        let t = Instant::now();
        let start = open_job(&path, OpenMode::Serve).unwrap();
        let first = t.elapsed();
        crash(&path);
        let t = Instant::now();
        open_job(&path, OpenMode::Serve).unwrap();
        let second = t.elapsed();
        eprintln!(
            "TIMING records={} job_file={} bytes changes={n} journal={bytes} bytes: first start {first:?} ({}), next start {second:?} (journal made in {made:?})",
            base.records.len(),
            std::fs::metadata(&path).unwrap().len(),
            start.lines[0]
        );
        assert_eq!(load(&path).unwrap().revision, rev);
        done(&dir, &path);
    }
}

// Round 17: confirmed writes must survive every readable-prefix failure.
mod fix17 {
    use super::*;
    #[test]
    fn c17_03_confirmed_prefix_damage_is_refused_and_repair_keeps_exactly_what_reads() {
        for case in [
            "missing", "empty", "head", "boundary", "middle", "older", "checksum",
        ] {
            let (dir, path, _, now) = shared(case);
            let mut old = Vec::new();
            for k in 0..8 {
                set(&path, k, 801 + k as u32, now + k as u64 + 1);
                if k == 3 {
                    old = std::fs::read(wal(&path)).unwrap();
                }
            }
            crash(&path);
            let all = std::fs::read(wal(&path)).unwrap();
            let ends: Vec<_> = all
                .iter()
                .enumerate()
                .filter_map(|(i, b)| (*b == b'\n').then_some(i + 1))
                .collect();
            let kept = match case {
                "missing" => {
                    std::fs::remove_file(wal(&path)).unwrap();
                    0
                }
                "empty" => {
                    std::fs::write(wal(&path), []).unwrap();
                    0
                }
                "head" => {
                    std::fs::write(wal(&path), &all[..ends[0]]).unwrap();
                    0
                }
                "boundary" => {
                    std::fs::write(wal(&path), &all[..ends[5]]).unwrap();
                    5
                }
                "middle" => {
                    std::fs::write(wal(&path), &all[..ends[5] + 15]).unwrap();
                    5
                }
                "older" => {
                    std::fs::write(wal(&path), old).unwrap();
                    4
                }
                _ => {
                    let mut b = all.clone();
                    let at = b.len() - 2;
                    b[at] = b'!';
                    std::fs::write(wal(&path), b).unwrap();
                    7
                }
            };
            let (ok, report) = check_job(&path).unwrap();
            assert!(!ok, "{case}: {report:?}");
            let refused = open_job(&path, OpenMode::Serve).unwrap_err().to_string();
            assert!(
                refused.starts_with(&format!("{} confirmed change", 8 - kept)),
                "{case}: {refused}"
            );
            assert!(refused.contains("jobdb repair") && refused.contains("jobdb restore"));
            crash(&path);
            let repair = open_job(&path, OpenMode::Repair).unwrap();
            assert!(
                repair
                    .problem
                    .as_ref()
                    .unwrap()
                    .contains(&format!("kept {kept} readable changes")),
                "{repair:?}"
            );
            crash(&path);
            open_job(&path, OpenMode::Serve).unwrap();
            let c = cells(&load(&path).unwrap());
            for (k, cell) in c.iter().enumerate().take(kept) {
                assert_eq!(cell.quantity, 801 + k as u32);
            }
            done(&dir, &path);
        }
    }
    #[test]
    fn c17_09_bom_crlf_keep_all_eight_confirmed_changes() {
        for bom in [false, true] {
            let (dir, path, _, now) = shared("bom-crlf");
            for k in 0..8 {
                set(&path, k, 901 + k as u32, now + k as u64 + 1);
            }
            crash(&path);
            let text = std::fs::read_to_string(wal(&path))
                .unwrap()
                .replace("\n", "\r\n");
            std::fs::write(
                wal(&path),
                format!("{}{text}", if bom { "\u{feff}" } else { "" }),
            )
            .unwrap();
            assert!(check_job(&path).unwrap().0);
            let repaired = open_job(&path, OpenMode::Repair).unwrap();
            assert!(repaired.lines[0].contains("8 changes read"), "{repaired:?}");
            for (k, c) in cells(&load(&path).unwrap()).iter().enumerate().take(8) {
                assert_eq!(c.quantity, 901 + k as u32);
            }
            done(&dir, &path);
        }
    }
    #[test]
    fn c17_08_check_and_start_use_the_same_lock_access() {
        for folder in [false, true] {
            let (dir, path, _, _) = shared("locks");
            crash(&path);
            let lock = with(&path, ".lock");
            if lock.exists() {
                std::fs::remove_file(&lock).unwrap();
            }
            let mut original_permissions = None;
            if folder {
                std::fs::create_dir(&lock).unwrap();
            } else {
                std::fs::write(&lock, []).unwrap();
                let mut p = std::fs::metadata(&lock).unwrap().permissions();
                original_permissions = Some(p.clone());
                p.set_readonly(true);
                std::fs::set_permissions(&lock, p).unwrap();
            }
            assert!(!check_job(&path).unwrap().0);
            assert!(open_job(&path, OpenMode::Serve).is_err());
            if let Some(p) = original_permissions {
                std::fs::set_permissions(&lock, p).unwrap();
            }
            done(&dir, &path);
        }
    }
    #[test]
    fn c17_07_job_file_bom_reads_and_damage_names_restore() {
        for content in [b"".as_slice(), b"{broken", b"[]"] {
            let dir = temp_dir("bad-job");
            let path = dir.join("factory.betajob");
            std::fs::write(&path, content).unwrap();
            let e = check_job(&path).unwrap().1.join("\n");
            assert!(
                e.contains("jobdb restore") && e.contains("factory.betajob"),
                "{e}"
            );
            done(&dir, &path);
        }
        let (dir, path, _, _) = shared("bom-job");
        crash(&path);
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend(std::fs::read(&path).unwrap());
        std::fs::write(&path, bytes).unwrap();
        assert!(check_job(&path).unwrap().0);
        open_job(&path, OpenMode::Serve).unwrap();
        done(&dir, &path);
    }
    #[test]
    fn c17_07_users_bom_crlf_and_plain_damage() {
        let dir = temp_dir("users-bom");
        let path = dir.join("users.json");
        std::fs::write(&path, "\u{feff}{\r\n\"users\":[]\r\n}").unwrap();
        assert!(start(&path).is_ok());
        forget_memory(&dir.join("unused"), Some(&path));
        std::fs::write(&path, "{broken").unwrap();
        let e = start(&path).unwrap_err().to_string();
        assert!(e.contains("users.json") && e.contains("Restore"), "{e}");
        forget_memory(&dir.join("unused"), Some(&path));
        std::fs::write(&path, [0xff, 0xfe, 0x80]).unwrap();
        let e = start(&path).unwrap_err().to_string();
        assert!(
            e.contains("users.json") && e.contains("UTF-8") && e.contains("backup"),
            "{e}"
        );
        done(&dir, &path);
    }
}

#[test]
#[cfg(windows)]
fn c17_03_a_failed_confirmation_refuses_the_append_and_keeps_the_previous_revision() {
    let (dir, path, _, now) = shared("confirmation-disk");
    let before = set(&path, 0, 977, now + 1);
    let file = with(&path, ".confirmed");
    let old = std::fs::read(&file).unwrap();
    let original_permissions = std::fs::metadata(&file).unwrap().permissions();
    let mut permissions = original_permissions.clone();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    let c = cells(&sample());
    let refused = run_with(
        &path,
        qty(&c[1].colour, &c[1].size, 978),
        before,
        "Asha",
        now + 2,
        &opts("failed-confirmation"),
    );
    assert!(refused.is_err());
    assert_eq!(std::fs::read(&file).unwrap(), old);
    std::fs::set_permissions(&file, original_permissions).unwrap();
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    assert_eq!(load(&path).unwrap().revision, before);
    done(&dir, &path);
}
#[test]
#[cfg(windows)]
fn c17_03_a_saved_compaction_stays_saved_when_confirmation_refresh_is_refused() {
    let (dir, path, _, now) = shared("confirmation-fold");
    let revision = set(&path, 0, 979, now + 1);
    let file = with(&path, ".confirmed");
    let original_permissions = std::fs::metadata(&file).unwrap().permissions();
    let mut permissions = original_permissions.clone();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    assert!(
        fold_now(&path).is_err(),
        "A blocked confirmation leaves a recoverable replacement marker"
    );
    std::fs::set_permissions(&file, original_permissions).unwrap();
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    assert_eq!(load(&path).unwrap().revision, revision);
    assert_eq!(cells(&load(&path).unwrap())[0].quantity, 979);
    done(&dir, &path);
}

#[test]
fn c17_08_check_predicts_a_first_start_with_no_job_file_yet() {
    let dir = temp_dir("new-start");
    let path = dir.join("new.betajob");
    assert!(check_job(&path).unwrap().0);
    open_job(&path, OpenMode::Serve).unwrap();
    done(&dir, &path);
}

#[test]
fn c17_09_repair_reports_readable_changes_that_cannot_continue_a_missing_snapshot() {
    let (dir, path, _, now) = shared("missing-snapshot-count");
    for k in 0..8 {
        set(&path, k, 1101 + k as u32, now + 1 + k as u64);
    }
    crash(&path);
    std::fs::remove_file(&path).unwrap();
    let refused = open_job(&path, OpenMode::Serve).unwrap_err().to_string();
    assert!(refused.contains("8 confirmed changes"), "{refused}");
    crash(&path);
    let repaired = open_job(&path, OpenMode::Repair).unwrap();
    let problem = repaired.problem.unwrap();
    assert!(
        problem.contains("kept 0 readable changes") && problem.contains("8 confirmed changes"),
        "{problem}"
    );
    done(&dir, &path);
}

#[test]
fn c17_03_recovered_unanswered_write_is_protected_before_it_is_reported_saved() {
    let (dir, path, _, now) = shared("recovered-confirmation");
    let base = set(&path, 0, 1201, now + 1);
    let old_confirmation = std::fs::read(with(&path, ".confirmed")).unwrap();
    let old_log = std::fs::read(with(&path, ".changes")).unwrap();
    let old_wal = std::fs::read(wal(&path)).unwrap();
    let revision = set(&path, 1, 1202, now + 2);
    crash(&path);
    // The line reached disk, but the process stopped before confirmation/log publication.
    std::fs::write(with(&path, ".confirmed"), old_confirmation).unwrap();
    std::fs::write(with(&path, ".changes"), old_log).unwrap();
    open_job(&path, OpenMode::Serve).unwrap();
    let c = cells(&sample());
    let (_, reply) = run_with(
        &path,
        qty(&c[1].colour, &c[1].size, 1202),
        base,
        "Asha",
        now + 3,
        &opts(&format!("req-1-1202-{}", now + 2)),
    )
    .unwrap();
    assert!(reply.repeat);
    assert_eq!(reply.revision, revision);
    crash(&path);
    std::fs::write(wal(&path), old_wal).unwrap();
    let message = open_job(&path, OpenMode::Serve).unwrap_err().to_string();
    assert!(message.contains("1 confirmed change"), "{message}");
    crash(&path);
    assert!(!check_job(&path).unwrap().0);
    done(&dir, &path);
}

#[test]
#[cfg(windows)]
fn c17_08_check_and_start_agree_when_a_torn_journal_is_read_only() {
    let (dir, path, _, now) = shared("torn-readonly");
    set(&path, 0, 1203, now + 1);
    crash(&path);
    let mut text = std::fs::read(wal(&path)).unwrap();
    text.extend_from_slice(b"{unfinished");
    std::fs::write(wal(&path), text).unwrap();
    let original = std::fs::metadata(wal(&path)).unwrap().permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(wal(&path), locked).unwrap();
    assert!(!check_job(&path).unwrap().0);
    assert!(open_job(&path, OpenMode::Serve).is_err());
    std::fs::set_permissions(wal(&path), original).unwrap();
    done(&dir, &path);
}

#[test]
fn c18_b02_live_same_length_damage_preserves_every_confirmed_change() {
    let (dir, path, _, now) = shared("live-content");
    open_job(&path, OpenMode::Serve).unwrap();
    set(&path, 0, 301, now + 1);
    // This later line is intact and confirmed before the earlier line is damaged.
    let before = set(&path, 1, 302, now + 2);
    let original = std::fs::read(wal(&path)).unwrap();
    let text = String::from_utf8(original).unwrap();
    let damaged = text.replacen("301", "901", 1);
    assert_ne!(text, damaged);
    assert_eq!(text.len(), damaged.len());
    std::fs::write(wal(&path), &damaged).unwrap();
    let c = cells(&sample());
    let refused = run_with(
        &path,
        qty(&c[2].colour, &c[2].size, 303),
        before,
        "Asha",
        now + 3,
        &opts("damaged-refused"),
    );
    assert!(refused.is_err());
    assert!(
        start_problem(&path)
            .unwrap()
            .contains("journal changed outside")
    );
    assert_eq!(load(&path).unwrap().revision, before);
    assert_eq!(cells(&load(&path).unwrap())[0].quantity, 301);
    let archived = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| {
            e.file_name().to_string_lossy().contains("before-replace")
                && std::fs::read(e.path()).is_ok_and(|b| b == damaged.as_bytes())
        });
    assert!(
        archived,
        "The damaged journal stays untouched in an archive"
    );
    crash(&path);
    assert!(check_job(&path).unwrap().0);
    open_job(&path, OpenMode::Serve).unwrap();
    assert_eq!(load(&path).unwrap().revision, before);
    open_job(&path, OpenMode::Repair).unwrap();
    assert_eq!(
        cells(&load(&path).unwrap())[1].quantity,
        302,
        "Repair must keep the later intact confirmed line"
    );
    let next = set(&path, 2, 303, now + 4);
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    let p = load(&path).unwrap();
    assert_eq!(p.revision, next);
    assert_eq!(cells(&p)[0].quantity, 301);
    assert_eq!(cells(&p)[1].quantity, 302);
    assert_eq!(cells(&p)[2].quantity, 303);
    done(&dir, &path);
}

#[test]
fn c18_b05_correction_api_names_fields_limits_and_roles() {
    let docs = include_str!("../../../docs/JOB-API.md");
    let api: Value =
        serde_json::from_str(include_str!("../../../docs/job-api.openapi.json")).unwrap();
    let schema = &api["components"]["schemas"]["ShortenLay"];
    for field in ["lay_id", "plies", "reason", "by", "reverse_cut"] {
        assert!(docs.contains(field));
        assert!(schema["properties"][field].is_object());
    }
    assert_eq!(schema["properties"]["reason"]["minLength"], 3);
    assert_eq!(schema["properties"]["reason"]["maxLength"], 300);
    assert_eq!(schema["properties"]["by"]["maxLength"], 80);
    assert_eq!(schema["properties"]["reverse_cut"]["default"], false);
    assert!(docs.contains("10,000"));
    assert!(docs.contains("Admin or Cutting"));
}

#[test]
fn c18_b06_failed_repair_keeps_source_and_retry_recovers_the_same_seven_changes() {
    let (dir, path, _, now) = shared("repair-staging");
    for k in 0..7 {
        set(&path, k, 1401 + k as u32, now + 1 + k as u64);
    }
    let seven = load(&path).unwrap();
    set(&path, 7, 1408, now + 8);
    crash(&path);
    let bytes = std::fs::read_to_string(wal(&path)).unwrap();
    let at = bytes.rfind('\t').unwrap();
    let damaged = format!("{}0000000000000000\n", &bytes[..at + 1]);
    std::fs::write(wal(&path), &damaged).unwrap();
    let temp = with(&path, ".tmp");
    std::fs::create_dir(&temp).unwrap();
    let error = open_job(&path, OpenMode::Repair).unwrap_err();
    assert!(!error.to_string().contains("Nothing was changed"));
    assert_eq!(std::fs::read_to_string(wal(&path)).unwrap(), damaged);
    std::fs::remove_dir(temp).unwrap();
    let report = open_job(&path, OpenMode::Repair).unwrap();
    assert!(report.problem.unwrap().contains("kept 7 readable changes"));
    let repaired = load(&path).unwrap();
    assert_eq!(
        serde_json::to_value(&repaired.records).unwrap(),
        serde_json::to_value(&seven.records).unwrap()
    );
    open_job(&path, OpenMode::Repair).unwrap();
    assert_eq!(load(&path).unwrap().revision, repaired.revision);
    done(&dir, &path);
}

#[test]
fn c18_compaction_keeps_the_wal_until_request_identities_can_be_staged() {
    let (dir, path, _, now) = shared("request-log-staging");
    let rev = set(&path, 0, 1801, now + 1);
    let request = format!("req-0-1801-{}", now + 1);
    let original = std::fs::read(wal(&path)).unwrap();
    let blocked = with(&path, ".changes.tmp");
    std::fs::create_dir(&blocked).unwrap();
    assert!(fold_now(&path).is_err());
    assert_eq!(std::fs::read(wal(&path)).unwrap(), original);
    std::fs::remove_dir(blocked).unwrap();
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    assert_eq!(load(&path).unwrap().revision, rev);
    assert!(request_status(&path, &request, "Asha").unwrap().is_some());
    fold_now(&path).unwrap();
    crash(&path);
    open_job(&path, OpenMode::Serve).unwrap();
    assert_eq!(load(&path).unwrap().revision, rev);
    assert!(request_status(&path, &request, "Asha").unwrap().is_some());
    done(&dir, &path);
}

#[test]
fn c18_idle_compaction_recovers_changed_or_missing_wal_and_reports_it() {
    for mode in ["changed", "missing"] {
        let (dir, path, _, now) = shared(&format!("idle-{mode}"));
        open_job(&path, OpenMode::Serve).unwrap();
        set(&path, 0, 1901, now + 1);
        let rev = set(&path, 1, 1902, now + 2);
        if mode == "missing" {
            std::fs::remove_file(wal(&path)).unwrap();
        } else {
            let mut bytes = std::fs::read(wal(&path)).unwrap();
            bytes[0] = b'X';
            std::fs::write(wal(&path), bytes).unwrap();
        }
        fold_now(&path).unwrap();
        assert!(
            start_problem(&path)
                .unwrap()
                .contains("journal changed outside")
        );
        crash(&path);
        open_job(&path, OpenMode::Serve).unwrap();
        let p = load(&path).unwrap();
        assert_eq!(p.revision, rev);
        assert_eq!(cells(&p)[0].quantity, 1901);
        assert_eq!(cells(&p)[1].quantity, 1902);
        for (k, quantity) in [(0, 1901), (1, 1902)] {
            assert!(
                request_status(
                    &path,
                    &format!("req-{k}-{quantity}-{}", now + 1 + k as u64),
                    "Asha"
                )
                .unwrap()
                .is_some()
            );
        }
        done(&dir, &path);
    }
}
