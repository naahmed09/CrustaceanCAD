//! mcad-index: 2D spatial index over entity bounds (P3.2).
//!
//! Wraps an R-tree (`rstar`, MIT or Apache-2.0). Entries are an id plus an
//! axis-aligned box in world coordinates. Queries return every id whose box
//! overlaps the query box.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mcad_geom::Point2;
use rstar::{AABB, RTree, RTreeObject};

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-index";

/// An axis-aligned box in world coordinates. `min` must not exceed `max` on either axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds2 {
    /// Lower-left corner.
    pub min: Point2,
    /// Upper-right corner.
    pub max: Point2,
}

impl Bounds2 {
    /// A box from two corners, in any order.
    #[must_use]
    pub fn from_corners(a: Point2, b: Point2) -> Self {
        Self {
            min: Point2::new(a.x.min(b.x), a.y.min(b.y)),
            max: Point2::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    /// Whether two boxes share any point, including edges.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
    }

    fn envelope(&self) -> AABB<[f64; 2]> {
        AABB::from_corners([self.min.x, self.min.y], [self.max.x, self.max.y])
    }
}

#[derive(Debug, Clone, Copy)]
struct Entry<T> {
    id: T,
    bounds: Bounds2,
}

impl<T: Copy> RTreeObject for Entry<T> {
    type Envelope = AABB<[f64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.bounds.envelope()
    }
}

/// A bulk-loaded or incrementally built R-tree of ids keyed by bounds.
#[derive(Debug)]
pub struct SpatialIndex<T: Copy> {
    tree: RTree<Entry<T>>,
}

impl<T: Copy> Default for SpatialIndex<T> {
    fn default() -> Self {
        Self { tree: RTree::new() }
    }
}

impl<T: Copy> SpatialIndex<T> {
    /// An empty index.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the whole index at once, which packs the tree better than repeated inserts.
    #[must_use]
    pub fn bulk_load(items: impl IntoIterator<Item = (T, Bounds2)>) -> Self {
        let entries: Vec<Entry<T>> = items
            .into_iter()
            .map(|(id, bounds)| Entry { id, bounds })
            .collect();
        Self {
            tree: RTree::bulk_load(entries),
        }
    }

    /// Adds one entry.
    pub fn insert(&mut self, id: T, bounds: Bounds2) {
        self.tree.insert(Entry { id, bounds });
    }

    /// Number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tree.size()
    }

    /// Whether the index holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tree.size() == 0
    }

    /// Ids of every entry whose bounds overlap `query`. Order is unspecified.
    #[must_use]
    pub fn query(&self, query: &Bounds2) -> Vec<T> {
        self.tree
            .locate_in_envelope_intersecting(&query.envelope())
            .map(|e| e.id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_name_is_set() {
        assert!(!CRATE_NAME.is_empty());
    }

    fn square(x: f64, y: f64, size: f64) -> Bounds2 {
        Bounds2::from_corners(Point2::new(x, y), Point2::new(x + size, y + size))
    }

    #[test]
    fn finds_overlapping_entries_only() {
        let index =
            SpatialIndex::bulk_load([(1u32, square(0.0, 0.0, 1.0)), (2, square(10.0, 10.0, 1.0))]);
        let mut hits = index.query(&square(0.5, 0.5, 1.0));
        hits.sort_unstable();
        assert_eq!(hits, vec![1]);
        assert!(index.query(&square(50.0, 50.0, 1.0)).is_empty());
    }

    #[test]
    fn touching_edges_count_as_overlap() {
        let index = SpatialIndex::bulk_load([(7u32, square(0.0, 0.0, 1.0))]);
        assert_eq!(index.query(&square(1.0, 0.0, 1.0)), vec![7]);
    }

    #[test]
    fn insert_adds_to_queries() {
        let mut index = SpatialIndex::new();
        assert!(index.is_empty());
        index.insert(3u32, square(2.0, 2.0, 1.0));
        assert_eq!(index.len(), 1);
        assert_eq!(index.query(&square(2.5, 2.5, 0.1)), vec![3]);
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    fn bounds() -> impl Strategy<Value = Bounds2> {
        (
            -1000.0f64..1000.0,
            -1000.0f64..1000.0,
            0.0f64..200.0,
            0.0f64..200.0,
        )
            .prop_map(|(x, y, w, h)| {
                Bounds2::from_corners(Point2::new(x, y), Point2::new(x + w, y + h))
            })
    }

    proptest! {
        /// The R-tree returns exactly the ids a linear scan finds.
        #[test]
        fn query_matches_brute_force(
            items in proptest::collection::vec(bounds(), 0..300),
            q in bounds(),
        ) {
            let indexed: Vec<(usize, Bounds2)> = items.iter().copied().enumerate().collect();
            let index = SpatialIndex::bulk_load(indexed.clone());
            let mut got = index.query(&q);
            got.sort_unstable();
            let mut want: Vec<usize> = indexed
                .iter()
                .filter(|(_, b)| b.overlaps(&q))
                .map(|(i, _)| *i)
                .collect();
            want.sort_unstable();
            prop_assert_eq!(got, want);
        }

        /// Inserting one at a time gives the same answers as bulk loading.
        #[test]
        fn incremental_matches_bulk(items in proptest::collection::vec(bounds(), 0..100), q in bounds()) {
            let mut inc = SpatialIndex::new();
            for (i, b) in items.iter().enumerate() {
                inc.insert(i, *b);
            }
            let bulk = SpatialIndex::bulk_load(items.iter().copied().enumerate());
            let mut a = inc.query(&q);
            let mut b = bulk.query(&q);
            a.sort_unstable();
            b.sort_unstable();
            prop_assert_eq!(a, b);
        }
    }
}
