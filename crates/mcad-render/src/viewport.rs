//! Paper space layouts and viewports (P3.7, partial).
//!
//! A viewport maps a region of model space onto a rectangle on the paper.
//! Model points map by `paper = paper_center + (model - view_center) * scale`,
//! where `scale` is paper units per model unit, as the reference application's viewport scale
//! works. Model content is clipped to the viewport's paper rectangle, or to a
//! polygon when the viewport has a polygonal clip. Layer visibility can be
//! overridden per viewport.
//!
//! Not done: twisted viewports, viewport clipping by a non-rectangular region
//! that is not a polygon, and drawing the clipped content. Golden images need a
//! reference application (ADR-0012).

use std::collections::BTreeMap;

use mcad_geom::Point2;

use crate::style::LayerState;

/// Why a layout set is invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    /// No layout named `Model`, or more than one.
    ModelSpaceCount(usize),
    /// Two layouts share a name, compared without case.
    DuplicateName(String),
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ModelSpaceCount(n) => write!(f, "expected exactly one Model layout, found {n}"),
            Self::DuplicateName(n) => write!(f, "two layouts are named {n}"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// A layout tab. The Model layout is always present and first.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Tab name.
    pub name: String,
    /// Paper width and height in drawing units.
    pub paper: (f64, f64),
    /// Viewports on this layout, in stacking order.
    pub viewports: Vec<Viewport>,
}

/// A viewport on a layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewport {
    /// Identifier used for per-viewport layer overrides.
    pub id: u32,
    /// Paper-space centre of the viewport.
    pub paper_center: Point2,
    /// Paper width and height.
    pub paper_size: (f64, f64),
    /// Model-space point shown at the centre of the viewport.
    pub view_center: Point2,
    /// Paper units per model unit. For 1:50, use 1/50.
    pub scale: f64,
    /// Optional polygon in paper coordinates. When absent, the rectangle is the clip.
    pub clip_polygon: Option<Vec<Point2>>,
}

impl Viewport {
    /// Maps a model-space point to paper space.
    #[must_use]
    pub fn model_to_paper(&self, p: Point2) -> Point2 {
        Point2::new(
            self.paper_center.x + (p.x - self.view_center.x) * self.scale,
            self.paper_center.y + (p.y - self.view_center.y) * self.scale,
        )
    }

    /// Whether a paper-space point lies inside the viewport clip.
    #[must_use]
    pub fn contains_paper(&self, p: Point2) -> bool {
        match &self.clip_polygon {
            Some(poly) => point_in_polygon(p, poly),
            None => {
                let (w, h) = self.paper_size;
                (p.x - self.paper_center.x).abs() <= w / 2.0
                    && (p.y - self.paper_center.y).abs() <= h / 2.0
            }
        }
    }

    /// Clips a paper-space segment to the viewport. Returns the inside pieces.
    #[must_use]
    pub fn clip_paper_segment(&self, a: Point2, b: Point2) -> Vec<(Point2, Point2)> {
        match &self.clip_polygon {
            Some(poly) => clip_segment_to_polygon(a, b, poly),
            None => {
                let (w, h) = self.paper_size;
                let (x0, y0) = (self.paper_center.x - w / 2.0, self.paper_center.y - h / 2.0);
                let (x1, y1) = (self.paper_center.x + w / 2.0, self.paper_center.y + h / 2.0);
                let corners = [
                    Point2::new(x0, y0),
                    Point2::new(x1, y0),
                    Point2::new(x1, y1),
                    Point2::new(x0, y1),
                ];
                clip_segment_to_polygon(a, b, &corners)
            }
        }
    }
}

/// Per-viewport layer overrides: `(viewport id, layer name)` mapped to a state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayerOverrides {
    map: BTreeMap<(u32, String), LayerState>,
}

impl LayerOverrides {
    /// No overrides.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the state of `layer` in viewport `viewport`. Layer names compare case-insensitively.
    pub fn set(&mut self, viewport: u32, layer: &str, state: LayerState) {
        self.map
            .insert((viewport, layer.to_ascii_uppercase()), state);
    }

    /// The effective state of `layer` in `viewport`: the override if one exists, else the layer's own state.
    #[must_use]
    pub fn effective(&self, viewport: u32, layer: &str, layer_state: LayerState) -> LayerState {
        self.map
            .get(&(viewport, layer.to_ascii_uppercase()))
            .copied()
            .unwrap_or(layer_state)
    }
}

/// Checks a set of layouts: exactly one Model layout, and no duplicate names.
///
/// # Errors
/// See [`LayoutError`].
pub fn validate_layouts(layouts: &[Layout]) -> Result<(), LayoutError> {
    let models = layouts
        .iter()
        .filter(|l| l.name.eq_ignore_ascii_case("Model"))
        .count();
    if models != 1 {
        return Err(LayoutError::ModelSpaceCount(models));
    }
    for (i, a) in layouts.iter().enumerate() {
        for b in layouts.iter().skip(i + 1) {
            if a.name.eq_ignore_ascii_case(&b.name) {
                return Err(LayoutError::DuplicateName(a.name.clone()));
            }
        }
    }
    Ok(())
}

