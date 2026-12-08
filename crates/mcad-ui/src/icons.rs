//! Original line-art icons, drawn with the egui painter. Nothing here is copied from another
//! product: each icon is a few strokes in a unit box, named after the job it stands for.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

const INK: Color32 = Color32::from_rgb(226, 230, 237);
const BLUE: Color32 = Color32::from_rgb(86, 168, 245);
const ORANGE: Color32 = Color32::from_rgb(255, 170, 60);
const GREEN: Color32 = Color32::from_rgb(110, 205, 120);
const RED: Color32 = Color32::from_rgb(240, 90, 90);
const YELLOW: Color32 = Color32::from_rgb(250, 215, 80);

struct Canvas<'a> {
    p: &'a Painter,
    r: Rect,
    w: f32,
}

impl Canvas<'_> {
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        pos2(
            self.r.min.x + x * self.r.width(),
            self.r.min.y + y * self.r.height(),
        )
    }
    fn st(&self, c: Color32) -> Stroke {
        Stroke::new(self.w, c)
    }
    fn line(&self, a: (f32, f32), b: (f32, f32), c: Color32) {
        self.p
            .line_segment([self.pt(a.0, a.1), self.pt(b.0, b.1)], self.st(c));
    }
    fn poly(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.pt(*x, *y)).collect();
        self.p.add(Shape::line(v, self.st(c)));
    }
    fn closed(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.pt(*x, *y)).collect();
        self.p.add(Shape::closed_line(v, self.st(c)));
    }
    fn rect(&self, a: (f32, f32), b: (f32, f32), c: Color32) {
        self.closed(&[(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)], c);
    }
    fn fill_rect(&self, a: (f32, f32), b: (f32, f32), c: Color32) {
        self.p.rect_filled(
            Rect::from_two_pos(self.pt(a.0, a.1), self.pt(b.0, b.1)),
            0.0,
            c,
        );
    }
    fn circle(&self, c: (f32, f32), r: f32, col: Color32) {
        self.p
            .circle_stroke(self.pt(c.0, c.1), r * self.r.width(), self.st(col));
    }
    fn dot(&self, c: (f32, f32), r: f32, col: Color32) {
        self.p
            .circle_filled(self.pt(c.0, c.1), r * self.r.width(), col);
    }
    /// An arc about `c` from angle `a0` to `a1` (degrees, counter-clockwise, y up).
    fn arc(&self, c: (f32, f32), r: f32, a0: f32, a1: f32, col: Color32) {
        let n = 20;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
                (c.0 + r * a.cos(), c.1 - r * a.sin())
            })
            .collect();
        self.poly(&pts, col);
    }
    fn arrow_tip(&self, tip: (f32, f32), dir: (f32, f32), col: Color32) {
        let (dx, dy) = dir;
        let n = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (ux, uy) = (dx / n, dy / n);
        let (px, py) = (-uy, ux);
        let l = 0.2;
        self.poly(
            &[
                (tip.0 - ux * l + px * l * 0.5, tip.1 - uy * l + py * l * 0.5),
                tip,
                (tip.0 - ux * l - px * l * 0.5, tip.1 - uy * l - py * l * 0.5),
            ],
            col,
        );
    }
    fn grip(&self, c: (f32, f32)) {
        self.fill_rect((c.0 - 0.08, c.1 - 0.08), (c.0 + 0.08, c.1 + 0.08), BLUE);
    }
}

