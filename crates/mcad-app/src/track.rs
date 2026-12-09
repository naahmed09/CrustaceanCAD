//! Drafting aids behind the status bar toggles: isometric snap and ortho, polar increments,
//! object snap tracking and selection cycling. The geometry is plain functions on world points
//! so it can be tested without a window; the `App` methods at the end connect it to the view.

use super::{App, pick};
use mcad_db::Handle;

/// Snaps `p` to a rectangular lattice with spacing `s`, anchored at the origin.
#[must_use]
pub(crate) fn rect_snap(p: [f64; 2], s: f64) -> [f64; 2] {
    [(p[0] / s).round() * s, (p[1] / s).round() * s]
}

fn dir(deg: f64) -> [f64; 2] {
    let r = deg.to_radians();
    [r.cos(), r.sin()]
}

/// Snaps `p` to the isometric lattice whose axes run along `axes` (degrees), with `s` the step
/// along each axis.
#[must_use]
pub(crate) fn iso_snap(p: [f64; 2], axes: [f64; 2], s: f64) -> [f64; 2] {
    let (u, v) = (dir(axes[0]), dir(axes[1]));
    let det = u[0] * v[1] - u[1] * v[0];
    if det.abs() < 1e-9 {
        return p;
    }
    let a = ((p[0] * v[1] - p[1] * v[0]) / det / s).round() * s;
    let b = ((u[0] * p[1] - u[1] * p[0]) / det / s).round() * s;
    [a * u[0] + b * v[0], a * u[1] + b * v[1]]
}

/// Smallest difference between two directions, in degrees, treating opposite directions as the
/// same line (0 to 90).
fn line_angle_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d)
}

/// Ortho in an isometric plane: moves `p` onto whichever of the two plane axes through `from`
/// is nearer in direction.
#[must_use]
pub(crate) fn iso_ortho(from: [f64; 2], p: [f64; 2], axes: [f64; 2]) -> [f64; 2] {
    let (dx, dy) = (p[0] - from[0], p[1] - from[1]);
    let len = dx.hypot(dy);
    if len == 0.0 {
        return p;
    }
    let ang = dy.atan2(dx).to_degrees();
    let best = axes
        .into_iter()
        .min_by(|a, b| line_angle_diff(ang, *a).total_cmp(&line_angle_diff(ang, *b)))
        .unwrap_or(axes[0]);
    let d = dir(best);
    let t = dx * d[0] + dy * d[1];
    [from[0] + t * d[0], from[1] + t * d[1]]
}

/// Polar tracking: if the direction from `from` to `p` is within `tol` degrees of a multiple of
/// `inc`, returns `p` moved onto that direction.
#[must_use]
pub(crate) fn polar_snap(from: [f64; 2], p: [f64; 2], inc: f64, tol: f64) -> Option<[f64; 2]> {
    let (dx, dy) = (p[0] - from[0], p[1] - from[1]);
    let ang = dy.atan2(dx).to_degrees();
    let near = (ang / inc).round() * inc;
    if (ang - near).abs() >= tol {
        return None;
    }
    let len = dx.hypot(dy);
    let r = near.to_radians();
    Some([from[0] + len * r.cos(), from[1] + len * r.sin()])
}

/// A tracking line: it runs through `from` in direction `angle` (degrees).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Guide {
    pub from: [f64; 2],
    pub angle: f64,
}

