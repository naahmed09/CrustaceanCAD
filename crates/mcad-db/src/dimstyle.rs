//! Dimension styles: the DIM* variables, style inheritance and per-dimension overrides
//! (P6.1, partial).
//!
//! - [`DimVar`] lists the variables this model knows, with their type and default.
//!   Defaults are from our own notes and must be checked against a reference
//!   application (needs reference files). Variables not listed here are not yet modelled.
//! - A [`DimStyle`] holds values for some variables and may name a parent style. A
//!   value not set here is inherited from the parent. Unset values resolve to the
//!   default in the table.
//! - A [`DimOverrides`] set holds values set on one dimension. An override wins over
//!   the style. Overrides round-trip through a list of (name, text) pairs, the form
//!   stored as extended data.
//!
//! Not done: writing styles as DXF table records, reading them from files, and
//! generating dimension geometry (P6.2).

use std::collections::BTreeMap;

use crate::{Database, Handle, ObjectKind};
use mcad_geom::{Point2, Vector2};
use std::fmt;

/// The type of a dimension variable's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DimKind {
    /// A real number (distances, scale factors).
    Real,
    /// An integer (flags, precision, colour indices).
    Int,
    /// Text (names of styles, text overrides).
    Text,
}

/// A typed value of a dimension variable.
#[derive(Debug, Clone, PartialEq)]
pub enum DimValue {
    /// A real number.
    Real(f64),
    /// An integer.
    Int(i32),
    /// Text.
    Text(String),
}

impl fmt::Display for DimValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Real(v) => write!(f, "{v}"),
            Self::Int(i) => write!(f, "{i}"),
            Self::Text(t) => write!(f, "{t}"),
        }
    }
}

/// A dimension variable: its name, type and default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DimVar {
    /// The DIM* name, such as `DIMASZ`.
    pub name: &'static str,
    /// The value's type.
    pub kind: DimKind,
    /// The default value, as text, parsed with the kind.
    pub default: &'static str,
}