/// Draws the icon called `name` inside `r`. Unknown names get a rounded tile with the first
/// letter, so a missing icon is visible rather than blank.
pub fn draw(p: &Painter, r: Rect, name: &str) {
    let w = (r.width() / 14.0).clamp(1.2, 2.4);
    let c = Canvas {
        p,
        r: r.shrink(r.width() * 0.08),
        w,
    };
    match name {
        "line" => {
            c.line((0.12, 0.88), (0.88, 0.12), INK);
            c.grip((0.12, 0.88));
            c.grip((0.88, 0.12));
        }
        "pline" => {
            c.poly(&[(0.1, 0.8), (0.35, 0.3), (0.62, 0.7), (0.9, 0.15)], INK);
            c.dot((0.1, 0.8), 0.06, BLUE);
            c.dot((0.9, 0.15), 0.06, BLUE);
        }
        "circle" => {
            c.circle((0.5, 0.5), 0.38, INK);
            c.dot((0.5, 0.5), 0.05, BLUE);
            c.line((0.5, 0.5), (0.85, 0.35), BLUE);
        }
        "arc" => {
            c.arc((0.5, 0.62), 0.42, 20.0, 160.0, INK);
            c.dot((0.12, 0.5), 0.06, BLUE);
            c.dot((0.88, 0.5), 0.06, BLUE);
            c.dot((0.5, 0.2), 0.06, BLUE);
        }
        "rect" => {
            c.rect((0.12, 0.25), (0.88, 0.75), INK);
            c.grip((0.12, 0.25));
            c.grip((0.88, 0.75));
        }
        "polygon" => {
            c.closed(
                &[
                    (0.5, 0.1),
                    (0.9, 0.4),
                    (0.75, 0.88),
                    (0.25, 0.88),
                    (0.1, 0.4),
                ],
                INK,
            );
        }
        "ellipse" => {
            let pts: Vec<(f32, f32)> = (0..=24)
                .map(|i| {
                    let a = i as f32 / 24.0 * std::f32::consts::TAU;
                    (0.5 + 0.4 * a.cos(), 0.5 + 0.24 * a.sin())
                })
                .collect();
            c.poly(&pts, INK);
        }
        "spline" => {
            c.poly(
                &[
                    (0.1, 0.7),
                    (0.25, 0.3),
                    (0.45, 0.35),
                    (0.6, 0.75),
                    (0.9, 0.3),
                ],
                INK,
            );
        }
        "hatch" => {
            c.rect((0.15, 0.15), (0.85, 0.85), INK);
            for k in 1..5 {
                let t = k as f32 * 0.17;
                c.line((0.15, 0.15 + t), (0.15 + t, 0.15), BLUE);
                c.line((0.85 - t, 0.85), (0.85, 0.85 - t), BLUE);
            }
            c.line((0.15, 0.85), (0.85, 0.15), BLUE);
        }
        "point" => {
            c.dot((0.5, 0.5), 0.08, INK);
            c.circle((0.5, 0.5), 0.25, BLUE);
        }
        "xline" => {
            c.line((0.05, 0.9), (0.95, 0.1), INK);
            c.arrow_tip((0.95, 0.1), (1.0, -0.9), INK);
            c.arrow_tip((0.05, 0.9), (-1.0, 0.9), INK);
        }
        "move" => {
            c.line((0.5, 0.1), (0.5, 0.9), INK);
            c.line((0.1, 0.5), (0.9, 0.5), INK);
            c.arrow_tip((0.5, 0.08), (0.0, -1.0), INK);
            c.arrow_tip((0.5, 0.92), (0.0, 1.0), INK);
            c.arrow_tip((0.08, 0.5), (-1.0, 0.0), INK);
            c.arrow_tip((0.92, 0.5), (1.0, 0.0), INK);
        }
        "copy" => {
            c.rect((0.1, 0.1), (0.6, 0.6), INK);
            c.rect((0.4, 0.4), (0.9, 0.9), BLUE);
        }
        "rotate" => {
            c.arc((0.5, 0.5), 0.36, 40.0, 330.0, INK);
            c.arrow_tip((0.78, 0.28), (0.4, -1.0), ORANGE);
            c.dot((0.5, 0.5), 0.05, BLUE);
        }
        "mirror" => {
            c.line((0.5, 0.05), (0.5, 0.95), ORANGE);
            c.closed(&[(0.1, 0.25), (0.4, 0.5), (0.1, 0.75)], INK);
            c.closed(&[(0.9, 0.25), (0.6, 0.5), (0.9, 0.75)], BLUE);
        }
        "scale" => {
            c.rect((0.1, 0.45), (0.55, 0.9), INK);
            c.rect((0.1, 0.1), (0.9, 0.9), BLUE);
            c.line((0.55, 0.45), (0.9, 0.1), ORANGE);
        }
        "stretch" => {
            c.rect((0.1, 0.3), (0.6, 0.7), INK);
            c.line((0.6, 0.5), (0.95, 0.5), ORANGE);
            c.arrow_tip((0.95, 0.5), (1.0, 0.0), ORANGE);
            c.dot((0.6, 0.3), 0.05, BLUE);
            c.dot((0.6, 0.7), 0.05, BLUE);
        }
        "trim" => {
            c.line((0.5, 0.05), (0.5, 0.95), INK);
            c.line((0.1, 0.5), (0.5, 0.5), INK);
            c.line((0.5, 0.5), (0.9, 0.5), RED);
        }
        "extend" => {
            c.line((0.75, 0.05), (0.75, 0.95), INK);
            c.line((0.1, 0.5), (0.45, 0.5), INK);
            c.line((0.45, 0.5), (0.75, 0.5), GREEN);
        }
        "fillet" => {
            c.line((0.15, 0.1), (0.15, 0.6), INK);
            c.arc((0.55, 0.6), 0.4, 90.0, 180.0, BLUE);
            c.line((0.55, 0.9), (0.9, 0.9), INK);
        }
        "chamfer" => {
            c.line((0.15, 0.1), (0.15, 0.55), INK);
            c.line((0.15, 0.55), (0.45, 0.9), BLUE);
            c.line((0.45, 0.9), (0.9, 0.9), INK);
        }
        "array" => {
            for i in 0..3 {
                for j in 0..3 {
                    let (x, y) = (0.15 + i as f32 * 0.3, 0.15 + j as f32 * 0.3);
                    c.rect(
                        (x, y),
                        (x + 0.2, y + 0.2),
                        if i + j == 0 { INK } else { BLUE },
                    );
                }
            }
        }
        "offset" => {
            c.arc((0.5, 0.9), 0.55, 40.0, 140.0, INK);
            c.arc((0.5, 0.9), 0.8, 50.0, 130.0, BLUE);
        }
        "explode" => {
            c.line((0.15, 0.15), (0.4, 0.4), INK);
            c.line((0.85, 0.15), (0.6, 0.4), INK);
            c.line((0.15, 0.85), (0.4, 0.6), INK);
            c.line((0.85, 0.85), (0.6, 0.6), INK);
            c.dot((0.5, 0.5), 0.07, ORANGE);
        }
        "erase" => {
            c.closed(&[(0.15, 0.6), (0.5, 0.15), (0.9, 0.4), (0.55, 0.85)], INK);
            c.line((0.3, 0.45), (0.7, 0.65), BLUE);
        }
        "join" => {
            c.line((0.1, 0.5), (0.45, 0.5), INK);
            c.line((0.55, 0.5), (0.9, 0.5), INK);
            c.dot((0.5, 0.5), 0.06, ORANGE);
        }
        "text" | "mtext" => {
            c.line((0.15, 0.2), (0.85, 0.2), INK);
            c.line((0.5, 0.2), (0.5, 0.85), INK);
            c.line((0.35, 0.85), (0.65, 0.85), INK);
            c.dot((0.85, 0.82), 0.06, BLUE);
        }
        "dim" => {
            c.line((0.12, 0.25), (0.12, 0.75), INK);
            c.line((0.88, 0.25), (0.88, 0.75), INK);
            c.line((0.12, 0.6), (0.88, 0.6), BLUE);
            c.arrow_tip((0.12, 0.6), (-1.0, 0.0), BLUE);
            c.arrow_tip((0.88, 0.6), (1.0, 0.0), BLUE);
        }
        "leader" => {
            c.line((0.15, 0.85), (0.6, 0.35), INK);
            c.arrow_tip((0.15, 0.85), (-0.9, 1.0), INK);
            c.line((0.6, 0.35), (0.9, 0.35), INK);
        }
        "table" => {
            c.rect((0.1, 0.15), (0.9, 0.85), INK);
            c.line((0.1, 0.4), (0.9, 0.4), BLUE);
            c.line((0.1, 0.62), (0.9, 0.62), BLUE);
            c.line((0.5, 0.15), (0.5, 0.85), BLUE);
        }
        "layers" => {
            c.closed(&[(0.5, 0.12), (0.92, 0.35), (0.5, 0.58), (0.08, 0.35)], INK);
            c.poly(&[(0.08, 0.5), (0.5, 0.73), (0.92, 0.5)], BLUE);
            c.poly(&[(0.08, 0.65), (0.5, 0.88), (0.92, 0.65)], GREEN);
        }
        "layer-cur" => {
            c.closed(&[(0.5, 0.2), (0.9, 0.42), (0.5, 0.64), (0.1, 0.42)], INK);
            c.poly(&[(0.2, 0.8), (0.4, 0.95), (0.85, 0.7)], GREEN);
        }
        "bulb" => {
            c.circle((0.5, 0.42), 0.28, YELLOW);
            c.line((0.4, 0.78), (0.6, 0.78), INK);
            c.line((0.42, 0.9), (0.58, 0.9), INK);
        }
        "sun" => {
            c.circle((0.5, 0.5), 0.2, YELLOW);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                c.line(
                    (0.5 + 0.3 * a.cos(), 0.5 + 0.3 * a.sin()),
                    (0.5 + 0.42 * a.cos(), 0.5 + 0.42 * a.sin()),
                    YELLOW,
                );
            }
        }
        "lock" => {
            c.rect((0.22, 0.45), (0.78, 0.9), INK);
            c.arc((0.5, 0.45), 0.22, 0.0, 180.0, INK);
        }
        "swatch" => c.fill_rect((0.2, 0.2), (0.8, 0.8), Color32::WHITE),
        "insert" => {
            c.rect((0.15, 0.3), (0.65, 0.85), INK);
            c.line((0.5, 0.05), (0.5, 0.45), BLUE);
            c.arrow_tip((0.5, 0.5), (0.0, 1.0), BLUE);
            c.line((0.65, 0.5), (0.9, 0.5), INK);
        }
        "block" => {
            c.rect((0.12, 0.25), (0.7, 0.85), INK);
            c.rect((0.3, 0.1), (0.88, 0.65), BLUE);
        }
        "editblock" => {
            c.rect((0.12, 0.3), (0.7, 0.88), INK);
            c.line((0.45, 0.6), (0.9, 0.1), ORANGE);
        }
        "attrib" => {
            c.rect((0.12, 0.15), (0.88, 0.85), INK);
            c.line((0.25, 0.4), (0.75, 0.4), BLUE);
            c.line((0.25, 0.6), (0.6, 0.6), BLUE);
        }
        "match" => {
            c.rect((0.1, 0.35), (0.5, 0.85), INK);
            c.line((0.5, 0.45), (0.85, 0.15), ORANGE);
            c.line((0.85, 0.15), (0.92, 0.3), ORANGE);
        }
        "paste" => {
            c.rect((0.2, 0.2), (0.8, 0.9), INK);
            c.rect((0.35, 0.08), (0.65, 0.3), BLUE);
        }
        "cut" => {
            c.line((0.3, 0.1), (0.7, 0.7), INK);
            c.line((0.7, 0.1), (0.3, 0.7), INK);
            c.circle((0.28, 0.82), 0.1, ORANGE);
            c.circle((0.72, 0.82), 0.1, ORANGE);
        }
        "group" => {
            c.rect((0.1, 0.1), (0.9, 0.9), BLUE);
            c.rect((0.25, 0.3), (0.5, 0.7), INK);
            c.rect((0.55, 0.3), (0.78, 0.7), INK);
        }
        "ungroup" => {
            c.rect((0.08, 0.3), (0.42, 0.7), INK);
            c.rect((0.58, 0.3), (0.92, 0.7), INK);
        }
        "measure" => {
            c.closed(&[(0.1, 0.65), (0.75, 0.1), (0.9, 0.3), (0.25, 0.85)], INK);
            for k in 1..5 {
                let t = k as f32 * 0.17;
                c.line(
                    (0.1 + t * 0.7, 0.65 - t * 0.55),
                    (0.18 + t * 0.7, 0.72 - t * 0.55),
                    BLUE,
                );
            }
        }
        "calc" => {
            c.rect((0.2, 0.1), (0.8, 0.9), INK);
            c.rect((0.3, 0.2), (0.7, 0.35), BLUE);
            for i in 0..3 {
                for j in 0..3 {
                    c.dot((0.35 + i as f32 * 0.15, 0.5 + j as f32 * 0.14), 0.035, INK);
                }
            }
        }
        "zoom" => {
            c.circle((0.42, 0.42), 0.28, INK);
            c.line((0.62, 0.62), (0.9, 0.9), INK);
        }
        "zoomext" => {
            c.circle((0.42, 0.42), 0.24, INK);
            c.line((0.6, 0.6), (0.85, 0.85), INK);
            c.rect((0.08, 0.08), (0.92, 0.92), BLUE);
        }
        "pan" => {
            c.line((0.5, 0.1), (0.5, 0.9), INK);
            c.line((0.1, 0.5), (0.9, 0.5), INK);
            c.dot((0.5, 0.5), 0.1, BLUE);
        }
        "orbit" => {
            c.circle((0.5, 0.5), 0.36, INK);
            c.arc((0.5, 0.5), 0.36, 200.0, 340.0, BLUE);
            c.dot((0.5, 0.5), 0.06, ORANGE);
        }
        "wheel" => {
            c.circle((0.5, 0.5), 0.4, INK);
            c.circle((0.5, 0.5), 0.12, BLUE);
            c.line((0.5, 0.1), (0.5, 0.38), INK);
            c.line((0.5, 0.62), (0.5, 0.9), INK);
            c.line((0.1, 0.5), (0.38, 0.5), INK);
            c.line((0.62, 0.5), (0.9, 0.5), INK);
        }
        "new" => {
            c.closed(
                &[
                    (0.2, 0.08),
                    (0.62, 0.08),
                    (0.82, 0.28),
                    (0.82, 0.92),
                    (0.2, 0.92),
                ],
                INK,
            );
            c.poly(&[(0.62, 0.08), (0.62, 0.28), (0.82, 0.28)], BLUE);
        }
        "open" => {
            c.poly(
                &[
                    (0.08, 0.25),
                    (0.08, 0.85),
                    (0.8, 0.85),
                    (0.92, 0.45),
                    (0.3, 0.45),
                    (0.2, 0.85),
                ],
                INK,
            );
            c.poly(
                &[
                    (0.08, 0.25),
                    (0.35, 0.25),
                    (0.45, 0.35),
                    (0.8, 0.35),
                    (0.8, 0.45),
                ],
                BLUE,
            );
        }
        "save" => {
            c.closed(
                &[
                    (0.12, 0.12),
                    (0.78, 0.12),
                    (0.88, 0.22),
                    (0.88, 0.88),
                    (0.12, 0.88),
                ],
                INK,
            );
            c.rect((0.28, 0.12), (0.68, 0.38), BLUE);
            c.rect((0.28, 0.58), (0.72, 0.88), INK);
        }
        "saveas" => {
            c.closed(
                &[
                    (0.1, 0.1),
                    (0.65, 0.1),
                    (0.75, 0.2),
                    (0.75, 0.75),
                    (0.1, 0.75),
                ],
                INK,
            );
            c.line((0.6, 0.9), (0.9, 0.6), ORANGE);
        }
        "plot" => {
            c.rect((0.2, 0.1), (0.8, 0.4), INK);
            c.rect((0.08, 0.4), (0.92, 0.75), INK);
            c.rect((0.25, 0.6), (0.75, 0.92), BLUE);
        }
        "undo" => {
            c.arc((0.5, 0.6), 0.3, -90.0, 150.0, INK);
            c.arrow_tip((0.22, 0.4), (-0.3, -1.0), BLUE);
        }
        "redo" => {
            c.arc((0.5, 0.6), 0.3, 30.0, 270.0, INK);
            c.arrow_tip((0.78, 0.4), (0.3, -1.0), BLUE);
        }
        "search" => {
            c.circle((0.42, 0.42), 0.26, INK);
            c.line((0.6, 0.6), (0.88, 0.88), INK);
        }
        "help" => {
            c.circle((0.5, 0.5), 0.4, INK);
            c.arc((0.5, 0.36), 0.14, -30.0, 200.0, INK);
            c.dot((0.5, 0.76), 0.04, INK);
        }
        "user" => {
            c.circle((0.5, 0.35), 0.18, INK);
            c.arc((0.5, 0.95), 0.4, 20.0, 160.0, INK);
        }
        "gear" => {
            c.circle((0.5, 0.5), 0.2, INK);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                c.line(
                    (0.5 + 0.28 * a.cos(), 0.5 + 0.28 * a.sin()),
                    (0.5 + 0.4 * a.cos(), 0.5 + 0.4 * a.sin()),
                    INK,
                );
            }
        }
        "grid" => {
            for k in 0..4 {
                let t = 0.15 + k as f32 * 0.233;
                c.line((t, 0.15), (t, 0.85), INK);
                c.line((0.15, t), (0.85, t), INK);
            }
        }
        "snap" => {
            c.line((0.12, 0.9), (0.12, 0.15), INK);
            c.line((0.12, 0.9), (0.9, 0.9), INK);
            c.rect((0.12, 0.9), (0.5, 0.5), BLUE);
            c.dot((0.5, 0.5), 0.05, ORANGE);
        }
        "dynin" => {
            c.rect((0.1, 0.3), (0.9, 0.7), INK);
            c.line((0.25, 0.5), (0.45, 0.5), BLUE);
            c.line((0.55, 0.5), (0.75, 0.5), BLUE);
        }
        "ortho" => {
            c.poly(&[(0.15, 0.15), (0.15, 0.85), (0.85, 0.85)], INK);
            c.rect((0.15, 0.85), (0.3, 0.7), BLUE);
        }
        "polar" => {
            c.arc((0.15, 0.85), 0.7, 0.0, 90.0, BLUE);
            c.line((0.15, 0.85), (0.85, 0.85), INK);
            c.line((0.15, 0.85), (0.15, 0.15), INK);
            c.line((0.15, 0.85), (0.7, 0.3), INK);
        }
        "iso" => {
            c.closed(
                &[
                    (0.5, 0.1),
                    (0.9, 0.32),
                    (0.9, 0.7),
                    (0.5, 0.92),
                    (0.1, 0.7),
                    (0.1, 0.32),
                ],
                INK,
            );
            c.poly(&[(0.1, 0.32), (0.5, 0.54), (0.9, 0.32)], BLUE);
            c.line((0.5, 0.54), (0.5, 0.92), BLUE);
        }
        "otrack" => {
            c.dot((0.5, 0.5), 0.06, INK);
            c.line((0.1, 0.5), (0.9, 0.5), BLUE);
            c.line((0.5, 0.1), (0.5, 0.9), BLUE);
        }
        "osnap" => {
            c.circle((0.5, 0.5), 0.32, INK);
            c.rect((0.38, 0.38), (0.62, 0.62), GREEN);
        }
        "lweight" => {
            c.line((0.1, 0.25), (0.9, 0.25), INK);
            c.p.line_segment(
                [c.pt(0.1, 0.5), c.pt(0.9, 0.5)],
                Stroke::new(c.w * 1.6, INK),
            );
            c.p.line_segment(
                [c.pt(0.1, 0.78), c.pt(0.9, 0.78)],
                Stroke::new(c.w * 2.4, INK),
            );
        }
        "transp" => {
            c.rect((0.12, 0.12), (0.7, 0.7), INK);
            c.rect((0.3, 0.3), (0.88, 0.88), BLUE);
        }
        "selcycle" => {
            c.rect((0.12, 0.12), (0.6, 0.6), INK);
            c.rect((0.4, 0.4), (0.88, 0.88), BLUE);
            c.dot((0.5, 0.5), 0.05, ORANGE);
        }
        "viewcube" => {
            c.closed(
                &[
                    (0.5, 0.1),
                    (0.9, 0.3),
                    (0.9, 0.7),
                    (0.5, 0.9),
                    (0.1, 0.7),
                    (0.1, 0.3),
                ],
                INK,
            );
        }
        "units" => {
            c.line((0.1, 0.7), (0.9, 0.7), INK);
            for k in 0..5 {
                let x = 0.1 + k as f32 * 0.2;
                c.line((x, 0.7), (x, if k % 2 == 0 { 0.4 } else { 0.55 }), BLUE);
            }
        }
        "menu" => {
            c.line((0.15, 0.25), (0.85, 0.25), INK);
            c.line((0.15, 0.5), (0.85, 0.5), INK);
            c.line((0.15, 0.75), (0.85, 0.75), INK);
        }
        "panels" => {
            c.rect((0.1, 0.15), (0.9, 0.85), INK);
            c.line((0.6, 0.15), (0.6, 0.85), BLUE);
        }
        "props" => {
            c.rect((0.12, 0.12), (0.88, 0.88), INK);
            c.line((0.25, 0.32), (0.75, 0.32), BLUE);
            c.line((0.25, 0.5), (0.75, 0.5), BLUE);
            c.line((0.25, 0.68), (0.55, 0.68), BLUE);
        }
        "list" => {
            c.line((0.2, 0.25), (0.9, 0.25), INK);
            c.line((0.2, 0.5), (0.9, 0.5), INK);
            c.line((0.2, 0.75), (0.9, 0.75), INK);
            c.dot((0.1, 0.25), 0.04, BLUE);
            c.dot((0.1, 0.5), 0.04, BLUE);
            c.dot((0.1, 0.75), 0.04, BLUE);
        }
        "dist" => {
            c.line((0.15, 0.8), (0.85, 0.2), INK);
            c.dot((0.15, 0.8), 0.06, BLUE);
            c.dot((0.85, 0.2), 0.06, BLUE);
        }
        "area" => {
            c.closed(&[(0.15, 0.8), (0.3, 0.2), (0.85, 0.35), (0.75, 0.85)], INK);
            c.line((0.3, 0.2), (0.75, 0.85), BLUE);
        }
        "xref" => {
            c.rect((0.1, 0.25), (0.6, 0.85), INK);
            c.line((0.5, 0.5), (0.9, 0.1), BLUE);
            c.line((0.7, 0.1), (0.9, 0.1), BLUE);
            c.line((0.9, 0.1), (0.9, 0.3), BLUE);
        }
        "image" => {
            c.rect((0.1, 0.2), (0.9, 0.8), INK);
            c.poly(
                &[
                    (0.1, 0.8),
                    (0.4, 0.45),
                    (0.6, 0.65),
                    (0.75, 0.5),
                    (0.9, 0.8),
                ],
                BLUE,
            );
            c.dot((0.7, 0.35), 0.06, YELLOW);
        }
        "pdf" => {
            c.closed(
                &[
                    (0.2, 0.08),
                    (0.62, 0.08),
                    (0.82, 0.28),
                    (0.82, 0.92),
                    (0.2, 0.92),
                ],
                INK,
            );
            c.line((0.32, 0.6), (0.7, 0.6), RED);
            c.line((0.32, 0.75), (0.7, 0.75), RED);
        }
        "cloud" => {
            c.arc((0.3, 0.6), 0.2, 90.0, 270.0, INK);
            c.arc((0.5, 0.4), 0.22, 0.0, 180.0, INK);
            c.arc((0.72, 0.58), 0.18, -90.0, 90.0, INK);
            c.line((0.3, 0.8), (0.72, 0.76), INK);
        }
        _ => {
            c.p.rect_stroke(c.r, 3.0, c.st(INK), egui::StrokeKind::Inside);
            let letter = name
                .chars()
                .next()
                .unwrap_or('?')
                .to_ascii_uppercase()
                .to_string();
            c.p.text(
                c.r.center(),
                egui::Align2::CENTER_CENTER,
                letter,
                egui::FontId::proportional(c.r.height() * 0.6),
                BLUE,
            );
        }
    }
}
