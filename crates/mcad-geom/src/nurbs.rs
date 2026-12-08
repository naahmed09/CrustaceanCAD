//! Non-uniform rational B-spline (NURBS) curves in 2D, as used by DXF SPLINE entities.
//!
//! Evaluation uses de Boor's algorithm on homogeneous coordinates. Fit-point interpolation
//! uses chord-length parameters and solves the small linear system directly.

use crate::curve2::Curve2;
use crate::vec::{Point2, Vector2};
use std::f64::consts::TAU;

/// Errors from constructing or evaluating a NURBS curve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NurbsError {
    /// Degree is zero or too large for the number of control points.
    BadDegree,
    /// Knot vector length must be `control points + degree + 1`.
    BadKnotCount,
    /// Knots must be non-decreasing.
    KnotsNotSorted,
    /// Weights must be positive and match the control point count.
    BadWeights,
    /// Interpolation needs at least `degree + 1` distinct fit points.
    TooFewFitPoints,
    /// The interpolation system is singular (for example, repeated fit points).
    Singular,
}

impl std::fmt::Display for NurbsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid NURBS: {self:?}")
    }
}

impl std::error::Error for NurbsError {}

/// A rational B-spline curve in 2D.
#[derive(Debug, Clone, PartialEq)]
pub struct NurbsCurve {
    degree: usize,
    knots: Vec<f64>,
    points: Vec<Point2>,
    weights: Vec<f64>,
}

impl NurbsCurve {
    /// Builds a curve, validating degree, knots and weights. `weights` may be empty for a
    /// non-rational curve (all weights 1).
    pub fn new(
        degree: usize,
        knots: Vec<f64>,
        points: Vec<Point2>,
        weights: Vec<f64>,
    ) -> Result<Self, NurbsError> {
        let n = points.len();
        if degree == 0 || n == 0 || degree >= n {
            return Err(NurbsError::BadDegree);
        }
        if knots.len() != n + degree + 1 {
            return Err(NurbsError::BadKnotCount);
        }
        if knots.windows(2).any(|w| w[0] > w[1]) {
            return Err(NurbsError::KnotsNotSorted);
        }
        let weights = if weights.is_empty() {
            vec![1.0; n]
        } else if weights.len() == n && weights.iter().all(|w| *w > 0.0 && w.is_finite()) {
            weights
        } else {
            return Err(NurbsError::BadWeights);
        };
        Ok(Self {
            degree,
            knots,
            points,
            weights,
        })
    }

    /// The degree.
    pub fn degree(&self) -> usize {
        self.degree
    }

    /// Control points.
    pub fn control_points(&self) -> &[Point2] {
        &self.points
    }

    /// Weights, one per control point (all 1 for a non-rational curve).
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    /// Knot vector.
    pub fn knots(&self) -> &[f64] {
        &self.knots
    }

    /// Parameter domain `[knots[p], knots[n]]`.
    pub fn domain(&self) -> (f64, f64) {
        let n = self.points.len();
        (self.knots[self.degree], self.knots[n])
    }

    /// Knot span index for parameter `t`, clamped to the valid spans.
    fn find_span(&self, t: f64) -> usize {
        let n = self.points.len() - 1;
        let p = self.degree;
        if t >= self.knots[n + 1] {
            return n;
        }
        if t <= self.knots[p] {
            return p;
        }
        let (mut lo, mut hi) = (p, n + 1);
        let mut mid = (lo + hi) / 2;
        while t < self.knots[mid] || t >= self.knots[mid + 1] {
            if t < self.knots[mid] {
                hi = mid;
            } else {
                lo = mid;
            }
            mid = (lo + hi) / 2;
        }
        mid
    }

    /// Insert knot `u` once and return the new curve (knot insertion leaves the shape unchanged).
    pub fn insert_knot(&self, u: f64) -> Self {
        let p = self.degree;
        let k = self.find_span(u);
        let n = self.points.len();
        // Homogeneous control points.
        let hw: Vec<(f64, f64, f64)> = self
            .points
            .iter()
            .zip(&self.weights)
            .map(|(q, w)| (q.x * w, q.y * w, *w))
            .collect();
        let mut new_hw = Vec::with_capacity(n + 1);
        for i in 0..=n {
            if i <= k - p {
                new_hw.push(hw[i]);
            } else if i > k {
                new_hw.push(hw[i - 1]);
            } else {
                let denom = self.knots[i + p] - self.knots[i];
                let a = if denom == 0.0 {
                    0.0
                } else {
                    (u - self.knots[i]) / denom
                };
                let (x0, y0, w0) = hw[i - 1];
                let (x1, y1, w1) = hw[i];
                new_hw.push((
                    (1.0 - a) * x0 + a * x1,
                    (1.0 - a) * y0 + a * y1,
                    (1.0 - a) * w0 + a * w1,
                ));
            }
        }
        let mut knots = self.knots.clone();
        knots.insert(k + 1, u);
        let points = new_hw
            .iter()
            .map(|(x, y, w)| Point2::new(x / w, y / w))
            .collect();
        let weights = new_hw.iter().map(|(_, _, w)| *w).collect();
        Self {
            degree: p,
            knots,
            points,
            weights,
        }
    }

