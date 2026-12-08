//! Navigation widgets drawn over the drawing: the view cube and the navigation wheel.
//!
//! This edition draws in 2D, so the "views" are rotations of the sheet about the screen: the
//! compass letters turn the view so that direction points up, the arrows turn it a quarter
//! turn, and the home button returns to the plan view. Edge, corner and side views belong to 3D
//! and report that. The wheel gives Zoom, Rewind, Pan and Orbit (turn the view) under the
//! cursor.

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// What the user did on the view cube.
#[derive(Debug, Clone, PartialEq)]
pub enum CubeAction {
    /// Nothing.
    None,
    /// Back to the plan view: no turn.
    Home,
    /// Turn the view to this absolute angle in degrees, counter-clockwise.
    TwistTo(f64),
    /// Turn the view by this many degrees from where it is.
    TwistBy(f64),
    /// A face, edge or corner that needs 3D. Holds its name.
    Needs3d(&'static str),
}

/// The screen direction of world +x for a view turned by `twist` degrees, as a unit vector with
/// screen y pointing down.
fn east(twist: f64) -> egui::Vec2 {
    let t = twist.to_radians();
    vec2(t.cos() as f32, -(t.sin() as f32))
}

/// The screen direction of world +y.
fn north(twist: f64) -> egui::Vec2 {
    let t = twist.to_radians();
    vec2(-(t.sin() as f32), -(t.cos() as f32))
}

/// Where the cube's centre is for a viewport rectangle.
#[must_use]
pub fn cube_center(rect: Rect) -> Pos2 {
    pos2(rect.max.x - 78.0, rect.min.y + 78.0)
}

/// Draws the view cube at the top right of `rect` and returns what was clicked.
pub fn view_cube(ui: &mut Ui, rect: Rect, twist: f64) -> CubeAction {
    let p = ui.painter().clone();
    let c = cube_center(rect);
    let hov = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|h| h.distance(c) < 62.0);
    let a = if hov { 235 } else { 150 };
    let ring = Color32::from_rgba_unmultiplied(190, 200, 215, a);
    let mut action = CubeAction::None;
    p.circle_stroke(c, 56.0, Stroke::new(1.5_f32, ring));

