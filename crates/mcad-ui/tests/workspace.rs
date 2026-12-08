//! Ribbon, workspaces and themes (P11.1, model only): switching, refusals, the default ribbon's
//! commands, and theme contrast. Nothing here draws a window.

use mcad_ui::ribbon::{Button, Panel, Ribbon, RibbonTab, drafting_ribbon, modelling_ribbon};
use mcad_ui::theme::{DARK, LIGHT, contrast};
use mcad_ui::workspace::{Workspace, WorkspaceError, WorkspaceSet};

/// The commands that the code registers today, as upper-case names. The default ribbon must use
/// only these.
const KNOWN: &[&str] = &[
    "LINE", "CIRCLE", "ARC", "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "TEXT", "LAYER", "BLOCK",
    "INSERT",
];

fn ws(name: &str) -> Workspace {
    Workspace {
        name: name.to_string(),
        ribbon: Ribbon::default(),
        theme: LIGHT,
    }
}

#[test]
fn the_default_set_starts_on_drafting() {
    let set = WorkspaceSet::default_set();
    assert_eq!(set.names(), vec!["Drafting", "Modelling"]);
    assert_eq!(set.active().name, "Drafting");
    assert_eq!(set.active().theme, LIGHT);
}

#[test]
fn switching_is_case_insensitive_and_remembers_the_previous_workspace() {
    let mut set = WorkspaceSet::default_set();
    assert_eq!(set.switch("modelling").expect("switch").name, "Modelling");
    assert_eq!(set.active().theme, DARK);
    assert_eq!(set.switch_back().expect("back").name, "Drafting");
    assert_eq!(set.switch_back().expect("forward").name, "Modelling");
}

#[test]
fn switching_to_the_active_workspace_keeps_the_previous_one() {
    let mut set = WorkspaceSet::default_set();
    set.switch("Drafting").expect("same");
    assert!(
        set.switch_back().is_none(),
        "no switch happened, so nothing to go back to"
    );
}

#[test]
fn an_unknown_workspace_is_refused_and_nothing_changes() {
    let mut set = WorkspaceSet::default_set();
    assert_eq!(
        set.switch("Plotting").unwrap_err(),
        WorkspaceError::Unknown("Plotting".to_string())
    );
    assert_eq!(set.active().name, "Drafting");
}

#[test]
fn an_empty_set_is_refused() {
    assert_eq!(
        WorkspaceSet::new(Vec::new()).unwrap_err(),
        WorkspaceError::Empty
    );
}

#[test]
fn a_duplicate_name_is_refused_without_regard_to_case() {
    assert_eq!(
        WorkspaceSet::new(vec![ws("Draft"), ws("draft")]).unwrap_err(),
        WorkspaceError::Duplicate("draft".to_string())
    );
}

#[test]
fn a_blank_name_is_refused() {
    assert_eq!(
        WorkspaceSet::new(vec![ws("   ")]).unwrap_err(),
        WorkspaceError::BlankName
    );
}

#[test]
fn the_drafting_ribbon_uses_only_registered_commands() {
    let r = drafting_ribbon();
    assert_eq!(r.tabs.len(), 2);
    assert!(r.button_count() >= 10);
    assert!(
        r.unknown_commands(KNOWN).is_empty(),
        "{:?}",
        r.unknown_commands(KNOWN)
    );
    for tab in &r.tabs {
        for panel in &tab.panels {
            for b in &panel.buttons {
                assert!(!b.label.trim().is_empty());
                assert!(b.icon.starts_with("icon."));
            }
        }
    }
}

#[test]
fn the_modelling_ribbon_names_commands_that_are_not_registered_yet() {
    // The solid commands are data only. This test records the gap rather than hiding it.
    let r = modelling_ribbon();
    assert_eq!(
        r.unknown_commands(KNOWN),
        vec!["BOX".to_string(), "CYLINDER".to_string()]
    );
}

#[test]
fn an_unknown_command_in_a_custom_ribbon_is_reported() {
    let r = Ribbon {
        tabs: vec![RibbonTab {
            title: "Custom".to_string(),
            panels: vec![Panel {
                title: "P".to_string(),
                buttons: vec![Button {
                    label: "Trim".to_string(),
                    command: "TRIM".to_string(),
                    icon: "icon.trim".to_string(),
                }],
            }],
        }],
    };
    assert_eq!(r.unknown_commands(KNOWN), vec!["TRIM".to_string()]);
}

#[test]
fn both_themes_keep_text_readable_on_their_panels() {
    for t in [LIGHT, DARK] {
        let ratio = contrast(t.text, t.panel);
        assert!(
            ratio >= 4.5,
            "{} text on panel is {ratio:.2}:1, below 4.5:1",
            t.name
        );
        let accent = contrast(t.accent, t.panel);
        assert!(
            accent >= 3.0,
            "{} accent on panel is {accent:.2}:1, below 3:1",
            t.name
        );
    }
}

#[test]
fn contrast_is_symmetric_and_spans_one_to_twenty_one() {
    let black = [0, 0, 0];
    let white = [255, 255, 255];
    assert!((contrast(black, white) - 21.0).abs() < 1e-9);
    assert!((contrast(white, black) - contrast(black, white)).abs() < 1e-12);
    assert!((contrast(white, white) - 1.0).abs() < 1e-12);
}
