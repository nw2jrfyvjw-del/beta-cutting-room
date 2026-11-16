//! Bounded branch-and-bound over integer ratio/ply choices. No external solver.
use crate::{Candidate, PlanOptions};
use std::collections::HashMap;

pub(crate) struct Solution {
    pub actions: Vec<(usize, u32)>,
    pub exhausted: bool,
}

struct Search<'a> {
    candidates: &'a [Candidate],
    required: &'a [u32],
    upper: &'a [u32],
    max_passes: u32,
    opts: &'a PlanOptions,
    best: Vec<(usize, u32)>,
    best_cost: f64,
    partial: Vec<(usize, u32)>,
    partial_covered: u64,
    partial_cost: f64,
    seen: HashMap<Vec<u32>, f64>,
    remaining: usize,
    exhausted: bool,
    unit_bound: f64,
    weights: Vec<f64>,
    capacity: Vec<u64>,
    total_capacity: u64,
}

impl Search<'_> {
    // A feasible dual price per size bounds fabric use. Capacity independently
    // bounds the number of lays. Neither bound assumes exact quantity equality.
    fn bound(&self, made: &[u32], action: Option<(usize, u32)>) -> f64 {
        let mut missing = 0u64;
        let mut weighted = 0.0;
        let mut lays = 0u64;
        for (i, (&n, &q)) in made.iter().zip(self.required).enumerate() {
            let n = n + action.map_or(0, |(c, p)| self.candidates[c].ratio[i] * p);
            let need = u64::from(q.saturating_sub(n));
            if need > 0 && self.capacity[i] == 0 {
                return f64::INFINITY;
            }
            missing += need;
            weighted += need as f64 * self.weights[i];
            if need > 0 {
                lays = lays.max(need.div_ceil(self.capacity[i]));
            }
        }
        if missing == 0 {
            return 0.0;
        }
        if self.total_capacity == 0 {
            return f64::INFINITY;
        }
        lays = lays.max(missing.div_ceil(self.total_capacity));
        weighted.max(missing as f64 * self.unit_bound) + lays as f64 * self.opts.lay_cost_m
    }

    fn cost(&self, i: usize, p: u32) -> f64 {
        self.opts.pass_mm(self.candidates[i].length) * f64::from(p) / 1000.0 + self.opts.lay_cost_m
    }

    /// fix13a (C13-08): fewest passes allowed for this ratio now: the minimum, or all it can
    /// still take when that is less.
    fn min_p(&self, cap: u32) -> u32 {
        self.opts.min_passes_per_lay.max(1).min(cap)
    }

    fn max_p(&self, i: usize, made: &[u32]) -> u32 {
        self.candidates[i]
            .ratio
            .iter()
            .zip(made)
            .zip(self.upper)
            .filter(|((r, _), _)| **r > 0)
            .map(|((r, n), upper)| (upper - n) / r)
            .min()
            .unwrap_or(0)
            .min(self.max_passes)
    }

    fn add(&self, made: &[u32], i: usize, p: u32) -> Vec<u32> {
        made.iter()
            .zip(&self.candidates[i].ratio)
            .map(|(n, r)| n + r * p)
            .collect()
    }

    fn covered(&self, made: &[u32]) -> u64 {
        made.iter()
            .zip(self.required)
            .map(|(n, q)| u64::from((*n).min(*q)))
            .sum()
    }

    fn record(&mut self, made: &[u32], cost: f64, path: &[(usize, u32)]) -> bool {
        let covered = self.covered(made);
        if covered > self.partial_covered
            || (covered == self.partial_covered && cost < self.partial_cost)
        {
            self.partial_covered = covered;
            self.partial_cost = cost;
            self.partial = path.to_vec();
        }
        let complete = made.iter().zip(self.required).all(|(n, q)| n >= q);
        if complete && cost < self.best_cost {
            self.best_cost = cost;
            self.best = path.to_vec();
        }
        complete
    }

    fn greedy(&mut self, first: Option<usize>) {
        let mut made = vec![0; self.required.len()];
        let mut path = Vec::new();
        let mut cost = 0.0;
        for step in 0..10_000 {
            if self.record(&made, cost, &path) {
                break;
            }
            let covered = self.covered(&made);
            let mut best = None;
            for i in 0..self.candidates.len() {
                if step == 0 && first.is_some_and(|v| v != i) {
                    continue;
                }
                if !self.candidates[i].length.is_finite() {
                    continue;
                }
                let max_p = self.max_p(i, &made);
                // Stop at the first quantity target reached; later steps repair the rest.
                let p = self.candidates[i]
                    .ratio
                    .iter()
                    .zip(&made)
                    .zip(self.required)
                    .filter(|((r, n), q)| **r > 0 && n < q)
                    .map(|((r, n), q)| (q - n).div_ceil(*r))
                    .min()
                    .unwrap_or(0)
                    .min(max_p);
                if p == 0 {
                    continue;
                }
                let p = p.max(self.min_p(max_p));
                let next = self.add(&made, i, p);
                let gain = self.covered(&next) - covered;
                if gain == 0 {
                    continue;
                }
                let score = self.cost(i, p) / gain as f64;
                if best.as_ref().is_none_or(|(_, _, _, s)| score < *s) {
                    best = Some((i, p, next, score));
                }
            }
            let Some((i, p, next, _)) = best else {
                break;
            };
            cost += self.cost(i, p);
            path.push((i, p));
            made = next;
        }
        self.record(&made, cost, &path);
    }

    fn repeated_ratio(&mut self, i: usize) {
        let c = &self.candidates[i];
        if !c.length.is_finite() {
            return;
        }
        let mut plies = 0;
        for (&q, &r) in self.required.iter().zip(&c.ratio) {
            if q > 0 && r == 0 {
                return;
            }
            if r > 0 {
                plies = plies.max(q.div_ceil(r));
            }
        }
        if c.ratio
            .iter()
            .zip(self.upper)
            .any(|(r, u)| u64::from(*r) * u64::from(plies) > u64::from(*u))
        {
            return;
        }
        let mut made = vec![0; self.required.len()];
        let mut cost = 0.0;
        let mut path = Vec::new();
        // fix13a (C13-08): with a fewest-passes rule, split the passes evenly (35, 34, 34)
        // instead of leaving a small last lay (50, 50, 3).
        let lays = plies.div_ceil(self.max_passes.max(1));
        let even = self.opts.min_passes_per_lay > 1 && lays > 1;
        while plies > 0 && path.len() < 10_000 {
            let p = if even {
                plies
                    .div_ceil(lays - path.len() as u32)
                    .min(self.max_passes)
            } else {
                plies.min(self.max_passes)
            };
            if p == 0 {
                return;
            }
            made = self.add(&made, i, p);
            cost += self.cost(i, p);
            path.push((i, p));
            plies -= p;
        }
        self.record(&made, cost, &path);
    }

    fn visit(&mut self, made: Vec<u32>, cost: f64, path: &mut Vec<(usize, u32)>) {
        if self.remaining == 0 {
            self.exhausted = false;
            return;
        }
        self.remaining -= 1;
        if self.record(&made, cost, path) {
            return;
        }
        if path.len() >= 256 {
            self.exhausted = false;
            return;
        }
        if cost + self.bound(&made, None) >= self.best_cost - 1e-10 {
            return;
        }
        if self.seen.get(&made).is_some_and(|v| *v <= cost) {
            return;
        }
        self.seen.insert(made.clone(), cost);
        // Any complete continuation must include a marker for this unmet size.
        // Lays commute, so exploring it first loses no feasible combination.
        let pivot = made
            .iter()
            .zip(self.required)
            .enumerate()
            .filter(|(_, (n, q))| n < q)
            .max_by_key(|(_, (n, q))| *q - *n)
            .map(|(i, _)| i);
        let Some(pivot) = pivot else {
            return;
        };
        let covered = self.covered(&made);
        let mut moves = Vec::new();
        for (i, c) in self.candidates.iter().enumerate() {
            if c.ratio[pivot] == 0 || !c.length.is_finite() {
                continue;
            }
            // Additional plies after satisfying every size in this ratio cannot help.
            let useful = c
                .ratio
                .iter()
                .zip(&made)
                .zip(self.required)
                .filter(|((r, _), _)| **r > 0)
                .map(|((r, n), q)| q.saturating_sub(*n).div_ceil(*r))
                .max()
                .unwrap_or(0);
            let max_p = self.max_p(i, &made).min(useful);
            let lo = self.min_p(max_p).max(1);
            let mut ply_choices: Vec<u32> = if max_p <= 4096 {
                (lo..=max_p).collect()
            } else {
                // Avoid allocating billions of moves for an unrealistic height limit.
                // Keep target breakpoints and report that this search is approximate.
                self.exhausted = false;
                let mut choices = vec![1, max_p];
                for ((r, n), q) in c.ratio.iter().zip(&made).zip(self.required) {
                    if *r == 0 {
                        continue;
                    }
                    let target = q.saturating_sub(*n).div_ceil(*r);
                    choices.extend([target.saturating_sub(1), target, target.saturating_add(1)]);
                }
                choices.retain(|p| *p >= lo && *p <= max_p);
                choices
            };
            ply_choices.sort_unstable();
            ply_choices.dedup();
            for p in ply_choices {
                let next_cost = self.cost(i, p);
                if cost + next_cost + self.bound(&made, Some((i, p))) >= self.best_cost - 1e-10 {
                    continue;
                }
                let next_covered: u64 = made
                    .iter()
                    .zip(&c.ratio)
                    .zip(self.required)
                    .map(|((n, r), q)| u64::from((n + r * p).min(*q)))
                    .sum();
                let gain = next_covered - covered;
                moves.push((i, p, next_cost / gain as f64));
            }
        }
        moves.sort_by(|a, b| {
            a.2.total_cmp(&b.2)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.0.cmp(&b.0))
        });
        for (i, p, _) in moves {
            if self.remaining == 0 {
                self.exhausted = false;
                break;
            }
            let next_cost = cost + self.cost(i, p);
            if next_cost >= self.best_cost {
                continue;
            }
            path.push((i, p));
            self.visit(self.add(&made, i, p), next_cost, path);
            path.pop();
        }
    }
}

