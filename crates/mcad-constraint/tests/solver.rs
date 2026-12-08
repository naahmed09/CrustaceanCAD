//! End-to-end checks of the solver on small sketches.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mcad_constraint::{AutoOptions, Constraint, Dim, Geom, GeomId, Sketch, SolveError};

fn ends(s: &Sketch, g: GeomId) -> ((f64, f64), (f64, f64)) {
    match s.geom(g).unwrap() {
        Geom::Line { a, b } => (s.point(a).unwrap(), s.point(b).unwrap()),
        _ => panic!("not a line"),
    }
}

fn line_ends(s: &Sketch, g: GeomId) -> (mcad_constraint::PointId, mcad_constraint::PointId) {
    match s.geom(g).unwrap() {
        Geom::Line { a, b } => (a, b),
        _ => panic!("not a line"),
    }
}

/// A roughly drawn quadrilateral, the four lines unconnected.
fn rough_box() -> (Sketch, [GeomId; 4]) {
    let mut s = Sketch::new();
    let l0 = s.add_line((0.2, 0.1), (10.3, -0.2));
    let l1 = s.add_line((10.1, 0.3), (9.8, 5.2));
    let l2 = s.add_line((9.9, 5.0), (0.3, 5.3));
    let l3 = s.add_line((0.1, 5.1), (0.0, 0.0));
    (s, [l0, l1, l2, l3])
}

fn join_box(s: &mut Sketch, l: &[GeomId; 4]) {
    for i in 0..4 {
        let (_, e) = line_ends(s, l[i]);
        let (b, _) = line_ends(s, l[(i + 1) % 4]);
        s.add_constraint(Constraint::Coincident(e, b)).unwrap();
    }
}

#[test]
fn rectangle_from_a_rough_box_with_dimensions() {
    let (mut s, l) = rough_box();
    join_box(&mut s, &l);
    s.add_constraint(Constraint::Horizontal(l[0])).unwrap();
    s.add_constraint(Constraint::Horizontal(l[2])).unwrap();
    s.add_constraint(Constraint::Vertical(l[1])).unwrap();
    s.add_constraint(Constraint::Vertical(l[3])).unwrap();
    let (a0, b0) = line_ends(&s, l[0]);
    let (_, b1) = line_ends(&s, l[1]);
    let fix = s.fix_point(a0).unwrap();
    s.add_constraint(fix).unwrap();
    let w = s.dim_distance(a0, b0).unwrap();
    s.add_constraint(w).unwrap();
    let h = s.dim_distance(b0, b1).unwrap();
    s.add_constraint(h).unwrap();
    let r = s.solve().unwrap();
    assert!(r.fully_constrained(), "dof {}", r.dof);
    assert!(r.residual < 1e-9);
    // Width and height are what the dimensions say.
    let (p, q) = ends(&s, l[0]);
    let want = (10.3_f64 - 0.2).hypot(-0.2 - 0.1);
    assert!(((q.0 - p.0).hypot(q.1 - p.1) - want).abs() < 1e-7);
    // The box is closed: every joint meets.
    for i in 0..4 {
        let (_, e) = ends(&s, l[i]);
        let (b, _) = ends(&s, l[(i + 1) % 4]);
        assert!((e.0 - b.0).hypot(e.1 - b.1) < 1e-8);
    }
}

#[test]
fn changing_a_dimension_reshapes_the_drawing() {
    let (mut s, l) = rough_box();
    join_box(&mut s, &l);
    for (h, v) in [(0, 1), (2, 3)] {
        s.add_constraint(Constraint::Horizontal(l[h])).unwrap();
        s.add_constraint(Constraint::Vertical(l[v])).unwrap();
    }
    let (a0, b0) = line_ends(&s, l[0]);
    let (_, b1) = line_ends(&s, l[1]);
    let fix = s.fix_point(a0).unwrap();
    s.add_constraint(fix).unwrap();
    s.params.push(("width".into(), "40".into()));
    let mut wd = s.dim_distance(a0, b0).unwrap();
    if let Constraint::Distance(_, _, d) = &mut wd {
        d.expr = Some("width".into());
    }
    s.add_constraint(wd).unwrap();
    let mut hd = s.dim_distance(b0, b1).unwrap();
    if let Constraint::Distance(_, _, d) = &mut hd {
        d.expr = Some("width / 2 + 5".into());
    }
    s.add_constraint(hd).unwrap();
    s.solve().unwrap();
    let (p, q) = ends(&s, l[0]);
    assert!(((q.0 - p.0).hypot(q.1 - p.1) - 40.0).abs() < 1e-7);
    let (p, q) = ends(&s, l[1]);
    assert!(((q.0 - p.0).hypot(q.1 - p.1) - 25.0).abs() < 1e-7);
    // Change the parameter and solve again.
    s.params[0].1 = "60".into();
    s.solve().unwrap();
    let (p, q) = ends(&s, l[1]);
    assert!(((q.0 - p.0).hypot(q.1 - p.1) - 35.0).abs() < 1e-7);
}

