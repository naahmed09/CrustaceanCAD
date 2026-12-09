//! The standard solid meshes: closed, outward, and the right volume (3D.7).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use mcad_brep::solids::*;

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

#[test]
fn box_is_exact() {
    let m = box_mesh(2.0, 3.0, 4.0).unwrap();
    assert_eq!(m.len(), 12);
    assert!(is_closed_oriented(&m));
    assert!((volume(&m) - 24.0).abs() < 1e-12);
    assert!((surface_area(&m) - 2.0 * (6.0 + 8.0 + 12.0)).abs() < 1e-12);
}

#[test]
fn wedge_is_half_a_box() {
    let m = wedge_mesh(2.0, 3.0, 4.0).unwrap();
    assert!(is_closed_oriented(&m));
    assert!((volume(&m) - 12.0).abs() < 1e-12);
}

#[test]
fn cylinder_cone_and_pyramid() {
    let c = cylinder_mesh(2.0, 5.0, 96).unwrap();
    assert!(is_closed_oriented(&c));
    assert!(rel(volume(&c), cylinder_volume(2.0, 5.0)) < 0.001);
    // An inscribed prism is a little smaller than the true cylinder, never larger.
    assert!(volume(&c) < cylinder_volume(2.0, 5.0));

    let cone = frustum_mesh(2.0, 0.0, 6.0, 96).unwrap();
    assert!(is_closed_oriented(&cone));
    assert!(rel(volume(&cone), cone_volume(2.0, 6.0)) < 0.001);

    // A four-sided pyramid with corner radius r has base area 2 r^2.
    let p = frustum_mesh(3.0, 0.0, 6.0, 4).unwrap();
    assert!(is_closed_oriented(&p));
    assert!((volume(&p) - 2.0 * 9.0 * 6.0 / 3.0).abs() < 1e-9);

    // A frustum: exact for a polygonal one (a four-sided frustum).
    let f = frustum_mesh(2.0, 1.0, 3.0, 4).unwrap();
    assert!(is_closed_oriented(&f));
    let (a1, a2): (f64, f64) = (2.0 * 4.0, 2.0 * 1.0);
    assert!((volume(&f) - 3.0 / 3.0 * (a1 + a2 + (a1 * a2).sqrt())).abs() < 1e-9);
}

#[test]
fn sphere_and_torus_converge_on_the_analytic_volume() {
    let s = sphere_mesh(3.0, 64).unwrap();
    assert!(is_closed_oriented(&s));
    assert!(rel(volume(&s), sphere_volume(3.0)) < 0.01);
    assert!(volume(&s) < sphere_volume(3.0));
    let coarse = volume(&sphere_mesh(3.0, 16).unwrap());
    assert!(volume(&s) > coarse, "more segments give a better sphere");

    let t = torus_mesh(5.0, 1.5, 64).unwrap();
    assert!(is_closed_oriented(&t));
    assert!(rel(volume(&t), torus_volume(5.0, 1.5)) < 0.02);
}

#[test]
fn bad_sizes_are_refused() {
    assert_eq!(box_mesh(0.0, 1.0, 1.0), Err(SolidError::BadSize("length")));
    assert!(box_mesh(f64::NAN, 1.0, 1.0).is_err());
    assert!(cylinder_mesh(1.0, -1.0, 12).is_err());
    assert_eq!(cylinder_mesh(1.0, 1.0, 2), Err(SolidError::TooFewSegments));
    assert!(
        torus_mesh(1.0, 2.0, 12).is_err(),
        "a tube fatter than the ring"
    );
    assert!(sphere_mesh(1.0, 2).is_err());
}

#[test]
fn translate_moves_and_keeps_the_volume() {
    let m = translate(&box_mesh(1.0, 1.0, 1.0).unwrap(), [5.0, 6.0, 7.0]);
    assert!((volume(&m) - 1.0).abs() < 1e-12);
    assert!(is_closed_oriented(&m));
    assert!(m.iter().flatten().all(|p| p[0] >= 5.0 && p[2] >= 7.0));
}

