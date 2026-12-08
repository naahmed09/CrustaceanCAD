//! Dimension commands and associativity (P6.3, partial).
//!
//! - [`Dimension`] keeps a dimension's definition (its points and parameters), not
//!   only its generated block. Moving a point and calling [`Dimension::block`] again
//!   regenerates the block, which is the associative update.
//! - [`baseline`] stacks linear dimensions from one origin, each one `spacing` further
//!   out than the last. [`continue_chain`] chains them end to start.
//!
//! Not done: QDIM, DIMEDIT and DIMTEDIT, updating dimensions when the drawing's
//! geometry is edited through commands (the drawing does not link to dimensions yet),
//! and the command prompts. The spacing and placement rules are our reading of the public
//! conventions and are **unvalidated against a reference application**.

use mcad_geom::{Point2, Vector2};

use crate::{DimBlock, DimError, DimParams, diameter, linear, radial};

/// What a dimension measures, with the points that define it.
#[derive(Debug, Clone, PartialEq)]
pub enum DimDef {
    /// A linear dimension between two feature points.
    Linear {
        /// First feature point.
        p1: Point2,
        /// Second feature point.
        p2: Point2,
        /// Measurement direction.
        direction: Vector2,
        /// A point on the dimension line, which sets its position.
        dim_point: Point2,
    },
    /// A radius dimension.
    Radial {
        /// Circle centre.
        center: Point2,
        /// Circle radius.
        radius: f64,
        /// Leader angle in degrees.
        angle_deg: f64,
    },
    /// A diameter dimension.
    Diameter {
        /// Circle centre.
        center: Point2,
        /// Circle radius.
        radius: f64,
        /// Angle of the diameter in degrees.
        angle_deg: f64,
    },
}

/// A dimension that can be regenerated after its points move.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    /// The definition.
    pub def: DimDef,
    /// The geometry parameters.
    pub params: DimParams,
}

impl Dimension {
    /// Generates the dimension block from the current definition.
    ///
    /// # Errors
    /// As the underlying generator: coincident points or a non-positive radius.
    pub fn block(&self) -> Result<DimBlock, DimError> {
        match &self.def {
            DimDef::Linear {
                p1,
                p2,
                direction,
                dim_point,
            } => linear(*p1, *p2, *direction, *dim_point, &self.params),
            DimDef::Radial {
                center,
                radius,
                angle_deg,
            } => radial(*center, *radius, *angle_deg, &self.params),
            DimDef::Diameter {
                center,
                radius,
                angle_deg,
            } => diameter(*center, *radius, *angle_deg, &self.params),
        }
    }

    /// Moves a defining point: for a linear dimension 0 is `p1`, 1 is `p2` and 2 is the
    /// dimension line point. For a radial or diameter dimension 0 is the centre.
    /// Returns false when the index does not name a point of this dimension.
    pub fn move_point(&mut self, index: usize, to: Point2) -> bool {
        match (&mut self.def, index) {
            (DimDef::Linear { p1, .. }, 0) => *p1 = to,
            (DimDef::Linear { p2, .. }, 1) => *p2 = to,
            (DimDef::Linear { dim_point, .. }, 2) => *dim_point = to,
            (DimDef::Radial { center, .. } | DimDef::Diameter { center, .. }, 0) => *center = to,
            _ => return false,
        }
        true
    }
}

/// A unit normal to `direction`, on the same side as `toward` from `from`.
fn side_normal(direction: Vector2, from: Point2, toward: Point2) -> Option<Vector2> {
    let len = direction.length();
    if len == 0.0 || !len.is_finite() {
        return None;
    }
    let n = Vector2::new(-direction.y / len, direction.x / len);
    let side = (toward - from).dot(n);
    Some(if side < 0.0 { n * -1.0 } else { n })
}

/// Baseline dimensions: each target is measured from `base`, and each dimension line
/// sits `spacing` further from the first one than the last, on the side of `dim_point`.
///
/// # Errors
/// [`DimError::CoincidentPoints`] when `direction` is zero or a target equals `base`.
pub fn baseline(
    base: Point2,
    targets: &[Point2],
    direction: Vector2,
    dim_point: Point2,
    spacing: f64,
    params: &DimParams,
) -> Result<Vec<Dimension>, DimError> {
    let Some(n) = side_normal(direction, base, dim_point) else {
        return Err(DimError::CoincidentPoints);
    };
    targets
        .iter()
        .enumerate()
        .map(|(i, &t)| {
            let dim = Dimension {
                def: DimDef::Linear {
                    p1: base,
                    p2: t,
                    direction,
                    dim_point: dim_point + n * (spacing * i as f64),
                },
                params: *params,
            };
            dim.block()?;
            Ok(dim)
        })
        .collect()
}

