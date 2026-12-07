//! TEXT and MTEXT alignment offsets (P3.4, partial).
//!
//! Given a text box size, these return the offset of the text's anchor point
//! from the box's lower-left corner, for each justification in the DXF TEXT
//! group codes 72 (horizontal) and 73 (vertical). Glyph advances come from the
//! caller; this module does not measure fonts.

/// Horizontal justification (group code 72).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Horizontal {
    /// Left at the anchor.
    Left,
    /// Centred on the anchor.
    Center,
    /// Right at the anchor.
    Right,
    /// Fitted between two points (treated as left here).
    Aligned,
    /// Centred, with the middle of the text at the anchor.
    Middle,
    /// Fitted to a width (treated as left here).
    Fit,
}

impl Horizontal {
    /// Maps the DXF code 72 value. Unknown codes return `None`.
    #[must_use]
    pub fn from_code(code: i16) -> Option<Self> {
        Some(match code {
            0 => Self::Left,
            1 => Self::Center,
            2 => Self::Right,
            3 => Self::Aligned,
            4 => Self::Middle,
            5 => Self::Fit,
            _ => return None,
        })
    }
}

/// Vertical justification (group code 73).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vertical {
    /// Baseline at the anchor.
    Baseline,
    /// Bottom of the box at the anchor.
    Bottom,
    /// Middle of the box at the anchor.
    Middle,
    /// Top of the box at the anchor.
    Top,
}

impl Vertical {
    /// Maps the DXF code 73 value. Unknown codes return `None`.
    #[must_use]
    pub fn from_code(code: i16) -> Option<Self> {
        Some(match code {
            0 => Self::Baseline,
            1 => Self::Bottom,
            2 => Self::Middle,
            3 => Self::Top,
            _ => return None,
        })
    }
}

/// Offset `(dx, dy)` from the box's lower-left corner to the anchor point.
/// Subtract it from the anchor to get the box origin. `width` and `height`
/// must be finite and non-negative; other values are treated as zero.
#[must_use]
pub fn anchor_offset(
    h: Horizontal,
    v: Vertical,
    width: f64,
    height: f64,
    baseline: f64,
) -> (f64, f64) {
    let w = if width.is_finite() && width > 0.0 {
        width
    } else {
        0.0
    };
    let ht = if height.is_finite() && height > 0.0 {
        height
    } else {
        0.0
    };
    let dx = match h {
        Horizontal::Left | Horizontal::Aligned | Horizontal::Fit => 0.0,
        Horizontal::Center | Horizontal::Middle => w / 2.0,
        Horizontal::Right => w,
    };
    let dy = match v {
        Vertical::Baseline => baseline,
        Vertical::Bottom => 0.0,
        Vertical::Middle => ht / 2.0,
        Vertical::Top => ht,
    };
    (dx, dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_map_to_justifications() {
        assert_eq!(Horizontal::from_code(2), Some(Horizontal::Right));
        assert_eq!(Horizontal::from_code(9), None);
        assert_eq!(Vertical::from_code(3), Some(Vertical::Top));
        assert_eq!(Vertical::from_code(-1), None);
    }

    #[test]
    fn centre_top_right_offsets() {
        assert_eq!(
            anchor_offset(Horizontal::Center, Vertical::Top, 10.0, 4.0, 1.0),
            (5.0, 4.0)
        );
        assert_eq!(
            anchor_offset(Horizontal::Right, Vertical::Bottom, 10.0, 4.0, 1.0),
            (10.0, 0.0)
        );
        assert_eq!(
            anchor_offset(Horizontal::Left, Vertical::Baseline, 10.0, 4.0, 1.5),
            (0.0, 1.5)
        );
    }

    #[test]
    fn bad_sizes_are_treated_as_zero() {
        assert_eq!(
            anchor_offset(Horizontal::Right, Vertical::Top, f64::NAN, -2.0, 0.0),
            (0.0, 0.0)
        );
    }
}
