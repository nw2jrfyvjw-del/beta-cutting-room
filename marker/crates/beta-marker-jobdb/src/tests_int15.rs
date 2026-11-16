//! int15 tests: the shared server's write path on a big job database (timing, ignored) and the
//! integration leftovers of round 1.5.
use crate::server::*;
use crate::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn temp(name: &str) -> PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("beta-int15-{name}-{}-{n}", std::process::id()))
}
fn cleanup(path: &Path) {
    for suffix in [
        "",
        ".journal",
        ".wal",
        ".sessions",
        ".signins",
        ".changes",
        ".tmp",
    ] {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(p));
    }
}
fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// Server time per change on the 200-order file (critic15's big-200-project.json):
/// `BETA_BIG_PROJECT=<file> cargo test -p beta-marker-jobdb --release --lib big_server_timing -- --ignored --nocapture`.
/// Prints the median of the whole server write (`run_with`) and of the engine alone (`execute`).
#[test]
#[ignore]
fn big_server_timing() {
    let Ok(file) = std::env::var("BETA_BIG_PROJECT") else {
        return;
    };
    let path = temp("big");
    std::fs::copy(&file, &path).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let p: Project = serde_json::from_value(v["job_database"].clone()).unwrap();
    let mut now = p.records.values().map(|r| r.updated_at).max().unwrap() + 1000;
    let orders: Vec<&Record> = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Order { .. }) && r.status != "cancelled")
        .collect();
    let rolls: Vec<&Record> = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Roll { .. }))
        .collect();
    let lays: Vec<&Record> = p
        .records
        .values()
        .filter(|r| matches!(r.entity, Entity::Lay { .. }) && r.status == "planned")
        .collect();
    let t = Instant::now();
    let first = revision(&path).unwrap()["revision"].as_u64().unwrap();
    println!("first load {:?} (revision {first})", t.elapsed());
    let mut base = first;
    let command = |kind: &str, k: usize| -> Option<Command> {
        Some(match kind {
            "quantity" => {
                let o = orders[k % orders.len()];
                let Entity::Order { quantities, .. } = &o.entity else {
                    unreachable!()
                };
                let q = &quantities[k % quantities.len()];
                serde_json::from_value(json!({"op":"set_order_quantity","order_id":o.id,"colour":q.colour,"size":q.size,"quantity":100 + k}))
                    .unwrap()
            }
            "flaw" => serde_json::from_value(json!({"op":"roll_add_defect","roll_id":rolls[k * 7 % rolls.len()].id,"defect":{"id":"","along_m":1 + k,"across_mm":100,"length_mm":10,"width_mm":10,"points":1,"defect_type":"slub"}})).unwrap(),
            _ => {
                let l = lays.get(k % lays.len().max(1))?;
                serde_json::from_value(json!({"op":"put","id":l.id,"status":"planned","entity":serde_json::to_value(&l.entity).unwrap()})).unwrap()
            }
        })
    };
    for kind in ["quantity", "flaw", "lay"] {
        let mut server = vec![];
        for k in 0..12usize {
            let Some(command) = command(kind, k) else {
                break;
            };
            now += 1000;
            let t = Instant::now();
            let opts = RunOptions {
                request_id: format!("int15-timing-{kind}-{k:04}"),
                client: "int15-timing-page".into(),
                admin: true,
            };
            match run_with(&path, command, base, "Asha", now, &opts) {
                Ok((p, _)) => base = p.revision,
                Err(e) => println!("{kind} {k}: {e:#}"),
            }
            server.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        if server.is_empty() {
            println!("{kind}: none in this job database");
            continue;
        }
        println!(
            "{kind}: server write median {:.1} ms (max {:.1}, first {:.1})",
            median(server.clone()),
            server.iter().cloned().fold(0.0, f64::max),
            server[0]
        );
    }
    // The engine alone on one copy (its geometry checks are cached by record, as on the server).
    let mut q = p.clone();
    for kind in ["quantity", "flaw"] {
        let mut engine = vec![];
        for k in 0..12usize {
            now += 1000;
            let t = Instant::now();
            let r = execute(Request {
                project: q.clone(),
                command: command(kind, k).unwrap(),
                user: "Asha".into(),
                now,
            })
            .unwrap();
            engine.push(t.elapsed().as_secs_f64() * 1000.0);
            q = r.project;
        }
        println!(
            "{kind}: engine alone median {:.1} ms (first {:.1})",
            median(engine.clone()),
            engine[0]
        );
    }
    cleanup(&path);
}

