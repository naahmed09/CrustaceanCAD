//! Navigation: the view cube's actions, the navigation wheel, Orbit, and the Rewind history.
//!
//! The drawing is 2D, so Orbit and the compass turn the view about the screen (the view's
//! `twist`) rather than tilting it.

use super::{App, View, to_world};
use egui::{Pos2, Rect};
use mcad_ui::nav::{CubeAction, WheelTool};

/// Views the Rewind wedge keeps.
const HISTORY_MAX: usize = 50;
/// Seconds a view must stay put to count as one worth coming back to.
const SETTLE: f64 = 0.4;
/// Pixels of leftward drag on the Rewind wedge per step back.
const REWIND_STEP_PX: f32 = 30.0;

/// Where a drag on the wheel started and what it is doing.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WheelDrag {
    pub tool: WheelTool,
    /// Wheel centre, fixed for the drag.
    pub at: Pos2,
    /// Leftward pixels dragged on Rewind that have not yet made a step.
    pub scrub: f32,
}

/// Earlier views, and the wheel's drag in progress.
#[derive(Debug, Default)]
pub(crate) struct NavState {
    history: Vec<View>,
    last: Option<View>,
    changed_at: f64,
    dirty: bool,
    pub drag: Option<WheelDrag>,
    /// Where the wheel is drawn when it is not being dragged.
    pub wheel_at: Option<Pos2>,
}

impl NavState {
    /// Watches the view each frame. A view that stops changing for [`SETTLE`] seconds is added
    /// to the history.
    pub fn observe(&mut self, view: View, now: f64) {
        match self.last {
            None => {
                self.history.push(view);
                self.last = Some(view);
            }
            Some(l) if l != view => {
                self.last = Some(view);
                self.changed_at = now;
                self.dirty = true;
            }
            Some(_) if self.dirty && now - self.changed_at >= SETTLE => {
                self.dirty = false;
                if self.history.last() != Some(&view) {
                    self.history.push(view);
                    if self.history.len() > HISTORY_MAX {
                        self.history.remove(0);
                    }
                }
            }
            Some(_) => {}
        }
    }

    /// True while a view change is waiting to settle into the history.
    pub fn pending(&self) -> bool {
        self.dirty
    }

    /// Steps back to the view before this one, if there is one.
    pub fn rewind(&mut self, current: View) -> Option<View> {
        if self.dirty {
            self.dirty = false;
            if self.history.last() != Some(&current) {
                self.history.push(current);
            }
        }
        if self.history.len() < 2 {
            return None;
        }
        self.history.pop();
        let v = *self.history.last()?;
        self.last = Some(v);
        Some(v)
    }
}

impl App {
    /// Zooms by `factor` keeping the world point under screen position `at` still.
    pub(crate) fn zoom_about(&mut self, center: Pos2, at: Pos2, factor: f64) {
        let before = to_world(&self.view, center, at);
        self.view.px_per_unit = (self.view.px_per_unit * factor).clamp(0.5, 5000.0);
        let after = to_world(&self.view, center, at);
        self.view.center[0] += before[0] - after[0];
        self.view.center[1] += before[1] - after[1];
    }

    /// Pans so the drawing follows a pointer drag of `d` screen pixels.
    pub(crate) fn pan_by(&mut self, center: Pos2, d: egui::Vec2) {
        self.view.center = to_world(&self.view, center, center - d);
    }

    /// Turns the view by `deg` degrees counter-clockwise about the middle of the viewport.
    pub(crate) fn twist_by(&mut self, deg: f64) {
        self.view.twist = (self.view.twist + deg).rem_euclid(360.0);
        if self.view.twist > 359.999_999 || self.view.twist < 1e-9 {
            self.view.twist = 0.0;
        }
    }

    /// Carries out a click on the view cube.
    pub(crate) fn apply_cube(&mut self, action: CubeAction) {
        match action {
            CubeAction::None => {}
            CubeAction::Home => self.view.twist = 0.0,
            CubeAction::TwistTo(t) => self.view.twist = t.rem_euclid(360.0),
            CubeAction::TwistBy(d) => self.twist_by(d),
            CubeAction::Needs3d(name) => {
                self.enter_3d(name);
            }
        }
    }

