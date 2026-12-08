//! Layout and hit testing for the ribbon and tool palettes (P11.5 item 5).
//!
//! Everything here is geometry in logical pixels. A renderer draws the rectangles this module
//! computes, and a pointer event is answered with [`RibbonLayout::hit`] or [`palette_hit`]. The
//! rectangles are computed from the model, so the layout can be tested without a window. How the
//! rectangles look is not tested: that rendering has not been viewed.

use crate::palette::{Palette, Tool};
use crate::ribbon::Ribbon;

/// An axis-aligned rectangle in logical pixels, with its top-left corner at (`x`, `y`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Rect {
    /// Whether the point is inside the rectangle. The left and top edges are inside; the right
    /// and bottom edges are not, so neighbouring rectangles do not both claim a point.
    #[must_use]
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// Sizes used by the layout. The defaults are ours and are not measured against any screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Height of the tab strip.
    pub tab_height: f64,
    /// Padding inside a panel, and between panels.
    pub padding: f64,
    /// Height of a panel's title line.
    pub panel_title_height: f64,
    /// Width of one ribbon button.
    pub button_width: f64,
    /// Height of one ribbon button.
    pub button_height: f64,
    /// Width of one palette cell.
    pub cell_size: f64,
    /// Number of palette cells in a row.
    pub palette_columns: usize,
    /// Approximate width of one character of a title, used to size tabs and panels.
    pub char_width: f64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            tab_height: 24.0,
            padding: 6.0,
            panel_title_height: 16.0,
            button_width: 64.0,
            button_height: 56.0,
            cell_size: 56.0,
            palette_columns: 4,
            char_width: 7.0,
        }
    }
}

/// What a pointer position on the ribbon is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RibbonHit {
    /// A tab in the tab strip.
    Tab(usize),
    /// A button in the active tab. The indices are into the active tab's panels and buttons.
    Button {
        /// Index of the panel in the active tab.
        panel: usize,
        /// Index of the button in that panel.
        button: usize,
    },
}

/// Where each part of the ribbon is drawn for one active tab.
#[derive(Debug, Clone, PartialEq)]
pub struct RibbonLayout {
    /// Index of the active tab.
    pub active: usize,
    /// One rectangle per tab, in tab order.
    pub tabs: Vec<Rect>,
    /// One rectangle per panel of the active tab.
    pub panels: Vec<Rect>,
    /// One rectangle per button of the active tab, as `(panel, button, rect)`.
    pub buttons: Vec<(usize, usize, Rect)>,
}

impl RibbonLayout {
    /// The part of the ribbon at a point, or `None` for empty space.
    #[must_use]
    pub fn hit(&self, px: f64, py: f64) -> Option<RibbonHit> {
        if let Some(i) = self.tabs.iter().position(|r| r.contains(px, py)) {
            return Some(RibbonHit::Tab(i));
        }
        self.buttons
            .iter()
            .find(|(_, _, r)| r.contains(px, py))
            .map(|&(panel, button, _)| RibbonHit::Button { panel, button })
    }

    /// The command of the button at a point, looked up in `ribbon`. `None` if the point is not
    /// on a button.
    #[must_use]
    pub fn command_at<'a>(&self, ribbon: &'a Ribbon, px: f64, py: f64) -> Option<&'a str> {
        match self.hit(px, py)? {
            RibbonHit::Tab(_) => None,
            RibbonHit::Button { panel, button } => ribbon
                .tabs
                .get(self.active)?
                .panels
                .get(panel)?
                .buttons
                .get(button)
                .map(|b| b.command.as_str()),
        }
    }
}

