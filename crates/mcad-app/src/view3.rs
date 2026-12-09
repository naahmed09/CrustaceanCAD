//! The 3D view of the drawing (3D.2): an orbit camera over the model, preset views, and the
//! projection of drawing entities as wireframe polylines.
//!
//! The camera maths lives in `mcad_render::view3::Camera3`. This module holds the state the app
//! keeps between frames (target, size, angles, projection) and the plain functions that the
//! viewport and the tests share. World up is +Z. Flat (2D) entities lie in the plane Z = 0.

use mcad_db::Entity;
use mcad_render::view3::{Camera3, Projection};

use crate::pick;

/// Vertical field of view of the perspective projection.
const FOV_Y: f64 = std::f64::consts::FRAC_PI_4;
/// Radians of orbit per pixel dragged.
const ORBIT_PER_PX: f64 = 0.01;
/// The elevation of an isometric view: `atan(1 / sqrt 2)`.
const ISO_PITCH: f64 = 0.615_479_708_670_387_3;
/// The pitch of the plan view. The camera keeps just short of the pole.
const POLE: f64 = std::f64::consts::FRAC_PI_2 - 1e-3;

/// A solid's edge shows in wireframe when its two faces differ by more than this angle.
const SOLID_EDGE_ANGLE: f64 = 0.35;

/// How the 3D view shows solids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VisualStyle {
    /// Edges only, with no hiding.
    #[default]
    Wireframe,
    /// Edges, with those behind a face hidden.
    Hidden,
    /// Shaded faces.
    Shaded,
}

impl VisualStyle {
    /// The style a name gives (not case sensitive; "2D wireframe" counts as wireframe).
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name
            .trim()
            .to_ascii_uppercase()
            .replace([' ', '-', '_'], "")
            .as_str()
        {
            "W" | "WIREFRAME" | "2DWIREFRAME" | "2D" => Some(Self::Wireframe),
            "H" | "HIDDEN" | "HIDE" => Some(Self::Hidden),
            "S" | "SHADED" | "SHADE" | "REALISTIC" | "R" => Some(Self::Shaded),
            _ => None,
        }
    }

    /// The name shown in the corner of the view.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Wireframe => "3D wireframe",
            Self::Hidden => "3D hidden",
            Self::Shaded => "Shaded",
        }
    }
}

/// The state of the 3D view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View3 {
    /// The point the camera looks at and orbits about.
    pub target: [f64; 3],
    /// The world height visible across the viewport at the target.
    pub size: f64,
    /// Angle of the eye about +Z, in radians, measured from +X.
    pub yaw: f64,
    /// Elevation of the eye above the horizontal, in radians.
    pub pitch: f64,
    /// Perspective when true, parallel (orthographic) projection when false.
    pub perspective: bool,
    /// How solids are shown.
    pub style: VisualStyle,
}

impl Default for View3 {
    fn default() -> Self {
        Self::preset("SE", [0.0; 3], 20.0).unwrap_or(Self {
            target: [0.0; 3],
            size: 20.0,
            yaw: -std::f64::consts::FRAC_PI_4,
            pitch: ISO_PITCH,
            perspective: false,
            style: VisualStyle::Wireframe,
        })
    }
}

/// The yaw and pitch of a named view, or `None` for an unknown name. Names are not case
/// sensitive. Faces: TOP, BOTTOM, FRONT, BACK, LEFT, RIGHT. Isometric corners: SW, SE, NE, NW
/// (also SWISO and so on, and "Front Left", "Front Right", "Back Right", "Back Left").
#[must_use]
pub fn preset_angles(name: &str) -> Option<(f64, f64)> {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
    let key = name.trim().to_ascii_uppercase().replace(' ', "");
    Some(match key.as_str() {
        "TOP" | "PLAN" => (-FRAC_PI_2, POLE),
        "BOTTOM" => (FRAC_PI_2, -POLE),
        "FRONT" => (-FRAC_PI_2, 0.0),
        "BACK" => (FRAC_PI_2, 0.0),
        "RIGHT" => (0.0, 0.0),
        "LEFT" => (PI, 0.0),
        "SE" | "SEISO" | "FRONTRIGHT" => (-FRAC_PI_4, ISO_PITCH),
        "SW" | "SWISO" | "FRONTLEFT" => (-3.0 * FRAC_PI_4, ISO_PITCH),
        "NE" | "NEISO" | "BACKRIGHT" => (FRAC_PI_4, ISO_PITCH),
        "NW" | "NWISO" | "BACKLEFT" => (3.0 * FRAC_PI_4, ISO_PITCH),
        _ => return None,
    })
}