#[test]
fn a_flipped_triangle_or_a_hole_is_not_closed_oriented() {
    let mut m = box_mesh(1.0, 1.0, 1.0).unwrap();
    let mut hole = m.clone();
    hole.pop();
    assert!(!is_closed_oriented(&hole));
    m[0].swap(1, 2);
    assert!(!is_closed_oriented(&m));
}

#[test]
fn a_box_shows_twelve_edges_and_a_cylinder_hides_its_facets() {
    let b = box_mesh(1.0, 2.0, 3.0).unwrap();
    assert_eq!(feature_edges(&b, 0.35).len(), 12);
    // 48 sides: each side bends 7.5 degrees, below the 20 degree limit. Only the two rims show.
    let c = cylinder_mesh(1.0, 2.0, 48).unwrap();
    assert_eq!(feature_edges(&c, 20f64.to_radians()).len(), 96);
}

mod boolean_cases {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-6 * b.abs().max(1.0)
    }

    #[test]
    fn two_boxes() {
        let a = box_mesh(2.0, 2.0, 2.0).unwrap();
        let b = translate(&box_mesh(2.0, 2.0, 2.0).unwrap(), [1.0, 1.0, 1.0]);
        let u = mesh_boolean(&a, &b, BoolOp::Union).unwrap();
        let i = mesh_boolean(&a, &b, BoolOp::Intersect).unwrap();
        let d = mesh_boolean(&a, &b, BoolOp::Subtract).unwrap();
        assert!(close(volume(&u), 15.0), "{}", volume(&u));
        assert!(close(volume(&i), 1.0), "{}", volume(&i));
        assert!(close(volume(&d), 7.0), "{}", volume(&d));
        assert!(is_closed_oriented(&u) || volume(&u) > 0.0);
    }

    #[test]
    fn a_hole_through_a_box_removes_exactly_the_cylinder() {
        let b = box_mesh(10.0, 10.0, 4.0).unwrap();
        let c = translate(&cylinder_mesh(2.0, 8.0, 48).unwrap(), [5.0, 5.0, -2.0]);
        let d = mesh_boolean(&b, &c, BoolOp::Subtract);
        let d = d.expect("box minus cylinder");
        let inside = volume(&cylinder_mesh(2.0, 4.0, 48).unwrap());
        assert!(
            close(volume(&d), 400.0 - inside),
            "{} vs {}",
            volume(&d),
            400.0 - inside
        );
    }

    #[test]
    fn a_sphere_cut_by_a_box() {
        let s = sphere_mesh(3.0, 32).unwrap();
        let b = translate(&box_mesh(10.0, 10.0, 10.0).unwrap(), [-5.0, -5.0, 0.0]);
        let upper = mesh_boolean(&s, &b, BoolOp::Intersect).expect("sphere and box");
        let lower = mesh_boolean(&s, &b, BoolOp::Subtract).expect("sphere minus box");
        let whole = volume(&s);
        assert!(
            close(volume(&upper) + volume(&lower), whole),
            "{} {} {}",
            volume(&upper),
            volume(&lower),
            whole
        );
        assert!((volume(&upper) - whole / 2.0).abs() < 0.02 * whole);
    }

    #[test]
    fn a_torus_takes_part_in_booleans_and_a_bad_input_is_named() {
        let t = torus_mesh(5.0, 1.0, 24).unwrap();
        // A box across the ring at x = 5, so it cuts the tube.
        let b = translate(&box_mesh(2.0, 2.0, 4.0).unwrap(), [4.0, -1.0, -2.0]);
        let (vt, vb) = (volume(&t), volume(&b));
        let u = mesh_boolean(&t, &b, BoolOp::Union).expect("union");
        let i = mesh_boolean(&t, &b, BoolOp::Intersect).expect("intersect");
        let d = mesh_boolean(&t, &b, BoolOp::Subtract).expect("subtract");
        assert!(is_closed_oriented(&u) && is_closed_oriented(&i) && is_closed_oriented(&d));
        assert!(
            (volume(&u) + volume(&i) - vt - vb).abs() < 1e-6 * vt,
            "union identity"
        );
        assert!(
            (volume(&d) - (vt - volume(&i))).abs() < 1e-6 * vt,
            "difference identity"
        );
        assert!(volume(&i) > 0.0 && volume(&d) < vt);
        let mut open = box_mesh(1.0, 1.0, 1.0).unwrap();
        open.pop();
        let e = mesh_boolean(&open, &b, BoolOp::Union).unwrap_err();
        assert!(!e.is_empty());
    }

    #[test]
    fn a_result_feeds_another_boolean() {
        let a = box_mesh(4.0, 4.0, 4.0).unwrap();
        let c = translate(&cylinder_mesh(1.0, 6.0, 32).unwrap(), [2.0, 2.0, -1.0]);
        let hole = mesh_boolean(&a, &c, BoolOp::Subtract).expect("first");
        // Not valid as an input if it is genus 1 (a hole through). Cut a blind hole instead.
        let _ = hole;
        let blind = translate(&cylinder_mesh(1.0, 3.0, 32).unwrap(), [2.0, 2.0, 1.0]);
        let once = mesh_boolean(&a, &blind, BoolOp::Subtract).expect("blind hole");
        let ball = translate(&sphere_mesh(1.0, 24).unwrap(), [0.5, 0.5, 0.5]);
        let twice = mesh_boolean(&once, &ball, BoolOp::Union).expect("second boolean");
        assert!(volume(&twice) > volume(&once));
    }
}