/// Object snap tracking. Each acquired point has tracking lines at `angles`. If the cursor is
/// within `tol` (world units) of a line, it is moved onto it; if it is near the crossing of two
/// lines from different points, it goes to the crossing. Returns the point and the lines used.
#[must_use]
pub(crate) fn track_align(
    acquired: &[[f64; 2]],
    cursor: [f64; 2],
    angles: &[f64],
    tol: f64,
) -> Option<([f64; 2], Vec<Guide>)> {
    // Each hit: (distance to line, projected point, guide).
    let mut hits: Vec<(f64, [f64; 2], Guide)> = Vec::new();
    for a in acquired {
        for ang in angles {
            let d = dir(*ang);
            let (rx, ry) = (cursor[0] - a[0], cursor[1] - a[1]);
            let along = rx * d[0] + ry * d[1];
            let off = (rx * d[1] - ry * d[0]).abs();
            // Ignore the cursor sitting on the acquired point itself.
            if off <= tol && along.abs() > tol {
                hits.push((
                    off,
                    [a[0] + along * d[0], a[1] + along * d[1]],
                    Guide {
                        from: *a,
                        angle: *ang,
                    },
                ));
            }
        }
    }
    // A crossing of two guides from different points wins.
    for (i, h1) in hits.iter().enumerate() {
        for h2 in hits.iter().skip(i + 1) {
            if h1.2.from == h2.2.from || line_angle_diff(h1.2.angle, h2.2.angle) < 1.0 {
                continue;
            }
            let (d1, d2) = (dir(h1.2.angle), dir(h2.2.angle));
            let det = d1[0] * d2[1] - d1[1] * d2[0];
            let (wx, wy) = (h2.2.from[0] - h1.2.from[0], h2.2.from[1] - h1.2.from[1]);
            let t = (wx * d2[1] - wy * d2[0]) / det;
            return Some((
                [h1.2.from[0] + t * d1[0], h1.2.from[1] + t * d1[1]],
                vec![h1.2, h2.2],
            ));
        }
    }
    hits.into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p, g)| (p, vec![g]))
}

/// What selection cycling remembers between clicks.
#[derive(Debug, Clone, Default)]
pub(crate) struct Cycle {
    at: [f64; 2],
    cands: Vec<Handle>,
    index: usize,
}

/// Picks the next candidate for a click at `at`: the nearest at first, then each overlapping
/// object in turn while clicks stay within `tol` of the same spot.
pub(crate) fn cycle_pick(
    memory: &mut Option<Cycle>,
    at: [f64; 2],
    cands: Vec<Handle>,
    tol: f64,
) -> Option<(Handle, usize, usize)> {
    if cands.is_empty() {
        *memory = None;
        return None;
    }
    let index = match memory.as_ref() {
        Some(m) if m.cands == cands && (m.at[0] - at[0]).hypot(m.at[1] - at[1]) <= tol => {
            (m.index + 1) % cands.len()
        }
        _ => 0,
    };
    let (h, n) = (cands[index], cands.len());
    *memory = Some(Cycle { at, cands, index });
    Some((h, index + 1, n))
}

/// State of object snap tracking and selection cycling.
#[derive(Debug, Default)]
pub(crate) struct TrackState {
    /// Points acquired by hovering over an object snap, oldest first.
    pub acquired: Vec<[f64; 2]>,
    /// Snap point being hovered, and when the hover began (seconds).
    pub hover: Option<([f64; 2], f64)>,
    cycle: Option<Cycle>,
}

/// Seconds a snap point must be hovered before it is acquired.
const ACQUIRE_AFTER: f64 = 0.35;
/// Most points held at once.
const MAX_ACQUIRED: usize = 7;

impl TrackState {
    /// Notes the snap point under the cursor at time `now`. Returns true when this call
    /// acquired it. A hover that stays on an already acquired point releases it, as hovering
    /// over it again does in other drafting programs.
    pub fn hover_snap(&mut self, snap: Option<[f64; 2]>, now: f64) -> bool {
        let Some(p) = snap else {
            self.hover = None;
            return false;
        };
        match self.hover {
            Some((q, t0)) if q == p => {
                if now - t0 >= ACQUIRE_AFTER {
                    self.hover = Some((p, f64::INFINITY));
                    if let Some(i) = self.acquired.iter().position(|a| *a == p) {
                        self.acquired.remove(i);
                    } else {
                        if self.acquired.len() >= MAX_ACQUIRED {
                            self.acquired.remove(0);
                        }
                        self.acquired.push(p);
                    }
                    return true;
                }
            }
            _ => self.hover = Some((p, now)),
        }
        false
    }
}

