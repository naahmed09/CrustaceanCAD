//! Solid primitive commands (3D.7): BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS and PYRAMID.
//!
//! Each command asks for its points and sizes in turn and stores one `Entity::Solid3`, a
//! triangle mesh from `mcad_brep::solids`. Points are `x,y` (on the plane Z = 0) or `x,y,z`, or
//! relative `@dx,dy[,dz]`. Curved solids are faceted with [`SEGMENTS`] sides.
//!
//! Not done: a preview while dragging, the Center and Length options of BOX, the Top radius of
//! CONE, and drawing on a user coordinate system (UCS arrives later).

use std::cell::RefCell;
use std::rc::Rc;

use mcad_brep::solids;
use mcad_db::{Entity, SolidMesh};

use crate::undo::add_entities;
use crate::{Outcome, Session};

/// Facets around a cylinder, cone, sphere or torus.
pub const SEGMENTS: usize = 48;

/// The solid commands.
pub const SOLID_COMMANDS: [&str; 7] = [
    "BOX", "WEDGE", "CYLINDER", "CONE", "SPHERE", "TORUS", "PYRAMID",
];

type P3 = [f64; 3];

/// Parses `x,y`, `x,y,z`, `@dx,dy` or `@dx,dy,dz`. A relative point needs a last point.
#[must_use]
pub fn parse_point3(text: &str, last: Option<P3>) -> Option<P3> {
    let t = text.trim();
    let (relative, body) = match t.strip_prefix('@') {
        Some(rest) => (true, rest),
        None => (false, t),
    };
    let nums: Vec<f64> = body
        .split(',')
        .map(|s| s.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<Vec<f64>>>()?;
    let p = match nums.as_slice() {
        [x, y] => [*x, *y, 0.0],
        [x, y, z] => [*x, *y, *z],
        _ => return None,
    };
    if relative {
        let b = last?;
        Some([b[0] + p[0], b[1] + p[1], b[2] + p[2]])
    } else {
        Some(p)
    }
}

/// The progress of one solid command.
#[derive(Debug, Clone, PartialEq)]
enum Stage {
    /// Waiting for the first point (a corner or a centre).
    First,
    /// BOX and WEDGE: the opposite corner.
    Corner { at: P3 },
    /// BOX: the side of a cube.
    CubeSide { at: P3 },
    /// BOX and WEDGE: the height.
    BoxHeight { at: P3, dx: f64, dy: f64 },
    /// A radius (cylinder, cone, sphere, pyramid), or a diameter after `Diameter`.
    Radius { at: P3, diameter: bool },
    /// CYLINDER, CONE and PYRAMID: the height.
    Height { at: P3, radius: f64 },
    /// TORUS: the radius of the tube.
    Tube { at: P3, major: f64 },
    /// PYRAMID: the number of sides.
    Sides,
}

#[derive(Debug)]
struct State {
    stage: Stage,
    last: Option<P3>,
    /// PYRAMID sides.
    sides: usize,
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn prompt(name: &str, stage: &Stage) -> String {
    match stage {
        Stage::First => match name {
            "BOX" | "WEDGE" => "Specify first corner:".to_string(),
            "PYRAMID" => "Specify center point of base or [Sides]:".to_string(),
            _ => "Specify center point:".to_string(),
        },
        Stage::Corner { .. } if name == "BOX" => "Specify other corner or [Cube]:".to_string(),
        Stage::Corner { .. } => "Specify other corner:".to_string(),
        Stage::CubeSide { .. } => "Specify length:".to_string(),
        Stage::BoxHeight { .. } | Stage::Height { .. } => "Specify height:".to_string(),
        Stage::Radius { diameter: true, .. } => "Specify diameter:".to_string(),
        Stage::Radius { .. } => match name {
            "TORUS" => "Specify radius of torus:".to_string(),
            "SPHERE" | "CYLINDER" | "CONE" => "Specify radius or [Diameter]:".to_string(),
            _ => "Specify base radius:".to_string(),
        },
        Stage::Tube { .. } => "Specify tube radius:".to_string(),
        Stage::Sides => "Enter number of sides <4>:".to_string(),
    }
}

/// What a step produced.
enum Step {
    Ask(String),
    Done(Entity),
    Error(String),
}

fn solid(name: &str, tris: Vec<solids::Tri>, lines: &[solids::Seg], at: P3, down: bool) -> Entity {
    // A negative height builds the solid downwards from the base: mirror it in Z.
    let (tris, lines): (Vec<solids::Tri>, Vec<solids::Seg>) = if down {
        (
            tris.into_iter()
                .map(|t| [flip_z(t[0]), flip_z(t[2]), flip_z(t[1])])
                .collect(),
            lines.iter().map(|l| [flip_z(l[0]), flip_z(l[1])]).collect(),
        )
    } else {
        (tris, lines.to_vec())
    };
    Entity::Solid3(
        SolidMesh::new(name, solids::translate(&tris, at))
            .with_lines(solids::translate_segs(&lines, at)),
    )
}

fn flip_z(p: P3) -> P3 {
    [p[0], p[1], -p[2]]
}

fn step(name: &str, st: &mut State, text: &str) -> Step {
    let ask = |st: &mut State, next: Stage| {
        let p = prompt(name, &next);
        st.stage = next;
        Step::Ask(p)
    };
    let err = |e: solids::SolidError| Step::Error(format!("{e}"));
    match st.stage.clone() {
        Stage::First => {
            if name == "PYRAMID" && text.eq_ignore_ascii_case("S")
                || text.eq_ignore_ascii_case("SIDES") && name == "PYRAMID"
            {
                return ask(st, Stage::Sides);
            }
            let Some(p) = parse_point3(text, st.last) else {
                return Step::Error("expected a point (x,y or x,y,z)".to_string());
            };
            st.last = Some(p);
            match name {
                "BOX" | "WEDGE" => ask(st, Stage::Corner { at: p }),
                "TORUS" => ask(
                    st,
                    Stage::Radius {
                        at: p,
                        diameter: false,
                    },
                ),
                _ => ask(
                    st,
                    Stage::Radius {
                        at: p,
                        diameter: false,
                    },
                ),
            }
        }
        Stage::Sides => match text.trim().parse::<usize>() {
            Ok(n) if (3..=64).contains(&n) => {
                st.sides = n;
                ask(st, Stage::First)
            }
            _ => Step::Error("enter a whole number from 3 to 64".to_string()),
        },
        Stage::Corner { at } => {
            if name == "BOX" && text.eq_ignore_ascii_case("C")
                || text.eq_ignore_ascii_case("CUBE") && name == "BOX"
            {
                return ask(st, Stage::CubeSide { at });
            }
            let Some(p) = parse_point3(text, st.last) else {
                return Step::Error("expected a point (x,y or x,y,z)".to_string());
            };
            let (dx, dy) = (p[0] - at[0], p[1] - at[1]);
            if dx == 0.0 || dy == 0.0 {
                return Step::Error("the two corners must differ in both X and Y".to_string());
            }
            st.last = Some(p);
            ask(st, Stage::BoxHeight { at, dx, dy })
        }
        Stage::CubeSide { at } => {
            let Some(side) = number(text).filter(|v| *v != 0.0) else {
                return Step::Error("expected a number".to_string());
            };
            let origin = [
                at[0].min(at[0] + side),
                at[1].min(at[1] + side),
                at[2].min(at[2] + side),
            ];
            match solids::box_mesh(side.abs(), side.abs(), side.abs()) {
                Ok(t) => Step::Done(solid("BOX", t, &[], origin, false)),
                Err(e) => err(e),
            }
        }
        Stage::BoxHeight { at, dx, dy } => {
            let Some(h) = number(text).filter(|v| *v != 0.0) else {
                return Step::Error("expected a non-zero number".to_string());
            };
            let origin = [at[0].min(at[0] + dx), at[1].min(at[1] + dy), at[2]];
            let mesh = if name == "WEDGE" {
                solids::wedge_mesh(dx.abs(), dy.abs(), h.abs())
            } else {
                solids::box_mesh(dx.abs(), dy.abs(), h.abs())
            };
            match mesh {
                Ok(t) => Step::Done(solid(name, t, &[], origin, h < 0.0)),
                Err(e) => err(e),
            }
        }
        Stage::Radius { at, diameter } => {
            if !diameter && text.eq_ignore_ascii_case("D") && !matches!(name, "TORUS" | "PYRAMID") {
                return ask(st, Stage::Radius { at, diameter: true });
            }
            let value = match parse_point3(text, None) {
                // A point gives the distance from the centre.
                Some(p) => (p[0] - at[0]).hypot(p[1] - at[1]),
                None => match number(text) {
                    Some(v) => v,
                    None => return Step::Error("expected a positive number".to_string()),
                },
            };
            let r = if diameter { value / 2.0 } else { value };
            if r <= 0.0 {
                return Step::Error("expected a positive number".to_string());
            }
            match name {
                "SPHERE" => match solids::sphere_mesh(r, SEGMENTS) {
                    Ok(t) => Step::Done(solid(
                        "SPHERE",
                        t,
                        &solids::sphere_isolines(r, SEGMENTS),
                        at,
                        false,
                    )),
                    Err(e) => err(e),
                },
                "TORUS" => ask(st, Stage::Tube { at, major: r }),
                _ => ask(st, Stage::Height { at, radius: r }),
            }
        }
        Stage::Tube { at, major } => {
            let Some(r) = number(text) else {
                return Step::Error("expected a positive number".to_string());
            };
            match solids::torus_mesh(major, r, SEGMENTS) {
                Ok(t) => Step::Done(solid(
                    "TORUS",
                    t,
                    &solids::torus_isolines(major, r, SEGMENTS),
                    at,
                    false,
                )),
                Err(e) => err(e),
            }
        }
        Stage::Height { at, radius } => {
            let Some(h) = number(text).filter(|v| *v != 0.0) else {
                return Step::Error("expected a non-zero number".to_string());
            };
            let (top, sides) = match name {
                "CYLINDER" => (radius, SEGMENTS),
                "CONE" => (0.0, SEGMENTS),
                _ => (0.0, st.sides),
            };
            // Smooth surfaces get their four lines; a pyramid's edges are creases already.
            let lines = if name == "PYRAMID" {
                Vec::new()
            } else {
                solids::frustum_isolines(radius, top, h.abs(), sides)
            };
            match solids::frustum_mesh(radius, top, h.abs(), sides) {
                Ok(t) => Step::Done(solid(name, t, &lines, at, h < 0.0)),
                Err(e) => err(e),
            }
        }
    }
}

/// A coordinate frame: an origin and the three unit axes, in world coordinates.
pub type Frame = [[f64; 3]; 4];

const WORLD_FRAME: Frame = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
];

thread_local! {
    static FRAME: std::cell::Cell<Frame> = const { std::cell::Cell::new(WORLD_FRAME) };
}

/// Sets the user coordinate system the solid commands work in: points typed or clicked are in
/// the frame, and the finished solid is moved from it to world coordinates. The setting is per
/// thread (the application runs its commands on one thread).
pub fn set_frame(frame: Frame) {
    FRAME.with(|f| f.set(frame));
}

fn to_world(f: &Frame, p: P3) -> P3 {
    [
        f[0][0] + f[1][0] * p[0] + f[2][0] * p[1] + f[3][0] * p[2],
        f[0][1] + f[1][1] * p[0] + f[2][1] * p[1] + f[3][1] * p[2],
        f[0][2] + f[1][2] * p[0] + f[2][2] * p[1] + f[3][2] * p[2],
    ]
}

/// Moves a solid built in the frame to world coordinates.
fn into_world(entity: Entity) -> Entity {
    let f = FRAME.with(std::cell::Cell::get);
    if f == WORLD_FRAME {
        return entity;
    }
    match entity {
        Entity::Solid3(s) => Entity::Solid3(s.map_points(false, |p| to_world(&f, p))),
        other => other,
    }
}

/// Registers the solid commands on `session`.
pub fn install(session: &mut Session) {
    for name in SOLID_COMMANDS {
        let state = Rc::new(RefCell::new(State {
            stage: Stage::First,
            last: None,
            sides: 4,
        }));
        session.register_boxed(name, move |s, text| {
            let mut st = state.borrow_mut();
            if s.is_starting() {
                st.stage = Stage::First;
                st.last = None;
                return Outcome::Ask(prompt(name, &st.stage));
            }
            match step(name, &mut st, text) {
                Step::Ask(p) => Outcome::Ask(p),
                Step::Error(msg) => Outcome::Ask(format!("{msg}. {}", prompt(name, &st.stage))),
                Step::Done(entity) => {
                    st.stage = Stage::First;
                    let Some(doc) = s.document_mut() else {
                        return Outcome::Error("no drawing is open".to_string());
                    };
                    let layer = doc.current_layer.clone();
                    if let Err(e) =
                        add_entities(&mut doc.db, &mut doc.history, &[into_world(entity)], &layer)
                    {
                        return Outcome::Error(format!("could not store the solid: {e}"));
                    }
                    doc.record_db_change();
                    Outcome::Done
                }
            }
        });
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic
)]
mod tests {
    use super::*;
    use mcad_db::{Database, ObjectKind};

    fn session() -> Session {
        let mut s = Session::new();
        crate::dbcmd::install(&mut s);
        s.attach_document(Database::new());
        s
    }

    fn run(s: &mut Session, lines: &[&str]) {
        for l in lines {
            s.input(l);
        }
    }

    fn solids_in(s: &Session) -> Vec<SolidMesh> {
        s.document()
            .map(|d| {
                d.db.objects()
                    .filter_map(|o| match &o.kind {
                        ObjectKind::Entity {
                            geometry: Entity::Solid3(m),
                            ..
                        } => Some(m.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn points_parse_in_two_or_three_dimensions() {
        assert_eq!(parse_point3("1,2", None), Some([1.0, 2.0, 0.0]));
        assert_eq!(parse_point3("1, 2, 3", None), Some([1.0, 2.0, 3.0]));
        assert_eq!(
            parse_point3("@1,1,1", Some([1.0, 2.0, 3.0])),
            Some([2.0, 3.0, 4.0])
        );
        assert_eq!(parse_point3("@1,1", None), None);
        assert_eq!(parse_point3("1", None), None);
        assert_eq!(parse_point3("a,b", None), None);
    }

    #[test]
    fn box_from_two_corners_and_a_height() {
        let mut s = session();
        run(&mut s, &["BOX", "1,1", "4,3", "5"]);
        let m = solids_in(&s);
        assert_eq!(m.len(), 1);
        assert!((m[0].volume() - 3.0 * 2.0 * 5.0).abs() < 1e-9);
        let (lo, hi) = m[0].bounds().expect("bounds");
        assert_eq!((lo, hi), ([1.0, 1.0, 0.0], [4.0, 3.0, 5.0]));
    }

    #[test]
    fn corners_in_any_order_and_a_negative_height_go_down() {
        let mut s = session();
        run(&mut s, &["BOX", "4,3,2", "1,1", "-5"]);
        let m = solids_in(&s);
        let (lo, hi) = m[0].bounds().expect("bounds");
        assert_eq!((lo, hi), ([1.0, 1.0, -3.0], [4.0, 3.0, 2.0]));
        assert!(m[0].volume() > 0.0, "still wound outwards");
    }

    #[test]
    fn cube_cylinder_cone_sphere_torus_pyramid_wedge() {
        let mut s = session();
        run(&mut s, &["BOX", "0,0", "C", "2"]);
        run(&mut s, &["CYLINDER", "10,0", "1", "3"]);
        run(&mut s, &["CONE", "20,0", "D", "4", "3"]);
        run(&mut s, &["SPHERE", "30,0,1", "1"]);
        run(&mut s, &["TORUS", "40,0", "3", "0.5"]);
        run(&mut s, &["PYRAMID", "50,0", "S", "6", "50,0", "2", "3"]);
        run(&mut s, &["WEDGE", "60,0", "62,3", "4"]);
        let m = solids_in(&s);
        let names: Vec<&str> = m.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "BOX", "CYLINDER", "CONE", "SPHERE", "TORUS", "PYRAMID", "WEDGE"
            ]
        );
        let v: Vec<f64> = m.iter().map(SolidMesh::volume).collect();
        assert!((v[0] - 8.0).abs() < 1e-9);
        assert!((v[1] - solids::cylinder_volume(1.0, 3.0)).abs() / v[1] < 0.01);
        assert!((v[2] - solids::cone_volume(2.0, 3.0)).abs() / v[2] < 0.01);
        assert!((v[3] - solids::sphere_volume(1.0)).abs() / v[3] < 0.01);
        assert!((v[4] - solids::torus_volume(3.0, 0.5)).abs() / v[4] < 0.01);
        assert!(v[5] > 0.0);
        assert!((v[6] - 2.0 * 3.0 * 4.0 / 2.0).abs() < 1e-9);
        // The sphere centre sits at Z = 1.
        let (lo, hi) = m[3].bounds().expect("bounds");
        assert!((lo[2] - 0.0).abs() < 1e-9 && (hi[2] - 2.0).abs() < 1e-9);
    }

    #[test]
    fn bad_answers_keep_the_command_waiting() {
        let mut s = session();
        run(&mut s, &["BOX", "0,0"]);
        let out = s.input("5,0");
        assert!(
            matches!(&out, Outcome::Ask(p) if p.contains("differ")),
            "{out:?}"
        );
        let out = s.input("5,5");
        assert!(matches!(&out, Outcome::Ask(p) if p.contains("height")));
        let out = s.input("0");
        assert!(matches!(&out, Outcome::Ask(p) if p.contains("non-zero")));
        s.input("2");
        assert_eq!(solids_in(&s).len(), 1);
        // A tube fatter than the ring is refused.
        run(&mut s, &["TORUS", "0,0", "1"]);
        let out = s.input("2");
        assert!(
            matches!(&out, Outcome::Ask(p) if p.contains("tube")),
            "{out:?}"
        );
    }

    #[test]
    fn a_solid_command_is_one_undo_step() {
        let mut s = session();
        run(&mut s, &["SPHERE", "0,0", "2"]);
        assert_eq!(solids_in(&s).len(), 1);
        run(&mut s, &["UNDO"]);
        assert_eq!(solids_in(&s).len(), 0);
    }
}
