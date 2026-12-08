//! Colour, layer visibility and linetype scale resolution (P3.3).
//!
//! Only ACI indices 1 to 9 are defined here. The rest of the 256-colour table is
//! not included yet, and [`aci_to_rgb`] returns `None` for those indices. Display
//! of any other index must wait until the full table is added and checked.

/// An sRGB colour with 8 bits per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

/// How an entity asks for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSpec {
    /// Take the colour of the entity's layer.
    ByLayer,
    /// Take the colour of the enclosing block reference, or the default if none.
    ByBlock,
    /// An DXF colour index (ACI), 1 to 255.
    Aci(u8),
    /// A 24-bit true colour.
    TrueColor(Rgb),
}

/// Colour used for ACI 7 and as the foreground default. White reads best on the dark background.
pub const FOREGROUND: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};

/// The RGB value of an ACI index, for the indices this module defines (1 to 9).
#[must_use]
pub fn aci_to_rgb(index: u8) -> Option<Rgb> {
    let (r, g, b) = match index {
        1 => (255, 0, 0),
        2 => (255, 255, 0),
        3 => (0, 255, 0),
        4 => (0, 255, 255),
        5 => (0, 0, 255),
        6 => (255, 0, 255),
        7 => return Some(FOREGROUND),
        8 => (128, 128, 128),
        9 => (192, 192, 192),
        _ => return None,
    };
    Some(Rgb { r, g, b })
}

/// Resolves a colour request.
///
/// `layer` is the entity's layer colour. `block` is the colour inherited from the
/// enclosing block reference, if any. Returns `None` when the colour depends on an
/// ACI index that this module does not define yet.
#[must_use]
pub fn resolve_color(spec: ColorSpec, layer: Rgb, block: Option<Rgb>) -> Option<Rgb> {
    match spec {
        ColorSpec::ByLayer => Some(layer),
        ColorSpec::ByBlock => Some(block.unwrap_or(FOREGROUND)),
        ColorSpec::Aci(0) => Some(block.unwrap_or(FOREGROUND)),
        ColorSpec::Aci(index) => aci_to_rgb(index),
        ColorSpec::TrueColor(c) => Some(c),
    }
}

/// Visibility flags for one layer. A layer is drawn when it is on and not frozen.
/// Locking does not hide anything, it only blocks edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerState {
    /// Whether the layer is switched on (group code 62 is negative when off).
    pub on: bool,
    /// Whether the layer is frozen.
    pub frozen: bool,
    /// Whether the layer is locked against edits.
    pub locked: bool,
}

impl Default for LayerState {
    fn default() -> Self {
        Self {
            on: true,
            frozen: false,
            locked: false,
        }
    }
}

impl LayerState {
    /// Whether entities on this layer are drawn.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.on && !self.frozen
    }
}

/// The effective dash scale for an entity: `LTSCALE` times the entity's own linetype scale.
/// Non-finite or non-positive inputs fall back to 1.0.
#[must_use]
pub fn effective_linetype_scale(ltscale: f64, entity_scale: f64) -> f64 {
    let product = ltscale * entity_scale;
    if product.is_finite() && product > 0.0 {
        product
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYER: Rgb = Rgb {
        r: 10,
        g: 20,
        b: 30,
    };
    const BLOCK: Rgb = Rgb { r: 1, g: 2, b: 3 };

    #[test]
    fn by_layer_uses_the_layer_colour() {
        assert_eq!(
            resolve_color(ColorSpec::ByLayer, LAYER, Some(BLOCK)),
            Some(LAYER)
        );
    }

    #[test]
    fn by_block_inherits_or_falls_back_to_foreground() {
        assert_eq!(
            resolve_color(ColorSpec::ByBlock, LAYER, Some(BLOCK)),
            Some(BLOCK)
        );
        assert_eq!(
            resolve_color(ColorSpec::ByBlock, LAYER, None),
            Some(FOREGROUND)
        );
        assert_eq!(
            resolve_color(ColorSpec::Aci(0), LAYER, Some(BLOCK)),
            Some(BLOCK)
        );
    }

    #[test]
    fn defined_aci_indices_resolve_and_others_do_not() {
        assert_eq!(aci_to_rgb(1), Some(Rgb { r: 255, g: 0, b: 0 }));
        assert_eq!(aci_to_rgb(5), Some(Rgb { r: 0, g: 0, b: 255 }));
        assert_eq!(aci_to_rgb(7), Some(FOREGROUND));
        assert_eq!(aci_to_rgb(10), None);
        assert_eq!(resolve_color(ColorSpec::Aci(200), LAYER, None), None);
    }

    #[test]
    fn true_colour_passes_through() {
        assert_eq!(
            resolve_color(ColorSpec::TrueColor(BLOCK), LAYER, None),
            Some(BLOCK)
        );
    }

    #[test]
    fn frozen_or_off_layers_are_hidden_and_locked_ones_are_not() {
        let mut s = LayerState::default();
        assert!(s.is_visible());
        s.frozen = true;
        assert!(!s.is_visible());
        s.frozen = false;
        s.on = false;
        assert!(!s.is_visible());
        s.on = true;
        s.locked = true;
        assert!(s.is_visible());
    }

    #[test]
    fn linetype_scale_falls_back_on_bad_input() {
        assert_eq!(effective_linetype_scale(2.0, 0.5), 1.0);
        assert_eq!(effective_linetype_scale(2.0, 3.0), 6.0);
        assert_eq!(effective_linetype_scale(f64::NAN, 1.0), 1.0);
        assert_eq!(effective_linetype_scale(-1.0, 1.0), 1.0);
    }
}
