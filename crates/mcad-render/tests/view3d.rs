//! 3D view (P10.6): camera projection and orbit, z-buffer occlusion in the hidden-line and
//! shaded styles, regression digests of fixed renders, and an ignored local timing run.

use mcad_render::mesh_view::{Frame, Style, Triangle3, digest, render, to_ppm};
use mcad_render::view3::{Camera3, Projection};

fn quad(a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]) -> [Triangle3; 2] {
    [[a, b, c], [a, c, d]]
}

/// The twelve triangles of an axis-aligned box, two per face, with consistent winding per face.
fn box_triangles(lo: [f64; 3], hi: [f64; 3]) -> Vec<Triangle3> {
    let c = |ux: f64, uy: f64, uz: f64| {
        [
            lo[0] + (hi[0] - lo[0]) * ux,
            lo[1] + (hi[1] - lo[1]) * uy,
            lo[2] + (hi[2] - lo[2]) * uz,
        ]
    };
    let v = [
        c(0.0, 0.0, 0.0),
        c(1.0, 0.0, 0.0),
        c(1.0, 1.0, 0.0),
        c(0.0, 1.0, 0.0),
        c(0.0, 0.0, 1.0),
        c(1.0, 0.0, 1.0),
        c(1.0, 1.0, 1.0),
        c(0.0, 1.0, 1.0),
    ];
    let faces = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7],
    ];
    faces
        .iter()
        .flat_map(|f| quad(v[f[0]], v[f[1]], v[f[2]], v[f[3]]))
        .collect()
}

fn pixel(frame: &Frame, x: usize, y: usize) -> [u8; 4] {
    let i = (y * frame.width + x) * 4;
    [
        frame.rgba[i],
        frame.rgba[i + 1],
        frame.rgba[i + 2],
        frame.rgba[i + 3],
    ]
}

const INK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

fn side_camera(projection: Projection) -> Camera3 {
    // Yaw 0 and pitch 0 put the eye on +X, looking towards -X, with +Z up and +Y to the right.
    Camera3::new([0.0; 3], 10.0, 0.0, 0.0, projection)
}

#[test]
fn the_target_projects_to_the_centre_of_the_frame() {
    for projection in [
        Projection::Perspective { fov_y: 0.8 },
        Projection::Orthographic { height: 4.0 },
    ] {
        let cam = side_camera(projection);
        let s = cam.project([0.0; 3], 200.0, 100.0).expect("visible");
        assert!((s.x - 100.0).abs() < 1e-9 && (s.y - 50.0).abs() < 1e-9);
        assert!((s.depth - 10.0).abs() < 1e-9);
    }
}

#[test]
fn orthographic_projection_is_exact_at_known_offsets() {
    let cam = side_camera(Projection::Orthographic { height: 4.0 });
    // Aspect 2: the frame shows 8 units across and 4 units high.
    let right = cam.project([0.0, 1.0, 0.0], 200.0, 100.0).expect("visible");
    assert!((right.x - 125.0).abs() < 1e-9, "x {}", right.x);
    let up = cam.project([0.0, 0.0, 1.0], 200.0, 100.0).expect("visible");
    assert!((up.y - 25.0).abs() < 1e-9, "y {}", up.y);
}

#[test]
fn perspective_projection_scales_with_depth() {
    let cam = side_camera(Projection::Perspective {
        fov_y: std::f64::consts::FRAC_PI_2,
    });
    // tan(45°) = 1, and the aspect is 2, so the point (0, 1, 0) at depth 10 maps to 1/20 of
    // the half width from the centre.
    let s = cam.project([0.0, 1.0, 0.0], 200.0, 100.0).expect("visible");
    assert!((s.x - 105.0).abs() < 1e-9, "x {}", s.x);
}

#[test]
fn points_behind_the_eye_do_not_project() {
    let cam = side_camera(Projection::Perspective { fov_y: 0.8 });
    assert!(cam.project([20.0, 0.0, 0.0], 200.0, 100.0).is_none());
}

#[test]
fn orbiting_keeps_the_distance_and_clamps_the_pitch() {
    let target = [1.0, 2.0, 3.0];
    let mut cam = Camera3::new(
        target,
        7.0,
        0.3,
        0.2,
        Projection::Orthographic { height: 4.0 },
    );
    let dist = |c: &Camera3| {
        let e = c.eye();
        ((e[0] - target[0]).powi(2) + (e[1] - target[1]).powi(2) + (e[2] - target[2]).powi(2))
            .sqrt()
    };
    cam.orbit(1.1, -0.4);
    assert!((dist(&cam) - 7.0).abs() < 1e-9);
    cam.orbit(0.0, 10.0);
    let e = cam.eye();
    assert!(
        e[2] - target[2] < 7.0 && e[2] - target[2] > 0.0,
        "pitch must stay below the pole"
    );
    assert!((dist(&cam) - 7.0).abs() < 1e-9);
}

