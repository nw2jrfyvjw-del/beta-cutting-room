//! Reproducible, sequential native portfolio matrix. Public inputs only.
//! prepare SAMPLE_JSONL MARKER_DIR OUT; run ROOT; summarize ROOT
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn read(path: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn write(path: impl AsRef<Path>, value: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}
fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes.as_ref()))
}
fn save_job(
    out: &Path,
    id: &str,
    job: Value,
    suite: &str,
    stratum: Value,
    reference: Value,
    production: bool,
) -> Result<Value> {
    ensure!(
        id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "Unsafe ID"
    );
    let typed: beta_marker_core::Job = serde_json::from_value(job.clone())?;
    ensure!(
        beta_marker_core::check_job(&typed).is_empty(),
        "Invalid public input {id}: {:?}",
        beta_marker_core::check_job(&typed)
    );
    let path = format!("inputs/{id}.json");
    write(out.join(&path), &job)?;
    let pieces = beta_marker_core::demands(&typed)
        .iter()
        .map(|d| u64::from(d.count))
        .sum::<u64>();
    Ok(
        json!({"id":id,"path":path,"sha256":hash(fs::read(out.join(&path))?),"suite":suite,"stratum":stratum,"reference":reference,"pieces":pieces,"production":production}),
    )
}
fn prepare(sample: &Path, marker: &Path, out: &Path) -> Result<()> {
    ensure!(
        !out.join("plan.json").exists(),
        "Plan already exists; never silently reselect inputs"
    );
    fs::create_dir_all(out.join("inputs"))?;
    let bytes = fs::read(sample)?;
    let mut strata: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for line in std::str::from_utf8(&bytes)?
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        let row: Value = serde_json::from_str(line)?;
        ensure!(
            row["comparable"] == true && row["sheet_type"] == 0,
            "Ineligible public row"
        );
        strata
            .entry(row["stratum"].as_str().context("stratum")?.into())
            .or_default()
            .push(row);
    }
    ensure!(
        strata.len() == 12 && strata.values().all(|rows| rows.len() == 25),
        "Expected the 12 x 25 public sample"
    );
    let mut tasks = Vec::new();
    for (stratum, mut rows) in strata {
        rows.sort_by_key(|r| hash(format!("round09-20261030:{}", r["id"].as_str().unwrap())));
        let group = if stratum.contains("pieces:1-25;") {
            0
        } else if stratum.contains("pieces:26-75;") {
            1
        } else if stratum.contains("pieces:76-150;") {
            2
        } else {
            3
        };
        let extra = ["lectra:<75", "lectra:75-85", "lectra:85+"][group % 3];
        let count = 8 + usize::from(stratum.ends_with(extra));
        for (i, row) in rows.into_iter().take(count).enumerate() {
            let id = format!("lectra-{}", row["id"].as_str().context("id")?);
            let mut task = save_job(
                out,
                &id,
                row["job"].clone(),
                "lectra",
                json!(stratum),
                row["lectra_efficiency"].clone(),
                i < 5,
            )?;
            task["reference_time_s"] = row["lectra_duration_s"].clone();
            task["tier"] = row["tier"].clone();
            tasks.push(task);
        }
    }
    ensure!(
        tasks.len() == 100 && tasks.iter().filter(|t| t["production"] == true).count() == 60,
        "Subset size mismatch"
    );
    let mut garments = Vec::new();
    for name in ["simon", "teagan", "titan"] {
        garments.push((
            format!("freesewing-{name}"),
            read(marker.join(format!("testdata/open/freesewing/{name}-ratio.job.json")))?,
        ));
    }
    for block in beta_pattern_core::blocks::catalog() {
        let name = serde_json::to_value(block.id)?
            .as_str()
            .context("block id")?
            .to_owned();
        let doc = beta_pattern_core::blocks::create(&beta_pattern_core::blocks::Create {
            name: Some(format!("Public BETA {name} S1 M2 L1")),
            block: Some(block.id),
            chart: Some(beta_pattern_core::blocks::size_chart("indian_adult")?),
            ..Default::default()
        })?;
        let job = beta_pattern_core::exchange::to_job(
            &doc,
            beta_marker_core::Fabric {
                width: 1500.,
                ..Default::default()
            },
            BTreeMap::from([("S".into(), 1), ("M".into(), 2), ("L".into(), 1)]),
            0.5,
        )?;
        garments.push((format!("beta-{name}"), serde_json::to_value(job)?));
    }
    for (name, original) in garments {
        for layout in ["open", "folded"] {
            for defect in [false, true] {
                let mut job = original.clone();
                job["fabric"]["layout"] = json!(layout);
                if layout == "folded" {
                    job["fabric"]["width"] =
                        json!(original["fabric"]["width"].as_f64().context("width")? / 2.);
                    if name == "freesewing-teagan" {
                        for p in job["pieces"].as_array_mut().context("pieces")? {
                            if ["front", "back"].contains(&p["name"].as_str().unwrap_or("")) {
                                let ys = p["outline"]
                                    .as_array()
                                    .context("outline")?
                                    .iter()
                                    .map(|point| point[1].as_f64().unwrap())
                                    .collect::<Vec<_>>();
                                p["fold_line"] = json!([
                                    [0., ys.iter().copied().fold(f64::INFINITY, f64::min)],
                                    [0., ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)]
                                ]);
                            }
                        }
                    }
                }
                if defect {
                    job["fabric"]["defects"] = json!([{"id":"public-start","polygon":[[0,0],[20,0],[20,20],[0,20]],"note":"Original synthetic 20 mm start defect"}]);
                }
                let status = if defect { "defect" } else { "clean" };
                let id = format!("{name}-{layout}-{status}");
                tasks.push(save_job(
                    out,
                    &id,
                    job,
                    if name.starts_with("beta-") {
                        "beta-blocks"
                    } else {
                        "freesewing"
                    },
                    json!(format!("{layout};{status}")),
                    Value::Null,
                    true,
                )?);
            }
        }
    }
    ensure!(
        tasks.len() == 140,
        "Expected 100 Lectra and 40 garment inputs"
    );
    // Freeze and interleave job classes before any result is seen.
    tasks.sort_by_key(|t| hash(format!("round09-order:{}", t["id"])));
    let plan = json!({"schema":"beta-round09-plan/1","source_sample_sha256":hash(bytes),"seed":1,"selection":"SHA-256 round09-20261030:id within each original stratum; 25 per piece-count group","conditions":["08-1x60","09-4x60","09-8x60","09-8x120"],"tasks":tasks,"trials":520,"sequential":true,"tie_tolerance_pp":0.1});
    write(out.join("plan.json"), &plan)?;
    println!(
        "Frozen 100 stratified Lectra tasks, 60 Production subset, 40 garment tasks; 520 sequential trials"
    );
    Ok(())
}