impl View3 {
    /// A named view looking at `target`, `size` world units tall. `None` for an unknown name.
    #[must_use]
    pub fn preset(name: &str, target: [f64; 3], size: f64) -> Option<Self> {
        let (yaw, pitch) = preset_angles(name)?;
        Some(Self {
            target,
            size,
            yaw,
            pitch,
            perspective: false,
            style: VisualStyle::Wireframe,
        })
    }

    /// Turns to a named view and keeps the target, size and projection. False when unknown.
    pub fn set_preset(&mut self, name: &str) -> bool {
        match preset_angles(name) {
            Some((yaw, pitch)) => {
                self.yaw = yaw;
                self.pitch = pitch;
                true
            }
            None => false,
        }
    }

    /// The camera for this view.
    #[must_use]
    pub fn camera(&self) -> Camera3 {
        let size = if self.size.is_finite() && self.size > 1e-9 {
            self.size
        } else {
            1e-9
        };
        if self.perspective {
            let distance = (size / 2.0) / (FOV_Y / 2.0).tan();
            Camera3::new(
                self.target,
                distance,
                self.yaw,
                self.pitch,
                Projection::Perspective { fov_y: FOV_Y },
            )
        } else {
            // Far enough back that the whole model is in front of the eye.
            Camera3::new(
                self.target,
                size * 100.0,
                self.yaw,
                self.pitch,
                Projection::Orthographic { height: size },
            )
        }
    }

    /// Orbits for a drag of `dx`, `dy` pixels: the model follows the pointer.
    pub fn orbit_by_pixels(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * ORBIT_PER_PX;
        self.pitch = (self.pitch + dy * ORBIT_PER_PX).clamp(-POLE, POLE);
    }

    /// Pans for a drag of `dx`, `dy` pixels in a viewport `height_px` tall: the model follows
    /// the pointer.
    pub fn pan_by_pixels(&mut self, dx: f64, dy: f64, height_px: f64) {
        if height_px <= 0.0 {
            return;
        }
        let per_px = self.size / height_px;
        let (_, right, up) = self.camera().basis();
        for i in 0..3 {
            self.target[i] += (-right[i] * dx + up[i] * dy) * per_px;
        }
    }

    /// Zooms by `factor` (above 1 closer), within a sane range.
    pub fn zoom(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.size = (self.size / factor).clamp(1e-6, 1e9);
        }
    }

    /// Looks at the middle of the box `min`..`max` with all of it in view.
    pub fn fit(&mut self, min: [f64; 3], max: [f64; 3]) {
        let mut diag = 0.0_f64;
        for i in 0..3 {
            self.target[i] = (min[i] + max[i]) / 2.0;
            diag += (max[i] - min[i]).powi(2);
        }
        self.size = (diag.sqrt() * 1.1).max(1.0);
    }
}

/// The edges of a solid that a wireframe shows.
#[must_use]
pub fn solid_edges(s: &mcad_db::SolidMesh) -> Vec<([f64; 3], [f64; 3])> {
    let mut edges = mcad_brep::solids::feature_edges(&s.triangles, SOLID_EDGE_ANGLE);
    edges.extend(s.lines.iter().map(|l| (l[0], l[1])));
    edges
}

/// The wireframe of an entity as polylines of 3D points. Flat entities lie at Z = 0. Entities
/// with no finite outline (rays and construction lines) give nothing.
#[must_use]
pub fn wire_polylines(e: &Entity) -> Vec<Vec<[f64; 3]>> {
    wire_polylines_in(e, &[])
}

/// Like [`wire_polylines`], for an entity with its unmodelled group codes `extra`: a circle, arc,
/// polyline or text that has an object plane (normal and elevation) is placed in that plane, so
/// a tilted circle is drawn tilted instead of flat at Z = 0.
#[must_use]
pub fn wire_polylines_in(e: &Entity, extra: &[(i32, mcad_db::RawValue)]) -> Vec<Vec<[f64; 3]>> {
    let plane = mcad_db::plane::plane_of(e, extra);
    let mut lines = wire_polylines_flat(e);
    if !plane.is_world() {
        for line in &mut lines {
            for p in line.iter_mut() {
                *p = plane.to_world(p[0], p[1]);
            }
        }
    }
    lines
}

