//! The numeric solver: damped Gauss-Newton (Levenberg-Marquardt) on the constraint residuals.
//!
//! The variables are split into independent groups, those that no chain of constraints links
//! together, and each group is solved on its own, so a drawing with many unrelated sketches
//! stays fast. When there are fewer equations than unknowns the damped step moves the geometry
//! as little as it can, which is what dragging a partly constrained shape should feel like.

use std::fmt;

use crate::expr::{ExprError, resolve_all};
use crate::model::GeomId;
use crate::model::Sketch;
use crate::residual::{arc_rule_vars, arity, eval, eval_arc_rule, vars_of};

/// The largest residual accepted as solved.
pub const TOLERANCE: f64 = 1e-9;
const MAX_ITER: usize = 200;

/// What a successful solve found.
#[derive(Debug, Clone, PartialEq)]
pub struct SolveReport {
    /// Iterations used, summed over groups.
    pub iterations: usize,
    /// The largest residual left.
    pub residual: f64,
    /// Degrees of freedom left: variables minus the rank of the constraints.
    pub dof: usize,
    /// Equations that add nothing the others do not already say (they hold, but are
    /// redundant). A redundant dimension cannot be told apart from a conflicting one until it
    /// fails, so this is a hint, not an error.
    pub redundant: usize,
}

impl SolveReport {
    /// True when nothing can move any more.
    #[must_use]
    pub fn fully_constrained(&self) -> bool {
        self.dof == 0
    }
}

/// Why a solve did not produce a result.
#[derive(Debug, Clone, PartialEq)]
pub enum SolveError {
    /// A parameter expression failed.
    Parameter(ExprError),
    /// The constraints cannot all hold, or the solver could not find where they do. The
    /// geometry is left as it was.
    NoSolution {
        /// The smallest largest-residual reached.
        residual: f64,
        /// The index of the constraint with the largest residual, when it is a user constraint.
        worst: Option<usize>,
    },
}

impl fmt::Display for SolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parameter(e) => write!(f, "{e}"),
            Self::NoSolution { residual, .. } => {
                write!(f, "the constraints conflict (off by {residual:.3e})")
            }
        }
    }
}

impl std::error::Error for SolveError {}

impl From<ExprError> for SolveError {
    fn from(e: ExprError) -> Self {
        Self::Parameter(e)
    }
}

#[derive(Clone, Copy)]
enum EqKind {
    Con(usize),
    Arc(GeomId),
}

struct Equation {
    kind: EqKind,
    vars: Vec<usize>,
    rows: usize,
}

impl Sketch {
    /// Recomputes every dimension that has an expression, from the parameters.
    ///
    /// # Errors
    /// The [`ExprError`] of the first parameter that fails.
    pub fn refresh_dimensions(&mut self) -> Result<(), ExprError> {
        let mut defs: Vec<(String, String)> = self.params.clone();
        for c in &self.constraints {
            if let Some(d) = c.dim() {
                defs.push((
                    d.name.clone(),
                    d.expr.clone().unwrap_or_else(|| format!("{:?}", d.value)),
                ));
            }
        }
        let values = resolve_all(&defs)?;
        for c in &mut self.constraints {
            if let Some(d) = c.dim_mut() {
                if d.expr.is_some() {
                    if let Some(v) = values.get(&d.name) {
                        d.value = *v;
                    }
                }
            }
        }
        Ok(())
    }

    /// The values of all parameters: user parameters first, then dimension names.
    ///
    /// # Errors
    /// The [`ExprError`] of the first parameter that fails.
    pub fn parameter_values(&self) -> Result<Vec<(String, f64)>, ExprError> {
        let mut defs: Vec<(String, String)> = self.params.clone();
        for c in &self.constraints {
            if let Some(d) = c.dim() {
                defs.push((
                    d.name.clone(),
                    d.expr.clone().unwrap_or_else(|| format!("{:?}", d.value)),
                ));
            }
        }
        let values = resolve_all(&defs)?;
        Ok(defs
            .into_iter()
            .filter_map(|(n, _)| values.get(&n).map(|v| (n, *v)))
            .collect())
    }