impl App {
    /// Snaps a point to the grid when snap mode is on: rectangular, or isometric when
    /// isometric drafting is on.
    pub(crate) fn grid_snap(&self, p: [f64; 2]) -> [f64; 2] {
        let a = &self.shell.cad;
        if !a.snap {
            return p;
        }
        let s = a.draft.snap_spacing;
        if a.iso {
            iso_snap(p, a.draft.iso_axes(), s)
        } else {
            rect_snap(p, s)
        }
    }

    /// Directions of the tracking lines: the isometric axes, or multiples of the polar
    /// increment when polar is on, or horizontal and vertical.
    pub(crate) fn track_angles(&self) -> Vec<f64> {
        let a = &self.shell.cad;
        if a.iso {
            let [u, v] = a.draft.iso_axes();
            return vec![u, v, 90.0];
        }
        let inc = if a.polar {
            a.draft.polar_increment
        } else {
            90.0
        };
        let n = (360.0 / inc).round() as i32;
        (0..n / 2).map(|i| f64::from(i) * inc).collect()
    }

    /// The tracking result for a cursor position, when object snap tracking is on.
    pub(crate) fn tracked(&self, world: [f64; 2]) -> Option<([f64; 2], Vec<Guide>)> {
        if !(self.shell.cad.otrack && self.shell.cad.osnap) {
            return None;
        }
        let tol = 6.0 / self.view.px_per_unit;
        track_align(&self.track.acquired, world, &self.track_angles(), tol)
    }

