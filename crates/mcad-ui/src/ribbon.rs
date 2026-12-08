//! Ribbon model for P11.1: tabs of panels of buttons, each button naming a command.
//!
//! This is data only. It does not draw anything, and the icons are identifiers that a later
//! artwork pass will fill in. The artwork is our own; nothing is copied from another product.

/// A button: a label, the command it runs, and the identifier of its icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    /// Text shown under the icon.
    pub label: String,
    /// The command name the button runs, in upper case.
    pub command: String,
    /// The icon identifier. Icons are not drawn yet, so this is only a key.
    pub icon: String,
}

/// A group of related buttons, with a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    /// The panel title.
    pub title: String,
    /// The buttons, in order.
    pub buttons: Vec<Button>,
}

/// One tab of the ribbon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RibbonTab {
    /// The tab title.
    pub title: String,
    /// The panels, in order.
    pub panels: Vec<Panel>,
}

/// The whole ribbon: its tabs, in order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ribbon {
    /// The tabs.
    pub tabs: Vec<RibbonTab>,
}

impl Ribbon {
    /// The commands named by the buttons that are not in `known`, in the order they appear.
    #[must_use]
    pub fn unknown_commands(&self, known: &[&str]) -> Vec<String> {
        self.tabs
            .iter()
            .flat_map(|t| t.panels.iter())
            .flat_map(|p| p.buttons.iter())
            .filter(|b| !known.iter().any(|k| k.eq_ignore_ascii_case(&b.command)))
            .map(|b| b.command.clone())
            .collect()
    }

    /// The number of buttons in the whole ribbon.
    #[must_use]
    pub fn button_count(&self) -> usize {
        self.tabs
            .iter()
            .flat_map(|t| t.panels.iter())
            .map(|p| p.buttons.len())
            .sum()
    }
}

fn button(label: &str, command: &str) -> Button {
    Button {
        label: label.to_string(),
        command: command.to_string(),
        icon: format!("icon.{}", command.to_ascii_lowercase()),
    }
}

/// The drafting ribbon: 2D creation, editing, and annotation commands that exist today.
#[must_use]
pub fn drafting_ribbon() -> Ribbon {
    Ribbon {
        tabs: vec![
            RibbonTab {
                title: "Home".to_string(),
                panels: vec![
                    Panel {
                        title: "Draw".to_string(),
                        buttons: vec![
                            button("Line", "LINE"),
                            button("Circle", "CIRCLE"),
                            button("Arc", "ARC"),
                        ],
                    },
                    Panel {
                        title: "Modify".to_string(),
                        buttons: vec![
                            button("Move", "MOVE"),
                            button("Copy", "COPY"),
                            button("Rotate", "ROTATE"),
                            button("Scale", "SCALE"),
                            button("Mirror", "MIRROR"),
                        ],
                    },
                    Panel {
                        title: "Annotate".to_string(),
                        buttons: vec![button("Text", "TEXT")],
                    },
                ],
            },
            RibbonTab {
                title: "Organise".to_string(),
                panels: vec![Panel {
                    title: "Layers and blocks".to_string(),
                    buttons: vec![
                        button("Layer", "LAYER"),
                        button("Block", "BLOCK"),
                        button("Insert", "INSERT"),
                    ],
                }],
            },
        ],
    }
}

/// The modelling ribbon. It has no commands yet, so its buttons are only the 3D tools that
/// exist as data (the solids and the booleans), and nothing here is wired to a command handler.
#[must_use]
pub fn modelling_ribbon() -> Ribbon {
    Ribbon {
        tabs: vec![RibbonTab {
            title: "Solid".to_string(),
            panels: vec![Panel {
                title: "Primitives".to_string(),
                buttons: vec![button("Box", "BOX"), button("Cylinder", "CYLINDER")],
            }],
        }],
    }
}