    /// Goes back to the previous view, as the Rewind wedge does.
    pub(crate) fn rewind_view(&mut self) {
        match self.nav.rewind(self.view) {
            Some(v) => self.view = v,
            None => self.log.push("No earlier view to go back to.".to_string()),
        }
    }

    /// Handles the pointer on the navigation wheel and the Orbit tool for one frame. Returns
    /// true when the wheel took the press, so the drawing area should ignore it.
    pub(crate) fn navigate(
        &mut self,
        response: &egui::Response,
        rect: Rect,
        pointer: Option<Pos2>,
        orbit_tool: bool,
        shift: bool,
    ) -> bool {
        let center = rect.center();
        let d = response.drag_delta();
        // Orbit tool, or Shift with the middle button: drag sideways to turn the view.
        if (orbit_tool && response.dragged_by(egui::PointerButton::Primary))
            || (shift && response.dragged_by(egui::PointerButton::Middle))
        {
            self.twist_by(f64::from(-d.x) * 0.5);
        }
        if !self.shell.cad.wheel {
            self.nav.drag = None;
            self.nav.wheel_at = None;
            return false;
        }
        // The wheel opens under the cursor and stays put while the cursor moves over it. Moving
        // the cursor off the wheel drags the wheel along.
        if self.nav.drag.is_none() {
            self.nav.wheel_at = match (self.nav.wheel_at, pointer) {
                (None, p) => p.or(Some(center)),
                (Some(at), Some(p)) if (p - at).length() > mcad_ui::nav::WHEEL_R => {
                    Some(p - (p - at).normalized() * (mcad_ui::nav::WHEEL_R - 2.0))
                }
                (at, _) => at,
            };
        }
        if response.drag_started_by(egui::PointerButton::Primary) || response.clicked() {
            if let (Some(at), None) = (self.nav.wheel_at, self.nav.drag) {
                let origin = response.interact_pointer_pos().unwrap_or(at);
                if let Some(tool) = mcad_ui::nav::wheel_hit(at, origin) {
                    self.nav.drag = Some(WheelDrag {
                        tool,
                        at,
                        scrub: 0.0,
                    });
                    if tool == WheelTool::Rewind {
                        self.rewind_view();
                    }
                }
            }
        }
        if let Some(mut w) = self.nav.drag {
            if response.dragged_by(egui::PointerButton::Primary) {
                match w.tool {
                    WheelTool::Zoom => {
                        // Dragging up zooms in.
                        self.zoom_about(center, w.at, (f64::from(-d.y) * 0.01).exp());
                    }
                    WheelTool::Pan => self.pan_by(center, d),
                    WheelTool::Orbit => self.twist_by(f64::from(-d.x) * 0.5),
                    WheelTool::Rewind => {
                        w.scrub -= d.x;
                        while w.scrub >= REWIND_STEP_PX {
                            w.scrub -= REWIND_STEP_PX;
                            self.rewind_view();
                        }
                        w.scrub = w.scrub.max(0.0);
                        self.nav.drag = Some(w);
                    }
                }
            }
            if !response.dragged_by(egui::PointerButton::Primary)
                && !response.is_pointer_button_down_on()
            {
                self.nav.drag = None;
            }
            return true;
        }
        // A press that missed every wedge is still not a drawing click.
        self.nav.wheel_at.is_some()
    }

    /// Draws the navigation wheel at the cursor (or where a drag started).
    pub(crate) fn draw_wheel(&self, painter: &egui::Painter, pointer: Option<Pos2>) {
        if !self.shell.cad.wheel {
            return;
        }
        let Some(at) = self.nav.drag.map(|d| d.at).or(self.nav.wheel_at) else {
            return;
        };
        let hover = pointer.and_then(|p| mcad_ui::nav::wheel_hit(at, p));
        mcad_ui::nav::draw_wheel(painter, at, hover, self.nav.drag.map(|d| d.tool));
    }

