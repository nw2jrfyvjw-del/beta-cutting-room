//! Deterministic pen-up travel optimisation. Strokes retain direction and start point.
use beta_marker_core::Pt;
use serde::{Deserialize, Serialize};
fn distance(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn length(strokes: &[(Pt, Pt)], order: &[usize], start: Pt) -> f64 {
    let mut p = start;
    let mut sum = 0.;
    for &i in order {
        sum += distance(p, strokes[i].0);
        p = strokes[i].1;
    }
    sum
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TravelReport {
    pub before_mm: f64,
    pub after_mm: f64,
    pub order: Vec<usize>,
}
/// Open route: travel starts at the supplied point and does not return home.
/// Two bounded 2-opt sweeps follow nearest neighbour for up to 256 strokes.
pub fn optimise(strokes: &[(Pt, Pt)], start: Pt) -> TravelReport {
    let original: Vec<_> = (0..strokes.len()).collect();
    let before = length(strokes, &original, start);
    let mut remaining = original.clone();
    let mut order = vec![];
    let mut current = start;
    while !remaining.is_empty() {
        let at = (0..remaining.len())
            .min_by(|&a, &b| {
                distance(current, strokes[remaining[a]].0)
                    .total_cmp(&distance(current, strokes[remaining[b]].0))
            })
            .unwrap();
        let i = remaining.remove(at);
        current = strokes[i].1;
        order.push(i);
    }
    let mut best = length(strokes, &order, start);
    if order.len() <= 256 {
        for _ in 0..2 {
            let mut improved = false;
            for a in 0..order.len() {
                for b in a + 1..order.len() {
                    order[a..=b].reverse();
                    let candidate = length(strokes, &order, start);
                    if candidate + 1e-9 < best {
                        best = candidate;
                        improved = true;
                    } else {
                        order[a..=b].reverse();
                    }
                }
            }
            if !improved {
                break;
            }
        }
    }
    if best > before {
        order = original;
        best = before;
    }
    TravelReport {
        before_mm: before,
        after_mm: best,
        order,
    }
}
/// HPGL cutting strokes only: marks before contours, no title, boundary or grain guides.
/// Fold-edge cutter paths must use the existing ISO postprocessor.
pub fn hpgl_cutter(
    job: &beta_marker_core::Job,
    result: &beta_marker_core::MarkerResult,
) -> anyhow::Result<(String, TravelReport)> {
    anyhow::ensure!(
        beta_marker_core::validate(job, result).ok,
        "Cutter requires a valid marker."
    );
    anyhow::ensure!(
        !result.placements.iter().any(|p| p.on_fold),
        "Use ISO for fold-edge cutting."
    );
    let mut scene = crate::scene::build_without_guides(job, result, &Default::default())?;
    scene.texts.clear();
    for centre in std::mem::take(&mut scene.circles) {
        let points = (0..32)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / 32.;
                [centre[0] + 0.75 * a.cos(), centre[1] + 0.75 * a.sin()]
            })
            .collect();
        scene.paths.push(crate::scene::Path {
            notch_stroke: false,
            points,
            closed: true,
            pen: 1,
            colour: "#000000",
            layer: 13,
            fold_edge: None,
        });
    }
    scene
        .paths
        .retain(|p| matches!(p.layer, 1 | 4 | 8 | 13) && !p.points.is_empty());
    let mut original = scene.paths.clone();
    original.sort_by_key(|p| p.layer == 1);
    for p in &mut original {
        p.pen = 1;
    }
    let original_strokes: Vec<_> = original
        .iter()
        .map(|p| {
            (
                p.points[0],
                if p.closed {
                    p.points[0]
                } else {
                    *p.points.last().unwrap()
                },
            )
        })
        .collect();
    let before = length(
        &original_strokes,
        &(0..original_strokes.len()).collect::<Vec<_>>(),
        [0., 0.],
    );
    let mut paths = std::mem::take(&mut scene.paths);
    let mut current = [0., 0.];
    let mut after = 0.;
    for outer in [false, true] {
        let mut group = vec![];
        let mut rest = vec![];
        for p in paths {
            if (p.layer == 1) == outer {
                group.push(p)
            } else {
                rest.push(p)
            }
        }
        paths = rest;
        let strokes: Vec<_> = group
            .iter()
            .map(|p| {
                (
                    p.points[0],
                    if p.closed {
                        p.points[0]
                    } else {
                        *p.points.last().unwrap()
                    },
                )
            })
            .collect();
        let report = optimise(&strokes, current);
        after += report.after_mm;
        let mut group: Vec<_> = group.into_iter().map(Some).collect();
        for i in report.order {
            let mut p = group[i].take().unwrap();
            p.pen = 1;
            current = if p.closed {
                p.points[0]
            } else {
                *p.points.last().unwrap()
            };
            scene.paths.push(p);
        }
    }
    if after > before {
        scene.paths = original;
        after = before;
    }
    Ok((
        crate::hpgl::render(&scene, false)?,
        TravelReport {
            before_mm: crate::production::coordinate(before),
            after_mm: crate::production::coordinate(after),
            order: vec![],
        },
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn travel() {
        let strokes = [
            ([0., 0.], [0., 0.]),
            ([100., 0.], [100., 0.]),
            ([10., 0.], [10., 0.]),
            ([90., 0.], [90., 0.]),
        ];
        let r = optimise(&strokes, [0., 0.]);
        assert_eq!(r.before_mm, 270.);
        assert_eq!(r.after_mm, 100.);
        assert_eq!(r.order.len(), 4);
    }
}
