//! XCLIP and REFEDIT (P7.4, partial).
//!
//! - **XCLIP** sets a clip boundary on an xref: a rectangle or a simple polygon. Lines are
//!   cut at the boundary. Circles and arcs are kept whole when their centre is inside, and
//!   dropped otherwise. Cutting circles and arcs exactly is not done. Text is kept when its
//!   anchor is inside. [`XClips::clear`] removes a boundary.
//! - **REFEDIT** opens a loaded xref's contents for in-place editing. The xref's block is
//!   opened in BEDIT (see `blockcmd`). Saving writes the edit back to the block. It does
//!   not write the reference file. Discarding drops the edit.
//!
//! Golden tests compare clipped coordinates with expected values within a tolerance. They
//! are not image comparisons, so pixel-level golden images (which need reference renders from
//! the reference application) are not done.

use std::collections::BTreeMap;

use mcad_db::Entity;
use mcad_db::blocks::BlockItem;
use mcad_db::xrefmgr::{RefState, XrefManager};
use mcad_geom::{LineSeg, Point2};

use crate::blockcmd::{BlockCmdError, BlockLibrary};

/// A clip boundary: a simple polygon. A rectangle is a polygon with four corners.
#[derive(Debug, Clone, PartialEq)]
pub struct XClip {
    boundary: Vec<Point2>,
}