/// Lays out the ribbon with its top-left corner at (`x`, `y`), showing tab `active`. A tab
/// index past the end selects the first tab. An empty ribbon has an empty layout.
#[must_use]
pub fn ribbon_layout(ribbon: &Ribbon, active: usize, x: f64, y: f64, m: &Metrics) -> RibbonLayout {
    let mut out = RibbonLayout {
        active: 0,
        tabs: Vec::new(),
        panels: Vec::new(),
        buttons: Vec::new(),
    };
    if ribbon.tabs.is_empty() {
        return out;
    }
    let active = if active < ribbon.tabs.len() {
        active
    } else {
        0
    };
    out.active = active;

    let mut tab_x = x;
    for tab in &ribbon.tabs {
        let w = text_width(&tab.title, m) + 2.0 * m.padding;
        out.tabs.push(Rect {
            x: tab_x,
            y,
            w,
            h: m.tab_height,
        });
        tab_x += w;
    }

    let body_y = y + m.tab_height;
    let panel_h = m.panel_title_height + m.button_height + 2.0 * m.padding;
    let mut panel_x = x + m.padding;
    if let Some(tab) = ribbon.tabs.get(active) {
        for (pi, panel) in tab.panels.iter().enumerate() {
            let buttons_w = panel.buttons.len() as f64 * m.button_width;
            let w = (buttons_w.max(text_width(&panel.title, m))) + 2.0 * m.padding;
            let rect = Rect {
                x: panel_x,
                y: body_y + m.padding,
                w,
                h: panel_h,
            };
            for (bi, _) in panel.buttons.iter().enumerate() {
                out.buttons.push((
                    pi,
                    bi,
                    Rect {
                        x: rect.x + m.padding + bi as f64 * m.button_width,
                        y: rect.y + m.panel_title_height + m.padding,
                        w: m.button_width,
                        h: m.button_height,
                    },
                ));
            }
            out.panels.push(rect);
            panel_x += w + m.padding;
        }
    }
    out
}

/// The cell rectangles of a palette, in tool order, laid out in rows of
/// `m.palette_columns` cells with the top-left corner at (`x`, `y`).
#[must_use]
pub fn palette_cells(palette: &Palette, x: f64, y: f64, m: &Metrics) -> Vec<Rect> {
    let columns = m.palette_columns.max(1);
    (0..palette.tools.len())
        .map(|i| {
            let col = i % columns;
            let row = i / columns;
            Rect {
                x: x + col as f64 * m.cell_size,
                y: y + row as f64 * m.cell_size,
                w: m.cell_size,
                h: m.cell_size,
            }
        })
        .collect()
}

/// The index of the tool under a point, or `None` when the point is outside every cell.
#[must_use]
pub fn palette_hit<'a>(
    palette: &'a Palette,
    x: f64,
    y: f64,
    px: f64,
    py: f64,
    m: &Metrics,
) -> Option<(usize, &'a Tool)> {
    let i = palette_cells(palette, x, y, m)
        .iter()
        .position(|r| r.contains(px, py))?;
    palette.tools.get(i).map(|t| (i, t))
}