/// The modelled DIM* variables. Defaults are unverified (see the module notes).
pub const DIM_VARS: &[DimVar] = &[
    DimVar {
        name: "DIMSCALE",
        kind: DimKind::Real,
        default: "1",
    },
    DimVar {
        name: "DIMASZ",
        kind: DimKind::Real,
        default: "0.18",
    },
    DimVar {
        name: "DIMEXO",
        kind: DimKind::Real,
        default: "0.0625",
    },
    DimVar {
        name: "DIMEXE",
        kind: DimKind::Real,
        default: "0.18",
    },
    DimVar {
        name: "DIMGAP",
        kind: DimKind::Real,
        default: "0.09",
    },
    DimVar {
        name: "DIMTXT",
        kind: DimKind::Real,
        default: "0.18",
    },
    DimVar {
        name: "DIMLFAC",
        kind: DimKind::Real,
        default: "1",
    },
    DimVar {
        name: "DIMTSZ",
        kind: DimKind::Real,
        default: "0",
    },
    DimVar {
        name: "DIMTOFL",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTAD",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTIH",
        kind: DimKind::Int,
        default: "1",
    },
    DimVar {
        name: "DIMTOH",
        kind: DimKind::Int,
        default: "1",
    },
    DimVar {
        name: "DIMDEC",
        kind: DimKind::Int,
        default: "4",
    },
    DimVar {
        name: "DIMZIN",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMJUST",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMCLRD",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMCLRE",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMCLRT",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTXSTY",
        kind: DimKind::Text,
        default: "Standard",
    },
    DimVar {
        name: "DIMBLK",
        kind: DimKind::Text,
        default: "",
    },
    DimVar {
        name: "DIMADEC",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMALT",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMALTD",
        kind: DimKind::Int,
        default: "2",
    },
    DimVar {
        name: "DIMALTF",
        kind: DimKind::Real,
        default: "25.4",
    },
    DimVar {
        name: "DIMALTRND",
        kind: DimKind::Real,
        default: "0",
    },
    DimVar {
        name: "DIMALTTD",
        kind: DimKind::Int,
        default: "2",
    },
    DimVar {
        name: "DIMALTTZ",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMALTU",
        kind: DimKind::Int,
        default: "2",
    },
    DimVar {
        name: "DIMALTZ",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMAPOST",
        kind: DimKind::Text,
        default: "",
    },
    DimVar {
        name: "DIMARCSYM",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMATFIT",
        kind: DimKind::Int,
        default: "3",
    },
    DimVar {
        name: "DIMAUNIT",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMAZIN",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMBLK1",
        kind: DimKind::Text,
        default: "",
    },
    DimVar {
        name: "DIMBLK2",
        kind: DimKind::Text,
        default: "",
    },
    DimVar {
        name: "DIMDLE",
        kind: DimKind::Real,
        default: "0",
    },
    DimVar {
        name: "DIMDLI",
        kind: DimKind::Real,
        default: "3.75",
    },
    DimVar {
        name: "DIMDSEP",
        kind: DimKind::Text,
        default: ".",
    },
    DimVar {
        name: "DIMFRAC",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMFXL",
        kind: DimKind::Real,
        default: "1",
    },
    DimVar {
        name: "DIMFXLON",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMJOGANG",
        kind: DimKind::Real,
        default: "45",
    },
    DimVar {
        name: "DIMLDRBLK",
        kind: DimKind::Text,
        default: "",
    },
    DimVar {
        name: "DIMLIM",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMLUNIT",
        kind: DimKind::Int,
        default: "2",
    },
    DimVar {
        name: "DIMLWD",
        kind: DimKind::Int,
        default: "-2",
    },
    DimVar {
        name: "DIMLWE",
        kind: DimKind::Int,
        default: "-2",
    },
    DimVar {
        name: "DIMPOST",
        kind: DimKind::Text,
        default: "",
    },
    DimVar {
        name: "DIMRND",
        kind: DimKind::Real,
        default: "0",
    },
    DimVar {
        name: "DIMSAH",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMSD1",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMSD2",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMSE1",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMSE2",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMSOXD",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTDEC",
        kind: DimKind::Int,
        default: "4",
    },
    DimVar {
        name: "DIMTFAC",
        kind: DimKind::Real,
        default: "1",
    },
    DimVar {
        name: "DIMTIX",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTM",
        kind: DimKind::Real,
        default: "0",
    },
    DimVar {
        name: "DIMTMOVE",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTOL",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTP",
        kind: DimKind::Real,
        default: "0",
    },
    DimVar {
        name: "DIMTVP",
        kind: DimKind::Real,
        default: "0",
    },
    DimVar {
        name: "DIMTFILL",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTFILLCLR",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTXTDIRECTION",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMTZIN",
        kind: DimKind::Int,
        default: "0",
    },
    DimVar {
        name: "DIMUNIT",
        kind: DimKind::Int,
        default: "2",
    },
];

/// Looks up a modelled variable by name, ignoring case.
#[must_use]
pub fn var(name: &str) -> Option<&'static DimVar> {
    let key = name.trim().to_ascii_uppercase();
    DIM_VARS.iter().find(|v| v.name == key)
}

/// Parses text as the kind of a variable.
///
/// # Errors
/// [`DimError::BadValue`] when the text does not parse as that kind, or a real is not finite.
pub fn parse_value(kind: DimKind, text: &str) -> Result<DimValue, DimError> {
    let t = text.trim();
    let bad = || DimError::BadValue(text.to_string());
    match kind {
        DimKind::Real => match t.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(DimValue::Real(v)),
            _ => Err(bad()),
        },
        DimKind::Int => t.parse::<i32>().map(DimValue::Int).map_err(|_| bad()),
        DimKind::Text => Ok(DimValue::Text(t.to_string())),
    }
}

/// Errors from dimension style handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DimError {
    /// The name is not a modelled DIM* variable.
    UnknownVariable(String),
    /// The text does not parse as the variable's type.
    BadValue(String),
    /// A parent chain loops back on itself.
    Cycle(String),
}