    /// Every entity within `tol` of a point, nearest first.
    pub(crate) fn pick_all(&self, p: [f64; 2], tol: f64) -> Vec<Handle> {
        let Some(doc) = self.document() else {
            return Vec::new();
        };
        let mut v: Vec<(f64, Handle)> = doc
            .db
            .objects()
            .filter_map(|o| match &o.kind {
                mcad_db::ObjectKind::Entity {
                    geometry, extra, ..
                } => {
                    let flat = crate::view3::plan_standin(geometry, extra);
                    pick::distance(flat.as_ref().unwrap_or(geometry), p)
                        .filter(|d| *d <= tol)
                        .map(|d| (d, o.handle))
                }
                _ => None,
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)));
        v.into_iter().map(|(_, h)| h).collect()
    }

    /// The entity a click selects. With selection cycling on, clicking again on the same spot
    /// moves to the next overlapping object and says which one it picked.
    pub(crate) fn pick_for_click(&mut self, p: [f64; 2], tol: f64) -> Option<Handle> {
        if !self.shell.cad.selcycle {
            self.track.cycle = None;
            return self.pick(p, tol);
        }
        let cands = self.pick_all(p, tol);
        let got = cycle_pick(&mut self.track.cycle, p, cands, tol);
        let (h, i, n) = got?;
        if n > 1 {
            self.log.push(format!(
                "Selection cycling: object {i} of {n}. Click again to cycle."
            ));
        }
        Some(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn rectangular_snap_uses_the_spacing() {
        assert!(close(rect_snap([1.3, 2.6], 0.5), [1.5, 2.5]));
        assert!(close(rect_snap([1.3, 2.6], 2.0), [2.0, 2.0]));
    }

    #[test]
    fn isometric_snap_lands_on_the_lattice() {
        let axes = [30.0, 150.0];
        let p = iso_snap([3.2, 1.9], axes, 1.0);
        // The result is a whole number of steps along each axis.
        let (u, v) = (dir(30.0), dir(150.0));
        let det = u[0] * v[1] - u[1] * v[0];
        let a = (p[0] * v[1] - p[1] * v[0]) / det;
        let b = (u[0] * p[1] - u[1] * p[0]) / det;
        assert!((a - a.round()).abs() < 1e-9 && (b - b.round()).abs() < 1e-9);
    }

    #[test]
    fn isometric_ortho_follows_the_plane_axes() {
        let q = iso_ortho([0.0, 0.0], [10.0, 4.0], [30.0, 150.0]);
        let ang = q[1].atan2(q[0]).to_degrees();
        assert!((ang - 30.0).abs() < 1e-9);
        let q = iso_ortho([0.0, 0.0], [-9.0, 6.0], [30.0, 150.0]);
        assert!((q[1].atan2(q[0]).to_degrees() - 150.0).abs() < 1e-9);
        // Left plane has a vertical axis.
        let q = iso_ortho([0.0, 0.0], [0.5, 8.0], [90.0, 150.0]);
        assert!(q[0].abs() < 1e-9 && q[1] > 0.0);
    }

    #[test]
    fn polar_uses_the_increment() {
        let near45 = polar_snap([0.0, 0.0], [10.0, 9.5], 45.0, 5.0).expect("45 degrees");
        assert!((near45[0] - near45[1]).abs() < 1e-9);
        assert!(polar_snap([0.0, 0.0], [10.0, 9.5], 90.0, 5.0).is_none());
    }

    #[test]
    fn tracking_follows_a_line_from_one_point() {
        let (p, g) = track_align(&[[5.0, 5.0]], [9.0, 5.2], &[0.0, 90.0], 0.5).expect("aligned");
        assert!(close(p, [9.0, 5.0]));
        assert_eq!(g.len(), 1);
        assert!(track_align(&[[5.0, 5.0]], [9.0, 7.0], &[0.0, 90.0], 0.5).is_none());
    }

    #[test]
    fn tracking_crosses_two_points() {
        let acq = [[0.0, 4.0], [6.0, 0.0]];
        let (p, g) = track_align(&acq, [6.1, 4.1], &[0.0, 90.0], 0.5).expect("crossing");
        assert!(close(p, [6.0, 4.0]));
        assert_eq!(g.len(), 2);
    }

    #[test]
    fn hovering_acquires_then_releases() {
        let mut t = TrackState::default();
        assert!(!t.hover_snap(Some([1.0, 1.0]), 0.0));
        assert!(!t.hover_snap(Some([1.0, 1.0]), 0.2));
        assert!(t.hover_snap(Some([1.0, 1.0]), 0.5));
        assert_eq!(t.acquired, vec![[1.0, 1.0]]);
        // Moving away and hovering the same point again releases it.
        t.hover_snap(None, 1.0);
        t.hover_snap(Some([1.0, 1.0]), 1.1);
        assert!(t.hover_snap(Some([1.0, 1.0]), 1.6));
        assert!(t.acquired.is_empty());
    }

    #[test]
    fn cycling_walks_through_overlapping_objects() {
        let c = vec![Handle(1), Handle(2), Handle(3)];
        let mut m = None;
        assert_eq!(
            cycle_pick(&mut m, [0.0, 0.0], c.clone(), 0.1),
            Some((Handle(1), 1, 3))
        );
        assert_eq!(
            cycle_pick(&mut m, [0.0, 0.0], c.clone(), 0.1),
            Some((Handle(2), 2, 3))
        );
        assert_eq!(
            cycle_pick(&mut m, [0.0, 0.0], c.clone(), 0.1),
            Some((Handle(3), 3, 3))
        );
        assert_eq!(
            cycle_pick(&mut m, [0.0, 0.0], c.clone(), 0.1),
            Some((Handle(1), 1, 3))
        );
        // A click elsewhere starts over.
        assert_eq!(
            cycle_pick(&mut m, [5.0, 0.0], c, 0.1),
            Some((Handle(1), 1, 3))
        );
        assert_eq!(cycle_pick(&mut m, [5.0, 0.0], Vec::new(), 0.1), None);
    }

    // ---- through the App ----

    use crate::{View, to_screen};
    use mcad_db::Entity;
    use mcad_geom::{LineSeg, Point2};

    fn line(a: (f64, f64), b: (f64, f64)) -> Entity {
        Entity::Line(LineSeg {
            a: Point2::new(a.0, a.1),
            b: Point2::new(b.0, b.1),
        })
    }

    fn center() -> egui::Pos2 {
        egui::pos2(500.0, 300.0)
    }

    fn screen(app: &App, w: [f64; 2]) -> egui::Pos2 {
        to_screen(&app.view, center(), w)
    }

    #[test]
    fn snap_spacing_is_configurable() {
        let mut app = App::new();
        app.view = View {
            center: [0.0, 0.0],
            px_per_unit: 20.0,
            twist: 0.0,
        };
        app.shell.cad.snap = true;
        let at = screen(&app, [3.1, 2.9]);
        assert_eq!(app.resolve_point(center(), at, false).0, [3.0, 3.0]);
        app.shell.cad.draft.snap_spacing = 2.0;
        assert_eq!(app.resolve_point(center(), at, false).0, [4.0, 2.0]);
    }

    #[test]
    fn isometric_snap_changes_where_points_land() {
        let mut app = App::new();
        app.shell.cad.snap = true;
        app.shell.cad.iso = true;
        app.shell.cad.draft.snap_spacing = 1.0;
        let at = screen(&app, [0.9, 0.55]);
        let (p, _) = app.resolve_point(center(), at, false);
        // (cos 30, sin 30) is one step along the first axis of the Top plane.
        assert!((p[0] - 30f64.to_radians().cos()).abs() < 1e-9, "{p:?}");
        assert!((p[1] - 0.5).abs() < 1e-9, "{p:?}");
    }

    #[test]
    fn polar_increment_is_configurable() {
        let mut app = App::new();
        app.shell.cad.polar = true;
        app.shell.cad.draft.polar_increment = 45.0;
        app.last_point = Some([0.0, 0.0]);
        let at = screen(&app, [10.0, 9.7]);
        let (p, _) = app.resolve_point(center(), at, false);
        assert!((p[0] - p[1]).abs() < 1e-6, "{p:?}");
    }

    #[test]
    fn tracking_pulls_the_cursor_onto_an_acquired_line() {
        let mut app = App::new();
        app.shell.cad.otrack = true;
        app.shell.cad.osnap = true;
        app.track.acquired.push([4.0, 4.0]);
        let at = screen(&app, [9.0, 4.1]);
        let (p, _) = app.resolve_point(center(), at, false);
        assert!(
            (p[1] - 4.0).abs() < 1e-9 && (p[0] - 9.0).abs() < 0.05,
            "{p:?}"
        );
        // With tracking off the point is left alone.
        app.shell.cad.otrack = false;
        let (q, _) = app.resolve_point(center(), at, false);
        assert!((q[1] - 4.1).abs() < 0.05);
    }

    #[test]
    fn selection_cycling_picks_each_overlapping_line_in_turn() {
        let mut app = App::new();
        app.add_entity(line((0.0, 0.0), (10.0, 0.0)));
        app.add_entity(line((2.0, 0.0), (8.0, 0.0)));
        app.shell.cad.selcycle = true;
        app.click_world([5.0, 0.0]);
        let first = app.selection;
        app.click_world([5.0, 0.0]);
        let second = app.selection;
        assert!(first.is_some() && second.is_some() && first != second);
        app.click_world([5.0, 0.0]);
        assert_eq!(app.selection, first);
        // Off, a click always takes the same object.
        app.shell.cad.selcycle = false;
        app.click_world([5.0, 0.0]);
        let a = app.selection;
        app.click_world([5.0, 0.0]);
        assert_eq!(app.selection, a);
    }

    #[test]
    fn dsettings_opens_the_settings_window() {
        let mut app = App::new();
        app.submit("DSETTINGS");
        assert!(app.shell.cad.draft.open);
        assert_eq!(app.shell.cad.draft.snap_text, "0.5");
    }
}