/// Continued dimensions: the first runs from `start` to `points[0]`, the next from
/// there to `points[1]`, and so on, all on the dimension line through `dim_point`.
///
/// # Errors
/// [`DimError::CoincidentPoints`] when `direction` is zero or two neighbours coincide.
pub fn continue_chain(
    start: Point2,
    points: &[Point2],
    direction: Vector2,
    dim_point: Point2,
    params: &DimParams,
) -> Result<Vec<Dimension>, DimError> {
    let mut out = Vec::with_capacity(points.len());
    let mut from = start;
    for &to in points {
        let dim = Dimension {
            def: DimDef::Linear {
                p1: from,
                p2: to,
                direction,
                dim_point,
            },
            params: *params,
        };
        dim.block()?;
        out.push(dim);
        from = to;
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn measured(d: &Dimension) -> f64 {
        d.block().expect("block").measurement
    }

    #[test]
    fn baseline_stacks_dimension_lines_by_the_spacing() {
        let p = DimParams::default();
        let dims = baseline(
            Point2::new(0.0, 0.0),
            &[
                Point2::new(5.0, 0.0),
                Point2::new(10.0, 0.0),
                Point2::new(15.0, 0.0),
            ],
            Vector2::new(1.0, 0.0),
            Point2::new(0.0, 2.0),
            0.38,
            &p,
        )
        .expect("baseline");
        assert_eq!(dims.len(), 3);
        assert!(close(measured(&dims[0]), 5.0));
        assert!(close(measured(&dims[2]), 15.0));
        let DimDef::Linear { dim_point, .. } = dims[2].def else {
            panic!("linear expected");
        };
        assert!(close(dim_point.y, 2.0 + 2.0 * 0.38));
    }

    #[test]
    fn baseline_on_the_other_side_stacks_downwards() {
        let p = DimParams::default();
        let dims = baseline(
            Point2::new(0.0, 0.0),
            &[Point2::new(5.0, 0.0), Point2::new(9.0, 0.0)],
            Vector2::new(1.0, 0.0),
            Point2::new(0.0, -2.0),
            0.5,
            &p,
        )
        .expect("baseline");
        let DimDef::Linear { dim_point, .. } = dims[1].def else {
            panic!("linear expected");
        };
        assert!(close(dim_point.y, -2.5));
    }

    #[test]
    fn continue_chains_each_dimension_from_the_previous_end() {
        let p = DimParams::default();
        let dims = continue_chain(
            Point2::new(0.0, 0.0),
            &[Point2::new(4.0, 0.0), Point2::new(9.0, 0.0)],
            Vector2::new(1.0, 0.0),
            Point2::new(0.0, 2.0),
            &p,
        )
        .expect("chain");
        assert!(close(measured(&dims[0]), 4.0));
        assert!(close(measured(&dims[1]), 5.0));
        let DimDef::Linear { p1, .. } = dims[1].def else {
            panic!("linear expected");
        };
        assert_eq!(p1, Point2::new(4.0, 0.0));
    }

    #[test]
    fn moving_a_point_regenerates_the_block() {
        let p = DimParams::default();
        let mut d = Dimension {
            def: DimDef::Linear {
                p1: Point2::new(0.0, 0.0),
                p2: Point2::new(10.0, 0.0),
                direction: Vector2::new(1.0, 0.0),
                dim_point: Point2::new(5.0, 3.0),
            },
            params: p,
        };
        assert!(close(measured(&d), 10.0));
        assert!(d.move_point(1, Point2::new(12.5, 0.0)));
        assert!(close(measured(&d), 12.5));
        assert!(!d.move_point(7, Point2::new(0.0, 0.0)));
    }

    #[test]
    fn empty_targets_give_no_dimensions_and_zero_direction_is_an_error() {
        let p = DimParams::default();
        let none = baseline(
            Point2::new(0.0, 0.0),
            &[],
            Vector2::new(1.0, 0.0),
            Point2::new(0.0, 2.0),
            0.38,
            &p,
        )
        .expect("empty");
        assert!(none.is_empty());
        assert!(
            baseline(
                Point2::new(0.0, 0.0),
                &[Point2::new(1.0, 0.0)],
                Vector2::new(0.0, 0.0),
                Point2::new(0.0, 2.0),
                0.38,
                &p,
            )
            .is_err()
        );
    }
}