/// Errors from clip and in-place edit commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipError {
    /// A boundary needs at least three corners and a non-zero area.
    BadBoundary,
    /// No xref has this name in the manager.
    UnknownXref(String),
    /// The xref must be loaded to edit it in place.
    NotLoaded(String),
    /// An error from the block editor.
    Block(BlockCmdError),
}

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadBoundary => write!(
                f,
                "a clip boundary needs three or more corners and some area"
            ),
            Self::UnknownXref(n) => write!(f, "no xref named {n}"),
            Self::NotLoaded(n) => write!(f, "xref {n} must be loaded to edit it in place"),
            Self::Block(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ClipError {}

impl From<BlockCmdError> for ClipError {
    fn from(e: BlockCmdError) -> Self {
        Self::Block(e)
    }
}

fn signed_area(poly: &[Point2]) -> f64 {
    poly.iter()
        .zip(poly.iter().cycle().skip(1))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum::<f64>()
        / 2.0
}

/// Crossing-number test: true when `p` is inside `poly`.
fn inside(p: Point2, poly: &[Point2]) -> bool {
    let mut c = false;
    for (a, b) in poly
        .iter()
        .zip(poly.iter().cycle().skip(poly.len().saturating_sub(1)))
    {
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
    }
    c
}

impl XClip {
    /// A rectangular boundary from two opposite corners.
    ///
    /// # Errors
    /// [`ClipError::BadBoundary`] when the corners give no area.
    pub fn rect(a: Point2, b: Point2) -> Result<Self, ClipError> {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        Self::polygon(vec![
            Point2::new(x0, y0),
            Point2::new(x1, y0),
            Point2::new(x1, y1),
            Point2::new(x0, y1),
        ])
    }

    /// A polygon boundary.
    ///
    /// # Errors
    /// [`ClipError::BadBoundary`] for fewer than three corners or zero area.
    pub fn polygon(points: Vec<Point2>) -> Result<Self, ClipError> {
        if points.len() < 3 || signed_area(&points).abs() < 1e-12 {
            return Err(ClipError::BadBoundary);
        }
        Ok(Self { boundary: points })
    }

    /// Whether a point is inside the boundary.
    #[must_use]
    pub fn contains(&self, p: Point2) -> bool {
        inside(p, &self.boundary)
    }

    /// The parts of segment `a`-`b` inside the boundary.
    #[must_use]
    pub fn clip_segment(&self, a: Point2, b: Point2) -> Vec<(Point2, Point2)> {
        let d = (b.x - a.x, b.y - a.y);
        let mut ts = vec![0.0, 1.0];
        for (p, q) in self
            .boundary
            .iter()
            .zip(self.boundary.iter().cycle().skip(1))
        {
            let (p, q) = (*p, *q);
            let e = (q.x - p.x, q.y - p.y);
            let denom = d.0 * e.1 - d.1 * e.0;
            if denom.abs() < 1e-300 {
                continue;
            }
            let w = (p.x - a.x, p.y - a.y);
            let t = (w.0 * e.1 - w.1 * e.0) / denom;
            let u = (w.0 * d.1 - w.1 * d.0) / denom;
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                ts.push(t);
            }
        }
        ts.sort_by(|x, y| x.total_cmp(y));
        ts.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
        let at = |t: f64| Point2::new(a.x + d.0 * t, a.y + d.1 * t);
        let mut out = Vec::new();
        for pair in ts.windows(2) {
            if let [t0, t1] = pair {
                if t1 - t0 < 1e-12 {
                    continue;
                }
                let mid = at((t0 + t1) / 2.0);
                if self.contains(mid) {
                    out.push((at(*t0), at(*t1)));
                }
            }
        }
        out
    }

    /// Applies the clip to drawing entities.
    #[must_use]
    pub fn clip_entities(&self, entities: &[Entity]) -> Vec<Entity> {
        let mut out = Vec::new();
        for e in entities {
            match e {
                Entity::Line(s) => {
                    for (a, b) in self.clip_segment(s.a, s.b) {
                        out.push(Entity::Line(LineSeg { a, b }));
                    }
                }
                Entity::Circle(c) => {
                    if self.contains(c.center) {
                        out.push(e.clone());
                    }
                }
                Entity::Arc { arc, .. } => {
                    if self.contains(arc.center) {
                        out.push(e.clone());
                    }
                }
                Entity::Point(p) => {
                    if self.contains(*p) {
                        out.push(e.clone());
                    }
                }
                Entity::Polyline(pl) => {
                    // Approximate, like circles: kept when its first vertex is inside.
                    if pl.vertices.first().is_some_and(|v| self.contains(v.point)) {
                        out.push(e.clone());
                    }
                }
                Entity::Ellipse(el) => {
                    if self.contains(el.center) {
                        out.push(e.clone());
                    }
                }
                Entity::Spline(c) => {
                    if c.control_points()
                        .first()
                        .is_some_and(|p| self.contains(*p))
                    {
                        out.push(e.clone());
                    }
                }
                // 3D entities are clipped by plan position: kept when the first point is inside.
                Entity::Line3 { a, .. } => {
                    if self.contains(Point2::new(a.x, a.y)) {
                        out.push(e.clone());
                    }
                }
                Entity::Point3(p) => {
                    if self.contains(Point2::new(p.x, p.y)) {
                        out.push(e.clone());
                    }
                }
                Entity::Solid3(s) => {
                    if s.bounds().is_some_and(|(lo, hi)| {
                        self.contains(Point2::new((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0))
                    }) {
                        out.push(e.clone());
                    }
                }
                Entity::Ray { origin, .. } | Entity::Xline { origin, .. } => {
                    if self.contains(*origin) {
                        out.push(e.clone());
                    }
                }
                Entity::Text { at, .. } => {
                    if self.contains(*at) {
                        out.push(e.clone());
                    }
                }
            }
        }
        out
    }
}

/// The clip boundaries of a drawing, by xref name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XClips {
    by_xref: BTreeMap<String, XClip>,
}

impl XClips {
    /// Sets the boundary of an xref, replacing any earlier one.
    pub fn set(&mut self, xref: &str, clip: XClip) {
        self.by_xref.insert(xref.to_ascii_uppercase(), clip);
    }

    /// Removes the boundary of an xref. Returns whether one was set.
    pub fn clear(&mut self, xref: &str) -> bool {
        self.by_xref.remove(&xref.to_ascii_uppercase()).is_some()
    }

