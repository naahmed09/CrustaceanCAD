//! Themes for P11.1: our own palettes, not matched to any other product.
//!
//! A theme is only colours. Its contrast is checked against the WCAG 2.x ratio in the tests, so
//! that text on a panel stays readable. Colours are `[r, g, b]` bytes.

/// A named palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// Name shown to the user.
    pub name: &'static str,
    /// Canvas background.
    pub canvas: [u8; 3],
    /// Ribbon and panel background.
    pub panel: [u8; 3],
    /// Body text on the panel.
    pub text: [u8; 3],
    /// Highlight for the active tab and selected button.
    pub accent: [u8; 3],
}

/// The light palette.
pub const LIGHT: Theme = Theme {
    name: "Light",
    canvas: [250, 250, 248],
    panel: [236, 238, 242],
    text: [24, 28, 36],
    accent: [30, 90, 180],
};

/// The dark palette.
pub const DARK: Theme = Theme {
    name: "Dark",
    canvas: [22, 24, 28],
    panel: [38, 42, 48],
    text: [230, 233, 238],
    accent: [90, 160, 240],
};

/// The relative luminance of a colour, per WCAG 2.x.
#[must_use]
pub fn luminance(c: [u8; 3]) -> f64 {
    let lin = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.039_28 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// The WCAG contrast ratio between two colours, from 1 to 21.
#[must_use]
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}