impl fmt::Display for DimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownVariable(n) => write!(f, "{n} is not a modelled dimension variable"),
            Self::BadValue(v) => write!(f, "'{v}' is not a valid value"),
            Self::Cycle(n) => write!(f, "dimension style parents loop at '{n}'"),
        }
    }
}

impl std::error::Error for DimError {}

/// A named dimension style: some variable values and an optional parent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DimStyle {
    /// The style's name, such as `STANDARD`.
    pub name: String,
    /// The parent style's name, whose values fill in unset ones.
    pub parent: Option<String>,
    values: BTreeMap<&'static str, DimValue>,
}

impl DimStyle {
    /// A style with no values set (everything resolves to the defaults, or the parent).
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_ascii_uppercase(),
            parent: None,
            values: BTreeMap::new(),
        }
    }

    /// Sets a variable from text.
    ///
    /// # Errors
    /// [`DimError::UnknownVariable`] or [`DimError::BadValue`].
    pub fn set_text(&mut self, name: &str, text: &str) -> Result<(), DimError> {
        let v = var(name).ok_or_else(|| DimError::UnknownVariable(name.to_string()))?;
        let value = parse_value(v.kind, text)?;
        self.values.insert(v.name, value);
        Ok(())
    }

    /// The value this style sets itself, without the parent.
    #[must_use]
    pub fn own(&self, name: &str) -> Option<&DimValue> {
        var(name).and_then(|v| self.values.get(v.name))
    }
}

impl DimStyle {
    /// Sets a variable to a typed value. The caller checks the value's kind.
    ///
    /// # Errors
    /// [`DimError::UnknownVariable`] for a name not modelled.
    pub fn set_value(&mut self, name: &str, value: DimValue) -> Result<(), DimError> {
        let v = var(name).ok_or_else(|| DimError::UnknownVariable(name.to_string()))?;
        self.values.insert(v.name, value);
        Ok(())
    }

    /// The values this style sets itself, in variable-table order.
    pub fn own_values(&self) -> impl Iterator<Item = (&'static str, &DimValue)> {
        DIM_VARS
            .iter()
            .filter_map(|v| self.values.get(v.name).map(|value| (v.name, value)))
    }
}

/// The DXF group code a dimension variable is written with in a DIMSTYLE record.
///
/// Every modelled variable has a code. The codes are this project's best reading of the public
/// DXF reference and are NOT checked against a reference application. Text variables that name a style or a
/// block are written as text here; the reference application writes those as handles.
#[must_use]
pub fn dxf_code(name: &str) -> Option<i32> {
    Some(match name {
        "DIMPOST" => 3,
        "DIMAPOST" => 4,
        "DIMSCALE" => 40,
        "DIMASZ" => 41,
        "DIMEXO" => 42,
        "DIMDLI" => 43,
        "DIMEXE" => 44,
        "DIMRND" => 45,
        "DIMDLE" => 46,
        "DIMTP" => 47,
        "DIMTM" => 48,
        "DIMFXL" => 49,
        "DIMJOGANG" => 50,
        "DIMTFILL" => 69,
        "DIMTFILLCLR" => 288,
        "DIMTOL" => 71,
        "DIMLIM" => 72,
        "DIMTIH" => 73,
        "DIMTOH" => 74,
        "DIMSE1" => 75,
        "DIMSE2" => 76,
        "DIMTAD" => 77,
        "DIMZIN" => 78,
        "DIMAZIN" => 79,
        "DIMARCSYM" => 90,
        "DIMTXT" => 140,
        "DIMTSZ" => 142,
        "DIMALTF" => 143,
        "DIMLFAC" => 144,
        "DIMTVP" => 145,
        "DIMTFAC" => 146,
        "DIMGAP" => 147,
        "DIMALTRND" => 148,
        "DIMALT" => 170,
        "DIMALTD" => 171,
        "DIMTOFL" => 172,
        "DIMSAH" => 173,
        "DIMTIX" => 174,
        "DIMSOXD" => 175,
        "DIMCLRD" => 176,
        "DIMCLRE" => 177,
        "DIMCLRT" => 178,
        "DIMADEC" => 179,
        "DIMUNIT" => 270,
        "DIMDEC" => 271,
        "DIMTDEC" => 272,
        "DIMALTU" => 273,
        "DIMALTTD" => 274,
        "DIMAUNIT" => 275,
        "DIMFRAC" => 276,
        "DIMLUNIT" => 277,
        "DIMDSEP" => 278,
        "DIMTMOVE" => 279,
        "DIMJUST" => 280,
        "DIMSD1" => 281,
        "DIMSD2" => 282,
        "DIMTZIN" => 284,
        "DIMALTZ" => 285,
        "DIMALTTZ" => 286,
        "DIMATFIT" => 289,
        "DIMFXLON" => 290,
        "DIMTXTDIRECTION" => 294,
        "DIMTXSTY" => 340,
        "DIMLDRBLK" => 341,
        "DIMBLK" => 342,
        "DIMBLK1" => 343,
        "DIMBLK2" => 344,
        "DIMLWD" => 371,
        "DIMLWE" => 372,
        _ => return None,
    })
}