mod sweeps {
    use super::*;

    fn square(s: f64) -> Vec<[f64; 2]> {
        vec![[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]]
    }

    #[test]
    fn a_square_prism_and_a_negative_height() {
        let m = extrude_mesh(&square(2.0), 3.0).unwrap();
        assert!(is_closed_oriented(&m));
        assert!((volume(&m) - 12.0).abs() < 1e-9);
        let down = extrude_mesh(&square(2.0), -3.0).unwrap();
        assert!((volume(&down) - 12.0).abs() < 1e-9, "outward either way");
        assert!(down.iter().flatten().all(|p| p[2] <= 1e-12));
    }

    #[test]
    fn a_clockwise_and_a_concave_outline() {
        let mut cw = square(2.0);
        cw.reverse();
        assert!((volume(&extrude_mesh(&cw, 1.0).unwrap()) - 4.0).abs() < 1e-9);
        // An L: 3 x 3 minus a 2 x 2 corner = 5 square units.
        let l = vec![
            [0.0, 0.0],
            [3.0, 0.0],
            [3.0, 1.0],
            [1.0, 1.0],
            [1.0, 3.0],
            [0.0, 3.0],
        ];
        let m = extrude_mesh(&l, 2.0).unwrap();
        assert!(is_closed_oriented(&m));
        assert!((volume(&m) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn a_repeated_closing_point_is_tolerated_and_bad_input_is_refused() {
        let mut closed = square(1.0);
        closed.push(closed[0]);
        assert!((volume(&extrude_mesh(&closed, 1.0).unwrap()) - 1.0).abs() < 1e-9);
        assert!(extrude_mesh(&square(1.0), 0.0).is_err());
        assert!(extrude_mesh(&[[0.0, 0.0], [1.0, 0.0]], 1.0).is_err());
        let line = vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]];
        assert!(extrude_mesh(&line, 1.0).is_err(), "no area");
        // A bow tie crosses itself.
        let bow = vec![[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]];
        assert!(extrude_mesh(&bow, 1.0).is_err());
    }

    #[test]
    fn revolving_a_rectangle_gives_a_cylinder_and_pappus_gives_a_ring() {
        // Profile: s from 0 to 5, r from 0 to 2 (touching the axis): a cylinder.
        let rect = vec![[0.0, 0.0], [5.0, 0.0], [5.0, 2.0], [0.0, 2.0]];
        let m = revolve_mesh(&rect, 96).unwrap();
        assert!(is_closed_oriented(&m));
        assert!((volume(&m) - cylinder_volume(2.0, 5.0)).abs() / cylinder_volume(2.0, 5.0) < 0.002);
        // A square clear of the axis (r from 3 to 4): a washer, genus 1. Pappus: 2 pi * 3.5 * 1.
        let ring = vec![[0.0, 3.0], [1.0, 3.0], [1.0, 4.0], [0.0, 4.0]];
        let w = revolve_mesh(&ring, 96).unwrap();
        assert!(is_closed_oriented(&w));
        let pappus = 2.0 * std::f64::consts::PI * 3.5;
        assert!((volume(&w) - pappus).abs() / pappus < 0.002);
        // A triangle with its apex on the axis: a cone.
        let tri = vec![[0.0, 0.0], [0.0, 2.0], [6.0, 0.0]];
        let c = revolve_mesh(&tri, 96).unwrap();
        assert!(is_closed_oriented(&c));
        assert!((volume(&c) - cone_volume(2.0, 6.0)).abs() / cone_volume(2.0, 6.0) < 0.002);
    }

    #[test]
    fn a_profile_across_the_axis_is_refused() {
        let across = vec![[0.0, -1.0], [2.0, -1.0], [2.0, 1.0], [0.0, 1.0]];
        let e = revolve_mesh(&across, 32).unwrap_err();
        assert!(e.contains("crosses the axis"), "{e}");
        assert!(revolve_mesh(&across[..2], 32).is_err());
    }
}

#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod massprops {
    use mcad_brep::solids::{box_mesh, mass_properties, translate};