fn run(root: &Path) -> Result<()> {
    let out = root.join("out");
    let plan = read(out.join("plan.json"))?;
    let fingerprints = json!({"plan":hash(fs::read(out.join("plan.json"))?),"08":hash(fs::read(root.join("bin/beta-marker08"))?),"09":hash(fs::read(root.join("bin/beta-marker09"))?)});
    if out.join("fingerprints.json").exists() {
        ensure!(
            read(out.join("fingerprints.json"))? == fingerprints,
            "Resume inputs/binaries changed"
        );
    } else {
        write(out.join("fingerprints.json"), &fingerprints)?;
    }
    let mut completed = 0;
    for (index, task) in plan["tasks"]
        .as_array()
        .context("tasks")?
        .iter()
        .enumerate()
    {
        let mut conditions = vec![
            ("08-1x60", "08", 1, 60),
            ("09-4x60", "09", 4, 60),
            ("09-8x60", "09", 8, 60),
        ];
        if task["production"] == true {
            conditions.push(("09-8x120", "09", 8, 120));
        }
        // Rotate condition order by job, avoiding one condition always running first.
        let rotate = index % conditions.len();
        conditions.rotate_left(rotate);
        for (label, version, cores, seconds) in conditions {
            let id = task["id"].as_str().context("id")?;
            let folder = out.join("trials").join(id).join(label);
            fs::create_dir_all(&folder)?;
            let row_path = folder.join("row.json");
            completed += 1;
            if row_path.exists() {
                continue;
            }
            let input = out.join(task["path"].as_str().context("path")?);
            ensure!(
                hash(fs::read(&input)?) == task["sha256"].as_str().unwrap(),
                "Input changed: {id}"
            );
            let result_path = folder.join("result.json");
            if result_path.exists() {
                fs::remove_file(&result_path)?;
            }
            let log = fs::File::create(folder.join("stdout.log"))?;
            let errors = fs::File::create(folder.join("stderr.log"))?;
            let load_before = fs::read_to_string("/proc/loadavg")
                .unwrap_or_default()
                .split_whitespace()
                .take(3)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let started = Instant::now();
            let mut cmd = Command::new(root.join(format!("bin/beta-marker{version}")));
            cmd.arg("nest")
                .arg(&input)
                .args(["--time", &seconds.to_string(), "--seed", "1", "-o"])
                .arg(&result_path);
            if version == "08" {
                cmd.args(["--runs", "1", "--workers", "1"]);
            } else {
                cmd.args([
                    "--cores",
                    &cores.to_string(),
                    "--preset",
                    if seconds == 120 {
                        "production"
                    } else {
                        "quick"
                    },
                    "--progress-json",
                ]);
            }
            let mut child = cmd
                .stdout(Stdio::from(log))
                .stderr(Stdio::from(errors))
                .spawn()?;
            let mut timed_out = false;
            let exit = loop {
                if let Some(status) = child.try_wait()? {
                    break status;
                }
                if started.elapsed().as_secs_f64() > f64::from(seconds) + 180. {
                    timed_out = true;
                    child.kill()?;
                    break child.wait()?;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            let wall = started.elapsed().as_secs_f64();
            let mut retained = false;
            if !result_path.exists() && version == "09" {
                for line in fs::read_to_string(folder.join("stderr.log"))?.lines().rev() {
                    if let Ok(event) = serde_json::from_str::<Value>(line) {
                        if event["result"].is_object() {
                            write(&result_path, &event["result"])?;
                            retained = true;
                            break;
                        }
                    }
                }
            }
            let mut row = json!({"id":id,"condition":label,"suite":task["suite"],"stratum":task["stratum"],"pieces":task["pieces"],"reference":task["reference"],"reference_time_s":task["reference_time_s"],"tier":task["tier"],"budget_s":seconds,"cores":cores,"runtime_s":wall,"valid":false,"timeout":timed_out,"retained_checkpoint":retained,"exit_code":exit.code(),"load_before":load_before});
            if result_path.exists() {
                let result = read(&result_path)?;
                let began = Instant::now();
                let validation = Command::new(root.join("bin/beta-marker09"))
                    .arg("validate")
                    .arg(&input)
                    .arg(&result_path)
                    .arg("--json")
                    .output()?;
                fs::write(folder.join("validation.json"), &validation.stdout)?;
                let report: Value =
                    serde_json::from_slice(&validation.stdout).context("validator JSON")?;
                row["validation_s"] = json!(began.elapsed().as_secs_f64());
                row["validation_sha256"] = json!(hash(&validation.stdout));
                row["valid"] = json!(validation.status.success() && report["ok"] == true);
                row["error"] = json!(report["errors"].to_string());
                row["efficiency"] =
                    json!(report["efficiency"].as_f64().context("efficiency")? * 100.);
                row["useful_yield_pct"] =
                    json!(report["useful_yield"].as_f64().context("yield")? * 100.);
                row["length"] = report["length"].clone();
                row["surplus_copies"] = report["surplus_copies"].clone();
                row["search"] = result["search"].clone();
                if version == "09" {
                    ensure!(
                        result["search"]["cores"] == cores,
                        "Worker cap differs from planned condition"
                    );
                }
            } else {
                row["error"] = json!(
                    fs::read_to_string(folder.join("stderr.log"))?
                        .chars()
                        .take(2000)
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
                "{completed}/520 {id} {label}: valid={} efficiency={} wall={wall:.2}s",
                row["valid"], row["efficiency"]
            );
            std::io::stdout().flush()?;
        }
    }
    fs::write(out.join("DONE"), b"all planned trials finished\n")?;
    Ok(())
}

fn stats(label: &str, differences: &[f64], attempts: usize) -> Value {
    let mut values = differences.to_vec();
    values.sort_by(f64::total_cmp);
    let median = if values.is_empty() {
        None
    } else if values.len() % 2 == 1 {
        Some(values[values.len() / 2])
    } else {
        Some((values[values.len() / 2 - 1] + values[values.len() / 2]) / 2.)
    };
    json!({"label":label,"attempts":attempts,"valid":values.len(),"other_failures":attempts-values.len(),"headline":true,"mean_diff_pp":(!values.is_empty()).then(||values.iter().sum::<f64>()/values.len() as f64),"median_diff_pp":median,"win":values.iter().filter(|&&x|x>0.1).count(),"tie":values.iter().filter(|&&x|x.abs()<=0.1).count(),"loss":values.iter().filter(|&&x|x< -0.1).count()})
}
fn summarize(root: &Path) -> Result<()> {
    let out = root.join("out");
    ensure!(out.join("DONE").exists(), "Matrix incomplete");
    let plan = read(out.join("plan.json"))?;
    let mut rows = Vec::new();
    let mut pairs = Vec::new();
    for task in plan["tasks"].as_array().context("tasks")? {
        let id = task["id"].as_str().unwrap();
        let base = read(out.join("trials").join(id).join("08-1x60/row.json"))?;
        rows.push(base.clone());
        for condition in ["09-4x60", "09-8x60", "09-8x120"] {
            if condition == "09-8x120" && task["production"] != true {
                continue;
            }
            let row = read(out.join("trials").join(id).join(condition).join("row.json"))?;
            let diff = if base["valid"] == true && row["valid"] == true {
                Some(row["efficiency"].as_f64().unwrap() - base["efficiency"].as_f64().unwrap())
            } else {
                None
            };
            pairs.push(json!({"id":id,"suite":task["suite"],"condition":condition,"before":base,"after":row,"change_pp":diff}));
            rows.push(row);
        }
    }
    ensure!(rows.len() == 520, "Missing trials");
    let mut paired_groups = Vec::new();
    let mut references = Vec::new();
    let mut garment_groups = Vec::new();
    for condition in ["08-1x60", "09-4x60", "09-8x60", "09-8x120"] {
        for group in [
            "all",
            "pieces:1-25;",
            "pieces:26-75;",
            "pieces:76-150;",
            "pieces:151+;",
        ] {
            let selected = rows
                .iter()
                .filter(|r| {
                    r["suite"] == "lectra"
                        && r["condition"] == condition
                        && (group == "all" || r["stratum"].as_str().unwrap().starts_with(group))
                })
                .collect::<Vec<_>>();
            let diffs = selected
                .iter()
                .filter(|r| r["valid"] == true)
                .map(|r| r["efficiency"].as_f64().unwrap() - r["reference"].as_f64().unwrap())
                .collect::<Vec<_>>();
            references.push(stats(
                &format!("{condition} minus Lectra: {group}"),
                &diffs,
                selected.len(),
            ));
            if condition != "08-1x60" {
                let selected = pairs
                    .iter()
                    .filter(|p| {
                        p["suite"] == "lectra"
                            && p["condition"] == condition
                            && (group == "all"
                                || p["after"]["stratum"].as_str().unwrap().starts_with(group))
                    })
                    .collect::<Vec<_>>();
                let diffs = selected
                    .iter()
                    .filter_map(|p| p["change_pp"].as_f64())
                    .collect::<Vec<_>>();
                paired_groups.push(stats(
                    &format!("{condition} minus 0.8: {group}"),
                    &diffs,
                    selected.len(),
                ));
            }
        }
        if condition == "08-1x60" {
            continue;
        }
        for suite in ["freesewing", "beta-blocks"] {
            for layout in ["open;clean", "open;defect", "folded;clean", "folded;defect"] {
                for metric in ["efficiency", "useful_yield_pct"] {
                    let selected = pairs
                        .iter()
                        .filter(|p| {
                            p["suite"] == suite
                                && p["condition"] == condition
                                && p["after"]["stratum"] == layout
                        })
                        .collect::<Vec<_>>();
                    let diffs = selected
                        .iter()
                        .filter(|p| p["before"]["valid"] == true && p["after"]["valid"] == true)
                        .map(|p| {
                            p["after"][metric].as_f64().unwrap()
                                - p["before"][metric].as_f64().unwrap()
                        })
                        .collect::<Vec<_>>();
                    garment_groups.push(stats(
                        &format!("{suite} {layout} {condition} {metric}"),
                        &diffs,
                        selected.len(),
                    ));
                }
            }
        }
    }
    let mut runtimes = Vec::new();
    for condition in ["08-1x60", "09-4x60", "09-8x60", "09-8x120"] {
        for suite in ["lectra", "freesewing", "beta-blocks"] {
            let selected = rows
                .iter()
                .filter(|r| r["condition"] == condition && r["suite"] == suite)
                .collect::<Vec<_>>();
            let mut wall = selected
                .iter()
                .map(|r| r["runtime_s"].as_f64().unwrap())
                .collect::<Vec<_>>();
            wall.sort_by(f64::total_cmp);
            let n = wall.len();
            ensure!(n > 0, "Missing runtime group");
            runtimes.push(json!({"condition":condition,"version":condition,"suite":suite,"attempts":n,
                "valid":selected.iter().filter(|r|r["valid"]==true).count(),
                "mean_wall_s":wall.iter().sum::<f64>()/n as f64,
                "median_wall_s":(wall[(n-1)/2]+wall[n/2])/2.,
                "max_wall_s":wall[n-1],"max_s":wall[n-1],"median_s":(wall[(n-1)/2]+wall[n/2])/2.,"sum_s":wall.iter().sum::<f64>(),"runner_wall_s":selected.iter().map(|r|r["runtime_s"].as_f64().unwrap()+r["validation_s"].as_f64().unwrap_or(0.)).sum::<f64>(),
                "overrun_5s":selected.iter().filter(|r|r["runtime_s"].as_f64().unwrap()>r["budget_s"].as_f64().unwrap()+5.).count(),
                "timeouts":selected.iter().filter(|r|r["timeout"]==true).count()}));
        }
    }
    let mut time_gain = Vec::new();
    for group in [
        "all",
        "pieces:1-25;",
        "pieces:26-75;",
        "pieces:76-150;",
        "pieces:151+;",
    ] {
        let selected = rows
            .iter()
            .filter(|r| {
                r["suite"] == "lectra"
                    && r["condition"] == "09-8x120"
                    && (group == "all" || r["stratum"].as_str().unwrap().starts_with(group))
            })
            .collect::<Vec<_>>();
        let mut differences = Vec::new();
        for after in &selected {
            let before = rows
                .iter()
                .find(|r| r["id"] == after["id"] && r["condition"] == "09-8x60")
                .context("Missing matched 60-second result")?;
            if before["valid"] == true && after["valid"] == true {
                differences.push(
                    after["efficiency"].as_f64().unwrap() - before["efficiency"].as_f64().unwrap(),
                );
            }
        }
        time_gain.push(stats(
            &format!("120s minus 60s, eight workers: {group}"),
            &differences,
            selected.len(),
        ));
    }
    let production_ids = rows
        .iter()
        .filter(|r| r["suite"] == "lectra" && r["condition"] == "09-8x120")
        .map(|r| r["id"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    let mut production_subset = Vec::new();
    for condition in ["08-1x60", "09-4x60", "09-8x60", "09-8x120"] {
        let selected = rows
            .iter()
            .filter(|r| {
                r["condition"] == condition && production_ids.contains(r["id"].as_str().unwrap())
            })
            .collect::<Vec<_>>();
        let differences = selected
            .iter()
            .filter(|r| r["valid"] == true)
            .map(|r| r["efficiency"].as_f64().unwrap() - r["reference"].as_f64().unwrap())
            .collect::<Vec<_>>();
        production_subset.push(stats(
            &format!("{condition} minus Lectra: matched Production subset"),
            &differences,
            selected.len(),
        ));
    }
    let mut garment_overall = Vec::new();
    for condition in ["09-4x60", "09-8x60", "09-8x120"] {
        for suite in ["all garments", "freesewing", "beta-blocks"] {
            for metric in ["efficiency", "useful_yield_pct"] {
                let selected = pairs
                    .iter()
                    .filter(|p| {
                        p["condition"] == condition
                            && p["suite"] != "lectra"
                            && (suite == "all garments" || p["suite"] == suite)
                    })
                    .collect::<Vec<_>>();
                let differences = selected
                    .iter()
                    .filter(|p| p["before"]["valid"] == true && p["after"]["valid"] == true)
                    .map(|p| {
                        p["after"][metric].as_f64().unwrap() - p["before"][metric].as_f64().unwrap()
                    })
                    .collect::<Vec<_>>();
                garment_overall.push(stats(
                    &format!("{condition} {suite} {metric}"),
                    &differences,
                    selected.len(),
                ));
            }
        }
    }
    let garment_primary = garment_overall
        .iter()
        .find(|g| g["label"] == "09-8x60 all garments useful_yield_pct")
        .cloned()
        .unwrap();
    let names = plan["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["suite"] == "lectra")
        .map(|t| t["stratum"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    let mut condition_strata = Vec::new();
    for condition in ["09-4x60", "09-8x60", "09-8x120"] {
        for name in &names {
            let selected = pairs
                .iter()
                .filter(|p| {
                    p["condition"] == condition
                        && p["suite"] == "lectra"
                        && p["after"]["stratum"] == *name
                })
                .collect::<Vec<_>>();
            let paired = selected
                .iter()
                .filter_map(|p| p["change_pp"].as_f64())
                .collect::<Vec<_>>();
            let reference = selected
                .iter()
                .filter(|p| p["after"]["valid"] == true)
                .map(|p| {
                    p["after"]["efficiency"].as_f64().unwrap()
                        - p["after"]["reference"].as_f64().unwrap()
                })
                .collect::<Vec<_>>();
            condition_strata.push(json!({"condition":condition,"paired":stats(name,&paired,selected.len()),"lectra":stats(name,&reference,selected.len())}));
        }
    }
    let primary_strata = condition_strata
        .iter()
        .filter(|g| g["condition"] == "09-8x60")
        .cloned()
        .collect::<Vec<_>>();
    let old_reference = references
        .iter()
        .find(|r| r["label"] == "08-1x60 minus Lectra: all")
        .cloned()
        .unwrap();
    let new_reference = references
        .iter()
        .find(|r| r["label"] == "09-8x60 minus Lectra: all")
        .cloned()
        .unwrap();
    write(
        out.join("summary.json"),
        &json!({"garment_overall_useful":garment_primary,"garment_overall":garment_overall,"strata":primary_strata,"condition_strata":condition_strata,"production_subset_vs_lectra":production_subset,"runtime":runtimes,"production_time_gain":time_gain,"old_vs_lectra":old_reference,"new_vs_lectra":new_reference,"condition_vs_lectra":references,"schema":"beta-launch8-paired/1","study":"round09-native-portfolio","plan":plan,"executable_sha256":read(out.join("fingerprints.json"))?,"paired_groups":paired_groups,"garment_groups":garment_groups,"pairs":pairs,"rows":rows,"tie_tolerance_pp":0.1,"more_workers_use_more_cpu":true}),
    )?;
    println!("Summarized 520 native trials");
    Ok(())
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.first().map(String::as_str) {
        Some("prepare") if args.len() == 4 => prepare(
            Path::new(&args[1]),
            Path::new(&args[2]),
            Path::new(&args[3]),
        ),
        Some("run") if args.len() == 2 => run(Path::new(&args[1])),
        Some("summarize") if args.len() == 2 => summarize(Path::new(&args[1])),
        _ => bail!("prepare SAMPLE MARKER OUT | run ROOT | summarize ROOT"),
    }
}