#[test]
fn conflicting_dimensions_are_refused_and_leave_the_drawing_alone() {
    let mut s = Sketch::new();
    let l = s.add_line((0.0, 0.0), (10.0, 0.0));
    let (a, b) = line_ends(&s, l);
    let before = s.vars.clone();
    let c1 = Constraint::Distance(a, b, Dim::new("d1", 10.0));
    let c2 = Constraint::Distance(a, b, Dim::new("d2", 25.0));
    s.add_constraint(c1).unwrap();
    s.add_constraint(c2).unwrap();
    match s.solve() {
        Err(SolveError::NoSolution { worst, .. }) => assert!(worst.is_some()),
        other => panic!("expected a conflict, got {other:?}"),
    }
    assert_eq!(s.vars, before);
}

#[test]
fn parallel_perpendicular_and_angle() {
    let mut s = Sketch::new();
    let a = s.add_line((0.0, 0.0), (10.0, 1.0));
    let b = s.add_line((0.0, 5.0), (9.0, 7.0));
    let c = s.add_line((3.0, 0.0), (4.0, 8.0));
    s.add_constraint(Constraint::Parallel(a, b)).unwrap();
    s.add_constraint(Constraint::Perpendicular(a, c)).unwrap();
    s.solve().unwrap();
    let dir = |g| {
        let (p, q) = ends(&s, g);
        (q.0 - p.0, q.1 - p.1)
    };
    let (da, db, dc) = (dir(a), dir(b), dir(c));
    assert!((da.0 * db.1 - da.1 * db.0).abs() / (da.0.hypot(da.1) * db.0.hypot(db.1)) < 1e-8);
    assert!((da.0 * dc.0 + da.1 * dc.1).abs() / (da.0.hypot(da.1) * dc.0.hypot(dc.1)) < 1e-8);
    let ang = s.dim_angle(a, c).unwrap();
    // Perpendicular holds, so setting 90 degrees adds no change but a redundant equation.
    let mut ang = ang;
    if let Some(d) = ang.dim_mut() {
        d.value = 90.0;
    }
    s.add_constraint(ang).unwrap();
    let r = s.solve().unwrap();
    assert!(r.redundant >= 1);
}

#[test]
fn line_tangent_to_circle_and_circles_tangent() {
    let mut s = Sketch::new();
    let line = s.add_line((-5.0, 0.0), (5.0, 0.0));
    let circle = s.add_circle((0.0, 3.5), 2.0);
    let other = s.add_circle((6.0, 4.0), 1.0);
    let t1 = s.tangent(line, circle).unwrap();
    s.add_constraint(t1).unwrap();
    let t2 = s.tangent(circle, other).unwrap();
    s.add_constraint(t2).unwrap();
    s.solve().unwrap();
    let (c, r) = (s.center(circle).unwrap(), s.radius(circle).unwrap());
    let (c2, r2) = (s.center(other).unwrap(), s.radius(other).unwrap());
    let (p, q) = ends(&s, line);
    let d = ((q.0 - p.0) * (p.1 - c.1) - (p.0 - c.0) * (q.1 - p.1)).abs()
        / (q.0 - p.0).hypot(q.1 - p.1);
    assert!((d - r).abs() < 1e-7);
    assert!(((c.0 - c2.0).hypot(c.1 - c2.1) - (r + r2)).abs() < 1e-7);
}

