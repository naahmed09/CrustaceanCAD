//! Dynamic blocks, stage 1: evaluating visibility, linear, flip, rotation and lookup
//! parameters, and their grips (P7.5, partial).
//!
//! A [`DynBlock`] wraps a block from a [`BlockLibrary`] with the parameters that change
//! it. A [`DynState`] holds the current values. [`DynBlock::evaluate`] gives the entities
//! the block draws in that state.
//!
//! - **Visibility**: each item of the block may belong to one visibility state. Items
//!   of other states are not drawn. Items with no state are always drawn.
//! - **Linear**: a distance. The block is stretched in X by `value / base`.
//! - **Flip**: mirrors the block in X about its insertion point.
//! - **Rotation**: rotates the block about its insertion point.
//! - **Lookup**: a named row that sets the linear value.
//! - **Grips**: the linear grip sits at the end of the stretch. Dragging it sets the value
//!   from the distance along the block's X axis.
//!
//! Golden tests compare coordinates, not images. Actions, the block editor's parameter
//! palette, and stage 2 parameters (polar, XY, alignment, array) are not done (P7.6).
//! The parameter rules follow the public conventions and are **unvalidated against
//! AutoCAD**. Checking them needs AutoCAD files.

use std::collections::BTreeMap;

use mcad_db::Entity;
use mcad_db::blocks::{BlockItem, InsertSpec, expand};
use mcad_geom::Point2;

use crate::blockcmd::BlockLibrary;

/// Errors from dynamic block evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum DynError {
    /// The block is not in the library.
    UndefinedBlock(String),
    /// The visibility state is not one of the block's states.
    UnknownState(String),
    /// The lookup row is not one of the block's rows.
    UnknownRow(String),
    /// A value is not a finite number, or a linear value is not positive.
    BadValue(String),
    /// The block has no linear parameter.
    NoLinear,
    /// Expansion failed.
    Expand(String),
}

impl std::fmt::Display for DynError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UndefinedBlock(n) => write!(f, "no block named {n}"),
            Self::UnknownState(s) => write!(f, "no visibility state named {s}"),
            Self::UnknownRow(r) => write!(f, "no lookup row named {r}"),
            Self::BadValue(v) => write!(f, "{v} is not a valid value"),
            Self::NoLinear => write!(f, "this block has no linear parameter"),
            Self::Expand(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DynError {}

/// The current values of a dynamic block's parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct DynState {
    /// The visibility state shown, if the block has visibility states.
    pub visibility: Option<String>,
    /// The linear distance. None means the base distance.
    pub linear: Option<f64>,
    /// Whether the block is mirrored in X.
    pub flip: bool,
    /// Rotation in degrees.
    pub rotation_deg: f64,
}

impl Default for DynState {
    fn default() -> Self {
        Self {
            visibility: None,
            linear: None,
            flip: false,
            rotation_deg: 0.0,
        }
    }
}

/// A dynamic block's definition: which block, its states, rows and grips.
#[derive(Debug, Clone, PartialEq)]
pub struct DynBlock {
    /// The block in the library.
    pub block: String,
    /// The base distance of the linear parameter. None when the block has no linear parameter.
    pub linear_base: Option<f64>,
    /// Visibility states, in order.
    pub states: Vec<String>,
    /// For each item index that has a visibility state, the state it belongs to.
    pub visible_in: BTreeMap<usize, String>,
    /// Lookup rows, each giving a linear value.
    pub rows: BTreeMap<String, f64>,
}

impl DynBlock {
    /// A dynamic block over a library block, with no parameters yet.
    #[must_use]
    pub fn new(block: &str) -> Self {
        Self {
            block: block.to_ascii_uppercase(),
            linear_base: None,
            states: Vec::new(),
            visible_in: BTreeMap::new(),
            rows: BTreeMap::new(),
        }
    }

    /// Chooses a lookup row and returns the state with its linear value set.
    ///
    /// # Errors
    /// [`DynError::UnknownRow`] or [`DynError::NoLinear`].
    pub fn lookup(&self, state: &DynState, row: &str) -> Result<DynState, DynError> {
        if self.linear_base.is_none() {
            return Err(DynError::NoLinear);
        }
        let v = self
            .rows
            .get(row)
            .copied()
            .ok_or_else(|| DynError::UnknownRow(row.to_string()))?;
        let mut next = state.clone();
        next.linear = Some(v);
        Ok(next)
    }

