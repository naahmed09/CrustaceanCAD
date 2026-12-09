//! The 3D wireframe viewport (3D.2): orbit, pan and zoom over the model, preset views, and the
//! commands that enter and leave it.
//!
//! Limits, listed in docs/STATUS.md: wireframe only; 2D editing, picking and point input are
//! switched off while the 3D view is showing (PLAN returns to them); selection is not shown.

use super::App;
use crate::view3::{self, View3};
use egui::{Align2, Color32, FontId, Rect, Shape, Stroke, pos2, vec2};
use mcad_db::ObjectKind;
use mcad_ui::cad::{self, NavAction};
use mcad_ui::nav::CubeAction;

const INK: Color32 = Color32::from_rgb(236, 239, 243);

impl App {
    /// Shows the 3D view, turning it to the named preset (see `view3::preset_angles`). The first
    /// time, it fits the drawing. Returns false for an unknown name.
    pub(crate) fn enter_3d(&mut self, name: &str) -> bool {
        let mut v = self.view3.unwrap_or_else(|| {
            let mut v = View3::default();
            let ents = self.entities();
            if let Some((lo, hi)) = view3::bounds(ents.iter().map(|(_, e)| e)) {
                v.fit(lo, hi);
            }
            v
        });
        if !v.set_preset(name) {
            return false;
        }
        self.view3 = Some(v);
        true
    }

    /// Leaves the 3D view for the plan view.
    pub(crate) fn exit_3d(&mut self) {
        self.view3 = None;
    }

    /// The 3D view commands. Returns true when `text` was one. 3DORBIT shows the 3D view,
    /// PLAN returns to the plan view, VIEW3D takes a preset name, and PERSPECTIVE switches
    /// between parallel and perspective projection.
    pub(crate) fn run_view3_command(&mut self, text: &str) -> bool {
        let (first, rest) = text
            .trim()
            .split_once(' ')
            .map_or((text.trim(), ""), |(a, b)| (a, b.trim()));
        match first.to_ascii_uppercase().as_str() {
            "3DORBIT" | "3DO" => {
                // Already in 3D: keep the angle.
                if self.view3.is_none() {
                    self.enter_3d("SE");
                }
                self.log
                    .push("Drag to orbit, middle button to pan, wheel to zoom. PLAN returns to the plan view.".to_string());
                true
            }
            "PLAN" => {
                self.exit_3d();
                self.log.push("Plan view.".to_string());
                true
            }
            "VIEW3D" => {
                if rest.is_empty() || !self.enter_3d(rest) {
                    self.log.push(
                        "VIEW3D name: TOP, BOTTOM, FRONT, BACK, LEFT, RIGHT, SW, SE, NE or NW."
                            .to_string(),
                    );
                }
                true
            }
            "PERSPECTIVE" | "3DPERSP" => {
                let v = self.view3.get_or_insert_with(View3::default);
                v.perspective = !v.perspective;
                let word = if v.perspective {
                    "Perspective"
                } else {
                    "Parallel"
                };
                self.log.push(format!("{word} projection."));
                true
            }
            _ => false,
        }
    }