#[test]
fn inside_tangent_is_kept_inside() {
    let mut s = Sketch::new();
    let big = s.add_circle((0.0, 0.0), 10.0);
    let small = s.add_circle((6.0, 0.5), 3.0);
    let t = s.tangent(big, small).unwrap();
    s.add_constraint(t).unwrap();
    s.solve().unwrap();
    let (c1, c2) = (s.center(big).unwrap(), s.center(small).unwrap());
    let d = (c1.0 - c2.0).hypot(c1.1 - c2.1);
    assert!((d - (s.radius(big).unwrap() - s.radius(small).unwrap())).abs() < 1e-7);
}

#[test]
fn concentric_equal_radius_and_fixed() {
    let mut s = Sketch::new();
    let a = s.add_circle((0.0, 0.0), 4.0);
    let b = s.add_circle((1.0, 1.0), 7.0);
    let (Geom::Circle { center: ca, .. }, Geom::Circle { center: cb, .. }) =
        (s.geom(a).unwrap(), s.geom(b).unwrap())
    else {
        panic!()
    };
    let fa = s.fix_point(ca).unwrap();
    s.add_constraint(fa).unwrap();
    s.add_constraint(Constraint::Concentric(a, b)).unwrap();
    s.add_constraint(Constraint::Equal(a, b)).unwrap();
    s.solve().unwrap();
    assert!(s.point(cb).unwrap().0.abs() < 1e-8);
    assert!((s.radius(a).unwrap() - s.radius(b).unwrap()).abs() < 1e-8);
    assert!(s.point(ca).unwrap().0.abs() < 1e-9);
}

#[test]
fn symmetric_points_about_a_line() {
    let mut s = Sketch::new();
    let axis = s.add_line((0.0, 0.0), (0.0, 10.0));
    let p = s.add_point(-3.0, 2.0);
    let q = s.add_point(4.5, 6.0);
    let fx = s.fix_point(p).unwrap();
    s.add_constraint(fx).unwrap();
    let (a, b) = line_ends(&s, axis);
    for pt in [a, b] {
        let f = s.fix_point(pt).unwrap();
        s.add_constraint(f).unwrap();
    }
    s.add_constraint(Constraint::Symmetric(p, q, axis)).unwrap();
    let r = s.solve().unwrap();
    assert!(r.fully_constrained());
    let q = s.point(q).unwrap();
    assert!((q.0 - 3.0).abs() < 1e-7 && (q.1 - 2.0).abs() < 1e-7);
}

#[test]
fn point_on_curve_and_radius_dimension() {
    let mut s = Sketch::new();
    let c = s.add_circle((0.0, 0.0), 5.0);
    let line = s.add_line((0.0, 0.0), (10.0, 10.0));
    let (_, end) = line_ends(&s, line);
    s.add_constraint(Constraint::PointOnCurve(end, c)).unwrap();
    let rad = s.dim_radius(c).unwrap();
    let mut rad = rad;
    rad.dim_mut().unwrap().value = 8.0;
    s.add_constraint(rad).unwrap();
    s.solve().unwrap();
    let e = s.point(end).unwrap();
    let ctr = s.center(c).unwrap();
    assert!(((e.0 - ctr.0).hypot(e.1 - ctr.1) - 8.0).abs() < 1e-7);
    assert!((s.radius(c).unwrap() - 8.0).abs() < 1e-8);
}

#[test]
fn smooth_joint_between_a_line_and_an_arc() {
    let mut s = Sketch::new();
    let line = s.add_line((-10.0, 0.0), (0.0, 0.0));
    // A quarter arc whose start is near the end of the line, but whose tangent is wrong.
    let arc = s.add_arc((0.0, 5.0), 5.0, -std::f64::consts::FRAC_PI_2 + 0.2, 0.3);
    let c = s.smooth(line, arc).unwrap();
    s.add_constraint(c).unwrap();
    s.solve().unwrap();
    assert!(s.max_residual() < 1e-9);
}

#[test]
fn arc_keeps_its_radius_while_dimensioned() {
    let mut s = Sketch::new();
    let arc = s.add_arc((0.0, 0.0), 3.0, 0.0, 1.0);
    let mut d = s.dim_radius(arc).unwrap();
    d.dim_mut().unwrap().value = 6.0;
    s.add_constraint(d).unwrap();
    s.solve().unwrap();
    assert!((s.radius(arc).unwrap() - 6.0).abs() < 1e-8);
    let Geom::Arc { center, end, .. } = s.geom(arc).unwrap() else {
        panic!()
    };
    let (c, e) = (s.point(center).unwrap(), s.point(end).unwrap());
    assert!(((e.0 - c.0).hypot(e.1 - c.1) - 6.0).abs() < 1e-7);
}