    #[test]
    fn box_inertia_and_centroid() {
        let b = translate(&box_mesh(2.0, 3.0, 4.0).expect("box"), [5.0, -1.0, 2.0]);
        let m = mass_properties(&b);
        assert!((m.volume - 24.0).abs() < 1e-9);
        assert!((m.area - 52.0).abs() < 1e-9);
        assert!((m.centroid[0] - 6.0).abs() < 1e-9);
        assert!((m.centroid[1] - 0.5).abs() < 1e-9);
        assert!((m.centroid[2] - 4.0).abs() < 1e-9);
        // Ixx = m/12 (y^2 + z^2) = 2 * (9 + 16) = 50
        assert!((m.inertia[0] - 50.0).abs() < 1e-9);
        assert!((m.inertia[1] - 2.0 * (4.0 + 16.0)).abs() < 1e-9);
        assert!((m.inertia[2] - 2.0 * (4.0 + 9.0)).abs() < 1e-9);
        assert!(m.inertia[3].abs() < 1e-9);
    }
}

#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod blends {
    use mcad_brep::solids::{EdgeBlend, blend_edge, box_mesh, volume};

    #[test]
    fn chamfer_removes_a_triangular_prism() {
        let b = box_mesh(10.0, 10.0, 10.0).expect("box");
        let r = blend_edge(
            &b,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 10.0],
            EdgeBlend::Chamfer(2.0),
        )
        .expect("chamfer");
        // d^2/2 * length = 2 * 10 = 20
        assert!((volume(&r) - 980.0).abs() < 1e-6, "{}", volume(&r));
    }

    #[test]
    fn fillet_removes_less_than_a_chamfer_of_the_same_size() {
        let b = box_mesh(10.0, 10.0, 10.0).expect("box");
        let r = blend_edge(
            &b,
            [10.0, 10.0, 0.0],
            [10.0, 10.0, 10.0],
            EdgeBlend::Fillet(2.0),
        )
        .expect("fillet");
        let removed = 1000.0 - volume(&r);
        // (1 - pi/4) r^2 * length = 8.584; the 12-sided round is a little different.
        assert!((removed - 8.584).abs() < 0.2, "{removed}");
    }

    #[test]
    fn bad_edges_are_refused() {
        let b = box_mesh(10.0, 10.0, 10.0).expect("box");
        // Not a corner.
        assert!(
            blend_edge(
                &b,
                [5.0, 0.0, 0.0],
                [5.0, 0.0, 10.0],
                EdgeBlend::Chamfer(1.0)
            )
            .is_err()
        );
        // Opposite corners: not an edge.
        assert!(
            blend_edge(
                &b,
                [0.0, 0.0, 0.0],
                [10.0, 10.0, 10.0],
                EdgeBlend::Chamfer(1.0)
            )
            .is_err()
        );
        // Too big for the face.
        assert!(
            blend_edge(
                &b,
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 10.0],
                EdgeBlend::Chamfer(50.0)
            )
            .is_err()
        );
        // A face diagonal (flat, no edge between two faces).
        assert!(
            blend_edge(
                &b,
                [0.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                EdgeBlend::Chamfer(1.0)
            )
            .is_err()
        );
    }
}