/// A rough width for a title: characters times the character width. Real text measurement needs
/// the font, which is not chosen yet.
fn text_width(text: &str, m: &Metrics) -> f64 {
    text.chars().count() as f64 * m.char_width
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{Action, Palette, Tool};
    use crate::ribbon::drafting_ribbon;

    fn tool(label: &str) -> Tool {
        Tool {
            label: label.to_string(),
            icon: String::new(),
            action: Action::Command("LINE".to_string()),
        }
    }

    #[test]
    fn contains_includes_left_top_and_excludes_right_bottom() {
        let r = Rect {
            x: 10.0,
            y: 10.0,
            w: 5.0,
            h: 5.0,
        };
        assert!(r.contains(10.0, 10.0));
        assert!(r.contains(14.9, 14.9));
        assert!(!r.contains(15.0, 12.0));
        assert!(!r.contains(12.0, 15.0));
    }

    #[test]
    fn ribbon_has_one_rect_per_tab_and_panel_and_button() {
        let ribbon = drafting_ribbon();
        let m = Metrics::default();
        let lay = ribbon_layout(&ribbon, 0, 0.0, 0.0, &m);
        assert_eq!(lay.tabs.len(), ribbon.tabs.len());
        let home = &ribbon.tabs[0];
        assert_eq!(lay.panels.len(), home.panels.len());
        let home_buttons: usize = home.panels.iter().map(|p| p.buttons.len()).sum();
        assert_eq!(lay.buttons.len(), home_buttons);
    }

    #[test]
    fn tabs_and_panels_do_not_overlap() {
        let ribbon = drafting_ribbon();
        let lay = ribbon_layout(&ribbon, 0, 0.0, 0.0, &Metrics::default());
        for pair in lay.tabs.windows(2) {
            assert!(pair[0].x + pair[0].w <= pair[1].x + 1e-9);
        }
        for pair in lay.panels.windows(2) {
            assert!(pair[0].x + pair[0].w <= pair[1].x + 1e-9);
        }
    }

    #[test]
    fn a_click_on_a_button_gives_its_command() {
        let ribbon = drafting_ribbon();
        let m = Metrics::default();
        let lay = ribbon_layout(&ribbon, 0, 0.0, 0.0, &m);
        let (_, _, first) = lay.buttons[0];
        let cx = first.x + first.w / 2.0;
        let cy = first.y + first.h / 2.0;
        assert_eq!(lay.command_at(&ribbon, cx, cy), Some("LINE"));
        assert_eq!(
            lay.hit(cx, cy),
            Some(RibbonHit::Button {
                panel: 0,
                button: 0
            })
        );
    }

    #[test]
    fn a_click_on_a_tab_selects_that_tab_and_empty_space_hits_nothing() {
        let ribbon = drafting_ribbon();
        let m = Metrics::default();
        let lay = ribbon_layout(&ribbon, 0, 0.0, 0.0, &m);
        let t1 = lay.tabs[1];
        assert_eq!(lay.hit(t1.x + 1.0, t1.y + 1.0), Some(RibbonHit::Tab(1)));
        assert_eq!(lay.hit(-5.0, -5.0), None);
        assert_eq!(lay.command_at(&ribbon, -5.0, -5.0), None);
    }

    #[test]
    fn switching_tab_changes_the_buttons_laid_out() {
        let ribbon = drafting_ribbon();
        let m = Metrics::default();
        let other = ribbon_layout(&ribbon, 1, 0.0, 0.0, &m);
        assert_eq!(other.active, 1);
        assert_eq!(other.panels.len(), ribbon.tabs[1].panels.len());
        let bad = ribbon_layout(&ribbon, 99, 0.0, 0.0, &m);
        assert_eq!(bad.active, 0);
    }

    #[test]
    fn an_empty_ribbon_has_an_empty_layout() {
        let lay = ribbon_layout(&Ribbon::default(), 0, 0.0, 0.0, &Metrics::default());
        assert!(lay.tabs.is_empty());
        assert_eq!(lay.hit(1.0, 1.0), None);
    }

    #[test]
    fn palette_cells_wrap_into_rows() {
        let palette = Palette {
            name: "P".to_string(),
            tools: (0..6).map(|i| tool(&i.to_string())).collect(),
        };
        let m = Metrics {
            palette_columns: 4,
            cell_size: 10.0,
            ..Metrics::default()
        };
        let cells = palette_cells(&palette, 0.0, 0.0, &m);
        assert_eq!(cells.len(), 6);
        assert_eq!((cells[4].x, cells[4].y), (0.0, 10.0));
        assert_eq!((cells[3].x, cells[3].y), (30.0, 0.0));
    }

    #[test]
    fn palette_hit_finds_the_tool_under_the_point() {
        let palette = Palette {
            name: "P".to_string(),
            tools: vec![tool("a"), tool("b"), tool("c")],
        };
        let m = Metrics {
            palette_columns: 2,
            cell_size: 10.0,
            ..Metrics::default()
        };
        let hit = palette_hit(&palette, 0.0, 0.0, 15.0, 5.0, &m);
        assert_eq!(
            hit.map(|(i, t)| (i, t.label.clone())),
            Some((1, "b".to_string()))
        );
        assert!(palette_hit(&palette, 0.0, 0.0, 25.0, 5.0, &m).is_none());
    }
}
