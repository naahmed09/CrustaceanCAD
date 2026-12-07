//! Read-only layer panel and model/layout tabs (P3.9, model only).
//!
//! These functions build the rows a panel draws. They do not draw anything, so
//! they can be tested without a window.

use mcad_render::style::{LayerState, Rgb};

/// One row of the read-only layer panel.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerRow {
    /// Layer name.
    pub name: String,
    /// Layer colour.
    pub color: Rgb,
    /// Layer state.
    pub state: LayerState,
    /// Whether the layer is drawn.
    pub visible: bool,
}

/// Builds the layer rows, sorted by name without regard to case.
#[must_use]
pub fn layer_rows(layers: &[(String, Rgb, LayerState)]) -> Vec<LayerRow> {
    let mut rows: Vec<LayerRow> = layers
        .iter()
        .map(|(name, color, state)| LayerRow {
            name: name.clone(),
            color: *color,
            state: *state,
            visible: state.is_visible(),
        })
        .collect();
    rows.sort_by(|a, b| {
        a.name
            .to_ascii_uppercase()
            .cmp(&b.name.to_ascii_uppercase())
    });
    rows
}

/// One tab in the bottom bar: the Model tab, then the layouts in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// Tab label.
    pub label: String,
    /// Whether this is the Model tab.
    pub is_model: bool,
}

/// Builds the tab list. Model always comes first, followed by the other layouts in the order given.
#[must_use]
pub fn tabs(layout_names: &[&str]) -> Vec<Tab> {
    let mut out = vec![Tab {
        label: "Model".to_string(),
        is_model: true,
    }];
    out.extend(
        layout_names
            .iter()
            .filter(|n| !n.eq_ignore_ascii_case("Model"))
            .map(|n| Tab {
                label: (*n).to_string(),
                is_model: false,
            }),
    );
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };

    #[test]
    fn rows_are_sorted_case_insensitively_and_show_visibility() {
        let frozen = LayerState {
            on: true,
            frozen: true,
            locked: false,
        };
        let rows = layer_rows(&[
            ("walls".to_string(), RED, LayerState::default()),
            ("Annotation".to_string(), RED, frozen),
        ]);
        assert_eq!(rows[0].name, "Annotation");
        assert!(!rows[0].visible);
        assert!(rows[1].visible);
    }

    #[test]
    fn model_tab_comes_first_once() {
        let t = tabs(&["A3", "model", "Detail"]);
        assert_eq!(t.len(), 3);
        assert!(t[0].is_model);
        assert_eq!(t[1].label, "A3");
    }
}
