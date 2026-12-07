//! Selection sets: pick, window, crossing, fence, polygons, previous, last, all, filters (P5.3, partial).
//!
//! Selection works on each entity's bounding box. Window and crossing tests use
//! the box, so an entity whose box is inside a window is selected even when its
//! geometry is not. Exact tests against geometry need the entity model and are
//! not done. Polygon and fence tests use the box corners and edges in the same way.
//!
//! PICKFIRST (a pre-selection made before a command) is kept here too. A
//! command takes it with [`Selector::take_pickfirst`].

use mcad_geom::Point2;
use mcad_index::Bounds2;

/// One selectable entity.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Entity handle or other id.
    pub id: u64,
    /// Bounding box in world coordinates.
    pub bounds: Bounds2,
    /// Layer name.
    pub layer: String,
    /// Entity type name, such as "LINE".
    pub kind: String,
}

/// A selection method.
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    /// Click at a point, within an aperture radius.
    Pick {
        /// Pick point.
        at: Point2,
        /// Aperture radius in world units.
        aperture: f64,
    },
    /// Entities whose box lies entirely inside the window.
    Window(Bounds2),
    /// Entities whose box touches the window.
    Crossing(Bounds2),
    /// Entities inside the polygon (WPolygon). Boxes must lie entirely inside.
    WPolygon(Vec<Point2>),
    /// Entities touching the polygon (CPolygon).
    CPolygon(Vec<Point2>),
    /// Entities crossed by the fence polyline.
    Fence(Vec<Point2>),
    /// Every item.
    All,
    /// The last selection set made.
    Previous,
    /// The most recently created item.
    Last,
}

/// A filter on the candidate items (the QSELECT idea).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    /// Only items on this layer, compared without regard to case.
    pub layer: Option<String>,
    /// Only items of this type, compared without regard to case.
    pub kind: Option<String>,
}

impl Filter {
    fn accepts(&self, item: &Item) -> bool {
        self.layer
            .as_ref()
            .is_none_or(|l| l.eq_ignore_ascii_case(&item.layer))
            && self
                .kind
                .as_ref()
                .is_none_or(|k| k.eq_ignore_ascii_case(&item.kind))
    }
}

/// Holds the items and the selection history.
#[derive(Debug, Default)]
pub struct Selector {
    items: Vec<Item>,
    previous: Vec<u64>,
    pickfirst: Vec<u64>,
}

impl Selector {
    /// An empty selector.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an item. Items keep insertion order, which "Last" uses.
    pub fn add(&mut self, item: Item) {
        self.items.push(item);
    }

    /// Makes a pre-selection, as PICKFIRST does before a command starts.
    pub fn set_pickfirst(&mut self, ids: Vec<u64>) {
        self.pickfirst = ids;
    }

    /// Returns the pre-selection and clears it.
    pub fn take_pickfirst(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.pickfirst)
    }

    /// Runs a selection, optionally filtered, and records it as the previous set. Ids come back in insertion order.
    pub fn select(&mut self, mode: &Mode, filter: Option<&Filter>) -> Vec<u64> {
        let mut ids: Vec<u64> = match mode {
            Mode::Previous => self.previous.clone(),
            Mode::Last => self.items.last().map(|i| vec![i.id]).unwrap_or_default(),
            Mode::Pick { at, aperture } => self.pick(*at, *aperture),
            _ => self
                .items
                .iter()
                .filter(|item| matches_mode(mode, item))
                .map(|item| item.id)
                .collect(),
        };
        if let Some(f) = filter {
            ids.retain(|id| self.items.iter().any(|i| i.id == *id && f.accepts(i)));
        }
        if !matches!(mode, Mode::Previous) {
            self.previous = ids.clone();
        }
        ids
    }

    fn pick(&self, at: Point2, aperture: f64) -> Vec<u64> {
        let aperture = if aperture.is_finite() && aperture >= 0.0 {
            aperture
        } else {
            0.0
        };
        let mut best: Option<(f64, u64)> = None;
        for item in &self.items {
            let d = distance_to_box(at, &item.bounds);
            if d <= aperture && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, item.id));
            }
        }
        best.map(|(_, id)| vec![id]).unwrap_or_default()
    }
}

