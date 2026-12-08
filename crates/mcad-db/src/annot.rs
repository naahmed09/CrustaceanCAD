//! Annotation objects: hatches, multiline text, tables, multileaders and angular dimensions.
//!
//! Like a dimension, an annotation keeps what the user gave (its boundary, text and points) and
//! owns the lines and text that draw it. The drawn entities are made by the command layer
//! (`mcad-cmd`); the DXF writer writes HATCH and MTEXT from the record, and writes the drawn
//! entities of the other kinds as plain LINE and TEXT.

use mcad_geom::Point2;

/// What an annotation is, with the data it was made from.
#[derive(Debug, Clone, PartialEq)]
pub enum AnnotShape {
    /// HATCH: a pattern or solid fill inside closed boundary loops (islands are extra loops,
    /// filled with the even-odd rule).
    Hatch {
        /// Boundary loops as closed polygons. Arcs and circles are stored as many short edges.
        loops: Vec<Vec<Point2>>,
        /// Pattern name, upper-case. `SOLID` is a solid fill.
        pattern: String,
        /// Pattern scale.
        scale: f64,
        /// Extra rotation of the pattern, in degrees.
        angle_deg: f64,
    },
    /// MTEXT: wrapped, formatted text in a box.
    MText {
        /// Top-left corner of the text box.
        at: Point2,
        /// Box width. Zero means no wrapping.
        width: f64,
        /// Text height.
        height: f64,
        /// Contents in MTEXT markup (`\P` is a paragraph break).
        text: String,
    },
    /// A table: a grid of cells.
    Table {
        /// Top-left corner.
        at: Point2,
        /// Width of each column.
        col_widths: Vec<f64>,
        /// Height of each row.
        row_heights: Vec<f64>,
        /// Cell text, row by row.
        cells: Vec<String>,
    },
    /// MLEADER: an arrow, a leader to a landing, and text.
    MLeader {
        /// Arrowhead location.
        arrow: Point2,
        /// Where the leader meets its landing.
        landing: Point2,
        /// The note.
        text: String,
        /// Text height.
        height: f64,
    },
    /// DIMANGULAR between two rays from a vertex.
    AngularDim {
        /// The vertex.
        vertex: Point2,
        /// A point on the first ray.
        first: Point2,
        /// A point on the second ray.
        second: Point2,
        /// A point the dimension arc passes through.
        arc_at: Point2,
        /// Text height.
        height: f64,
    },
}

/// An annotation object: its layer and its shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// Layer of the annotation and of the entities that draw it.
    pub layer: String,
    /// What it is.
    pub shape: AnnotShape,
}

impl AnnotShape {
    /// True when the DXF writer writes this kind as its own entity (HATCH, MTEXT) instead of
    /// writing the drawn entities.
    #[must_use]
    pub fn has_dxf_entity(&self) -> bool {
        matches!(self, Self::Hatch { .. } | Self::MText { .. })
    }
}