    /// Global interpolation through `fit` points with chord-length parameters. The curve
    /// passes through every fit point exactly, up to solver rounding.
    pub fn interpolate(fit: &[Point2], degree: usize) -> Result<Self, NurbsError> {
        let m = fit.len();
        if m < degree + 1 || degree == 0 {
            return Err(NurbsError::TooFewFitPoints);
        }
        // Chord-length parameters in [0, 1].
        let mut params = vec![0.0];
        for w in fit.windows(2) {
            let d = (w[1] - w[0]).length();
            params.push(params.last().copied().unwrap_or(0.0) + d);
        }
        let total = params.last().copied().unwrap_or(0.0);
        if total <= 0.0 {
            return Err(NurbsError::Singular);
        }
        for t in params.iter_mut() {
            *t /= total;
        }
        // Averaged knot vector (standard interpolation construction).
        let mut knots = vec![0.0; degree + 1];
        for j in 1..(m - degree) {
            let s: f64 = params[j..j + degree].iter().sum();
            knots.push(s / degree as f64);
        }
        knots.extend(std::iter::repeat_n(1.0, degree + 1));
        // Solve the collocation system A * P = fit.
        let mut a = vec![vec![0.0; m]; m];
        for (row, &t) in a.iter_mut().zip(&params) {
            let span = find_span_raw(&knots, m, degree, t);
            let basis = basis_funcs(&knots, degree, span, t);
            for (k, b) in basis.iter().enumerate() {
                if let Some(cell) = row.get_mut(span - degree + k) {
                    *cell = *b;
                }
            }
        }
        let xs = solve(&a, &fit.iter().map(|q| q.x).collect::<Vec<_>>())?;
        let ys = solve(&a, &fit.iter().map(|q| q.y).collect::<Vec<_>>())?;
        let points = xs
            .iter()
            .zip(&ys)
            .map(|(x, y)| Point2::new(*x, *y))
            .collect();
        Self::new(degree, knots, points, Vec::new())
    }

    /// Exact rational representation of a full circle (degree 2, nine control points).
    pub fn circle(center: Point2, radius: f64) -> Self {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let c = center;
        let r = radius;
        let pts = [
            (r, 0.0),
            (r, r),
            (0.0, r),
            (-r, r),
            (-r, 0.0),
            (-r, -r),
            (0.0, -r),
            (r, -r),
            (r, 0.0),
        ]
        .iter()
        .map(|(x, y)| Point2::new(c.x + x, c.y + y))
        .collect();
        let weights = vec![1.0, w, 1.0, w, 1.0, w, 1.0, w, 1.0];
        let knots = vec![
            0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
        ];
        Self {
            degree: 2,
            knots,
            points: pts,
            weights,
        }
    }

    /// Fits a 2D point at parameter `t` (no clamping beyond the domain).
    fn point_at(&self, t: f64) -> Point2 {
        let p = self.degree;
        let span = self.find_span(t);
        let basis = basis_funcs(&self.knots, p, span, t);
        let mut x = 0.0;
        let mut y = 0.0;
        let mut w = 0.0;
        for (k, b) in basis.iter().enumerate() {
            let i = span - p + k;
            let bw = b * self.weights[i];
            x += bw * self.points[i].x;
            y += bw * self.points[i].y;
            w += bw;
        }
        Point2::new(x / w, y / w)
    }
}

/// Span index for a raw knot vector (used during interpolation, before a curve exists).
fn find_span_raw(knots: &[f64], n_points: usize, p: usize, t: f64) -> usize {
    let n = n_points - 1;
    if t >= knots[n + 1] {
        return n;
    }
    if t <= knots[p] {
        return p;
    }
    let (mut lo, mut hi) = (p, n + 1);
    let mut mid = (lo + hi) / 2;
    while t < knots[mid] || t >= knots[mid + 1] {
        if t < knots[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
        mid = (lo + hi) / 2;
    }
    mid
}

/// The `p+1` non-zero B-spline basis functions at `t` for knot span `span` (Cox–de Boor).
fn basis_funcs(knots: &[f64], p: usize, span: usize, t: f64) -> Vec<f64> {
    let mut n = vec![0.0; p + 1];
    let mut left = vec![0.0; p + 1];
    let mut right = vec![0.0; p + 1];
    n[0] = 1.0;
    for j in 1..=p {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let denom = right[r + 1] + left[j - r];
            let temp = if denom == 0.0 { 0.0 } else { n[r] / denom };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    n
}

/// Solves `a * x = b` by Gaussian elimination with partial pivoting.
fn solve(a: &[Vec<f64>], b: &[f64]) -> Result<Vec<f64>, NurbsError> {
    let n = b.len();
    let mut m: Vec<Vec<f64>> = a
        .iter()
        .zip(b)
        .map(|(row, rhs)| {
            let mut r = row.clone();
            r.push(*rhs);
            r
        })
        .collect();
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))
            .ok_or(NurbsError::Singular)?;
        if m[pivot][col].abs() < 1e-14 {
            return Err(NurbsError::Singular);
        }
        m.swap(col, pivot);
        for row in 0..n {
            if row != col {
                let f = m[row][col] / m[col][col];
                if f != 0.0 {
                    let pivot_row = m[col].clone();
                    for (cell, pv) in m[row].iter_mut().zip(pivot_row).skip(col) {
                        *cell -= f * pv;
                    }
                }
            }
        }
    }
    Ok((0..n).map(|i| m[i][n] / m[i][i]).collect())
}