fn matches_mode(mode: &Mode, item: &Item) -> bool {
    let b = &item.bounds;
    match mode {
        Mode::Window(w) => inside_box(b, w),
        Mode::Crossing(w) => b.overlaps(w),
        Mode::WPolygon(poly) => corners(b).iter().all(|c| point_in_polygon(*c, poly)),
        Mode::CPolygon(poly) => polygon_touches_box(poly, b),
        Mode::Fence(line) => line.windows(2).any(|w| match (w.first(), w.get(1)) {
            (Some(p), Some(q)) => segment_touches_box(*p, *q, b),
            _ => false,
        }),
        Mode::All => true,
        Mode::Pick { .. } | Mode::Previous | Mode::Last => false,
    }
}

fn inside_box(inner: &Bounds2, outer: &Bounds2) -> bool {
    inner.min.x >= outer.min.x
        && inner.max.x <= outer.max.x
        && inner.min.y >= outer.min.y
        && inner.max.y <= outer.max.y
}

fn corners(b: &Bounds2) -> [Point2; 4] {
    [
        b.min,
        Point2::new(b.max.x, b.min.y),
        b.max,
        Point2::new(b.min.x, b.max.y),
    ]
}

fn distance_to_box(p: Point2, b: &Bounds2) -> f64 {
    let dx = (b.min.x - p.x).max(0.0).max(p.x - b.max.x);
    let dy = (b.min.y - p.y).max(0.0).max(p.y - b.max.y);
    (dx * dx + dy * dy).sqrt()
}

fn point_in_box(p: Point2, b: &Bounds2) -> bool {
    p.x >= b.min.x && p.x <= b.max.x && p.y >= b.min.y && p.y <= b.max.y
}