    /// The entities drawn in a state, placed at `at`.
    ///
    /// # Errors
    /// See [`DynError`].
    pub fn evaluate(
        &self,
        lib: &BlockLibrary,
        state: &DynState,
        at: Point2,
    ) -> Result<Vec<Entity>, DynError> {
        let items = lib
            .items(&self.block)
            .ok_or_else(|| DynError::UndefinedBlock(self.block.clone()))?;
        if let Some(v) = &state.visibility {
            if !self.states.contains(v) {
                return Err(DynError::UnknownState(v.clone()));
            }
        }
        // Keep only the items visible in this state.
        let kept: Vec<BlockItem> = items
            .iter()
            .enumerate()
            .filter(|(i, _)| match (self.visible_in.get(i), &state.visibility) {
                (None, _) => true,
                (Some(own), Some(cur)) => own == cur,
                (Some(_), None) => false,
            })
            .map(|(_, it)| it.clone())
            .collect();
        let mut defs: BTreeMap<String, Vec<BlockItem>> = BTreeMap::new();
        for n in lib.names() {
            defs.insert(n.to_string(), lib.items(n).unwrap_or(&[]).to_vec());
        }
        defs.insert(self.block.clone(), kept);
        let sx = match (self.linear_base, state.linear) {
            (Some(base), Some(v)) => {
                if !v.is_finite() || v <= 0.0 {
                    return Err(DynError::BadValue(v.to_string()));
                }
                v / base
            }
            _ => 1.0,
        };
        let sx = if state.flip { -sx } else { sx };
        let spec = InsertSpec {
            block: self.block.clone(),
            at,
            sx,
            sy: 1.0,
            rotation_deg: state.rotation_deg,
            rows: 1,
            cols: 1,
            row_spacing: 0.0,
            col_spacing: 0.0,
            attribs: BTreeMap::new(),
        };
        expand(&defs, &spec).map_err(|e| DynError::Expand(e.to_string()))
    }

    /// Where the linear grip sits for a state, placed at `at`. None when there is no linear
    /// parameter.
    #[must_use]
    pub fn linear_grip(&self, state: &DynState, at: Point2) -> Option<Point2> {
        let base = self.linear_base?;
        let len = state.linear.unwrap_or(base);
        let a = state.rotation_deg.to_radians();
        let local = len * if state.flip { -1.0 } else { 1.0 };
        Some(Point2::new(at.x + local * a.cos(), at.y + local * a.sin()))
    }

