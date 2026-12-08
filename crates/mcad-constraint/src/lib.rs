//! mcad-constraint: parametric constraints for 2D sketches.
//!
//! A [`Sketch`] holds points, lines, circles and arcs, the [`Constraint`]s between them, and
//! named parameters. [`Sketch::solve`] moves the geometry until every constraint holds, using a
//! damped Gauss-Newton solver written for this crate. Dimensional constraints take a number or
//! an expression over parameters (`width / 2 + 5`), so changing one parameter reshapes the
//! drawing. Angles are in degrees at this interface.
//!
//! The crate depends on nothing but `std`. Wiring to the drawing database lives in `mcad-cmd`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod auto;
pub mod expr;
pub mod model;
pub mod residual;
pub mod solve;

pub use auto::{AutoOptions, find_constraints};
pub use expr::{Expr, ExprError};
pub use model::{Constraint, Dim, Geom, GeomId, Item, ModelError, PointId, Sketch, TangentKind};
pub use solve::{SolveError, SolveReport, TOLERANCE};

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-constraint";