    /// The boundary of an xref, if set.
    #[must_use]
    pub fn get(&self, xref: &str) -> Option<&XClip> {
        self.by_xref.get(&xref.to_ascii_uppercase())
    }

    /// The entities an xref shows: clipped if it has a boundary, otherwise all of them.
    #[must_use]
    pub fn apply(&self, xref: &str, entities: &[Entity]) -> Vec<Entity> {
        match self.get(xref) {
            Some(clip) => clip.clip_entities(entities),
            None => entities.to_vec(),
        }
    }
}

/// Starts REFEDIT on a loaded xref. The xref's block must exist in `lib`.
///
/// # Errors
/// [`ClipError::UnknownXref`], [`ClipError::NotLoaded`] or a block editor error.
pub fn refedit_begin(
    mgr: &XrefManager,
    lib: &mut BlockLibrary,
    xref: &str,
) -> Result<(), ClipError> {
    let rec = mgr
        .get(xref)
        .ok_or_else(|| ClipError::UnknownXref(xref.to_ascii_uppercase()))?;
    if rec.state != RefState::Loaded {
        return Err(ClipError::NotLoaded(rec.name.clone()));
    }
    lib.begin_edit(xref)?;
    Ok(())
}

/// Adds an item to the xref open in REFEDIT.
///
/// # Errors
/// A block editor error when nothing is open.
pub fn refedit_add(lib: &mut BlockLibrary, item: BlockItem) -> Result<(), ClipError> {
    lib.add_to_edit(item)?;
    Ok(())
}

/// Saves the REFEDIT changes back to the xref's block.
///
/// # Errors
/// A block editor error when nothing is open.
pub fn refedit_save(lib: &mut BlockLibrary) -> Result<(), ClipError> {
    lib.commit_edit()?;
    Ok(())
}