#[test]
fn bad_constraints_are_rejected_when_added() {
    let mut s = Sketch::new();
    let c = s.add_circle((0.0, 0.0), 1.0);
    let l = s.add_line((0.0, 0.0), (1.0, 0.0));
    assert!(s.add_constraint(Constraint::Horizontal(c)).is_err());
    assert!(s.add_constraint(Constraint::Parallel(c, l)).is_err());
    assert!(s.add_constraint(Constraint::Equal(c, l)).is_err());
    assert!(
        s.add_constraint(Constraint::Horizontal(GeomId(99)))
            .is_err()
    );
    assert!(s.constraints().is_empty());
}

#[test]
fn parameter_errors_surface() {
    let mut s = Sketch::new();
    let l = s.add_line((0.0, 0.0), (1.0, 0.0));
    let (a, b) = line_ends(&s, l);
    let mut d = s.dim_distance(a, b).unwrap();
    d.dim_mut().unwrap().expr = Some("missing * 2".into());
    s.add_constraint(d).unwrap();
    assert!(matches!(s.solve(), Err(SolveError::Parameter(_))));
}

#[test]
fn autoconstrain_finds_a_rectangle() {
    let mut s = Sketch::new();
    // Exactly drawn rectangle of four loose lines.
    let l0 = s.add_line((0.0, 0.0), (8.0, 0.0));
    let l1 = s.add_line((8.0, 0.0), (8.0, 4.0));
    let l2 = s.add_line((8.0, 4.0), (0.0, 4.0));
    let l3 = s.add_line((0.0, 4.0), (0.0, 0.0));
    let n = s.auto_constrain(&AutoOptions::default());
    // Four joints, two horizontal, two vertical; no parallel or perpendicular noise on top.
    let count = |f: fn(&Constraint) -> bool| s.constraints().iter().filter(|c| f(c)).count();
    assert_eq!(count(|c| matches!(c, Constraint::Coincident(..))), 4);
    assert_eq!(count(|c| matches!(c, Constraint::Horizontal(_))), 2);
    assert_eq!(count(|c| matches!(c, Constraint::Vertical(_))), 2);
    assert_eq!(
        count(|c| matches!(c, Constraint::Parallel(..) | Constraint::Perpendicular(..))),
        0
    );
    assert!(n >= 8);
    // Running it again finds nothing new.
    assert_eq!(s.auto_constrain(&AutoOptions::default()), 0);
    let _ = (l0, l1, l2, l3);
}

#[test]
fn autoconstrain_finds_tangent_and_smooth() {
    let mut s = Sketch::new();
    // A slot end: a line running into an arc along the same tangent.
    s.add_line((0.0, 0.0), (10.0, 0.0));
    s.add_arc(
        (10.0, 2.0),
        2.0,
        -std::f64::consts::FRAC_PI_2,
        std::f64::consts::FRAC_PI_2,
    );
    // A circle resting on the line.
    s.add_circle((4.0, 3.0), 3.0);
    s.auto_constrain(&AutoOptions::default());
    assert!(
        s.constraints()
            .iter()
            .any(|c| matches!(c, Constraint::Smooth { .. }))
    );
    assert!(
        s.constraints()
            .iter()
            .any(|c| matches!(c, Constraint::Tangent { .. }))
    );
    assert!(s.max_residual() < 1e-9);
}

#[test]
fn removing_constraints_on_an_object() {
    let (mut s, l) = rough_box();
    join_box(&mut s, &l);
    s.add_constraint(Constraint::Horizontal(l[0])).unwrap();
    let n = s.remove_constraints_on(mcad_constraint::Item::Geom(l[0]));
    // The horizontal and the two joints at line 0's ends.
    assert_eq!(n, 3);
    assert_eq!(s.constraints().len(), 2);
}

#[test]
fn many_unrelated_groups_solve_quickly() {
    let mut s = Sketch::new();
    for i in 0..300 {
        let y = f64::from(i) * 10.0;
        let l = s.add_line((0.0, y), (10.0, y + 0.5));
        s.add_constraint(Constraint::Horizontal(l)).unwrap();
    }
    let t = std::time::Instant::now();
    s.solve().unwrap();
    assert!(t.elapsed().as_secs() < 5);
}