    // Compass letters: each is a button that turns the view so that direction is up.
    let (e, n) = (east(twist), north(twist));
    for (label, dir, to) in [
        ("N", n, 0.0),
        ("E", e, 90.0),
        ("S", -n, 180.0),
        ("W", -e, -90.0),
    ] {
        let at = c + dir * 48.0;
        let b = Rect::from_center_size(at, vec2(18.0, 18.0));
        let r = ui
            .interact(b, ui.id().with(("cube", label)), Sense::click())
            .on_hover_text(format!("Turn the view so {label} is up"));
        if r.hovered() {
            p.circle_filled(at, 9.0, Color32::from_rgba_unmultiplied(72, 150, 232, 120));
        }
        p.text(
            at,
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.0),
            ring,
        );
        if r.clicked() {
            action = CubeAction::TwistTo(to);
        }
    }

    // The top face, turned with the view.
    let corner = |sx: f32, sy: f32, r: f32| c + e * (sx * r) + n * (sy * r);
    let face = vec![
        corner(-1.0, 1.0, 22.0),
        corner(1.0, 1.0, 22.0),
        corner(1.0, -1.0, 22.0),
        corner(-1.0, -1.0, 22.0),
    ];
    p.add(egui::Shape::convex_polygon(
        face.clone(),
        Color32::from_rgba_unmultiplied(210, 218, 230, if hov { 70 } else { 36 }),
        Stroke::new(1.5_f32, ring),
    ));
    p.text(
        c,
        Align2::CENTER_CENTER,
        "TOP",
        FontId::proportional(12.0),
        Color32::from_rgba_unmultiplied(230, 235, 245, a + 20),
    );
    let fr = ui
        .interact(
            Rect::from_center_size(c, vec2(30.0, 30.0)),
            ui.id().with("cube_top"),
            Sense::click(),
        )
        .on_hover_text("Top: plan view");
    if fr.clicked() {
        action = CubeAction::Home;
    }

    // Edges and corners of the cube: small zones around the face. They name the 3D view they
    // would give.
    let zones: [(f32, f32, &'static str); 8] = [
        (0.0, 1.0, "Back"),
        (1.0, 0.0, "Right"),
        (0.0, -1.0, "Front"),
        (-1.0, 0.0, "Left"),
        (1.0, 1.0, "Back Right"),
        (1.0, -1.0, "Front Right"),
        (-1.0, -1.0, "Front Left"),
        (-1.0, 1.0, "Back Left"),
    ];
    for (sx, sy, name) in zones {
        let at = corner(sx, sy, 31.0);
        let b = Rect::from_center_size(at, vec2(12.0, 12.0));
        let r = ui
            .interact(b, ui.id().with(("cube_zone", name)), Sense::click())
            .on_hover_text(format!("{name} view (needs 3D)"));
        let fill = if r.hovered() {
            Color32::from_rgba_unmultiplied(72, 150, 232, 150)
        } else {
            Color32::from_rgba_unmultiplied(190, 200, 215, if hov { 60 } else { 26 })
        };
        p.rect_filled(b.shrink(2.0), 2.0, fill);
        if r.clicked() {
            action = CubeAction::Needs3d(name);
        }
    }

    // Home and the two quarter-turn arrows.
    let home = Rect::from_center_size(c + vec2(-52.0, -52.0), vec2(18.0, 18.0));
    let r = ui
        .interact(home, ui.id().with("cube_home"), Sense::click())
        .on_hover_text("Home: plan view");
    draw_home(&p, home, if r.hovered() { Color32::WHITE } else { ring });
    if r.clicked() {
        action = CubeAction::Home;
    }
    for (key, at, turn, tip) in [
        (
            "cube_ccw",
            c + vec2(-30.0, 56.0),
            90.0,
            "Turn the view 90 degrees counter-clockwise",
        ),
        (
            "cube_cw",
            c + vec2(30.0, 56.0),
            -90.0,
            "Turn the view 90 degrees clockwise",
        ),
    ] {
        let b = Rect::from_center_size(at, vec2(18.0, 18.0));
        let r = ui
            .interact(b, ui.id().with(key), Sense::click())
            .on_hover_text(tip);
        draw_turn_arrow(
            &p,
            at,
            turn > 0.0,
            if r.hovered() { Color32::WHITE } else { ring },
        );
        if r.clicked() {
            action = CubeAction::TwistBy(turn);
        }
    }

    p.text(
        c + vec2(0.0, 74.0),
        Align2::CENTER_CENTER,
        "WCS",
        FontId::proportional(11.0),
        ring,
    );
    action
}

fn draw_home(p: &Painter, r: Rect, col: Color32) {
    let c = r.center();
    let s = Stroke::new(1.4_f32, col);
    p.add(egui::Shape::closed_line(
        vec![
            c + vec2(-6.0, 0.0),
            c + vec2(0.0, -6.0),
            c + vec2(6.0, 0.0),
            c + vec2(4.5, 0.0),
            c + vec2(4.5, 5.5),
            c + vec2(-4.5, 5.5),
            c + vec2(-4.5, 0.0),
        ],
        s,
    ));
}

/// A circular arrow, counter-clockwise when `ccw`.
fn draw_turn_arrow(p: &Painter, c: Pos2, ccw: bool, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    let pts: Vec<Pos2> = (0..=10)
        .map(|i| {
            let a = (-30.0 + 240.0 * i as f32 / 10.0).to_radians();
            let x = a.cos() * 6.5;
            pos2(c.x + if ccw { -x } else { x }, c.y - a.sin() * 6.5)
        })
        .collect();
    p.add(egui::Shape::line(pts.clone(), s));
    if let (Some(last), Some(prev)) = (pts.last(), pts.get(pts.len() - 2)) {
        let d = (*last - *prev).normalized();
        let n = vec2(-d.y, d.x);
        p.add(egui::Shape::convex_polygon(
            vec![*last + d * 3.5, *last + n * 3.0, *last - n * 3.0],
            col,
            Stroke::NONE,
        ));
    }
}

/// The parts of the navigation wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelTool {
    /// Drag up or down to zoom about the wheel.
    Zoom,
    /// Click or drag left to go back through earlier views.
    Rewind,
    /// Drag to pan.
    Pan,
    /// Drag sideways to turn the view.
    Orbit,
}