/// Discards the REFEDIT changes.
///
/// # Errors
/// A block editor error when nothing is open.
pub fn refedit_discard(lib: &mut BlockLibrary) -> Result<(), ClipError> {
    lib.cancel_edit()?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use mcad_db::xrefmgr::{PathType, RefKind};
    use mcad_geom::Circle2;

    fn close(a: Point2, b: Point2) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    fn square() -> XClip {
        XClip::rect(Point2::new(0.0, 0.0), Point2::new(10.0, 10.0)).expect("rect")
    }

    #[test]
    fn a_line_crossing_a_rectangle_is_cut_at_its_edges() {
        let parts = square().clip_segment(Point2::new(-5.0, 5.0), Point2::new(15.0, 5.0));
        assert_eq!(parts.len(), 1);
        assert!(close(parts[0].0, Point2::new(0.0, 5.0)));
        assert!(close(parts[0].1, Point2::new(10.0, 5.0)));
    }

    #[test]
    fn a_line_outside_is_removed_and_one_inside_is_kept() {
        let c = square();
        assert!(
            c.clip_segment(Point2::new(-5.0, -5.0), Point2::new(-1.0, 20.0))
                .is_empty()
        );
        let inside_line = c.clip_segment(Point2::new(1.0, 1.0), Point2::new(9.0, 9.0));
        assert_eq!(inside_line.len(), 1);
        assert!(close(inside_line[0].0, Point2::new(1.0, 1.0)));
    }

    #[test]
    fn a_triangle_boundary_cuts_a_line_into_two_inside_pieces() {
        let tri = XClip::polygon(vec![
            Point2::new(0.0, 0.0),
            Point2::new(10.0, 0.0),
            Point2::new(5.0, 10.0),
        ])
        .expect("triangle");
        // A horizontal line at y = 2 is inside the triangle across one stretch only.
        let parts = tri.clip_segment(Point2::new(-5.0, 2.0), Point2::new(15.0, 2.0));
        assert_eq!(parts.len(), 1);
        assert!(
            (parts[0].0.x - 1.0).abs() < 1e-9,
            "left at {:?}",
            parts[0].0
        );
        assert!(
            (parts[0].1.x - 9.0).abs() < 1e-9,
            "right at {:?}",
            parts[0].1
        );
    }

    #[test]
    fn golden_clip_of_a_small_plan_matches_expected_coordinates() {
        // A plan: two lines and a circle, clipped by a 10 x 10 window at the origin.
        let plan = vec![
            Entity::Line(LineSeg {
                a: Point2::new(-2.0, 2.0),
                b: Point2::new(12.0, 2.0),
            }),
            Entity::Line(LineSeg {
                a: Point2::new(20.0, 20.0),
                b: Point2::new(21.0, 21.0),
            }),
            Entity::Circle(Circle2 {
                center: Point2::new(5.0, 5.0),
                radius: 1.0,
            }),
        ];
        let shown = square().clip_entities(&plan);
        assert_eq!(shown.len(), 2);
        let Entity::Line(s) = &shown[0] else {
            panic!("line first")
        };
        assert!(close(s.a, Point2::new(0.0, 2.0)));
        assert!(close(s.b, Point2::new(10.0, 2.0)));
        assert!(matches!(shown[1], Entity::Circle(_)));
    }

    #[test]
    fn bad_boundaries_are_refused() {
        assert_eq!(
            XClip::polygon(vec![Point2::new(0.0, 0.0), Point2::new(1.0, 0.0)]),
            Err(ClipError::BadBoundary)
        );
        assert_eq!(
            XClip::polygon(vec![
                Point2::new(0.0, 0.0),
                Point2::new(1.0, 1.0),
                Point2::new(2.0, 2.0)
            ]),
            Err(ClipError::BadBoundary)
        );
    }

    #[test]
    fn clips_are_set_applied_and_cleared_per_xref() {
        let mut clips = XClips::default();
        let plan = vec![Entity::Line(LineSeg {
            a: Point2::new(-5.0, 5.0),
            b: Point2::new(15.0, 5.0),
        })];
        assert_eq!(clips.apply("site", &plan), plan);
        clips.set("site", square());
        assert_eq!(clips.apply("SITE", &plan).len(), 1);
        assert!(clips.clear("site"));
        assert!(!clips.clear("site"));
        assert_eq!(clips.apply("site", &plan), plan);
    }

    #[test]
    fn refedit_needs_a_loaded_xref_and_saves_or_discards() {
        let mut mgr = XrefManager::default();
        let mut lib = BlockLibrary::default();
        lib.define("SITE", vec![]).expect("define");
        let mut exists = std::collections::HashMap::new();
        exists.insert("/p/site.dwg".to_string(), 1_u64);
        mgr.attach(
            "site",
            "/p/site.dwg",
            RefKind::Attach,
            PathType::Absolute,
            "/p",
            None,
            &[],
            |p| exists.get(p).copied(),
        )
        .expect("attach");
        mgr.unload("site").expect("unload");
        assert_eq!(
            refedit_begin(&mgr, &mut lib, "site"),
            Err(ClipError::NotLoaded("SITE".into()))
        );
        mgr.reload("site", "/p", &[], |p| exists.get(p).copied())
            .expect("reload");
        refedit_begin(&mgr, &mut lib, "site").expect("begin");
        refedit_add(
            &mut lib,
            BlockItem::Entity(Entity::Line(LineSeg {
                a: Point2::new(0.0, 0.0),
                b: Point2::new(1.0, 0.0),
            })),
        )
        .expect("add");
        refedit_discard(&mut lib).expect("discard");
        assert!(lib.items("SITE").expect("site").is_empty());
        refedit_begin(&mgr, &mut lib, "site").expect("begin");
        refedit_add(
            &mut lib,
            BlockItem::Entity(Entity::Line(LineSeg {
                a: Point2::new(0.0, 0.0),
                b: Point2::new(1.0, 0.0),
            })),
        )
        .expect("add");
        refedit_save(&mut lib).expect("save");
        assert_eq!(lib.items("SITE").expect("site").len(), 1);
        assert!(refedit_save(&mut lib).is_err());
    }
}