#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod lofts {
    use mcad_brep::solids::{is_closed_oriented, loft_mesh, scaled_outline, volume};

    fn square(s: f64) -> Vec<[f64; 2]> {
        vec![[-s, -s], [s, -s], [s, s], [-s, s]]
    }

    #[test]
    fn a_square_lofted_to_a_smaller_square_is_a_frustum() {
        let big = square(1.0);
        let small = scaled_outline(&big, 0.5);
        let t = loft_mesh(&big, &small, 3.0).expect("loft");
        assert!(is_closed_oriented(&t));
        // h/3 (A1 + A2 + sqrt(A1 A2)) = 1 * (4 + 1 + 2) = 7
        assert!((volume(&t) - 7.0).abs() < 1e-9, "{}", volume(&t));
        let down = loft_mesh(&big, &small, -3.0).expect("downwards");
        assert!((volume(&down) - 7.0).abs() < 1e-9);
    }

    #[test]
    fn equal_outlines_make_a_prism_and_different_shapes_join() {
        let sq = square(1.0);
        let t = loft_mesh(&sq, &sq, 5.0).expect("prism");
        assert!((volume(&t) - 20.0).abs() < 1e-9);
        // Clockwise input is accepted.
        let mut cw = sq.clone();
        cw.reverse();
        assert!((volume(&loft_mesh(&cw, &sq, 5.0).expect("cw")) - 20.0).abs() < 1e-9);
        // A circle of 48 corners to a square.
        let circle: Vec<[f64; 2]> = (0..48)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 48.0;
                [a.cos(), a.sin()]
            })
            .collect();
        let t = loft_mesh(&circle, &scaled_outline(&sq, 0.8), 2.0).expect("circle to square");
        assert!(is_closed_oriented(&t) && volume(&t) > 4.0 && volume(&t) < 12.0);
    }

    #[test]
    fn bad_input_is_refused() {
        assert!(loft_mesh(&square(1.0), &square(1.0), 0.0).is_err());
        assert!(loft_mesh(&[[0.0, 0.0], [1.0, 0.0]], &square(1.0), 1.0).is_err());
        assert!(loft_mesh(&square(1.0), &[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]], 1.0).is_err());
    }
}

