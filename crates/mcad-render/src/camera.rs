//! 2D camera with f64 world coordinates and camera-relative rebasing (P3.1).
//!
//! Survey coordinates such as `(512345.678, 6123456.789)` have more precision
//! than an `f32` can hold near that magnitude. The camera therefore keeps its
//! centre in f64, and the GPU only ever receives offsets from a rebased origin,
//! which are small enough for `f32`.

use mcad_geom::Point2;

/// Zoom limits, in pixels per world unit.
const MIN_SCALE: f64 = 1e-12;
const MAX_SCALE: f64 = 1e12;

/// A pan-and-zoom view onto world space. Screen space is in pixels with the
/// origin at the top left and y growing downwards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera2 {
    center: Point2,
    pixels_per_unit: f64,
    width: f64,
    height: f64,
}

impl Camera2 {
    /// A camera centred on `center`, showing `width` by `height` pixels at
    /// `pixels_per_unit` zoom. Non-finite or out-of-range scales are clamped.
    #[must_use]
    pub fn new(center: Point2, pixels_per_unit: f64, width: f64, height: f64) -> Self {
        Self {
            center,
            pixels_per_unit: clamp_scale(pixels_per_unit),
            width: width.max(1.0),
            height: height.max(1.0),
        }
    }

    /// The world point at the middle of the view.
    #[must_use]
    pub fn center(&self) -> Point2 {
        self.center
    }

    /// Zoom in pixels per world unit.
    #[must_use]
    pub fn pixels_per_unit(&self) -> f64 {
        self.pixels_per_unit
    }

    /// Converts a world point to screen pixels.
    #[must_use]
    pub fn world_to_screen(&self, p: Point2) -> Point2 {
        Point2::new(
            (p.x - self.center.x) * self.pixels_per_unit + self.width / 2.0,
            self.height / 2.0 - (p.y - self.center.y) * self.pixels_per_unit,
        )
    }

    /// Converts a screen pixel to a world point.
    #[must_use]
    pub fn screen_to_world(&self, s: Point2) -> Point2 {
        Point2::new(
            (s.x - self.width / 2.0) / self.pixels_per_unit + self.center.x,
            (self.height / 2.0 - s.y) / self.pixels_per_unit + self.center.y,
        )
    }

    /// The point relative to `origin`, as `f32` for the GPU. Subtraction happens
    /// in f64 first, so the `f32` only has to represent a small offset.
    #[must_use]
    pub fn relative_to(p: Point2, origin: Point2) -> [f32; 2] {
        [(p.x - origin.x) as f32, (p.y - origin.y) as f32]
    }

    /// Pans by a screen-space drag of `(dx, dy)` pixels. Dragging right moves the view left.
    pub fn pan_pixels(&mut self, dx: f64, dy: f64) {
        self.center.x -= dx / self.pixels_per_unit;
        self.center.y += dy / self.pixels_per_unit;
    }

    /// Zooms by `factor` (greater than 1 zooms in), keeping the world point under
    /// the screen position `anchor` fixed.
    pub fn zoom_about(&mut self, anchor: Point2, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let before = self.screen_to_world(anchor);
        self.pixels_per_unit = clamp_scale(self.pixels_per_unit * factor);
        let after = self.screen_to_world(anchor);
        self.center.x += before.x - after.x;
        self.center.y += before.y - after.y;
    }
}

fn clamp_scale(scale: f64) -> f64 {
    if scale.is_finite() {
        scale.clamp(MIN_SCALE, MAX_SCALE)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn world_and_screen_round_trip() {
        let cam = Camera2::new(Point2::new(10.0, -5.0), 3.5, 800.0, 600.0);
        let p = Point2::new(12.25, -1.0);
        let back = cam.screen_to_world(cam.world_to_screen(p));
        assert!(close(back.x, p.x, 1e-12) && close(back.y, p.y, 1e-12));
    }

    #[test]
    fn center_maps_to_middle_of_view() {
        let cam = Camera2::new(Point2::new(3.0, 4.0), 2.0, 200.0, 100.0);
        let s = cam.world_to_screen(Point2::new(3.0, 4.0));
        assert_eq!((s.x, s.y), (100.0, 50.0));
    }

    #[test]
    fn y_axis_points_up_in_world_and_down_on_screen() {
        let cam = Camera2::new(Point2::new(0.0, 0.0), 1.0, 100.0, 100.0);
        assert!(cam.world_to_screen(Point2::new(0.0, 10.0)).y < 50.0);
    }

    #[test]
    fn zoom_keeps_the_anchor_fixed() {
        let mut cam = Camera2::new(Point2::new(100.0, 200.0), 1.0, 640.0, 480.0);
        let anchor = Point2::new(500.0, 100.0);
        let before = cam.screen_to_world(anchor);
        cam.zoom_about(anchor, 4.0);
        let after = cam.screen_to_world(anchor);
        assert!(close(before.x, after.x, 1e-9) && close(before.y, after.y, 1e-9));
        assert!(close(cam.pixels_per_unit(), 4.0, 1e-12));
    }

    #[test]
    fn pan_moves_the_world_with_the_drag() {
        let mut cam = Camera2::new(Point2::new(0.0, 0.0), 2.0, 100.0, 100.0);
        let p = Point2::new(1.0, 1.0);
        let before = cam.world_to_screen(p);
        cam.pan_pixels(10.0, -4.0);
        let after = cam.world_to_screen(p);
        assert!(close(after.x - before.x, 10.0, 1e-9));
        assert!(close(after.y - before.y, -4.0, 1e-9));
    }

    #[test]
    fn survey_coordinates_keep_sub_millimetre_precision_after_rebasing() {
        // Coordinates near 6e6 units: an f32 has spacing of 0.5 units there.
        let origin = Point2::new(512_345.678, 6_123_456.789);
        let cam = Camera2::new(origin, 1000.0, 1920.0, 1080.0);
        let p = Point2::new(origin.x + 0.0005, origin.y - 0.0003);
        let rel = Camera2::relative_to(p, cam.center());
        // Rebased offsets are tiny, so f32 keeps them to well under a micron.
        assert!(close(f64::from(rel[0]), 0.0005, 1e-7));
        assert!(close(f64::from(rel[1]), -0.0003, 1e-7));
    }
}