pub(crate) fn solve(
    candidates: &[Candidate],
    required: &[u32],
    upper: &[u32],
    max_passes: u32,
    opts: &PlanOptions,
) -> Solution {
    let unit_bound = candidates
        .iter()
        .filter(|c| c.length.is_finite())
        .map(|c| {
            opts.pass_mm(c.length) / 1000.0 / c.ratio.iter().map(|r| f64::from(*r)).sum::<f64>()
        })
        .fold(f64::INFINITY, f64::min);
    let measured: Vec<_> = candidates.iter().filter(|c| c.length.is_finite()).collect();
    let mut weights: Vec<_> = (0..required.len())
        .map(|i| {
            measured
                .iter()
                .filter(|c| {
                    c.ratio[i] > 0 && c.ratio.iter().enumerate().all(|(j, r)| j == i || *r == 0)
                })
                .map(|c| opts.pass_mm(c.length) / 1000.0 / f64::from(c.ratio[i]))
                .reduce(f64::min)
                .unwrap_or(if unit_bound.is_finite() {
                    unit_bound
                } else {
                    0.0
                })
        })
        .collect();
    // Scale all prices until every marker costs at least the garments' prices.
    // This is a feasible dual solution even when mixed markers pack much better.
    let scale = measured
        .iter()
        .map(|c| {
            let value: f64 = c
                .ratio
                .iter()
                .zip(&weights)
                .map(|(r, w)| f64::from(*r) * w)
                .sum();
            if value > 0.0 {
                (opts.pass_mm(c.length) / 1000.0) / value
            } else {
                1.0
            }
        })
        .fold(1.0, f64::min);
    weights.iter_mut().for_each(|w| *w *= scale);
    let capacity: Vec<_> = (0..required.len())
        .map(|i| {
            measured
                .iter()
                .map(|c| u64::from(c.ratio[i]) * u64::from(max_passes))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let total_capacity = measured
        .iter()
        .map(|c| c.ratio.iter().map(|r| u64::from(*r)).sum::<u64>() * u64::from(max_passes))
        .max()
        .unwrap_or(0);
    let mut search = Search {
        candidates,
        required,
        upper,
        max_passes,
        opts,
        best: Vec::new(),
        best_cost: f64::INFINITY,
        partial: Vec::new(),
        partial_covered: 0,
        partial_cost: f64::INFINITY,
        seen: HashMap::new(),
        remaining: opts.search_nodes,
        exhausted: true,
        unit_bound,
        weights,
        capacity,
        total_capacity,
    };
    search.greedy(None);
    for i in 0..candidates.len() {
        search.repeated_ratio(i);
        search.greedy(Some(i));
    }
    search.visit(vec![0; required.len()], 0.0, &mut Vec::new());
    Solution {
        actions: if search.best_cost.is_finite() {
            even_passes(search.best, max_passes, opts.min_passes_per_lay)
        } else {
            search.partial
        },
        exhausted: search.exhausted,
    }
}

/// fix14a (C14-49): lays of one marker that leave a small last lay (60, 60, 2 passes) are
/// split evenly (41, 41, 40) when the fewest-passes rule asks for it. The garments and the
/// fabric stay the same and there are never more lays, so the plan never costs more.
pub(crate) fn even_passes(
    actions: Vec<(usize, u32)>,
    max_passes: u32,
    min_passes: u32,
) -> Vec<(usize, u32)> {
    if min_passes <= 1 || max_passes == 0 {
        return actions;
    }
    let mut order: Vec<usize> = Vec::new();
    let mut groups: HashMap<usize, Vec<u32>> = HashMap::new();
    for (i, p) in &actions {
        if !groups.contains_key(i) {
            order.push(*i);
        }
        groups.entry(*i).or_default().push(*p);
    }
    let mut out = Vec::with_capacity(actions.len());
    let mut changed = false;
    for i in order {
        let passes = &groups[&i];
        let total: u32 = passes.iter().sum();
        let lays = total.div_ceil(max_passes).max(1);
        let small = passes.iter().any(|p| *p < min_passes);
        if small && lays <= passes.len() as u32 && total / lays >= min_passes.min(total) {
            let (base, extra) = (total / lays, total % lays);
            changed = true;
            for k in 0..lays {
                out.push((i, base + u32::from(k < extra)));
            }
        } else {
            out.extend(passes.iter().map(|p| (i, *p)));
        }
    }
    // Unchanged plans keep their lay order.
    if changed { out } else { actions }
}

/// Fabric plus lay cost of a set of lays.
fn plan_cost(candidates: &[Candidate], actions: &[(usize, u32)], opts: &PlanOptions) -> (f64, f64) {
    let fabric: f64 = actions
        .iter()
        .map(|(i, p)| opts.pass_mm(candidates[*i].length) * f64::from(*p) / 1000.0)
        .sum();
    (fabric, fabric + opts.lay_cost_m * actions.len() as f64)
}

fn complete(candidates: &[Candidate], actions: &[(usize, u32)], required: &[u32]) -> bool {
    let mut made = vec![0u64; required.len()];
    for (i, p) in actions {
        for (m, r) in made.iter_mut().zip(&candidates[*i].ratio) {
            *m += u64::from(*r) * u64::from(*p);
        }
    }
    made.iter().zip(required).all(|(m, q)| *m >= u64::from(*q))
}

/// fix13a (C13-08): a new marker stays only when it saves at least `marker_saving_m` and
/// `marker_saving_pct` of the plan's fabric against the best plan without it. Approved
/// markers are never dropped. Each dropped marker is named in `warnings`.
// The planner's inputs are passed through unchanged; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn drop_small_markers(
    candidates: &[Candidate],
    required: &[u32],
    upper: &[u32],
    max_passes: u32,
    opts: &PlanOptions,
    mut solution: Solution,
    name: impl Fn(usize) -> String,
    warnings: &mut Vec<String>,
) -> Solution {
    if opts.marker_saving_m <= 0.0 && opts.marker_saving_pct <= 0.0 {
        return solution;
    }
    let mut banned: Vec<usize> = Vec::new();
    for _ in 0..candidates.len() {
        if !complete(candidates, &solution.actions, required) {
            break;
        }
        let (fabric, cost) = plan_cost(candidates, &solution.actions, opts);
        let need = opts
            .marker_saving_m
            .max(fabric * opts.marker_saving_pct / 100.0);
        let mut used: Vec<usize> = solution.actions.iter().map(|(i, _)| *i).collect();
        used.sort_unstable();
        used.dedup();
        let new: Vec<usize> = used
            .into_iter()
            .filter(|i| !candidates[*i].approved)
            .collect();
        let distinct = |actions: &[(usize, u32)]| {
            let mut v: Vec<usize> = actions
                .iter()
                .map(|(i, _)| *i)
                .filter(|i| !candidates[*i].approved)
                .collect();
            v.sort_unstable();
            v.dedup();
            v.len()
        };
        // Try the new marker that cuts the fewest garments first.
        let mut order: Vec<(u64, usize)> = new
            .iter()
            .map(|i| {
                let garments: u64 = solution
                    .actions
                    .iter()
                    .filter(|(j, _)| j == i)
                    .map(|(_, p)| {
                        u64::from(*p)
                            * candidates[*i]
                                .ratio
                                .iter()
                                .map(|r| u64::from(*r))
                                .sum::<u64>()
                    })
                    .sum();
                (garments, *i)
            })
            .collect();
        order.sort_unstable();
        let mut dropped = false;
        for (_, i) in order {
            let mut without: Vec<Candidate> = candidates.to_vec();
            for b in banned.iter().chain(std::iter::once(&i)) {
                without[*b].length = f64::INFINITY;
            }
            let other = solve(&without, required, upper, max_passes, opts);
            // Only a plan with fewer new markers is "one marker fewer".
            if !complete(&without, &other.actions, required)
                || other
                    .actions
                    .iter()
                    .any(|(j, _)| !without[*j].length.is_finite())
                || distinct(&other.actions) >= new.len()
            {
                continue;
            }
            let (_, other_cost) = plan_cost(candidates, &other.actions, opts);
            let saving = other_cost - cost;
            if saving < need {
                warnings.push(format!(
                    // fix14a (C14-43): plain words ("A marker with S 1 was not made ...").
                    "A marker with {} was not made: it saved only {:.2} m, less than the {:.2} m needed for a new marker. One marker fewer to make and check.",
                    name(i),
                    saving.max(0.0),
                    need
                ));
                banned.push(i);
                solution = other;
                dropped = true;
                break;
            }
        }
        if !dropped {
            break;
        }
    }
    solution
}