/// Whether a point is inside a polygon by the even-odd rule.
#[must_use]
pub fn point_in_polygon(p: Point2, poly: &[Point2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    for i in 0..n {
        let (Some(a), Some(b)) = (poly.get(i), poly.get((i + 1) % n)) else {
            continue;
        };
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if p.x < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Clips a segment to a polygon, keeping the pieces inside it (even-odd rule).
#[must_use]
pub fn clip_segment_to_polygon(a: Point2, b: Point2, poly: &[Point2]) -> Vec<(Point2, Point2)> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let mut ts = vec![0.0, 1.0];
    for i in 0..n {
        let (Some(p0), Some(p1)) = (poly.get(i), poly.get((i + 1) % n)) else {
            continue;
        };
        let ex = p1.x - p0.x;
        let ey = p1.y - p0.y;
        let denom = dx * ey - dy * ex;
        if denom.abs() < 1e-15 {
            continue;
        }
        let qx = p0.x - a.x;
        let qy = p0.y - a.y;
        let t = (qx * ey - qy * ex) / denom;
        let s = (qx * dy - qy * dx) / denom;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s) {
            ts.push(t);
        }
    }
    ts.sort_by(|x, y| x.total_cmp(y));
    ts.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
    let mut out = Vec::new();
    for pair in ts.windows(2) {
        let (Some(&t0), Some(&t1)) = (pair.first(), pair.get(1)) else {
            continue;
        };
        if t1 - t0 < 1e-12 {
            continue;
        }
        let mid = Point2::new(a.x + dx * (t0 + t1) / 2.0, a.y + dy * (t0 + t1) / 2.0);
        if point_in_polygon(mid, poly) {
            out.push((
                Point2::new(a.x + dx * t0, a.y + dy * t0),
                Point2::new(a.x + dx * t1, a.y + dy * t1),
            ));
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn vp(scale: f64) -> Viewport {
        Viewport {
            id: 2,
            paper_center: Point2::new(100.0, 50.0),
            paper_size: (40.0, 20.0),
            view_center: Point2::new(1000.0, 2000.0),
            scale,
            clip_polygon: None,
        }
    }

    #[test]
    fn model_points_map_with_the_viewport_scale() {
        let v = vp(0.02);
        let p = v.model_to_paper(Point2::new(1050.0, 2000.0));
        assert!((p.x - 101.0).abs() < 1e-9 && (p.y - 50.0).abs() < 1e-9);
        assert_eq!(v.model_to_paper(v.view_center), v.paper_center);
    }

    #[test]
    fn rectangular_clip_keeps_the_inside_part() {
        let v = vp(1.0);
        let pieces = v.clip_paper_segment(Point2::new(70.0, 50.0), Point2::new(130.0, 50.0));
        assert_eq!(pieces.len(), 1);
        let (p, q) = pieces[0];
        assert!((p.x - 80.0).abs() < 1e-9 && (q.x - 120.0).abs() < 1e-9);
    }

    #[test]
    fn polygonal_clip_keeps_only_inside_pieces() {
        // A triangle; a horizontal line through it has one inside piece.
        let tri = vec![
            Point2::new(0.0, 0.0),
            Point2::new(10.0, 0.0),
            Point2::new(5.0, 10.0),
        ];
        let pieces = clip_segment_to_polygon(Point2::new(-1.0, 5.0), Point2::new(11.0, 5.0), &tri);
        assert_eq!(pieces.len(), 1);
        assert!(point_in_polygon(Point2::new(5.0, 5.0), &tri));
        assert!(!point_in_polygon(Point2::new(20.0, 5.0), &tri));
    }

    #[test]
    fn layer_overrides_win_over_layer_state() {
        let mut o = LayerOverrides::new();
        let frozen = LayerState {
            on: true,
            frozen: true,
            locked: false,
        };
        assert!(LayerState::default().is_visible());
        o.set(2, "walls", frozen);
        assert!(!o.effective(2, "WALLS", LayerState::default()).is_visible());
        assert!(o.effective(3, "walls", LayerState::default()).is_visible());
    }

    #[test]
    fn layouts_need_one_model_and_unique_names() {
        let layout = |name: &str| Layout {
            name: name.to_string(),
            paper: (420.0, 297.0),
            viewports: Vec::new(),
        };
        assert!(validate_layouts(&[layout("Model"), layout("A3")]).is_ok());
        assert_eq!(
            validate_layouts(&[layout("A3")]),
            Err(LayoutError::ModelSpaceCount(0))
        );
        assert_eq!(
            validate_layouts(&[layout("Model"), layout("a3"), layout("A3")]),
            Err(LayoutError::DuplicateName("a3".to_string()))
        );
    }
}
