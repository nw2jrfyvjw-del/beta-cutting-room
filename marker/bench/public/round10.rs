//! Round 1.0 worker-allocation study. Public inputs only.
//!
//! prepare NEST9_OUT OUT              freeze dev and eval cases before any trial
//! run ROOT MATRIX_JSON               run one named matrix sequentially (resumable)
//! summarize ROOT NAME BASELINE       paired tables against one baseline condition
//!
//! A matrix is `{"name","set":"dev"|"eval","budget_s","seeds":[..],
//! "conditions":[{"label","bin","args":[..],"trace":bool}]}`. Binaries live in
//! ROOT/bin. Every saved result is checked by ROOT/bin/VALIDATOR.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const VALIDATOR: &str = "beta-marker-base";

fn read(path: impl AsRef<Path>) -> Result<Value> {
    let path = path.as_ref();
    serde_json::from_slice(&fs::read(path).with_context(|| format!("read {}", path.display()))?)
        .with_context(|| format!("parse {}", path.display()))
}
fn write(path: impl AsRef<Path>, value: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}
fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}
fn area(outline: &Value) -> f64 {
    let points = outline.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut sum = 0.;
    for (i, a) in points.iter().enumerate() {
        let b = &points[(i + 1) % points.len()];
        sum += a[0].as_f64().unwrap_or(0.) * b[1].as_f64().unwrap_or(0.)
            - b[0].as_f64().unwrap_or(0.) * a[1].as_f64().unwrap_or(0.);
    }
    sum.abs() / 2.
}
fn pieces(job: &Value) -> Result<u64> {
    let typed: beta_marker_core::Job = serde_json::from_value(job.clone())?;
    let issues = beta_marker_core::check_job(&typed);
    ensure!(issues.is_empty(), "Invalid public input: {issues:?}");
    Ok(beta_marker_core::demands(&typed)
        .iter()
        .map(|d| u64::from(d.count))
        .sum())
}

struct Case {
    id: String,
    set: &'static str,
    suite: &'static str,
    group: String,
    job: Value,
    reference: Value,
    fixed: Option<Value>,
}

fn block_job(kind: &str, ratio: &[(&str, u32)], layout: &str, defect: bool) -> Result<Value> {
    let block = beta_pattern_core::blocks::catalog()
        .into_iter()
        .find(|b| {
            serde_json::to_value(b.id)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                == Some(kind.into())
        })
        .with_context(|| format!("block {kind}"))?;
    let doc = beta_pattern_core::blocks::create(&beta_pattern_core::blocks::Create {
        name: Some(format!("Public BETA {kind} dense")),
        block: Some(block.id),
        chart: Some(beta_pattern_core::blocks::size_chart("indian_adult")?),
        ..Default::default()
    })?;
    let mut job = serde_json::to_value(beta_pattern_core::exchange::to_job(
        &doc,
        beta_marker_core::Fabric {
            width: 1500.,
            ..Default::default()
        },
        ratio.iter().map(|(s, n)| ((*s).to_owned(), *n)).collect(),
        0.5,
    )?)?;
    job["fabric"]["layout"] = json!(layout);
    if layout == "folded" {
        job["fabric"]["width"] = json!(750.);
    }
    if defect {
        job["fabric"]["defects"] = json!([
            {"id":"public-start","polygon":[[0,0],[20,0],[20,20],[0,20]],"note":"Original synthetic 20 mm start defect"},
            {"id":"public-hole","polygon":[[1500,300],[1540,300],[1540,340],[1500,340]],"note":"Original synthetic 40 mm hole"}
        ]);
    }
    Ok(job)
}