    fn equations(&self) -> Vec<Equation> {
        let mut out = Vec::new();
        for (i, c) in self.constraints.iter().enumerate() {
            out.push(Equation {
                kind: EqKind::Con(i),
                vars: vars_of(self, c),
                rows: arity(c),
            });
        }
        for (g, vars) in arc_rule_vars(self) {
            out.push(Equation {
                kind: EqKind::Arc(g),
                vars,
                rows: 1,
            });
        }
        out
    }

    fn eval_eq(&self, e: &Equation, x: &[f64], out: &mut Vec<f64>) {
        match e.kind {
            EqKind::Con(i) => {
                if let Some(c) = self.constraints.get(i) {
                    eval(self, c, x, out);
                }
            }
            EqKind::Arc(g) => eval_arc_rule(self, g, x, out),
        }
    }

    /// The largest residual over all constraints at the current values.
    #[must_use]
    pub fn max_residual(&self) -> f64 {
        let mut worst: f64 = 0.0;
        for e in &self.equations() {
            let mut r = Vec::new();
            self.eval_eq(e, &self.vars, &mut r);
            for v in r {
                worst = worst.max(v.abs());
            }
        }
        worst
    }

    /// Solves the constraints, moving the geometry as little as it can.
    ///
    /// Dimension expressions are evaluated first. On failure the geometry is left as it was.
    ///
    /// # Errors
    /// [`SolveError::Parameter`] for a bad expression, [`SolveError::NoSolution`] when the
    /// constraints conflict or the solver does not converge.
    pub fn solve(&mut self) -> Result<SolveReport, SolveError> {
        self.refresh_dimensions()?;
        let eqs = self.equations();
        let n = self.vars.len();
        // Union-find over variables, joined by the equations that use them together.
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(parent: &mut [usize], mut i: usize) -> usize {
            while parent.get(i).copied().unwrap_or(i) != i {
                let up = parent.get(i).copied().unwrap_or(i);
                let grand = parent.get(up).copied().unwrap_or(up);
                if let Some(slot) = parent.get_mut(i) {
                    *slot = grand;
                }
                i = grand;
            }
            i
        }
        for e in &eqs {
            if let Some(&first) = e.vars.first() {
                for &v in e.vars.iter().skip(1) {
                    let (a, b) = (find(&mut parent, first), find(&mut parent, v));
                    if let Some(slot) = parent.get_mut(a) {
                        *slot = b;
                    }
                }
            }
        }
        let mut groups: std::collections::BTreeMap<usize, Vec<usize>> =
            std::collections::BTreeMap::new();
        for (i, e) in eqs.iter().enumerate() {
            if let Some(&first) = e.vars.first() {
                groups.entry(find(&mut parent, first)).or_default().push(i);
            }
        }
        let original = self.vars.clone();
        let mut x = self.vars.clone();
        let mut report = SolveReport {
            iterations: 0,
            residual: 0.0,
            dof: n,
            redundant: 0,
        };
        let mut rank_total = 0;
        for members in groups.values() {
            let group: Vec<&Equation> = members.iter().filter_map(|&i| eqs.get(i)).collect();
            match self.solve_group(&group, &mut x) {
                Ok(g) => {
                    report.iterations += g.iterations;
                    report.residual = report.residual.max(g.residual);
                    report.redundant += g.rows.saturating_sub(g.rank);
                    rank_total += g.rank;
                }
                Err((residual, worst)) => {
                    self.vars = original;
                    return Err(SolveError::NoSolution { residual, worst });
                }
            }
        }
        report.dof = n.saturating_sub(rank_total);
        self.vars = x;
        Ok(report)
    }