impl Curve2 for NurbsCurve {
    fn eval(&self, t: f64) -> Point2 {
        let (a, b) = self.domain();
        self.point_at(t.clamp(a, b))
    }
    fn param_range(&self) -> (f64, f64) {
        self.domain()
    }
    fn length(&self) -> f64 {
        let pts = self.tessellate(1e-6);
        pts.windows(2).map(|w| (w[1] - w[0]).length()).sum()
    }
    fn bbox(&self) -> (Point2, Point2) {
        // The control polygon's convex hull contains the curve (true for positive weights).
        let mut lo = Point2::new(f64::INFINITY, f64::INFINITY);
        let mut hi = Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in &self.points {
            lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
        }
        (lo, hi)
    }
    fn closest_point(&self, p: Point2) -> (f64, Point2) {
        // The foot-point function g(t) = (C(t) - p) . C'(t) is the derivative of half the squared
        // distance. Its sign changes from negative to positive mark the local minima of the
        // distance. Sampling the sign of g finds them even where the distance changes so fast
        // between samples that its own samples miss the minimum (the distance itself does not).
        let (a, b) = self.domain();
        let n = 2000;
        let h = (b - a) * 1e-7;
        let g = |t: f64| {
            let lo = (t - h).max(a);
            let hi = (t + h).min(b);
            let d1 = (self.eval(hi) - self.eval(lo)) * (1.0 / (hi - lo));
            (self.eval(t) - p).dot(d1)
        };
        let ts: Vec<f64> = (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect();
        let gs: Vec<f64> = ts.iter().map(|&t| g(t)).collect();
        let mut candidates: Vec<f64> = vec![a, b];
        for i in 0..n {
            let (g0, g1) = (gs[i], gs[i + 1]);
            if g0 < 0.0 && g1 >= 0.0 {
                let (mut lo, mut hi) = (ts[i], ts[i + 1]);
                for _ in 0..80 {
                    let mid = (lo + hi) / 2.0;
                    if g(mid) < 0.0 {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                candidates.push((lo + hi) / 2.0);
            }
        }
        let mut best = (a, self.eval(a));
        let mut best_d = f64::INFINITY;
        for t in candidates {
            let q = self.eval(t);
            let dq = (q - p).length();
            if dq < best_d {
                best_d = dq;
                best = (t, q);
            }
        }
        best
    }
    fn tessellate(&self, chord_tol: f64) -> Vec<Point2> {
        // Uniform sampling refined where the midpoint error exceeds the tolerance.
        let (a, b) = self.domain();
        let mut out = vec![(a, self.point_at(a))];
        let mut stack: Vec<(f64, f64)> = Vec::new();
        let steps = (self.points.len() * 8).max(16);
        let mut ts: Vec<f64> = (0..=steps)
            .map(|i| a + (b - a) * i as f64 / steps as f64)
            .collect();
        ts.dedup();
        for w in ts.windows(2) {
            stack.push((w[0], w[1]));
        }
        stack.reverse();
        let mut refined: Vec<(f64, Point2)> = Vec::new();
        let mut depth = 0;
        while let Some((t0, t1)) = stack.pop() {
            let tm = (t0 + t1) / 2.0;
            let p0 = self.point_at(t0);
            let p1 = self.point_at(t1);
            let pm = self.point_at(tm);
            let chord_mid = Point2::new((p0.x + p1.x) / 2.0, (p0.y + p1.y) / 2.0);
            depth += 1;
            if (pm - chord_mid).length() > chord_tol && depth < 200_000 {
                stack.push((tm, t1));
                stack.push((t0, tm));
            } else {
                refined.push((t1, p1));
            }
        }
        refined.sort_by(|x, y| x.0.total_cmp(&y.0));
        out.extend(refined);
        out.into_iter().map(|(_, p)| p).collect()
    }
}

/// Whether a value is a full turn; used to keep the circle knots readable in tests.
#[allow(dead_code)]
fn is_full_turn(a: f64) -> bool {
    (a - TAU).abs() < 1e-12
}

/// Vector helper for derivative-free tangent estimates.
pub fn chord_direction(a: Point2, b: Point2) -> Option<Vector2> {
    (b - a).normalized()
}