/// The variable a DIMSTYLE group code names, if it is one of those in [`dxf_code`].
#[must_use]
pub fn var_for_code(code: i32) -> Option<&'static str> {
    DIM_VARS
        .iter()
        .map(|v| v.name)
        .find(|name| dxf_code(name) == Some(code))
}

/// A dimension's measured points and what kind of dimension it is (ADR-0017, ADR-0018).
#[derive(Debug, Clone, PartialEq)]
pub enum DimShape {
    /// Linear or aligned: two measured points and where the dimension line sits.
    Linear {
        /// First measured point.
        p1: Point2,
        /// Second measured point.
        p2: Point2,
        /// Where the dimension line sits.
        line_at: Point2,
        /// The measuring direction. Not normalised. For an aligned dimension, p2 minus p1.
        direction: Vector2,
        /// True for an aligned dimension.
        aligned: bool,
    },
    /// Radius or diameter: the centre and a point on the circle.
    Radial {
        /// Centre.
        centre: Point2,
        /// A point on the circle.
        on: Point2,
        /// True for a diameter, false for a radius.
        diameter: bool,
    },
    /// A leader: its points, first at the feature.
    Leader {
        /// The points in order.
        points: Vec<Point2>,
    },
}

impl DimShape {
    /// True when the dimension is written as a DIMENSION entity with an anonymous block. Leaders
    /// have no DXF dimension entity, so their drawn entities stay ordinary entities.
    #[must_use]
    pub fn has_block(&self) -> bool {
        !matches!(self, Self::Leader { .. })
    }

    /// The measured points, in slot order (the order anchors refer to).
    #[must_use]
    pub fn points(&self) -> Vec<Point2> {
        match self {
            Self::Linear {
                p1, p2, line_at, ..
            } => vec![*p1, *p2, *line_at],
            Self::Radial { centre, on, .. } => vec![*centre, *on],
            Self::Leader { points } => points.clone(),
        }
    }

    /// Replaces the measured points, in slot order. Returns false when the count is wrong.
    pub fn set_points(&mut self, pts: &[Point2]) -> bool {
        match self {
            Self::Linear {
                p1,
                p2,
                line_at,
                direction,
                aligned,
            } => {
                let [a, b, c] = pts else { return false };
                *p1 = *a;
                *p2 = *b;
                *line_at = *c;
                if *aligned {
                    *direction = Vector2::new(b.x - a.x, b.y - a.y);
                }
                true
            }
            Self::Radial { centre, on, .. } => {
                let [a, b] = pts else { return false };
                *centre = *a;
                *on = *b;
                true
            }
            Self::Leader { points } => {
                if pts.len() < 2 {
                    return false;
                }
                *points = pts.to_vec();
                true
            }
        }
    }
}

/// A dimension point that follows a grip of an entity (ADR-0018).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    /// The measured point, by slot (see [`DimShape::points`]).
    pub slot: usize,
    /// The entity the point follows.
    pub entity: Handle,
    /// Which grip of that entity (see [`crate::grip_points`]).
    pub grip: usize,
}

