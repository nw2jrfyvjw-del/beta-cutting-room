//! Score Quick scans of the synthetic photo set: landmark errors in both
//! directions (x across the reference sheet, y along it), tape-like length
//! and width spans, outline distance, marks and the reference verdict.
//!
//! cargo run --release -p beta-pattern-digitize --example sim_evaluate -- SET_DIR OUT.json [LABEL]
//!
//! Standalone on purpose: it uses only `quick::scan_bytes` and JSON, so the
//! same file also builds against older versions for a before/after table.
use anyhow::{Context, Result};
use beta_pattern_digitize::quick::{self, Options};
use serde_json::{Value, json};
use std::path::Path;

type Pt = [f64; 2];
fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn seg_closest(p: Pt, a: Pt, b: Pt) -> Pt {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0] * d[0] + d[1] * d[1];
    let t = if l > 0. {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0., 1.)
    } else {
        0.
    };
    [a[0] + t * d[0], a[1] + t * d[1]]
}
fn closest(p: Pt, poly: &[Pt]) -> Pt {
    let mut best = poly[0];
    let mut bd = f64::INFINITY;
    for i in 0..poly.len() {
        let q = seg_closest(p, poly[i], poly[(i + 1) % poly.len()]);
        let d = dist(p, q);
        if d < bd {
            bd = d;
            best = q;
        }
    }
    best
}
fn area(p: &[Pt]) -> f64 {
    (0..p.len())
        .map(|i| {
            let q = p[(i + 1) % p.len()];
            p[i][0] * q[1] - p[i][1] * q[0]
        })
        .sum::<f64>()
        / 2.
}
/// Points every `step` mm around a closed outline.
fn sample(poly: &[Pt], step: f64) -> Vec<Pt> {
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let n = (dist(a, b) / step).ceil().max(1.) as usize;
        for k in 0..n {
            let t = k as f64 / n as f64;
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out
}
/// Point at signed arc length `s` from vertex `i` along the closed outline.
fn walk(poly: &[Pt], i: usize, s: f64) -> Pt {
    let n = poly.len();
    let (mut k, mut left) = (i, s.abs());
    loop {
        let j = if s >= 0. {
            (k + 1) % n
        } else {
            (k + n - 1) % n
        };
        let d = dist(poly[k], poly[j]);
        if d >= left || d == 0. && left == 0. {
            let t = if d > 0. { left / d } else { 0. };
            return [
                poly[k][0] + t * (poly[j][0] - poly[k][0]),
                poly[k][1] + t * (poly[j][1] - poly[k][1]),
            ];
        }
        left -= d;
        k = j;
        if k == i {
            return poly[i];
        }
    }
}
fn fit_line(p: &[Pt]) -> (Pt, f64) {
    let n = p.len() as f64;
    let c = [
        p.iter().map(|q| q[0]).sum::<f64>() / n,
        p.iter().map(|q| q[1]).sum::<f64>() / n,
    ];
    let (mut xx, mut yy, mut xy) = (0., 0., 0.);
    for q in p {
        xx += (q[0] - c[0]).powi(2);
        yy += (q[1] - c[1]).powi(2);
        xy += (q[0] - c[0]) * (q[1] - c[1]);
    }
    let a = 0.5 * (2. * xy).atan2(xx - yy);
    let nrm = [-a.sin(), a.cos()];
    (nrm, nrm[0] * c[0] + nrm[1] * c[1])
}
fn intersect(a: (Pt, f64), b: (Pt, f64)) -> Option<Pt> {
    let det = a.0[0] * b.0[1] - a.0[1] * b.0[0];
    (det.abs() > 0.05).then(|| {
        [
            (a.1 * b.0[1] - a.0[1] * b.1) / det,
            (a.0[0] * b.1 - a.1 * b.0[0]) / det,
        ]
    })
}
/// Sharp corners: turning angle between +-8 mm chords of at least 30 degrees,
/// at least 25 mm apart, with 16 mm of outline on both sides.
fn corners(poly: &[Pt]) -> Vec<usize> {
    let mut c: Vec<(usize, f64)> = (0..poly.len())
        .filter_map(|i| {
            let a = walk(poly, i, -8.);
            let b = walk(poly, i, 8.);
            let u = [poly[i][0] - a[0], poly[i][1] - a[1]];
            let v = [b[0] - poly[i][0], b[1] - poly[i][1]];
            let ang = (u[0] * v[1] - u[1] * v[0])
                .atan2(u[0] * v[0] + u[1] * v[1])
                .abs()
                .to_degrees();
            (ang >= 30.).then_some((i, ang))
        })
        .collect();
    c.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut keep: Vec<usize> = Vec::new();
    for (i, _) in c {
        if keep.iter().all(|&k| dist(poly[k], poly[i]) > 25.) {
            keep.push(i);
        }
    }
    keep.truncate(14);
    keep
}
/// Corner as the intersection of lines fitted 4..16 mm along both sides,
/// built the same way on the truth and on the recovered outline.
fn landmark(truth: &[Pt], i: usize, recovered: Option<&[Pt]>) -> Option<Pt> {
    let side = |sign: f64| -> Vec<Pt> {
        (4..=16)
            .map(|k| {
                let p = walk(truth, i, sign * k as f64);
                recovered.map_or(p, |r| closest(p, r))
            })
            .collect()
    };
    intersect(fit_line(&side(-1.)), fit_line(&side(1.)))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let dir = Path::new(&args[1]);
    let out_path = Path::new(&args[2]);
    let label = args.get(3).cloned().unwrap_or_else(|| "run".into());
    let only: Option<&String> = args.get(4);
    let names: Vec<String> = serde_json::from_slice(&std::fs::read(dir.join("index.json"))?)?;
    let mut rows = Vec::new();
    for name in &names {
        if only.is_some_and(|f| !name.contains(f.as_str())) {
            continue;
        }
        let truth: Value =
            serde_json::from_slice(&std::fs::read(dir.join(format!("{name}.truth.json")))?)?;
        let bytes = std::fs::read(dir.join(format!("{name}.jpg")))?;
        let pts = |v: &Value| -> Vec<Pt> {
            v.as_array()
                .map(|a| {
                    a.iter()
                        .map(|p| [p[0].as_f64().unwrap_or(0.), p[1].as_f64().unwrap_or(0.)])
                        .collect()
                })
                .unwrap_or_default()
        };
        let sheet = truth["sheet"].as_str().unwrap_or("a4").to_string();
        let ref_px = pts(&truth["reference_px"]);
        let ref_floor = pts(&truth["reference_floor"]);
        let mut rng = name
            .bytes()
            .fold(7_u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64));
        let mut jitter = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            ((rng % 2001) as f64 / 1000. - 1.) * 10.
        };
        // Operator taps: true corners plus up to 10 px of finger error, in the
        // order older versions require (clockwise on screen, short edge first).
        let taps: Vec<Value> = [1, 0, 3, 2]
            .iter()
            .map(|&k| json!([ref_px[k][0] + jitter(), ref_px[k][1] + jitter()]))
            .collect();
        for mode in ["auto", "corrected"] {
            let mut opt = json!({"photoId": "sim"});
            if sheet != "a4" {
                opt["sheet"] = sheet.clone().into();
            }
            if mode == "corrected" {
                opt["a4Corners"] = Value::Array(taps.clone());
            }
            let mut row = json!({"label": label, "scene": name, "mode": mode, "condition": truth["condition"], "piece": truth["piece"], "sheet": sheet});
            let options: Options = match serde_json::from_value(opt) {
                Ok(o) => o,
                Err(e) => {
                    row["error"] = format!("not supported: {e}").into();
                    rows.push(row);
                    continue;
                }
            };
            let start = std::time::Instant::now();
            let scan = match quick::scan_bytes(&bytes, &options) {
                Ok(s) => s,
                Err(e) => {
                    row["error"] = e.to_string().into();
                    rows.push(row);
                    continue;
                }
            };
            row["seconds"] = start.elapsed().as_secs_f64().into();
            let scan = serde_json::to_value(&scan)?;
            let warnings: Vec<String> = scan["warnings"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|w| w["code"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            row["warnings"] = json!(warnings);
            row["verdict"] = scan["scale"]["referenceCheck"]["verdict"].clone();
            row["reasons"] = json!(
                scan["scale"]["referenceCheck"]["reasons"]
                    .as_array()
                    .map(|a| a.iter().map(|r| r["code"].clone()).collect::<Vec<_>>())
                    .unwrap_or_default()
            );
            row["tilt_measured_deg"] = scan["scale"]["referenceCheck"]["tiltDeg"].clone();
            row["check"] = scan["scale"]["referenceCheck"].clone();
            // Frame: match reported corners to the true ones (identification only).
            let reported = pts(&scan["scale"]["referenceCorners"][0]);
            if reported.len() != 4 {
                row["error"] = "no reference corners".into();
                rows.push(row);
                continue;
            }
            let m: Vec<usize> = reported
                .iter()
                .map(|r| {
                    (0..4)
                        .min_by(|&a, &b| dist(*r, ref_px[a]).total_cmp(&dist(*r, ref_px[b])))
                        .unwrap()
                })
                .collect();
            row["reference_corner_error_px"] = json!(
                reported
                    .iter()
                    .zip(&m)
                    .map(|(r, &k)| dist(*r, ref_px[k]))
                    .fold(0., f64::max)
            );
            let (f0, f1, f3) = (ref_floor[m[0]], ref_floor[m[1]], ref_floor[m[3]]);
            let ex = {
                let d = dist(f0, f1);
                [(f1[0] - f0[0]) / d, (f1[1] - f0[1]) / d]
            };
            let ey = {
                let d = dist(f0, f3);
                [-(f3[0] - f0[0]) / d, -(f3[1] - f0[1]) / d]
            };
            let to_scan = |p: Pt| {
                let v = [p[0] - f0[0], p[1] - f0[1]];
                [v[0] * ex[0] + v[1] * ex[1], v[0] * ey[0] + v[1] * ey[1]]
            };
            let tp = &truth["pieces"][0];
            let t_outline: Vec<Pt> = pts(&tp["outline"]).into_iter().map(to_scan).collect();
            let pieces = scan["pieces"].as_array().cloned().unwrap_or_default();
            let Some(best) = pieces.iter().max_by(|a, b| {
                area(&pts(&a["outline"]))
                    .abs()
                    .total_cmp(&area(&pts(&b["outline"])).abs())
            }) else {
                row["error"] = "no piece".into();
                rows.push(row);
                continue;
            };
            let r_outline = pts(&best["outline"]);
            row["pieces_found"] = pieces.len().into();
            // Outline distance, both ways, sampled every 0.5 mm.
            let mut d: Vec<f64> = sample(&t_outline, 0.5)
                .iter()
                .map(|&p| dist(p, closest(p, &r_outline)))
                .collect();
            d.extend(
                sample(&r_outline, 0.5)
                    .iter()
                    .map(|&p| dist(p, closest(p, &t_outline))),
            );
            row["outline_mean_mm"] = (d.iter().sum::<f64>() / d.len() as f64).into();
            row["outline_max_mm"] = d.iter().copied().fold(0., f64::max).into();
            row["area_error_pct"] =
                ((area(&r_outline).abs() / area(&t_outline).abs() - 1.) * 100.).into();
            // Corner landmarks.
            let mut lms = Vec::new();
            for i in corners(&t_outline) {
                if let (Some(t), Some(r)) = (
                    landmark(&t_outline, i, None),
                    landmark(&t_outline, i, Some(&r_outline)),
                ) && dist(t, t_outline[i]) < 3.
                {
                    lms.push((t, r));
                }
            }
            row["landmarks"] = json!(
                lms.iter()
                    .map(|(t, r)| json!({"truth": t, "dx": r[0] - t[0], "dy": r[1] - t[1]}))
                    .collect::<Vec<_>>()
            );
            // Tape-like spans between the landmarks farthest apart in y and in x.
            let span = |axis: usize| -> Option<(f64, f64)> {
                let mut best: Option<(usize, usize, f64)> = None;
                for a in 0..lms.len() {
                    for b in a + 1..lms.len() {
                        let s = (lms[a].0[axis] - lms[b].0[axis]).abs();
                        if best.is_none_or(|x| s > x.2) {
                            best = Some((a, b, s));
                        }
                    }
                }
                let (a, b, _) = best?;
                let t = dist(lms[a].0, lms[b].0);
                Some((t, dist(lms[a].1, lms[b].1) - t))
            };
            if let Some((t, e)) = span(1) {
                row["length_mm"] = t.into();
                row["length_error_mm"] = e.into();
            }
            if let Some((t, e)) = span(0) {
                row["width_mm"] = t.into();
                row["width_error_mm"] = e.into();
            }
            // Marks.
            let marks = best["marks"].as_array().cloned().unwrap_or_default();
            let near = |kind: &str, p: Pt| -> Option<f64> {
                marks
                    .iter()
                    .filter(|m| m["kind"] == kind)
                    .filter_map(|m| {
                        let q = m["points"].get(0)?;
                        Some(dist([q[0].as_f64()?, q[1].as_f64()?], p))
                    })
                    .filter(|d| *d < 6.)
                    .reduce(f64::min)
            };
            let notch: Vec<Option<f64>> = pts(&tp["notches"])
                .into_iter()
                .map(|p| near("notch", to_scan(p)))
                .collect();
            let drill: Vec<Option<f64>> = pts(&tp["drills"])
                .into_iter()
                .map(|p| near("drill", to_scan(p)))
                .collect();
            row["notch_found"] = notch.iter().filter(|d| d.is_some()).count().into();
            row["notch_total"] = notch.len().into();
            row["notch_error_mm"] = json!(notch.iter().flatten().collect::<Vec<_>>());
            row["drill_found"] = drill.iter().filter(|d| d.is_some()).count().into();
            row["drill_total"] = drill.len().into();
            row["drill_error_mm"] = json!(drill.iter().flatten().collect::<Vec<_>>());
            rows.push(row);
        }
        eprintln!("{name}");
    }
    std::fs::write(out_path, serde_json::to_vec_pretty(&rows)?).context("write results")?;
    Ok(())
}