    /// Drags the linear grip to `to`: the linear value becomes the distance along the
    /// block's X axis from `at`, measured in the block's frame. Returns the new state.
    ///
    /// # Errors
    /// [`DynError::NoLinear`] or [`DynError::BadValue`] when the distance is not positive.
    pub fn drag_linear(
        &self,
        state: &DynState,
        at: Point2,
        to: Point2,
    ) -> Result<DynState, DynError> {
        if self.linear_base.is_none() {
            return Err(DynError::NoLinear);
        }
        let a = state.rotation_deg.to_radians();
        let (dx, dy) = (to.x - at.x, to.y - at.y);
        // Project onto the block's X axis, which is rotated by the block's rotation.
        let along = dx * a.cos() + dy * a.sin();
        let value = along.abs();
        if !value.is_finite() || value <= 0.0 {
            return Err(DynError::BadValue(value.to_string()));
        }
        let mut next = state.clone();
        next.linear = Some(value);
        Ok(next)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use mcad_geom::LineSeg;

    fn seg(a: (f64, f64), b: (f64, f64)) -> BlockItem {
        BlockItem::Entity(Entity::Line(LineSeg {
            a: Point2::new(a.0, a.1),
            b: Point2::new(b.0, b.1),
        }))
    }

    fn lib() -> BlockLibrary {
        let mut lib = BlockLibrary::default();
        lib.define(
            "WINDOW",
            vec![
                seg((0.0, 0.0), (2.0, 0.0)),
                seg((0.0, 1.0), (2.0, 1.0)),
                seg((0.0, 0.0), (0.0, 1.0)),
            ],
        )
        .expect("define");
        lib
    }

    fn window() -> DynBlock {
        let mut d = DynBlock::new("window");
        d.linear_base = Some(2.0);
        d.states = vec!["OPEN".into(), "SHUT".into()];
        d.rows.insert("SMALL".into(), 1.0);
        d.rows.insert("LARGE".into(), 4.0);
        d
    }

    fn xs(ents: &[Entity]) -> Vec<(f64, f64)> {
        ents.iter()
            .filter_map(|e| match e {
                Entity::Line(s) => Some((s.a.x, s.b.x)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn linear_stretches_the_block_in_x() {
        let (lib, d) = (lib(), window());
        let base = d
            .evaluate(&lib, &DynState::default(), Point2::new(0.0, 0.0))
            .expect("base");
        assert_eq!(xs(&base)[0], (0.0, 2.0));
        let large = d.lookup(&DynState::default(), "LARGE").expect("row");
        let ents = d
            .evaluate(&lib, &large, Point2::new(0.0, 0.0))
            .expect("large");
        assert_eq!(xs(&ents)[0], (0.0, 4.0));
        assert_eq!(xs(&ents)[2], (0.0, 0.0), "the vertical edge stays at x = 0");
    }

    #[test]
    fn flip_mirrors_about_the_insertion_point() {
        let (lib, d) = (lib(), window());
        let state = DynState {
            flip: true,
            ..DynState::default()
        };
        let ents = d
            .evaluate(&lib, &state, Point2::new(10.0, 0.0))
            .expect("flip");
        assert_eq!(xs(&ents)[0], (10.0, 8.0));
    }

    #[test]
    fn rotation_turns_the_block_about_its_insertion_point() {
        let (lib, d) = (lib(), window());
        let state = DynState {
            rotation_deg: 90.0,
            ..DynState::default()
        };
        let ents = d
            .evaluate(&lib, &state, Point2::new(0.0, 0.0))
            .expect("rotate");
        let Entity::Line(s) = &ents[0] else {
            panic!("line")
        };
        assert!(s.b.x.abs() < 1e-9 && (s.b.y - 2.0).abs() < 1e-9);
    }

    #[test]
    fn visibility_hides_items_of_other_states() {
        let (lib, mut d) = (lib(), window());
        // Item 1 (the top edge) only shows when shut.
        d.visible_in.insert(1, "SHUT".into());
        let open = DynState {
            visibility: Some("OPEN".into()),
            ..DynState::default()
        };
        assert_eq!(
            d.evaluate(&lib, &open, Point2::new(0.0, 0.0))
                .expect("open")
                .len(),
            2
        );
        let shut = DynState {
            visibility: Some("SHUT".into()),
            ..DynState::default()
        };
        assert_eq!(
            d.evaluate(&lib, &shut, Point2::new(0.0, 0.0))
                .expect("shut")
                .len(),
            3
        );
        let bad = DynState {
            visibility: Some("AJAR".into()),
            ..DynState::default()
        };
        assert_eq!(
            d.evaluate(&lib, &bad, Point2::new(0.0, 0.0)),
            Err(DynError::UnknownState("AJAR".into()))
        );
    }

    #[test]
    fn dragging_the_grip_sets_the_linear_value() {
        let (lib, d) = (lib(), window());
        let at = Point2::new(0.0, 0.0);
        let start = DynState::default();
        assert_eq!(d.linear_grip(&start, at), Some(Point2::new(2.0, 0.0)));
        let dragged = d
            .drag_linear(&start, at, Point2::new(7.0, 0.5))
            .expect("drag");
        assert_eq!(dragged.linear, Some(7.0));
        let ents = d.evaluate(&lib, &dragged, at).expect("eval");
        assert_eq!(xs(&ents)[0], (0.0, 7.0));
        assert!(matches!(
            d.drag_linear(&start, at, at),
            Err(DynError::BadValue(_))
        ));
    }

    #[test]
    fn lookup_and_linear_errors_are_reported() {
        let (lib, d) = (lib(), window());
        assert!(matches!(
            d.lookup(&DynState::default(), "HUGE"),
            Err(DynError::UnknownRow(_))
        ));
        let mut no_linear = DynBlock::new("WINDOW");
        no_linear.rows.insert("X".into(), 1.0);
        assert_eq!(
            no_linear.lookup(&DynState::default(), "X"),
            Err(DynError::NoLinear)
        );
        assert!(matches!(
            d.evaluate(
                &lib,
                &DynState {
                    linear: Some(-1.0),
                    ..DynState::default()
                },
                Point2::new(0.0, 0.0)
            ),
            Err(DynError::BadValue(_))
        ));
        assert!(matches!(
            DynBlock::new("NOPE").evaluate(&lib, &DynState::default(), Point2::new(0.0, 0.0)),
            Err(DynError::UndefinedBlock(_))
        ));
    }
}