/// int15: `changed_since` walks both sorted record maps once instead of a lookup per record;
/// it finds the same records as a lookup per record, in the same order (changed, then removed).
#[test]
fn changed_since_walk_matches_a_lookup_per_record() {
    let before = sample::factory().unwrap();
    let mut after = before.clone();
    let ids: Vec<String> = after.records.keys().cloned().collect();
    // Touch one record with a real change, one with no change (a copy), remove one, add one.
    after.records.get_mut(&ids[3]).unwrap().status = "changed by int15".into();
    let _ = after.records.get_mut(&ids[5]).unwrap();
    let removed = after.records.remove(&ids[7]).unwrap();
    let mut added = removed.clone();
    added.id = "zz-int15-new".into();
    after.records.insert(added.id.clone(), added);
    let walk: Vec<(String, bool)> = after
        .records
        .changed_since(&before.records)
        .into_iter()
        .map(|(k, r)| (k.to_string(), r.is_some()))
        .collect();
    let mut lookup: Vec<(String, bool)> = after
        .records
        .iter()
        .filter(|(k, a)| {
            before
                .records
                .get(*k)
                .is_none_or(|b| !crate::records::equal(a, b))
        })
        .map(|(k, _)| (k.clone(), true))
        .collect();
    lookup.extend(
        before
            .records
            .keys()
            .filter(|k| !after.records.contains_key(*k))
            .map(|k| (k.clone(), false)),
    );
    assert_eq!(walk, lookup);
    assert_eq!(
        walk,
        vec![
            (ids[3].clone(), true),
            ("zz-int15-new".to_string(), true),
            (ids[7].clone(), false)
        ]
    );
    // The touched-but-equal record is a pointer change, not a value change.
    let pointers: Vec<&str> = after
        .records
        .pointer_changes(&before.records)
        .into_iter()
        .map(|(k, _, _)| k)
        .collect();
    assert!(pointers.contains(&ids[5].as_str()));
    assert_eq!(pointers.len(), 4);
}

/// int15: a poll that reads the job file's stamp just before a write finishes must not load the
/// whole job file from disk again (31.6 MB with 200 orders: every poll and write waited ~1 s).
/// Many polls run while 300 changes are saved; the file is read from disk only once, at the start.
#[test]
fn polls_during_writes_never_reload_the_job_file() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let path = temp("polls");
    let p = sample::factory().unwrap();
    let mut now = p.records.values().map(|r| r.updated_at).max().unwrap() + 1;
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
    let mut base = opened.revision;
    let _ = revision(&path).unwrap();
    let start = disk_loads(&path);
    let stop = Arc::new(AtomicBool::new(false));
    let polls: Vec<_> = (0..4)
        .map(|_| {
            let (path, stop) = (path.clone(), Arc::clone(&stop));
            std::thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let _ = revision(&path).unwrap();
                    n += 1;
                }
                n
            })
        })
        .collect();
    for k in 0..300u32 {
        now += 1;
        let command = Command::SetOrderQuantity {
            order_id: "order0".into(),
            colour: "Navy".into(),
            size: "S".into(),
            quantity: 100 + k % 50,
        };
        let opts = RunOptions {
            request_id: format!("int15-race-{k:06}"),
            client: "int15-race-page".into(),
            admin: true,
        };
        base = run_with(&path, command, base, "Asha", now, &opts)
            .unwrap()
            .0
            .revision;
        // As on a real server, writes come apart: the write lock is free most of the time.
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    stop.store(true, Ordering::Relaxed);
    let n: u64 = polls.into_iter().map(|t| t.join().unwrap()).sum();
    assert!(n > 300, "the polls ran ({n})");
    assert_eq!(
        disk_loads(&path) - start,
        0,
        "the job file was read from disk again during {n} polls"
    );
    cleanup(&path);
}