    /// Screen position of a world point in the current view, for tests.
    #[cfg(test)]
    pub(crate) fn screen(&self, center: Pos2, w: [f64; 2]) -> Pos2 {
        super::to_screen(&self.view, center, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, ppu: f64) -> View {
        View {
            center: [x, 0.0],
            px_per_unit: ppu,
            twist: 0.0,
        }
    }

    #[test]
    fn settled_views_make_the_history_and_rewind_walks_it() {
        let mut n = NavState::default();
        n.observe(v(0.0, 20.0), 0.0);
        n.observe(v(5.0, 20.0), 1.0); // changing
        n.observe(v(5.0, 20.0), 1.5); // settled
        n.observe(v(5.0, 40.0), 2.0);
        n.observe(v(5.0, 40.0), 2.5);
        assert_eq!(n.rewind(v(5.0, 40.0)), Some(v(5.0, 20.0)));
        assert_eq!(n.rewind(v(5.0, 20.0)), Some(v(0.0, 20.0)));
        assert_eq!(n.rewind(v(0.0, 20.0)), None);
    }

    #[test]
    fn rewind_keeps_an_unsettled_view() {
        let mut n = NavState::default();
        n.observe(v(0.0, 20.0), 0.0);
        n.observe(v(9.0, 20.0), 0.1);
        assert_eq!(n.rewind(v(9.0, 20.0)), Some(v(0.0, 20.0)));
    }

    #[test]
    fn zoom_about_keeps_the_point_under_the_pointer() {
        let mut app = App::new();
        let c = egui::pos2(500.0, 300.0);
        app.view = View {
            center: [3.0, 2.0],
            px_per_unit: 20.0,
            twist: 30.0,
        };
        let at = egui::pos2(620.0, 250.0);
        let w = to_world(&app.view, c, at);
        app.zoom_about(c, at, 2.0);
        let w2 = to_world(&app.view, c, at);
        assert!((w[0] - w2[0]).abs() < 1e-6 && (w[1] - w2[1]).abs() < 1e-6);
        assert!((app.view.px_per_unit - 40.0).abs() < 1e-9);
    }

    #[test]
    fn world_and_screen_agree_when_turned() {
        let mut app = App::new();
        let c = egui::pos2(400.0, 300.0);
        app.view.twist = 90.0;
        // Turned a quarter counter-clockwise, world +x points up the screen.
        let o = app.screen(c, [0.0, 0.0]);
        let x = app.screen(c, [1.0, 0.0]);
        assert!((x.x - o.x).abs() < 1e-3 && x.y < o.y);
        let back = to_world(&app.view, c, x);
        assert!((back[0] - 1.0).abs() < 1e-6 && back[1].abs() < 1e-6);
    }

    #[test]
    fn cube_clicks_turn_the_view() {
        let mut app = App::new();
        app.apply_cube(CubeAction::TwistTo(90.0));
        assert_eq!(app.view.twist, 90.0);
        app.apply_cube(CubeAction::TwistBy(-90.0));
        assert_eq!(app.view.twist, 0.0);
        app.apply_cube(CubeAction::TwistBy(-90.0));
        assert_eq!(app.view.twist, 270.0);
        app.apply_cube(CubeAction::Home);
        assert_eq!(app.view.twist, 0.0);
        // An edge or corner of the cube shows the 3D view from there.
        app.apply_cube(CubeAction::Needs3d("Front"));
        let v = app.view3.expect("the front view is a 3D view");
        assert!(v.pitch.abs() < 1e-12);
    }

    #[test]
    fn zoom_extents_fits_a_turned_view() {
        let mut app = App::new();
        app.add_entity(mcad_db::Entity::Line(mcad_geom::LineSeg {
            a: mcad_geom::Point2::new(0.0, 0.0),
            b: mcad_geom::Point2::new(10.0, 0.0),
        }));
        app.view.twist = 90.0;
        app.zoom_extents();
        assert_eq!(app.view.twist, 90.0);
        assert!((app.view.center[0] - 5.0).abs() < 1e-9 && app.view.center[1].abs() < 1e-9);
    }
}
