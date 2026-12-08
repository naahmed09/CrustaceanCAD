//! Workspaces for P11.1: a named ribbon and theme, and switching between them.
//!
//! The set keeps an active workspace and remembers the one before it, so the user can switch
//! back. Names are compared without regard to case. This is model only: nothing is drawn.

use crate::ribbon::{Ribbon, drafting_ribbon, modelling_ribbon};
use crate::theme::{DARK, LIGHT, Theme};

/// One workspace: its name, its ribbon, and its theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Workspace {
    /// The name shown to the user. Unique in a set, without regard to case.
    pub name: String,
    /// The ribbon for this workspace.
    pub ribbon: Ribbon,
    /// The theme for this workspace.
    pub theme: Theme,
}

/// Why a workspace set could not be made or switched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceError {
    /// A set needs at least one workspace.
    Empty,
    /// Two workspaces share a name, without regard to case.
    Duplicate(String),
    /// No workspace has this name.
    Unknown(String),
    /// A workspace name is blank.
    BlankName,
}

impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorkspaceError::Empty => write!(f, "a workspace set needs at least one workspace"),
            WorkspaceError::Duplicate(n) => write!(f, "workspace {n} is already in the set"),
            WorkspaceError::Unknown(n) => write!(f, "no workspace named {n}"),
            WorkspaceError::BlankName => write!(f, "a workspace name cannot be blank"),
        }
    }
}

impl std::error::Error for WorkspaceError {}

/// The workspaces, with the active one and the one before it.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceSet {
    workspaces: Vec<Workspace>,
    active: usize,
    previous: Option<usize>,
}

impl WorkspaceSet {
    /// A set with `workspaces`, where the first is active.
    ///
    /// # Errors
    ///
    /// Returns [`WorkspaceError::Empty`] for no workspaces, [`WorkspaceError::BlankName`] for a
    /// blank name, and [`WorkspaceError::Duplicate`] for a repeated name.
    pub fn new(workspaces: Vec<Workspace>) -> Result<Self, WorkspaceError> {
        if workspaces.is_empty() {
            return Err(WorkspaceError::Empty);
        }
        for (i, w) in workspaces.iter().enumerate() {
            if w.name.trim().is_empty() {
                return Err(WorkspaceError::BlankName);
            }
            if workspaces[..i]
                .iter()
                .any(|o| o.name.eq_ignore_ascii_case(&w.name))
            {
                return Err(WorkspaceError::Duplicate(w.name.clone()));
            }
        }
        Ok(Self {
            workspaces,
            active: 0,
            previous: None,
        })
    }

    /// The default set: a drafting workspace on the light theme, and a modelling workspace on the
    /// dark theme. Both ribbons are built from the data in [`crate::ribbon`].
    #[must_use]
    pub fn default_set() -> Self {
        Self {
            workspaces: vec![
                Workspace {
                    name: "Drafting".to_string(),
                    ribbon: drafting_ribbon(),
                    theme: LIGHT,
                },
                Workspace {
                    name: "Modelling".to_string(),
                    ribbon: modelling_ribbon(),
                    theme: DARK,
                },
            ],
            active: 0,
            previous: None,
        }
    }

    /// The names of the workspaces, in order.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.workspaces.iter().map(|w| w.name.as_str()).collect()
    }

    /// The active workspace.
    #[must_use]
    pub fn active(&self) -> &Workspace {
        &self.workspaces[self.active]
    }

    /// Makes the workspace with this name active. The one left behind becomes the previous one.
    ///
    /// # Errors
    ///
    /// Returns [`WorkspaceError::Unknown`] when no workspace has the name.
    pub fn switch(&mut self, name: &str) -> Result<&Workspace, WorkspaceError> {
        let index = self
            .workspaces
            .iter()
            .position(|w| w.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| WorkspaceError::Unknown(name.to_string()))?;
        if index != self.active {
            self.previous = Some(self.active);
            self.active = index;
        }
        Ok(&self.workspaces[self.active])
    }

    /// Switches back to the workspace that was active before the last switch. Returns `None`
    /// when there is no such workspace.
    pub fn switch_back(&mut self) -> Option<&Workspace> {
        let prev = self.previous?;
        self.previous = Some(self.active);
        self.active = prev;
        Some(&self.workspaces[self.active])
    }
}