#[test]
fn a_hidden_back_edge_is_not_drawn() {
    // A large front square at x = 5 hides a small back square at x = 0 whose right edge, at y =
    // 0.5, crosses the frame centre line. Pixel (125, 100) lies on that edge.
    let front = quad(
        [5.0, -1.0, -1.0],
        [5.0, 1.0, -1.0],
        [5.0, 1.0, 1.0],
        [5.0, -1.0, 1.0],
    );
    let back = quad(
        [0.0, -0.5, -0.5],
        [0.0, 0.5, -0.5],
        [0.0, 0.5, 0.5],
        [0.0, -0.5, 0.5],
    );
    let tris: Vec<Triangle3> = front.iter().chain(back.iter()).copied().collect();
    let cam = side_camera(Projection::Orthographic { height: 4.0 });
    let hidden = render(&tris, &cam, 200, 200, Style::HiddenLine);
    let wire = render(&tris, &cam, 200, 200, Style::Wireframe);
    assert_eq!(
        pixel(&hidden, 125, 100),
        WHITE,
        "the hidden edge must not show"
    );
    assert_eq!(
        pixel(&wire, 125, 100),
        INK,
        "wireframe shows every feature edge"
    );
}

#[test]
fn a_front_face_covers_what_is_behind_it() {
    let front = quad(
        [5.0, -1.0, -1.0],
        [5.0, 1.0, -1.0],
        [5.0, 1.0, 1.0],
        [5.0, -1.0, 1.0],
    );
    let back = quad(
        [0.0, -3.0, -3.0],
        [0.0, 3.0, -3.0],
        [0.0, 3.0, 3.0],
        [0.0, -3.0, 3.0],
    );
    let cam = side_camera(Projection::Orthographic { height: 8.0 });
    // The centre pixel lies in both squares. Both have the same normal, so shading gives the same
    // colour, and the combined render must show that colour.
    let only_front = render(&front, &cam, 100, 100, Style::Shaded);
    let both: Vec<Triangle3> = front.iter().chain(back.iter()).copied().collect();
    let combined = render(&both, &cam, 100, 100, Style::Shaded);
    assert_eq!(pixel(&combined, 50, 50), pixel(&only_front, 50, 50));
    assert_ne!(pixel(&combined, 50, 50), WHITE);
}

#[test]
fn the_ppm_header_matches_the_frame() {
    let cam = side_camera(Projection::Perspective { fov_y: 0.8 });
    let f = render(
        &box_triangles([0.0; 3], [1.0; 3]),
        &cam,
        16,
        8,
        Style::Shaded,
    );
    let ppm = to_ppm(&f);
    assert!(ppm.starts_with(b"P6\n16 8\n255\n"));
    assert_eq!(ppm.len(), b"P6\n16 8\n255\n".len() + 16 * 8 * 3);
}

fn golden_scene() -> (Vec<Triangle3>, Camera3) {
    let tris = box_triangles([0.0; 3], [2.0; 3]);
    let cam = Camera3::new(
        [1.0, 1.0, 1.0],
        8.0,
        0.6,
        0.5,
        Projection::Perspective { fov_y: 0.7 },
    );
    (tris, cam)
}

#[test]
fn golden_shaded_box() {
    let (tris, cam) = golden_scene();
    let f = render(&tris, &cam, 160, 120, Style::Shaded);
    assert_eq!(digest(&f), GOLDEN_SHADED);
}

#[test]
fn golden_hidden_line_box() {
    let (tris, cam) = golden_scene();
    let f = render(&tris, &cam, 160, 120, Style::HiddenLine);
    assert_eq!(digest(&f), GOLDEN_HIDDEN);
}

#[test]
fn golden_wireframe_box() {
    let (tris, cam) = golden_scene();
    let f = render(&tris, &cam, 160, 120, Style::Wireframe);
    assert_eq!(digest(&f), GOLDEN_WIRE);
}

/// Regression baselines produced by this renderer, not reference renders from a CAD application.
const GOLDEN_SHADED: u64 = 16565645443835056061;
const GOLDEN_HIDDEN: u64 = 8114167006456452661;
const GOLDEN_WIRE: u64 = 138227145467734501;

#[test]
#[ignore = "local timing only; run with --ignored --nocapture"]
fn timing_of_a_dense_mesh() {
    // A torus-like grid of 128 by 128 cells, 32,768 triangles, at 800 by 600 pixels.
    let n = 128;
    let mut tris: Vec<Triangle3> = Vec::with_capacity(2 * n * n);
    let pt = |i: usize, j: usize| {
        let u = std::f64::consts::TAU * i as f64 / n as f64;
        let v = std::f64::consts::TAU * j as f64 / n as f64;
        [
            (3.0 + v.cos()) * u.cos(),
            (3.0 + v.cos()) * u.sin(),
            v.sin(),
        ]
    };
    for i in 0..n {
        for j in 0..n {
            let (a, b, c, d) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
            tris.extend(quad(a, b, c, d));
        }
    }
    let cam = Camera3::new(
        [0.0; 3],
        12.0,
        0.4,
        0.6,
        Projection::Perspective { fov_y: 0.9 },
    );
    let start = std::time::Instant::now();
    let f = render(&tris, &cam, 800, 600, Style::Shaded);
    let elapsed = start.elapsed();
    println!(
        "{} triangles, 800x600 shaded: {:?}, digest {}",
        tris.len(),
        elapsed,
        digest(&f)
    );
}

#[test]
#[ignore = "writes sample images for manual review; run with --ignored"]
fn write_sample_images() {
    let (tris, cam) = golden_scene();
    std::fs::create_dir_all("/tmp/crustaceancad_views").expect("dir");
    for (name, style) in [
        ("shaded", Style::Shaded),
        ("hidden", Style::HiddenLine),
        ("wire", Style::Wireframe),
    ] {
        let f = render(&tris, &cam, 320, 240, style);
        std::fs::write(format!("/tmp/crustaceancad_views/{name}.ppm"), to_ppm(&f)).expect("write");
    }
}