/// Even-odd point-in-polygon test, as in the hatch and viewport code.
fn point_in_polygon(p: Point2, poly: &[Point2]) -> bool {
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

fn orient(a: Point2, b: Point2, c: Point2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Whether segments `p1p2` and `q1q2` intersect (touching counts).
fn segments_cross(p1: Point2, p2: Point2, q1: Point2, q2: Point2) -> bool {
    let d1 = orient(q1, q2, p1);
    let d2 = orient(q1, q2, p2);
    let d3 = orient(p1, p2, q1);
    let d4 = orient(p1, p2, q2);
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    let on_segment = |a: Point2, b: Point2, p: Point2| {
        p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y)
    };
    (d1 == 0.0 && on_segment(q1, q2, p1))
        || (d2 == 0.0 && on_segment(q1, q2, p2))
        || (d3 == 0.0 && on_segment(p1, p2, q1))
        || (d4 == 0.0 && on_segment(p1, p2, q2))
}

fn segment_touches_box(a: Point2, b: Point2, box_: &Bounds2) -> bool {
    if point_in_box(a, box_) || point_in_box(b, box_) {
        return true;
    }
    let c = corners(box_);
    (0..4).any(|i| {
        let (Some(p), Some(q)) = (c.get(i), c.get((i + 1) % 4)) else {
            return false;
        };
        segments_cross(a, b, *p, *q)
    })
}

fn polygon_touches_box(poly: &[Point2], b: &Bounds2) -> bool {
    if corners(b).iter().any(|c| point_in_polygon(*c, poly)) {
        return true;
    }
    if poly.iter().any(|p| point_in_box(*p, b)) {
        return true;
    }
    let n = poly.len();
    (0..n).any(|i| match (poly.get(i), poly.get((i + 1) % n)) {
        (Some(p), Some(q)) => segment_touches_box(*p, *q, b),
        _ => false,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn bx(x0: f64, y0: f64, x1: f64, y1: f64) -> Bounds2 {
        Bounds2::from_corners(Point2::new(x0, y0), Point2::new(x1, y1))
    }

    fn item(id: u64, b: Bounds2, layer: &str, kind: &str) -> Item {
        Item {
            id,
            bounds: b,
            layer: layer.to_string(),
            kind: kind.to_string(),
        }
    }

    fn sample() -> Selector {
        let mut s = Selector::new();
        s.add(item(1, bx(0.0, 0.0, 1.0, 1.0), "WALLS", "LINE"));
        s.add(item(2, bx(4.0, 4.0, 6.0, 6.0), "DOORS", "LINE"));
        s.add(item(3, bx(9.0, 9.0, 12.0, 12.0), "WALLS", "CIRCLE"));
        s
    }

    #[test]
    fn window_takes_only_boxes_fully_inside() {
        let mut s = sample();
        assert_eq!(
            s.select(&Mode::Window(bx(-1.0, -1.0, 7.0, 7.0)), None),
            vec![1, 2]
        );
    }

    #[test]
    fn crossing_takes_boxes_that_touch() {
        let mut s = sample();
        assert_eq!(
            s.select(&Mode::Crossing(bx(0.5, 0.5, 4.5, 4.5)), None),
            vec![1, 2]
        );
    }

    #[test]
    fn wpolygon_and_cpolygon_differ_on_partial_overlap() {
        let mut s = sample();
        let tri = vec![
            Point2::new(-1.0, -1.0),
            Point2::new(7.0, -1.0),
            Point2::new(7.0, 7.0),
            Point2::new(-1.0, 7.0),
        ];
        assert_eq!(s.select(&Mode::WPolygon(tri.clone()), None), vec![1, 2]);
        // Partial overlap: item 1 pokes across the edge of a small polygon.
        let small = vec![
            Point2::new(0.5, 0.5),
            Point2::new(3.0, 0.5),
            Point2::new(3.0, 3.0),
            Point2::new(0.5, 3.0),
        ];
        assert_eq!(
            s.select(&Mode::WPolygon(small.clone()), None),
            Vec::<u64>::new()
        );
        assert_eq!(s.select(&Mode::CPolygon(small), None), vec![1]);
    }

    #[test]
    fn fence_selects_what_it_crosses() {
        let mut s = sample();
        let fence = vec![Point2::new(-1.0, 5.0), Point2::new(20.0, 5.0)];
        assert_eq!(s.select(&Mode::Fence(fence), None), vec![2]);
    }

    #[test]
    fn pick_takes_the_nearest_item_within_the_aperture() {
        let mut s = sample();
        assert_eq!(
            s.select(
                &Mode::Pick {
                    at: Point2::new(0.5, 0.5),
                    aperture: 0.1
                },
                None
            ),
            vec![1]
        );
        assert!(
            s.select(
                &Mode::Pick {
                    at: Point2::new(50.0, 50.0),
                    aperture: 1.0
                },
                None
            )
            .is_empty()
        );
    }

    #[test]
    fn filters_narrow_by_layer_and_kind() {
        let mut s = sample();
        let walls = Filter {
            layer: Some("walls".to_string()),
            kind: None,
        };
        assert_eq!(s.select(&Mode::All, Some(&walls)), vec![1, 3]);
        let lines = Filter {
            layer: None,
            kind: Some("line".to_string()),
        };
        assert_eq!(s.select(&Mode::All, Some(&lines)), vec![1, 2]);
    }

    #[test]
    fn previous_last_and_pickfirst() {
        let mut s = sample();
        assert_eq!(s.select(&Mode::Last, None), vec![3]);
        assert_eq!(
            s.select(&Mode::Window(bx(-1.0, -1.0, 2.0, 2.0)), None),
            vec![1]
        );
        assert_eq!(s.select(&Mode::Previous, None), vec![1]);
        s.set_pickfirst(vec![2]);
        assert_eq!(s.take_pickfirst(), vec![2]);
        assert!(s.take_pickfirst().is_empty());
    }

    #[test]
    fn empty_selector_gives_empty_sets() {
        let mut s = Selector::new();
        assert!(s.select(&Mode::All, None).is_empty());
        assert!(s.select(&Mode::Last, None).is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// A window selection is always a subset of a crossing selection over the same window.
        #[test]
        fn window_is_a_subset_of_crossing(
            boxes in proptest::collection::vec((-50.0f64..50.0, -50.0f64..50.0, 0.0f64..10.0, 0.0f64..10.0), 0..60),
            wx in -50.0f64..50.0, wy in -50.0f64..50.0, ww in 0.0f64..60.0, wh in 0.0f64..60.0,
        ) {
            let mut s = Selector::new();
            for (i, (x, y, w, h)) in boxes.iter().enumerate() {
                s.add(Item {
                    id: i as u64,
                    bounds: Bounds2::from_corners(Point2::new(*x, *y), Point2::new(x + w, y + h)),
                    layer: "0".to_string(),
                    kind: "LINE".to_string(),
                });
            }
            let window = Bounds2::from_corners(Point2::new(wx, wy), Point2::new(wx + ww, wy + wh));
            let win = s.select(&Mode::Window(window), None);
            let cross = s.select(&Mode::Crossing(window), None);
            for id in win {
                prop_assert!(cross.contains(&id));
            }
        }
    }
}