/// A dimension stored as an object: its shape, its style and layer, and the anchors that keep
/// its points on entities (ADR-0017, ADR-0018).
#[derive(Debug, Clone, PartialEq)]
pub struct DimRecord {
    /// The dimension style's name.
    pub style: String,
    /// Layer of the dimension.
    pub layer: String,
    /// The measured points and the kind of dimension.
    pub shape: DimShape,
    /// Points that follow entity grips.
    pub anchors: Vec<Anchor>,
}

impl DimRecord {
    /// Moves every anchored point to where its grip now is. Returns true when a point moved.
    /// An anchor whose entity is gone keeps its last point.
    pub fn resolve_anchors(&mut self, db: &Database) -> bool {
        let mut pts = self.shape.points();
        let mut changed = false;
        for a in &self.anchors {
            let Some(now) = grip_of(db, a.entity, a.grip) else {
                continue;
            };
            if let Some(slot) = pts.get_mut(a.slot) {
                if *slot != now {
                    *slot = now;
                    changed = true;
                }
            }
        }
        if changed {
            self.shape.set_points(&pts);
        }
        changed
    }
}

/// The grip of an entity object, if it exists and has that grip.
fn grip_of(db: &Database, entity: Handle, grip: usize) -> Option<Point2> {
    match db.get(entity).map(|r| &r.kind) {
        Some(ObjectKind::Entity { geometry, .. }) => {
            crate::grip_points(geometry).get(grip).copied()
        }
        _ => None,
    }
}

/// The styles in a drawing, looked up by name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DimStyles {
    styles: BTreeMap<String, DimStyle>,
}

impl DimStyles {
    /// Adds or replaces a style.
    pub fn insert(&mut self, style: DimStyle) {
        self.styles.insert(style.name.clone(), style);
    }

    /// Every style, in name order.
    pub fn iter(&self) -> impl Iterator<Item = &DimStyle> {
        self.styles.values()
    }

    /// Looks up a style by name, ignoring case.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&DimStyle> {
        self.styles.get(&name.to_ascii_uppercase())
    }

    /// Resolves a variable through the style and its parents. Returns the default when
    /// no style in the chain sets it.
    ///
    /// # Errors
    /// [`DimError::UnknownVariable`] for a name not modelled, or [`DimError::Cycle`]
    /// when the parent chain loops.
    pub fn resolve(&self, style: &str, name: &str) -> Result<DimValue, DimError> {
        let v = var(name).ok_or_else(|| DimError::UnknownVariable(name.to_string()))?;
        let mut current = self.get(style);
        let mut hops = 0;
        while let Some(s) = current {
            if let Some(value) = s.own(v.name) {
                return Ok(value.clone());
            }
            hops += 1;
            if hops > self.styles.len() {
                return Err(DimError::Cycle(s.name.clone()));
            }
            current = s.parent.as_deref().and_then(|p| self.get(p));
        }
        parse_value(v.kind, v.default)
    }
}

/// Values set on one dimension. They win over the style.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DimOverrides {
    values: BTreeMap<&'static str, DimValue>,
}

impl DimOverrides {
    /// Sets an override from text.
    ///
    /// # Errors
    /// [`DimError::UnknownVariable`] or [`DimError::BadValue`].
    pub fn set_text(&mut self, name: &str, text: &str) -> Result<(), DimError> {
        let v = var(name).ok_or_else(|| DimError::UnknownVariable(name.to_string()))?;
        self.values.insert(v.name, parse_value(v.kind, text)?);
        Ok(())
    }