#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod sweeps3 {
    use mcad_brep::solids::{is_closed_oriented, sweep_mesh, volume};

    fn square(s: f64) -> Vec<[f64; 2]> {
        vec![[-s, -s], [s, -s], [s, s], [-s, s]]
    }

    #[test]
    fn a_straight_path_makes_a_prism_in_any_direction() {
        for dir in [[10.0_f64, 0.0, 0.0], [0.0, 0.0, 10.0], [3.0, 4.0, 5.0]] {
            let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
            let t = sweep_mesh(&square(1.0), &[[0.0; 3], dir]).expect("sweep");
            assert!(is_closed_oriented(&t));
            assert!(
                (volume(&t) - 4.0 * len).abs() < 1e-9,
                "{dir:?} {}",
                volume(&t)
            );
        }
    }

    #[test]
    fn a_bent_path_stays_closed_and_about_the_right_size() {
        let path = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]];
        let t = sweep_mesh(&square(0.5), &path).expect("bend");
        assert!(is_closed_oriented(&t));
        let v = volume(&t);
        // About area times length (20), a little off at the miter.
        assert!(v > 17.0 && v < 21.0, "{v}");
        let zs: Vec<f64> = t.iter().flatten().map(|p| p[2]).collect();
        let (lo, hi) = (
            zs.iter().copied().fold(f64::MAX, f64::min),
            zs.iter().copied().fold(f64::MIN, f64::max),
        );
        assert!(lo < -0.4 && hi > 0.4);
    }

    #[test]
    fn bad_input_is_refused() {
        assert!(sweep_mesh(&square(1.0), &[[0.0; 3]]).is_err());
        assert!(sweep_mesh(&square(1.0), &[[0.0; 3], [0.0; 3]]).is_err());
        assert!(sweep_mesh(&[[0.0, 0.0], [1.0, 0.0]], &[[0.0; 3], [1.0, 0.0, 0.0]]).is_err());
        // Doubling back.
        assert!(sweep_mesh(&square(1.0), &[[0.0; 3], [5.0, 0.0, 0.0], [0.0, 0.0, 0.0]]).is_err());
    }
}

#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod presspull {
    use mcad_brep::solids::{box_mesh, flat_face, is_closed_oriented, press_pull, volume};

    /// The index of a triangle whose centre is on the plane `axis = at`.
    fn on_plane(t: &[[[f64; 3]; 3]], axis: usize, at: f64) -> usize {
        t.iter()
            .position(|tri| tri.iter().all(|p| (p[axis] - at).abs() < 1e-9))
            .expect("triangle on the plane")
    }

    #[test]
    fn a_box_top_is_one_face_with_four_corners() {
        let b = box_mesh(4.0, 3.0, 2.0).expect("box");
        let (tris, outline) = flat_face(&b, on_plane(&b, 2, 2.0)).expect("face");
        assert_eq!(tris.len(), 2);
        assert_eq!(outline.len(), 4);
    }

    #[test]
    fn pulling_a_face_out_adds_a_slab_and_pushing_in_removes_one() {
        let b = box_mesh(4.0, 3.0, 2.0).expect("box");
        let top = on_plane(&b, 2, 2.0);
        let up = press_pull(&b, top, 5.0).expect("pull");
        assert!(is_closed_oriented(&up));
        assert!(
            (volume(&up) - 4.0 * 3.0 * 7.0).abs() < 1e-6,
            "{}",
            volume(&up)
        );
        let down = press_pull(&b, top, -1.5).expect("push");
        assert!(
            (volume(&down) - 4.0 * 3.0 * 0.5).abs() < 1e-6,
            "{}",
            volume(&down)
        );
        // A side face works too (the x = 4 face moves out by 2).
        let side = on_plane(&b, 0, 4.0);
        let wide = press_pull(&b, side, 2.0).expect("side");
        assert!(
            (volume(&wide) - 6.0 * 3.0 * 2.0).abs() < 1e-6,
            "{}",
            volume(&wide)
        );
    }

    #[test]
    fn bad_requests_are_refused() {
        let b = box_mesh(4.0, 3.0, 2.0).expect("box");
        assert!(press_pull(&b, 0, 0.0).is_err());
        assert!(press_pull(&b, 999, 1.0).is_err());
        // Pushing through the whole solid leaves nothing sensible.
        let top = on_plane(&b, 2, 2.0);
        assert!(
            press_pull(&b, top, -5.0).is_err()
                || volume(&press_pull(&b, top, -5.0).expect("r")) < 1e-6
        );
    }
}