    fn solve_group(
        &self,
        group: &[&Equation],
        x: &mut [f64],
    ) -> Result<GroupResult, (f64, Option<usize>)> {
        let mut vars: Vec<usize> = group.iter().flat_map(|e| e.vars.iter().copied()).collect();
        vars.sort_unstable();
        vars.dedup();
        let nv = vars.len();
        let rows: usize = group.iter().map(|e| e.rows).sum();
        let local = |v: usize| vars.binary_search(&v).unwrap_or(0);

        let residuals = |x: &[f64]| -> Vec<f64> {
            let mut r = Vec::with_capacity(rows);
            for e in group {
                self.eval_eq(e, x, &mut r);
            }
            r
        };
        let max_abs = |r: &[f64]| r.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        let cost = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();

        let jacobian = |x: &mut [f64]| -> Vec<f64> {
            let mut j = vec![0.0; rows * nv];
            let mut row0 = 0;
            for e in group {
                for &v in &e.vars {
                    let orig = x.get(v).copied().unwrap_or(0.0);
                    let h = 1e-6 * orig.abs().max(1.0);
                    let mut plus = Vec::with_capacity(e.rows);
                    let mut minus = Vec::with_capacity(e.rows);
                    if let Some(s) = x.get_mut(v) {
                        *s = orig + h;
                    }
                    self.eval_eq(e, x, &mut plus);
                    if let Some(s) = x.get_mut(v) {
                        *s = orig - h;
                    }
                    self.eval_eq(e, x, &mut minus);
                    if let Some(s) = x.get_mut(v) {
                        *s = orig;
                    }
                    let col = local(v);
                    for k in 0..e.rows {
                        let d = (plus.get(k).copied().unwrap_or(0.0)
                            - minus.get(k).copied().unwrap_or(0.0))
                            / (2.0 * h);
                        if let Some(slot) = j.get_mut((row0 + k) * nv + col) {
                            *slot = d;
                        }
                    }
                }
                row0 += e.rows;
            }
            j
        };

        let start = x.to_vec();
        let mut r = residuals(x);
        let mut iterations = 0;
        let mut lambda = 1e-3;
        while max_abs(&r) > TOLERANCE && iterations < MAX_ITER {
            iterations += 1;
            let j = jacobian(x);
            // Normal equations: A = J^T J, g = J^T r.
            let mut a = vec![0.0; nv * nv];
            let mut g = vec![0.0; nv];
            for row in 0..rows {
                let jr = j.get(row * nv..(row + 1) * nv).unwrap_or(&[]);
                let rv = r.get(row).copied().unwrap_or(0.0);
                for (p, jp) in jr.iter().enumerate() {
                    if *jp == 0.0 {
                        continue;
                    }
                    if let Some(gp) = g.get_mut(p) {
                        *gp += jp * rv;
                    }
                    for (q, jq) in jr.iter().enumerate() {
                        if let Some(slot) = a.get_mut(p * nv + q) {
                            *slot += jp * jq;
                        }
                    }
                }
            }
            let c0 = cost(&r);
            let mut accepted = false;
            for _ in 0..40 {
                let mut damped = a.clone();
                for d in 0..nv {
                    if let Some(slot) = damped.get_mut(d * nv + d) {
                        *slot += lambda * (1.0 + *slot);
                    }
                }
                let rhs: Vec<f64> = g.iter().map(|v| -v).collect();
                let Some(step) = cholesky_solve(&mut damped, &rhs, nv) else {
                    lambda *= 10.0;
                    continue;
                };
                let mut trial = x.to_vec();
                for (k, &v) in vars.iter().enumerate() {
                    if let Some(t) = trial.get_mut(v) {
                        *t += step.get(k).copied().unwrap_or(0.0);
                    }
                }
                let rt = residuals(&trial);
                if cost(&rt) < c0 {
                    x.copy_from_slice(&trial);
                    r = rt;
                    lambda = (lambda * 0.3).max(1e-12);
                    accepted = true;
                    break;
                }
                lambda *= 4.0;
                if lambda > 1e14 {
                    break;
                }
            }
            if !accepted {
                break;
            }
        }
        let residual = max_abs(&r);
        if residual > TOLERANCE {
            // Report the worst constraint, then put the group back.
            let worst = self.worst_user_constraint(group, x);
            x.copy_from_slice(&start);
            return Err((residual, worst));
        }
        let j = jacobian(x);
        let rank = matrix_rank(&j, rows, nv);
        Ok(GroupResult {
            iterations,
            residual,
            rank,
            rows,
        })
    }

