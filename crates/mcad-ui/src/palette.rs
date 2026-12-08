//! Tool palettes for P11.3: named palettes of tools, and the request made when a tool is dropped
//! on the drawing.
//!
//! This is model only. A drop becomes a [`DropRequest`] that the command layer runs, so the
//! behaviour can be tested without a window. Palette content is ours.

/// What a tool does when it is dropped on the drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Run a command, with the drop point as its first input.
    Command(String),
    /// Insert a block reference by name, at the drop point.
    InsertBlock(String),
}

/// One tool in a palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    /// The label shown under the icon.
    pub label: String,
    /// The icon identifier. Icons are not drawn yet, so this is only a key.
    pub icon: String,
    /// What the tool does.
    pub action: Action,
}

/// A named palette of tools, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    /// The palette name. Unique in a set, without regard to case.
    pub name: String,
    /// The tools, in order.
    pub tools: Vec<Tool>,
}

/// The command request that a drop produces.
#[derive(Debug, Clone, PartialEq)]
pub struct DropRequest {
    /// The command to run, in upper case.
    pub command: String,
    /// Arguments after the command. A block insert passes the block name here.
    pub args: Vec<String>,
    /// The drop point, in drawing coordinates.
    pub point: [f64; 2],
}

/// Why a palette operation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteError {
    /// A palette with this name is already in the set.
    Duplicate(String),
    /// No palette has this name.
    Unknown(String),
    /// A name is blank.
    BlankName,
    /// The tool runs a command that is not known.
    UnknownCommand(String),
    /// The drop point is not finite.
    BadPoint,
    /// A block name is blank.
    BlankBlock,
}

impl std::fmt::Display for PaletteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PaletteError::Duplicate(n) => write!(f, "palette {n} is already in the set"),
            PaletteError::Unknown(n) => write!(f, "no palette named {n}"),
            PaletteError::BlankName => write!(f, "a palette name cannot be blank"),
            PaletteError::UnknownCommand(c) => write!(f, "{c} is not a known command"),
            PaletteError::BadPoint => write!(f, "the drop point is not a finite position"),
            PaletteError::BlankBlock => write!(f, "a block name cannot be blank"),
        }
    }
}

impl std::error::Error for PaletteError {}

/// The palettes, in order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PaletteSet {
    palettes: Vec<Palette>,
}

impl PaletteSet {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a palette.
    ///
    /// # Errors
    ///
    /// Returns [`PaletteError::BlankName`] for a blank name and [`PaletteError::Duplicate`] for a
    /// name already used, without regard to case.
    pub fn add(&mut self, palette: Palette) -> Result<(), PaletteError> {
        if palette.name.trim().is_empty() {
            return Err(PaletteError::BlankName);
        }
        if self
            .palettes
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(&palette.name))
        {
            return Err(PaletteError::Duplicate(palette.name));
        }
        self.palettes.push(palette);
        Ok(())
    }

    /// The palette with this name, without regard to case.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Palette> {
        self.palettes
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }

    /// The palette names, in order.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.palettes.iter().map(|p| p.name.as_str()).collect()
    }

    /// Removes a palette. Returns whether it was there.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.palettes.len();
        self.palettes.retain(|p| !p.name.eq_ignore_ascii_case(name));
        self.palettes.len() != before
    }
}

/// Resolves a drop of tool `index` from palette `palette` onto the drawing at `point`.
///
/// # Errors
///
/// Returns [`PaletteError::Unknown`] when the palette or the tool index does not exist,
/// [`PaletteError::UnknownCommand`] when the command is not in `known`, [`PaletteError::BlankBlock`]
/// for a blank block name, and [`PaletteError::BadPoint`] for a point that is not finite.
pub fn drop_tool(
    set: &PaletteSet,
    palette: &str,
    index: usize,
    point: [f64; 2],
    known: &[&str],
) -> Result<DropRequest, PaletteError> {
    if !point[0].is_finite() || !point[1].is_finite() {
        return Err(PaletteError::BadPoint);
    }
    let pal = set
        .get(palette)
        .ok_or_else(|| PaletteError::Unknown(palette.to_string()))?;
    let tool = pal
        .tools
        .get(index)
        .ok_or_else(|| PaletteError::Unknown(format!("{palette}[{index}]")))?;
    match &tool.action {
        Action::Command(cmd) => {
            let name = known
                .iter()
                .find(|k| k.eq_ignore_ascii_case(cmd))
                .map(|k| k.to_ascii_uppercase())
                .ok_or_else(|| PaletteError::UnknownCommand(cmd.to_ascii_uppercase()))?;
            Ok(DropRequest {
                command: name,
                args: Vec::new(),
                point,
            })
        }
        Action::InsertBlock(block) => {
            if block.trim().is_empty() {
                return Err(PaletteError::BlankBlock);
            }
            Ok(DropRequest {
                command: "INSERT".to_string(),
                args: vec![block.trim().to_ascii_uppercase()],
                point,
            })
        }
    }
}

fn command_tool(label: &str, command: &str) -> Tool {
    Tool {
        label: label.to_string(),
        icon: format!("icon.{}", command.to_ascii_lowercase()),
        action: Action::Command(command.to_string()),
    }
}

/// The default palettes: drawing, modifying, and one block tool that needs a block library.
#[must_use]
pub fn default_palettes() -> PaletteSet {
    let mut set = PaletteSet::new();
    let draw = Palette {
        name: "Draw".to_string(),
        tools: vec![
            command_tool("Line", "LINE"),
            command_tool("Circle", "CIRCLE"),
            command_tool("Arc", "ARC"),
            command_tool("Text", "TEXT"),
        ],
    };
    let modify = Palette {
        name: "Modify".to_string(),
        tools: vec![
            command_tool("Move", "MOVE"),
            command_tool("Copy", "COPY"),
            command_tool("Rotate", "ROTATE"),
            command_tool("Scale", "SCALE"),
            command_tool("Mirror", "MIRROR"),
        ],
    };
    let blocks = Palette {
        name: "Blocks".to_string(),
        tools: vec![Tool {
            label: "Sample block".to_string(),
            icon: "icon.sample_block".to_string(),
            action: Action::InsertBlock("SAMPLE_BLOCK".to_string()),
        }],
    };
    // The names are distinct, so these adds cannot fail.
    for p in [draw, modify, blocks] {
        let _ = set.add(p);
    }
    set
}