    /// The override for a variable, if one is set.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&DimValue> {
        var(name).and_then(|v| self.values.get(v.name))
    }

    /// Resolves a variable: the override if set, otherwise the style.
    ///
    /// # Errors
    /// As [`DimStyles::resolve`].
    pub fn resolve(
        &self,
        styles: &DimStyles,
        style: &str,
        name: &str,
    ) -> Result<DimValue, DimError> {
        match self.get(name) {
            Some(value) => Ok(value.clone()),
            None => styles.resolve(style, name),
        }
    }

    /// The overrides as (name, text) pairs, in name order, for storing as extended data.
    #[must_use]
    pub fn to_xdata(&self) -> Vec<(String, String)> {
        self.values
            .iter()
            .map(|(name, value)| {
                let text = match value {
                    DimValue::Real(v) => format!("{v:?}"),
                    DimValue::Int(v) => v.to_string(),
                    DimValue::Text(t) => t.clone(),
                };
                ((*name).to_string(), text)
            })
            .collect()
    }

    /// Reads overrides back from (name, text) pairs.
    ///
    /// # Errors
    /// The first pair that is not a modelled variable or does not parse.
    pub fn from_xdata(pairs: &[(String, String)]) -> Result<Self, DimError> {
        let mut out = Self::default();
        for (name, text) in pairs {
            out.set_text(name, text)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn styles() -> DimStyles {
        let mut base = DimStyle::new("base");
        base.set_text("DIMASZ", "2.5").expect("asz");
        base.set_text("DIMTXT", "2.5").expect("txt");
        let mut child = DimStyle::new("Metric");
        child.parent = Some("BASE".to_string());
        child.set_text("DIMTXT", "3.5").expect("txt");
        let mut s = DimStyles::default();
        s.insert(base);
        s.insert(child);
        s
    }

    #[test]
    fn a_child_style_inherits_unset_values_from_its_parent() {
        let s = styles();
        assert_eq!(
            s.resolve("METRIC", "DIMASZ").expect("v"),
            DimValue::Real(2.5)
        );
        assert_eq!(
            s.resolve("METRIC", "DIMTXT").expect("v"),
            DimValue::Real(3.5)
        );
    }

    #[test]
    fn unset_values_fall_back_to_defaults() {
        let s = styles();
        assert_eq!(
            s.resolve("BASE", "DIMEXO").expect("v"),
            DimValue::Real(0.0625)
        );
        assert_eq!(
            s.resolve("BASE", "DIMTXSTY").expect("v"),
            DimValue::Text("Standard".into())
        );
        assert_eq!(s.resolve("MISSING", "DIMDEC").expect("v"), DimValue::Int(4));
    }

    #[test]
    fn an_override_wins_over_the_style() {
        let s = styles();
        let mut o = DimOverrides::default();
        o.set_text("dimtxt", "5").expect("set");
        assert_eq!(
            o.resolve(&s, "METRIC", "DIMTXT").expect("v"),
            DimValue::Real(5.0)
        );
        assert_eq!(
            o.resolve(&s, "METRIC", "DIMASZ").expect("v"),
            DimValue::Real(2.5)
        );
    }

    #[test]
    fn overrides_round_trip_through_xdata() {
        let mut o = DimOverrides::default();
        o.set_text("DIMASZ", "0.35").expect("set");
        o.set_text("DIMDEC", "2").expect("set");
        o.set_text("DIMTXSTY", "Notes").expect("set");
        let pairs = o.to_xdata();
        let back = DimOverrides::from_xdata(&pairs).expect("read back");
        assert_eq!(back, o);
        assert_eq!(back.to_xdata(), pairs);
    }

    #[test]
    fn bad_names_and_values_are_rejected() {
        let mut o = DimOverrides::default();
        assert_eq!(
            o.set_text("DIMNOPE", "1"),
            Err(DimError::UnknownVariable("DIMNOPE".into()))
        );
        assert_eq!(
            o.set_text("DIMDEC", "2.5"),
            Err(DimError::BadValue("2.5".into()))
        );
        assert_eq!(
            o.set_text("DIMASZ", "nan"),
            Err(DimError::BadValue("nan".into()))
        );
        let pairs = vec![("DIMASZ".to_string(), "x".to_string())];
        assert!(DimOverrides::from_xdata(&pairs).is_err());
    }

    #[test]
    fn a_parent_loop_is_reported_not_followed_forever() {
        let mut a = DimStyle::new("A");
        a.parent = Some("B".into());
        let mut b = DimStyle::new("B");
        b.parent = Some("A".into());
        let mut s = DimStyles::default();
        s.insert(a);
        s.insert(b);
        assert!(matches!(s.resolve("A", "DIMASZ"), Err(DimError::Cycle(_))));
    }
}