    fn worst_user_constraint(&self, group: &[&Equation], x: &[f64]) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for e in group {
            if let EqKind::Con(i) = e.kind {
                let mut r = Vec::new();
                self.eval_eq(e, x, &mut r);
                let m = r.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
                if best.is_none_or(|(b, _)| m > b) {
                    best = Some((m, i));
                }
            }
        }
        best.map(|(_, i)| i)
    }

    /// The degrees of freedom at the current values, without moving anything.
    #[must_use]
    pub fn degrees_of_freedom(&self) -> usize {
        let mut copy = self.clone();
        copy.solve().map_or(self.vars.len(), |r| r.dof)
    }

    /// The constraint the solver would call the most violated at the current values.
    #[must_use]
    pub fn most_violated(&self) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for (i, c) in self.constraints.iter().enumerate() {
            let mut r = Vec::new();
            eval(self, c, &self.vars, &mut r);
            let m = r.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
            if m > TOLERANCE && best.is_none_or(|(b, _)| m > b) {
                best = Some((m, i));
            }
        }
        best.map(|(_, i)| i)
    }
}

struct GroupResult {
    iterations: usize,
    residual: f64,
    rank: usize,
    rows: usize,
}

/// Solves `A x = b` for a symmetric positive definite `A` (row-major, `n` by `n`), overwriting
/// `A` with its factor. `None` when `A` is not positive definite.
fn cholesky_solve(a: &mut [f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    for i in 0..n {
        for j in 0..=i {
            let mut sum = *a.get(i * n + j)?;
            for k in 0..j {
                sum -= a.get(i * n + k)? * a.get(j * n + k)?;
            }
            if i == j {
                if sum <= 0.0 || !sum.is_finite() {
                    return None;
                }
                *a.get_mut(i * n + j)? = sum.sqrt();
            } else {
                let d = *a.get(j * n + j)?;
                *a.get_mut(i * n + j)? = sum / d;
            }
        }
    }
    let mut y = vec![0.0; n];
    for i in 0..n {
        let mut sum = *b.get(i)?;
        for k in 0..i {
            sum -= a.get(i * n + k)? * y.get(k)?;
        }
        *y.get_mut(i)? = sum / a.get(i * n + i)?;
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut sum = *y.get(i)?;
        for k in i + 1..n {
            sum -= a.get(k * n + i)? * x.get(k)?;
        }
        *x.get_mut(i)? = sum / a.get(i * n + i)?;
    }
    Some(x)
}

/// The numerical rank of a `rows` by `cols` row-major matrix, by elimination with full pivoting.
fn matrix_rank(m: &[f64], rows: usize, cols: usize) -> usize {
    let mut a = m.to_vec();
    let scale = a.iter().fold(0.0_f64, |s, v| s.max(v.abs()));
    if scale == 0.0 {
        return 0;
    }
    let eps = scale * 1e-7;
    let mut rank = 0;
    let mut used_rows = vec![false; rows];
    let mut used_cols = vec![false; cols];
    while rank < rows.min(cols) {
        let mut best = (0.0, 0, 0);
        for r in 0..rows {
            if used_rows.get(r).copied().unwrap_or(true) {
                continue;
            }
            for c in 0..cols {
                if used_cols.get(c).copied().unwrap_or(true) {
                    continue;
                }
                let v = a.get(r * cols + c).copied().unwrap_or(0.0).abs();
                if v > best.0 {
                    best = (v, r, c);
                }
            }
        }
        if best.0 <= eps {
            break;
        }
        let (_, pr, pc) = best;
        let pivot = a.get(pr * cols + pc).copied().unwrap_or(1.0);
        for r in 0..rows {
            if r == pr || used_rows.get(r).copied().unwrap_or(true) {
                continue;
            }
            let f = a.get(r * cols + pc).copied().unwrap_or(0.0) / pivot;
            if f == 0.0 {
                continue;
            }
            for c in 0..cols {
                let sub = a.get(pr * cols + c).copied().unwrap_or(0.0) * f;
                if let Some(slot) = a.get_mut(r * cols + c) {
                    *slot -= sub;
                }
            }
        }
        if let Some(u) = used_rows.get_mut(pr) {
            *u = true;
        }
        if let Some(u) = used_cols.get_mut(pc) {
            *u = true;
        }
        rank += 1;
    }
    rank
}