fn wire_polylines_flat(e: &Entity) -> Vec<Vec<[f64; 3]>> {
    match e {
        Entity::Line3 { a, b } => vec![vec![[a.x, a.y, a.z], [b.x, b.y, b.z]]],
        Entity::Point3(p) => vec![vec![[p.x, p.y, p.z]]],
        // Only the edges that bend, so flat faces split into triangles show no diagonals.
        Entity::Solid3(s) => solid_edges(s)
            .into_iter()
            .map(|(a, b)| vec![a, b])
            .collect(),
        other => {
            let pts = pick::outline(other);
            if pts.is_empty() {
                Vec::new()
            } else {
                vec![pts.into_iter().map(|p| [p[0], p[1], 0.0]).collect()]
            }
        }
    }
}

/// What the plan view (looking down the world Z axis) sees of an entity that lies in a tilted
/// object plane: a polyline (or a point) of its outline dropped onto the world XY plane, or
/// `None` when the entity is in the world plane and draws as it is. This is for drawing and
/// picking only; the entity itself is never replaced by it.
#[must_use]
pub fn plan_standin(e: &Entity, extra: &[(i32, mcad_db::RawValue)]) -> Option<Entity> {
    if mcad_db::plane::plane_of(e, extra).is_world() {
        return None;
    }
    let lines = wire_polylines_in(e, extra);
    let line = lines.first()?;
    let pts: Vec<mcad_geom::Point2> = line
        .iter()
        .map(|p| mcad_geom::Point2::new(p[0], p[1]))
        .collect();
    match pts.as_slice() {
        [] => None,
        [p] => Some(Entity::Point(*p)),
        _ => Some(Entity::Polyline(mcad_geom::Polyline2 {
            vertices: pts
                .into_iter()
                .map(|point| mcad_geom::Vertex2 { point, bulge: 0.0 })
                .collect(),
            closed: false,
        })),
    }
}

/// The box around the wireframes of `entities`, or `None` when there are no points.
#[must_use]
pub fn bounds<'a>(entities: impl Iterator<Item = &'a Entity>) -> Option<([f64; 3], [f64; 3])> {
    bounds_in(entities.map(|e| (e, &[][..])))
}

/// Like [`bounds`], with each entity's unmodelled group codes (so object planes count).
#[must_use]
pub fn bounds_in<'a>(
    entities: impl Iterator<Item = (&'a Entity, &'a [(i32, mcad_db::RawValue)])>,
) -> Option<([f64; 3], [f64; 3])> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut any = false;
    for (e, extra) in entities {
        for line in wire_polylines_in(e, extra) {
            for p in line {
                any = true;
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
        }
    }
    any.then_some((min, max))
}