/// Lock the three largest-area placements of an earlier checked layout.
fn lock(job: &Value, result: &Value) -> Result<Value> {
    let areas = job["pieces"]
        .as_array()
        .context("pieces")?
        .iter()
        .map(|p| {
            (
                p["id"].as_str().unwrap_or("").to_owned(),
                area(&p["outline"]),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut placements = result["placements"]
        .as_array()
        .context("placements")?
        .clone();
    placements.sort_by(|a, b| {
        let key = |p: &Value| {
            areas
                .get(p["piece_id"].as_str().unwrap_or(""))
                .copied()
                .unwrap_or(0.)
        };
        key(b)
            .total_cmp(&key(a))
            .then_with(|| a.to_string().cmp(&b.to_string()))
    });
    let mut fixed = result.clone();
    fixed["placements"] = json!(
        placements
            .into_iter()
            .take(3)
            .map(|mut p| {
                p["locked"] = json!(true);
                p
            })
            .collect::<Vec<_>>()
    );
    Ok(fixed)
}

fn prepare(nest9: &Path, out: &Path) -> Result<()> {
    ensure!(
        !out.join("plan.json").exists(),
        "Plan already exists; never silently reselect inputs"
    );
    fs::create_dir_all(out.join("inputs"))?;
    let old = read(nest9.join("plan.json"))?;
    let tasks = old["tasks"].as_array().context("tasks")?;
    let mut cases = Vec::new();
    // Lectra: rank inside each piece-count group with a fixed salt, eval first.
    let groups = [
        ("pieces:1-25;", 2, 0),
        ("pieces:26-75;", 3, 0),
        ("pieces:76-150;", 6, 4),
        ("pieces:151+;", 8, 4),
    ];
    for (group, eval, dev) in groups {
        let mut rows = tasks
            .iter()
            .filter(|t| {
                t["suite"] == "lectra" && t["stratum"].as_str().unwrap_or("").starts_with(group)
            })
            .collect::<Vec<_>>();
        ensure!(rows.len() == 25, "Expected 25 tasks in {group}");
        rows.sort_by_key(|t| hash(format!("round10-nest10:{}", t["id"].as_str().unwrap())));
        for (i, task) in rows.into_iter().take(eval + dev).enumerate() {
            cases.push(Case {
                id: task["id"].as_str().unwrap().into(),
                set: if i < eval { "eval" } else { "dev" },
                suite: "lectra",
                group: format!(
                    "lectra:{}",
                    group.trim_start_matches("pieces:").trim_end_matches(';')
                ),
                job: read(nest9.join(task["path"].as_str().unwrap()))?,
                reference: task["reference"].clone(),
                fixed: None,
            });
        }
    }
    let old_job = |id: &str| read(nest9.join(format!("inputs/{id}.json")));
    let old_result = |id: &str| read(nest9.join(format!("trials/{id}/09-4x60/result.json")));
    let dense = [("S", 2), ("M", 3), ("L", 3), ("XL", 2)];
    let tee = [("S", 3), ("M", 4), ("L", 4), ("XL", 3)];
    let garments: Vec<(&str, &'static str, &str, Value, Option<Value>)> = vec![
        (
            "dense-shirt-open-clean",
            "eval",
            "dense",
            block_job("shirt", &dense, "open", false)?,
            None,
        ),
        (
            "dense-shirt-folded-clean",
            "eval",
            "folded",
            block_job("shirt", &dense, "folded", false)?,
            None,
        ),
        (
            "dense-kurta-open-defect",
            "eval",
            "defect",
            block_job("kurta", &dense, "open", true)?,
            None,
        ),
        (
            "dense-tshirt-folded-defect",
            "eval",
            "folded+defect",
            block_job("t_shirt", &tee, "folded", true)?,
            None,
        ),
        (
            "freesewing-simon-open-clean",
            "eval",
            "open",
            old_job("freesewing-simon-open-clean")?,
            None,
        ),
        (
            "freesewing-teagan-folded-defect",
            "eval",
            "folded+defect",
            old_job("freesewing-teagan-folded-defect")?,
            None,
        ),
        (
            "beta-polo-folded-defect",
            "eval",
            "folded+defect",
            old_job("beta-polo-folded-defect")?,
            None,
        ),
        (
            "freesewing-titan-open-lock",
            "eval",
            "lock",
            old_job("freesewing-titan-open-clean")?,
            Some(lock(
                &old_job("freesewing-titan-open-clean")?,
                &old_result("freesewing-titan-open-clean")?,
            )?),
        ),
        (
            "beta-trouser-open-lock",
            "eval",
            "lock",
            old_job("beta-trouser-open-clean")?,
            Some(lock(
                &old_job("beta-trouser-open-clean")?,
                &old_result("beta-trouser-open-clean")?,
            )?),
        ),
        (
            "dense-polo-open-clean",
            "dev",
            "dense",
            block_job("polo", &dense, "open", false)?,
            None,
        ),
        (
            "beta-shirt-folded-defect",
            "dev",
            "folded+defect",
            old_job("beta-shirt-folded-defect")?,
            None,
        ),
        (
            "beta-kurta-open-defect",
            "dev",
            "defect",
            old_job("beta-kurta-open-defect")?,
            None,
        ),
        (
            "beta-track_pant-open-lock",
            "dev",
            "lock",
            old_job("beta-track_pant-open-clean")?,
            Some(lock(
                &old_job("beta-track_pant-open-clean")?,
                &old_result("beta-track_pant-open-clean")?,
            )?),
        ),
    ];
    for (id, set, group, job, fixed) in garments {
        cases.push(Case {
            id: id.into(),
            set,
            suite: "garment",
            group: format!("garment:{group}"),
            job,
            reference: Value::Null,
            fixed,
        });
    }
    let mut frozen = Vec::new();
    for case in cases {
        ensure!(
            case.id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "Unsafe ID"
        );
        let path = format!("inputs/{}.json", case.id);
        write(out.join(&path), &case.job)?;
        let mut row = json!({"id":case.id,"set":case.set,"suite":case.suite,"group":case.group,
            "path":path,"sha256":hash(fs::read(out.join(&path))?),"pieces":pieces(&case.job)?,"reference":case.reference});
        if let Some(fixed) = case.fixed {
            let path = format!("inputs/{}.fixed.json", case.id);
            write(out.join(&path), &fixed)?;
            row["fixed"] = json!(path);
            row["fixed_sha256"] = json!(hash(fs::read(out.join(&path))?));
        }
        frozen.push(row);
    }
    let count = |set: &str| frozen.iter().filter(|c| c["set"] == set).count();
    ensure!(
        count("eval") == 28 && count("dev") == 12,
        "Case count mismatch"
    );
    write(
        out.join("plan.json"),
        &json!({"schema":"beta-round10-cases/1","frozen_before_trials":true,
            "selection":"Lectra: SHA-256 of round10-nest10:<id> inside each round 0.9 piece group (eval first, then dev). Garments: fixed list; dense = S2 M3 L3 XL2 (T-shirt S3 M4 L4 XL3); locks = three largest placements of the round 0.9 four-worker layout.",
            "source_plan_sha256":hash(fs::read(nest9.join("plan.json"))?),"cases":frozen}),
    )?;
    println!(
        "Frozen {} eval and {} dev cases",
        count("eval"),
        count("dev")
    );
    Ok(())
}

fn proc_sample(pid: u32) -> Option<(f64, u64)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .collect::<Vec<_>>();
    let ticks = fields.get(11)?.parse::<f64>().ok()? + fields.get(12)?.parse::<f64>().ok()?;
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let hwm = status
        .lines()
        .find(|l| l.starts_with("VmHWM:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    Some((ticks / 100., hwm))
}

fn run(root: &Path, matrix_path: &Path) -> Result<()> {
    let cases = read(root.join("plan.json"))?;
    let matrix = read(matrix_path)?;
    let name = matrix["name"].as_str().context("name")?;
    ensure!(
        name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Unsafe matrix name"
    );
    let out = root.join("runs").join(name);
    fs::create_dir_all(&out)?;
    let mut fingerprint = json!({"plan":hash(fs::read(root.join("plan.json"))?),"matrix":matrix});
    let mut bins = BTreeSet::from([VALIDATOR.to_owned()]);
    for c in matrix["conditions"].as_array().context("conditions")? {
        bins.insert(c["bin"].as_str().context("bin")?.into());
    }
    for bin in &bins {
        fingerprint["bin"][bin] = json!(hash(fs::read(root.join("bin").join(bin))?));
    }
    if out.join("fingerprint.json").exists() {
        ensure!(
            read(out.join("fingerprint.json"))? == fingerprint,
            "Resume inputs changed"
        );
    } else {
        write(out.join("fingerprint.json"), &fingerprint)?;
    }
    let budget = matrix["budget_s"].as_f64().context("budget")?;
    let set = matrix["set"].as_str().context("set")?;
    let selected = cases["cases"]
        .as_array()
        .context("cases")?
        .iter()
        .filter(|c| {
            c["set"] == set
                && matrix["only"]
                    .as_array()
                    .is_none_or(|only| only.contains(&c["id"]))
        })
        .collect::<Vec<_>>();
    let seeds = matrix["seeds"].as_array().context("seeds")?;
    let conditions = matrix["conditions"].as_array().context("conditions")?;
    let total = selected.len() * seeds.len() * conditions.len();
    let mut done = 0;
    let mut order = 0;
    for seed in seeds {
        for case in &selected {
            let mut list = conditions.iter().collect::<Vec<_>>();
            let shift = order % list.len();
            list.rotate_left(shift);
            order += 1;
            for condition in list {
                done += 1;
                let id = case["id"].as_str().unwrap();
                let label = condition["label"].as_str().context("label")?;
                let folder = out
                    .join("trials")
                    .join(id)
                    .join(format!("seed{seed}"))
                    .join(label);
                fs::create_dir_all(&folder)?;
                let row_path = folder.join("row.json");
                if row_path.exists() {
                    continue;
                }
                let input = root.join(case["path"].as_str().unwrap());
                ensure!(
                    hash(fs::read(&input)?) == case["sha256"].as_str().unwrap(),
                    "Input changed: {id}"
                );
                let result_path = folder.join("result.json");
                let _ = fs::remove_file(&result_path);
                let load = fs::read_to_string("/proc/loadavg").unwrap_or_default();
                let mut cmd =
                    Command::new(root.join("bin").join(condition["bin"].as_str().unwrap()));
                cmd.arg("nest")
                    .arg(&input)
                    .args([
                        "--time",
                        &budget.to_string(),
                        "--seed",
                        &seed.to_string(),
                        "--progress-json",
                        "-o",
                    ])
                    .arg(&result_path);
                for arg in condition["args"].as_array().context("args")? {
                    cmd.arg(arg.as_str().context("arg")?);
                }
                if let Some(fixed) = case["fixed"].as_str() {
                    cmd.arg("--fixed").arg(root.join(fixed));
                }
                if condition["trace"] == true {
                    cmd.arg("--trace").arg(folder.join("trace.json"));
                }
                let started = Instant::now();
                let mut child = cmd
                    .stdout(Stdio::from(fs::File::create(folder.join("stdout.log"))?))
                    .stderr(Stdio::from(fs::File::create(folder.join("stderr.log"))?))
                    .spawn()?;
                let (mut cpu_s, mut rss_kb, mut timed_out) = (0., 0_u64, false);
                let exit = loop {
                    if let Some((cpu, hwm)) = proc_sample(child.id()) {
                        cpu_s = cpu;
                        rss_kb = rss_kb.max(hwm);
                    }
                    if let Some(status) = child.try_wait()? {
                        break status;
                    }
                    if started.elapsed().as_secs_f64() > budget + 180. {
                        timed_out = true;
                        child.kill()?;
                        break child.wait()?;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                };
                let wall = started.elapsed().as_secs_f64();
                let mut first_valid = None;
                let mut last_improvement = None;
                let mut retained = false;
                let stderr = fs::read_to_string(folder.join("stderr.log"))?;
                let events = stderr
                    .lines()
                    .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                    .filter(|e| e["result"].is_object())
                    .collect::<Vec<_>>();
                if let Some(event) = events.first() {
                    first_valid = event["seconds"].as_f64();
                }
                if let Some(event) = events.last() {
                    last_improvement = event["seconds"].as_f64();
                    if !result_path.exists() {
                        write(&result_path, &event["result"])?;
                        retained = true;
                    }
                }
                let mut row = json!({"id":id,"set":set,"suite":case["suite"],"group":case["group"],"pieces":case["pieces"],
                    "reference":case["reference"],"seed":seed,"condition":label,"budget_s":budget,"wall_s":wall,
                    "cpu_s":cpu_s,"peak_rss_mb":rss_kb as f64/1024.,"first_valid_s":first_valid,"last_improvement_s":last_improvement,
                    "improvements":events.len(),"timeout":timed_out,"retained_checkpoint":retained,"exit_code":exit.code(),
                    "load_before":load.split_whitespace().take(3).collect::<Vec<_>>(),"valid":false});
                if let Ok(trace) = read(folder.join("trace.json")) {
                    row["trace"] = json!({"layout":trace["layout"],"validations":trace["validations"],"validation_s":trace["validation_s"],"restarts":trace["restarts"],"late_starts":trace["late_starts"]});
                }
                if result_path.exists() {
                    let began = Instant::now();
                    let validation = Command::new(root.join("bin").join(VALIDATOR))
                        .arg("validate")
                        .arg(&input)
                        .arg(&result_path)
                        .arg("--json")
                        .output()?;
                    fs::write(folder.join("validation.json"), &validation.stdout)?;
                    let report: Value =
                        serde_json::from_slice(&validation.stdout).context("validator JSON")?;
                    let result = read(&result_path)?;
                    let fixed_ok = match case["fixed"].as_str() {
                        None => true,
                        Some(fixed) => {
                            let fixed = read(root.join(fixed))?;
                            fixed["placements"].as_array().unwrap().iter().all(|f| {
                                result["placements"].as_array().unwrap().iter().any(|p| {
                                    p["piece_id"] == f["piece_id"]
                                        && p["copy"] == f["copy"]
                                        && p["mirrored"] == f["mirrored"]
                                        && p["translate"] == f["translate"]
                                        && p["rotation_deg"] == f["rotation_deg"]
                                })
                            })
                        }
                    };
                    row["validation_s"] = json!(began.elapsed().as_secs_f64());
                    row["validation_sha256"] = json!(hash(&validation.stdout));
                    row["locks_kept"] = json!(fixed_ok);
                    row["valid"] =
                        json!(validation.status.success() && report["ok"] == true && fixed_ok);
                    row["errors"] = report["errors"].clone();
                    row["efficiency"] =
                        json!(report["efficiency"].as_f64().context("efficiency")? * 100.);
                    row["useful_yield_pct"] =
                        json!(report["useful_yield"].as_f64().context("yield")? * 100.);
                    row["length"] = report["length"].clone();
                    row["search"] = result["search"].clone();
                } else {
                    row["errors"] = json!(
                        stderr
                            .chars()
                            .rev()
                            .take(2000)
                            .collect::<String>()
                            .chars()
                            .rev()
                            .collect::<String>()
                    );
                }
                write(&row_path, &row)?;
                let mut journal = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(out.join("progress.jsonl"))?;
                writeln!(journal, "{}", serde_json::to_string(&row)?)?;
                println!(
                    "{done}/{total} {id} seed{seed} {label}: valid={} yield={:.3} first={:?} wall={wall:.1}s cpu={cpu_s:.0}s rss={:.0}MB",
                    row["valid"],
                    row["useful_yield_pct"].as_f64().unwrap_or(f64::NAN),
                    first_valid,
                    rss_kb as f64 / 1024.
                );
                std::io::stdout().flush()?;
            }
        }
    }
    fs::write(out.join("DONE"), b"all planned trials finished\n")?;
    Ok(())
}

fn stats(values: &[f64]) -> Value {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        return json!({"n":0});
    }
    json!({"n":n,"mean":v.iter().sum::<f64>()/n as f64,"median":(v[(n-1)/2]+v[n/2])/2.,
        "win":v.iter().filter(|&&x|x>0.1).count(),"tie":v.iter().filter(|&&x|x.abs()<=0.1).count(),
        "loss":v.iter().filter(|&&x|x< -0.1).count(),"min":v[0],"max":v[n-1]})
}
fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let v = values.collect::<Vec<_>>();
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

fn summarize(root: &Path, name: &str, baseline: &str) -> Result<()> {
    let out = root.join("runs").join(name);
    let rows = fs::read_to_string(out.join("progress.jsonl"))?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?;
    let mut latest = BTreeMap::new();
    for row in rows {
        latest.insert(
            (
                row["id"].to_string(),
                row["seed"].to_string(),
                row["condition"].as_str().unwrap().to_owned(),
            ),
            row,
        );
    }
    let conditions = latest.keys().map(|k| k.2.clone()).collect::<BTreeSet<_>>();
    let groups = latest
        .values()
        .map(|r| r["group"].as_str().unwrap().to_owned())
        .collect::<BTreeSet<_>>();
    let mut table = Vec::new();
    for condition in &conditions {
        let rows = latest
            .values()
            .filter(|r| r["condition"] == condition.as_str())
            .collect::<Vec<_>>();
        let pair = |r: &Value| {
            latest.get(&(
                r["id"].to_string(),
                r["seed"].to_string(),
                baseline.to_owned(),
            ))
        };
        let diffs = |filter: &dyn Fn(&Value) -> bool| {
            rows.iter()
                .filter(|r| filter(r))
                .filter_map(|r| {
                    let b = pair(r)?;
                    (r["valid"] == true && b["valid"] == true).then(|| {
                        r["useful_yield_pct"].as_f64().unwrap()
                            - b["useful_yield_pct"].as_f64().unwrap()
                    })
                })
                .collect::<Vec<_>>()
        };
        // Per-case mean over seeds: fewer, less noisy pairs.
        let mut per_case: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for r in &rows {
            if let Some(b) = pair(r)
                && r["valid"] == true
                && b["valid"] == true
            {
                per_case.entry(r["id"].to_string()).or_default().push(
                    r["useful_yield_pct"].as_f64().unwrap()
                        - b["useful_yield_pct"].as_f64().unwrap(),
                );
            }
        }
        let case_means = per_case
            .values()
            .map(|v| v.iter().sum::<f64>() / v.len() as f64)
            .collect::<Vec<_>>();
        let mut by_group = serde_json::Map::new();
        for group in &groups {
            by_group.insert(
                group.clone(),
                stats(&diffs(&|r: &Value| r["group"] == group.as_str())),
            );
        }
        let lectra_gap = rows
            .iter()
            .filter(|r| r["valid"] == true && r["reference"].is_number())
            .map(|r| r["efficiency"].as_f64().unwrap() - r["reference"].as_f64().unwrap())
            .collect::<Vec<_>>();
        table.push(json!({"condition":condition,"attempts":rows.len(),
            "valid":rows.iter().filter(|r|r["valid"]==true).count(),
            "paired_trials":stats(&diffs(&|_| true)),"paired_cases":stats(&case_means),"groups":by_group,
            "mean_useful_yield_pct":mean(rows.iter().filter_map(|r|r["useful_yield_pct"].as_f64())),
            "vs_lectra_pp":stats(&lectra_gap),
            "first_valid_s":mean(rows.iter().filter_map(|r|r["first_valid_s"].as_f64())),
            "first_valid_s_dense":mean(rows.iter().filter(|r|r["pieces"].as_u64().unwrap_or(0)>150).filter_map(|r|r["first_valid_s"].as_f64())),
            "last_improvement_s":mean(rows.iter().filter_map(|r|r["last_improvement_s"].as_f64())),
            "wall_s":mean(rows.iter().filter_map(|r|r["wall_s"].as_f64())),
            "wall_max_s":rows.iter().filter_map(|r|r["wall_s"].as_f64()).fold(0., f64::max),
            "cpu_s":mean(rows.iter().filter_map(|r|r["cpu_s"].as_f64())),
            "peak_rss_mb":mean(rows.iter().filter_map(|r|r["peak_rss_mb"].as_f64())),
            "peak_rss_max_mb":rows.iter().filter_map(|r|r["peak_rss_mb"].as_f64()).fold(0., f64::max),
            "timeouts":rows.iter().filter(|r|r["timeout"]==true).count(),
            "retained":rows.iter().filter(|r|r["retained_checkpoint"]==true).count()}));
    }
    let summary = json!({"schema":"beta-round10-summary/1","matrix":name,"baseline":baseline,"metric":"useful_yield_pct paired by case and seed; ties within 0.1 pp","conditions":table});
    write(out.join(format!("summary-vs-{baseline}.json")), &summary)?;
    println!(
        "| condition | valid | mean pp | median pp | W/T/L trials | W/T/L cases | dense first valid s | CPU s | RSS MB |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|");
    for c in &table {
        let p = &c["paired_trials"];
        let q = &c["paired_cases"];
        println!(
            "| {} | {}/{} | {:+.3} | {:+.3} | {}/{}/{} | {}/{}/{} | {:.2} | {:.0} | {:.0} |",
            c["condition"].as_str().unwrap(),
            c["valid"],
            c["attempts"],
            p["mean"].as_f64().unwrap_or(0.),
            p["median"].as_f64().unwrap_or(0.),
            p["win"],
            p["tie"],
            p["loss"],
            q["win"],
            q["tie"],
            q["loss"],
            c["first_valid_s_dense"].as_f64().unwrap_or(f64::NAN),
            c["cpu_s"].as_f64().unwrap_or(0.),
            c["peak_rss_mb"].as_f64().unwrap_or(0.)
        );
    }
    for c in &table {
        let mut line = format!("{}:", c["condition"].as_str().unwrap());
        for (group, s) in c["groups"].as_object().unwrap() {
            line += &format!(
                " {group} {:+.2} ({}/{}/{})",
                s["mean"].as_f64().unwrap_or(0.),
                s["win"],
                s["tie"],
                s["loss"]
            );
        }
        println!("{line}");
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.first().map(String::as_str) {
        Some("prepare") if args.len() == 3 => prepare(Path::new(&args[1]), Path::new(&args[2])),
        Some("run") if args.len() == 3 => run(Path::new(&args[1]), Path::new(&args[2])),
        Some("summarize") if args.len() == 4 => summarize(Path::new(&args[1]), &args[2], &args[3]),
        _ => bail!("prepare NEST9_OUT OUT | run ROOT MATRIX | summarize ROOT NAME BASELINE"),
    }
}