    /// Draws and handles the 3D view in `rect`. Returns no click: points cannot be entered here.
    pub(crate) fn draw_model3(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        painter: egui::Painter,
        rect: Rect,
    ) -> Option<[f64; 2]> {
        let mut v = self.view3?;
        self.viewport_rect = Some(rect);
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        let shift = ui.input(|i| i.modifiers.shift);
        let d = response.drag_delta();
        let (dx, dy) = (f64::from(d.x), f64::from(d.y));
        // Primary drag, or Shift with the middle button, orbits. The middle button pans.
        if response.dragged_by(egui::PointerButton::Middle) && !shift {
            v.pan_by_pixels(dx, dy, h);
        } else if response.dragged_by(egui::PointerButton::Primary)
            || (shift && response.dragged_by(egui::PointerButton::Middle))
        {
            v.orbit_by_pixels(dx, dy);
        }
        if response.hovered() {
            let s = ui.input(|i| i.smooth_scroll_delta.y);
            if s != 0.0 {
                v.zoom((1.0 + f64::from(s) * 0.002).clamp(0.5, 2.0));
            }
            if ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Middle)) {
                self.fit_3d(&mut v);
            }
        }

        // Navigation widgets.
        if self.shell.cad.show_navbar {
            match cad::nav_bar(ui, rect, &mut self.shell) {
                NavAction::ZoomExtents => self.fit_3d(&mut v),
                NavAction::ZoomIn => v.zoom(1.5),
                NavAction::ZoomOut => v.zoom(1.0 / 1.5),
                NavAction::None => {}
            }
        }
        if self.shell.cad.show_navcube {
            let twist = (-(v.yaw + std::f64::consts::FRAC_PI_2))
                .to_degrees()
                .rem_euclid(360.0);
            match mcad_ui::nav::view_cube(ui, rect, twist) {
                CubeAction::None => {}
                CubeAction::Home => {
                    self.exit_3d();
                    return None;
                }
                CubeAction::Needs3d(name) => {
                    v.set_preset(name);
                }
                CubeAction::TwistTo(t) => v.yaw = -std::f64::consts::FRAC_PI_2 - t.to_radians(),
                CubeAction::TwistBy(t) => v.yaw -= t.to_radians(),
            }
        }
        self.view3 = Some(v);

        // Paint.
        painter.rect_filled(rect, 0.0, cad::VIEWPORT);
        let origin = rect.min;
        let ink = INK;
        if let Some(doc) = self.session.document() {
            for o in doc.db.objects() {
                let ObjectKind::Entity {
                    geometry,
                    layer,
                    extra,
                } = &o.kind
                else {
                    continue;
                };
                if !self.layer_visible(layer) {
                    continue;
                }
                let (color, width, _) = self.entity_style(layer, extra, ink);
                let stroke = Stroke::new(width, color);
                for line in view3::wire_polylines(geometry) {
                    for run in view3::project_polyline(&v, &line, w, h) {
                        let pts: Vec<egui::Pos2> = run
                            .iter()
                            .map(|p| pos2(origin.x + p[0] as f32, origin.y + p[1] as f32))
                            .collect();
                        match pts.as_slice() {
                            [] => {}
                            [p] => {
                                painter.line_segment(
                                    [*p - vec2(3.0, 0.0), *p + vec2(3.0, 0.0)],
                                    stroke,
                                );
                                painter.line_segment(
                                    [*p - vec2(0.0, 3.0), *p + vec2(0.0, 3.0)],
                                    stroke,
                                );
                            }
                            _ => {
                                painter.add(Shape::line(pts, stroke));
                            }
                        }
                    }
                }
            }
        }
        self.draw_triad(&painter, rect, &v);
        painter.text(
            rect.min + vec2(12.0, 10.0),
            Align2::LEFT_TOP,
            format!(
                "[3D wireframe] [{}]",
                if v.perspective {
                    "Perspective"
                } else {
                    "Parallel"
                }
            ),
            FontId::proportional(12.0),
            Color32::from_rgb(190, 198, 210),
        );
        None
    }

    fn fit_3d(&self, v: &mut View3) {
        let ents = self.entities();
        if let Some((lo, hi)) = view3::bounds(ents.iter().map(|(_, e)| e)) {
            v.fit(lo, hi);
        }
    }

    /// The axis triad at the bottom left, turned with the camera: X red, Y green, Z blue.
    fn draw_triad(&self, painter: &egui::Painter, rect: Rect, v: &View3) {
        let o = pos2(rect.min.x + 54.0, rect.max.y - 54.0);
        let (_, right, up) = v.camera().basis();
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        for (axis, label, color) in [
            ([1.0, 0.0, 0.0], "X", Color32::from_rgb(235, 70, 70)),
            ([0.0, 1.0, 0.0], "Y", Color32::from_rgb(80, 210, 90)),
            ([0.0, 0.0, 1.0], "Z", Color32::from_rgb(90, 140, 255)),
        ] {
            let end = o + vec2(
                (dot(axis, right) * 36.0) as f32,
                (-dot(axis, up) * 36.0) as f32,
            );
            painter.line_segment([o, end], Stroke::new(1.8_f32, color));
            painter.text(
                o + (end - o) * 1.25,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.0),
                color,
            );
        }
    }
}