/// Projects a polyline to the screen of `width` by `height` pixels. Parts behind the near plane
/// are cut off, so a path that passes the eye splits into several runs.
#[must_use]
pub fn project_polyline(
    view: &View3,
    pts: &[[f64; 3]],
    width: f64,
    height: f64,
) -> Vec<Vec<[f64; 2]>> {
    let camera = view.camera();
    let near = if view.perspective {
        // A small fraction of the distance to the target.
        camera.to_view(view.target)[2] * 0.05
    } else {
        1e-9
    };
    let depth = |p: [f64; 3]| camera.to_view(p)[2];
    let mut runs: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut current: Vec<[f64; 2]> = Vec::new();
    let flush = |current: &mut Vec<[f64; 2]>, runs: &mut Vec<Vec<[f64; 2]>>| {
        if !current.is_empty() {
            runs.push(std::mem::take(current));
        }
    };
    let put = |p: [f64; 3], current: &mut Vec<[f64; 2]>| {
        if let Some(s) = camera.project(p, width, height) {
            current.push([s.x, s.y]);
        }
    };
    for (i, &p) in pts.iter().enumerate() {
        let dp = depth(p);
        if i == 0 {
            if dp >= near {
                put(p, &mut current);
            }
            continue;
        }
        let q = pts[i - 1];
        let dq = depth(q);
        match (dq >= near, dp >= near) {
            (true, true) => put(p, &mut current),
            (true, false) => {
                let t = (dq - near) / (dq - dp);
                put(lerp(q, p, t), &mut current);
                flush(&mut current, &mut runs);
            }
            (false, true) => {
                let t = (near - dq) / (dp - dq);
                put(lerp(q, p, t), &mut current);
                put(p, &mut current);
            }
            (false, false) => {}
        }
    }
    flush(&mut current, &mut runs);
    runs
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::Point3;

    fn screen(v: &View3, p: [f64; 3]) -> [f64; 2] {
        let s = v.camera().project(p, 800.0, 600.0).expect("in front");
        [s.x, s.y]
    }

    #[test]
    fn the_top_view_is_the_plan_view() {
        let v = View3::preset("TOP", [0.0; 3], 10.0).expect("preset");
        let o = screen(&v, [0.0, 0.0, 0.0]);
        let x = screen(&v, [1.0, 0.0, 0.0]);
        let y = screen(&v, [0.0, 1.0, 0.0]);
        assert!(
            x[0] > o[0] + 1.0 && (x[1] - o[1]).abs() < 0.5,
            "+X is to the right"
        );
        assert!(
            y[1] < o[1] - 1.0 && (y[0] - o[0]).abs() < 0.5,
            "+Y is up the screen"
        );
    }

    #[test]
    fn the_front_view_shows_x_right_and_z_up() {
        let v = View3::preset("Front", [0.0; 3], 10.0).expect("preset");
        let o = screen(&v, [0.0; 3]);
        let x = screen(&v, [1.0, 0.0, 0.0]);
        let z = screen(&v, [0.0, 0.0, 1.0]);
        assert!(x[0] > o[0] && (x[1] - o[1]).abs() < 1e-6);
        assert!(z[1] < o[1] && (z[0] - o[0]).abs() < 1e-6);
    }

    #[test]
    fn the_right_view_shows_y_right_and_the_back_view_turns_x_round() {
        let r = View3::preset("RIGHT", [0.0; 3], 10.0).expect("preset");
        let (o, y) = (screen(&r, [0.0; 3]), screen(&r, [0.0, 1.0, 0.0]));
        assert!(y[0] > o[0]);
        let b = View3::preset("BACK", [0.0; 3], 10.0).expect("preset");
        let (o, x) = (screen(&b, [0.0; 3]), screen(&b, [1.0, 0.0, 0.0]));
        assert!(x[0] < o[0]);
    }

    #[test]
    fn the_isometric_view_foreshortens_the_three_axes_equally() {
        let v = View3::preset("SE", [0.0; 3], 10.0).expect("preset");
        let o = screen(&v, [0.0; 3]);
        let len = |p: [f64; 3]| {
            let s = screen(&v, p);
            (s[0] - o[0]).hypot(s[1] - o[1])
        };
        let (a, b, c) = (
            len([1.0, 0.0, 0.0]),
            len([0.0, 1.0, 0.0]),
            len([0.0, 0.0, 1.0]),
        );
        assert!((a - b).abs() < 1e-6 && (b - c).abs() < 1e-6, "{a} {b} {c}");
    }

    #[test]
    fn unknown_presets_are_refused_and_known_ones_ignore_case_and_spaces() {
        assert!(preset_angles("sideways").is_none());
        assert_eq!(preset_angles("front right"), preset_angles("SEISO"));
    }

    #[test]
    fn orbit_follows_the_pointer_and_pitch_stays_off_the_poles() {
        let mut v = View3::preset("FRONT", [0.0; 3], 10.0).expect("preset");
        v.orbit_by_pixels(30.0, 0.0);
        // Dragging right brings the near side of the model (towards the eye) to the right.
        let centre = screen(&v, [0.0; 3]);
        let near_side = screen(&v, [0.0, -1.0, 0.0]);
        assert!(near_side[0] > centre[0] + 1.0, "{near_side:?} {centre:?}");
        v.orbit_by_pixels(0.0, 1e6);
        assert!(v.pitch < std::f64::consts::FRAC_PI_2);
    }

    #[test]
    fn pan_moves_the_model_with_the_pointer_and_zoom_scales() {
        let mut v = View3::preset("TOP", [0.0; 3], 10.0).expect("preset");
        let p = [0.0; 3];
        let a = screen(&v, p);
        v.pan_by_pixels(60.0, 0.0, 600.0);
        let b = screen(&v, p);
        assert!((b[0] - a[0] - 60.0).abs() < 1e-6, "{a:?} {b:?}");
        v.zoom(2.0);
        assert!((v.size - 5.0).abs() < 1e-12);
    }

    #[test]
    fn fit_centres_the_box_and_covers_its_diagonal() {
        let mut v = View3::default();
        v.fit([0.0, 0.0, 0.0], [4.0, 4.0, 2.0]);
        assert_eq!(v.target, [2.0, 2.0, 1.0]);
        assert!(v.size >= 6.0);
    }

    #[test]
    fn a_3d_line_keeps_its_z_and_flat_entities_lie_at_zero() {
        let l = Entity::Line3 {
            a: Point3::new(0.0, 0.0, 1.0),
            b: Point3::new(1.0, 1.0, 3.0),
        };
        assert_eq!(
            wire_polylines(&l),
            vec![vec![[0.0, 0.0, 1.0], [1.0, 1.0, 3.0]]]
        );
        let flat = Entity::Line(mcad_geom::LineSeg {
            a: mcad_geom::Point2::new(0.0, 0.0),
            b: mcad_geom::Point2::new(2.0, 0.0),
        });
        assert_eq!(
            wire_polylines(&flat),
            vec![vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]]
        );
        let (lo, hi) = bounds([&l, &flat].into_iter()).expect("bounds");
        assert_eq!((lo, hi), ([0.0, 0.0, 0.0], [2.0, 1.0, 3.0]));
    }

    #[test]
    fn a_path_that_passes_the_eye_is_cut_at_the_near_plane() {
        let mut v = View3::preset("FRONT", [0.0; 3], 10.0).expect("preset");
        v.perspective = true;
        let cam = v.camera();
        // From well in front of the target to far behind the eye (the eye is on -Y).
        let eye_y = cam.eye()[1];
        let runs = project_polyline(
            &v,
            &[[0.0, 0.0, 0.0], [0.0, 2.0 * eye_y, 0.0]],
            800.0,
            600.0,
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].len(), 2, "the far end is cut, not dropped");
        let whole = project_polyline(&v, &[[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]], 800.0, 600.0);
        assert_eq!(whole.len(), 1);
        assert_eq!(whole[0].len(), 2);
    }

    #[test]
    fn an_object_plane_places_a_circle_in_space() {
        use mcad_db::RawValue;
        let c = Entity::Circle(mcad_geom::Circle2 {
            center: mcad_geom::Point2::new(1.0, 2.0),
            radius: 3.0,
        });
        // Normal along Y at elevation 5: plane x = -X, plane y = Z, so the world centre is (-1, 5, 2).
        let extra = vec![
            (210, RawValue::Real(0.0)),
            (220, RawValue::Real(1.0)),
            (230, RawValue::Real(0.0)),
            (30, RawValue::Real(5.0)),
        ];
        let lines = wire_polylines_in(&c, &extra);
        assert_eq!(lines.len(), 1);
        for p in &lines[0] {
            assert!((p[1] - 5.0).abs() < 1e-9, "{p:?}");
            let d = ((p[0] + 1.0).powi(2) + (p[2] - 2.0).powi(2)).sqrt();
            assert!((d - 3.0).abs() < 1e-9, "{p:?}");
        }
        // Without the groups it is flat at Z = 0.
        assert!(wire_polylines_in(&c, &[])[0].iter().all(|p| p[2] == 0.0));
        let (lo, hi) = bounds_in([(&c, extra.as_slice())].into_iter()).expect("bounds");
        assert!((lo[1] - 5.0).abs() < 1e-9 && (hi[1] - 5.0).abs() < 1e-9);
    }

    #[test]
    fn the_plan_view_sees_a_tilted_circle_as_its_projection() {
        use mcad_db::{ObjectKind, RawValue};
        let mut app = crate::App::new();
        let extra = vec![
            (210, RawValue::Real(0.0)),
            (220, RawValue::Real(1.0)),
            (230, RawValue::Real(0.0)),
            (30, RawValue::Real(5.0)),
        ];
        let doc = app.session.document_mut().expect("document");
        let h = doc
            .db
            .insert(
                ObjectKind::Entity {
                    geometry: Entity::Circle(mcad_geom::Circle2 {
                        center: mcad_geom::Point2::new(1.0, 2.0),
                        radius: 3.0,
                    }),
                    layer: "0".to_string(),
                    extra,
                },
                None,
            )
            .expect("insert");
        // Seen from above it is a segment on y = 5 from x = -4 to x = 2.
        assert_eq!(app.pick([-1.0, 5.0], 0.1), Some(h));
        assert_eq!(app.pick([-4.0, 5.0], 0.1), Some(h));
        // Where the flat circle would have been, there is nothing.
        assert_eq!(app.pick([4.0, 2.0], 0.1), None);
        assert_eq!(app.pick([1.0, 5.0], 0.1), Some(h));
    }
}