impl WheelTool {
    /// The name on the wedge.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            WheelTool::Zoom => "ZOOM",
            WheelTool::Rewind => "REWIND",
            WheelTool::Pan => "PAN",
            WheelTool::Orbit => "ORBIT",
        }
    }
}

/// Radius of the wheel in pixels.
pub const WHEEL_R: f32 = 66.0;

/// The wedge of a wheel centred at `c` under `p`, if `p` is on the wheel.
#[must_use]
pub fn wheel_hit(c: Pos2, p: Pos2) -> Option<WheelTool> {
    let d = p - c;
    if d.length() > WHEEL_R || d.length() < 14.0 {
        return None;
    }
    Some(if d.y.abs() >= d.x.abs() {
        if d.y < 0.0 {
            WheelTool::Zoom
        } else {
            WheelTool::Pan
        }
    } else if d.x > 0.0 {
        WheelTool::Rewind
    } else {
        WheelTool::Orbit
    })
}

/// Draws the wheel at `c`. `hover` is the wedge under the cursor and `active` the one in use.
pub fn draw_wheel(p: &Painter, c: Pos2, hover: Option<WheelTool>, active: Option<WheelTool>) {
    let body = Color32::from_rgba_unmultiplied(60, 68, 84, 215);
    let edge = Color32::from_rgb(150, 162, 182);
    p.circle_filled(c, WHEEL_R, body);
    p.circle_stroke(c, WHEEL_R, Stroke::new(1.5_f32, edge));
    for (tool, off, a0) in [
        (WheelTool::Zoom, vec2(0.0, -40.0), -135.0_f32),
        (WheelTool::Rewind, vec2(40.0, 0.0), -45.0),
        (WheelTool::Pan, vec2(0.0, 40.0), 45.0),
        (WheelTool::Orbit, vec2(-40.0, 0.0), 135.0),
    ] {
        let on = Some(tool) == active;
        if on || Some(tool) == hover {
            let pts: Vec<Pos2> = std::iter::once(c)
                .chain((0..=12).map(|i| {
                    let a = (a0 + 90.0 * i as f32 / 12.0).to_radians();
                    c + vec2(a.cos(), a.sin()) * (WHEEL_R - 1.0)
                }))
                .collect();
            p.add(egui::Shape::convex_polygon(
                pts,
                Color32::from_rgba_unmultiplied(72, 150, 232, if on { 200 } else { 120 }),
                Stroke::NONE,
            ));
        }
        p.text(
            c + off,
            Align2::CENTER_CENTER,
            tool.name(),
            FontId::proportional(10.5),
            Color32::WHITE,
        );
    }
    // Spokes between the wedges and the hub.
    let spoke = Stroke::new(1.0_f32, edge);
    for (dx, dy) in [(1.0_f32, 1.0_f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        let d = vec2(dx, dy).normalized();
        p.line_segment([c + d * 14.0, c + d * WHEEL_R], spoke);
    }
    p.circle_filled(c, 13.0, Color32::from_rgb(40, 47, 58));
    p.circle_stroke(c, 13.0, spoke);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_wedges_by_direction() {
        let c = pos2(100.0, 100.0);
        assert_eq!(wheel_hit(c, pos2(100.0, 60.0)), Some(WheelTool::Zoom));
        assert_eq!(wheel_hit(c, pos2(140.0, 100.0)), Some(WheelTool::Rewind));
        assert_eq!(wheel_hit(c, pos2(100.0, 140.0)), Some(WheelTool::Pan));
        assert_eq!(wheel_hit(c, pos2(60.0, 100.0)), Some(WheelTool::Orbit));
        assert_eq!(wheel_hit(c, pos2(100.0, 98.0)), None);
        assert_eq!(wheel_hit(c, pos2(100.0, 200.0)), None);
    }

    #[test]
    fn compass_follows_the_twist() {
        // Untwisted: north is up the screen, east to the right.
        assert!((north(0.0) - vec2(0.0, -1.0)).length() < 1e-6);
        assert!((east(0.0) - vec2(1.0, 0.0)).length() < 1e-6);
        // Turned 90 degrees counter-clockwise, east is up.
        assert!((east(90.0) - vec2(0.0, -1.0)).length() < 1e-6);
    }
}
