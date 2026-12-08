//! Tool palettes (P11.3, model only): palette content, the set's rules, and drop-to-drawing
//! requests. Nothing here draws a window.

use mcad_ui::palette::{
    Action, DropRequest, Palette, PaletteError, PaletteSet, Tool, default_palettes, drop_tool,
};

/// The commands that the code registers today, as upper-case names.
const KNOWN: &[&str] = &[
    "LINE", "CIRCLE", "ARC", "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "TEXT", "LAYER", "BLOCK",
    "INSERT",
];

fn pal(name: &str) -> Palette {
    Palette {
        name: name.to_string(),
        tools: Vec::new(),
    }
}

#[test]
fn the_default_palettes_hold_drawing_and_modifying_tools() {
    let set = default_palettes();
    assert_eq!(set.names(), vec!["Draw", "Modify", "Blocks"]);
    assert_eq!(set.get("draw").expect("draw").tools.len(), 4);
    assert_eq!(set.get("MODIFY").expect("modify").tools.len(), 5);
}

#[test]
fn every_command_tool_in_the_defaults_is_a_known_command() {
    let set = default_palettes();
    for name in set.names() {
        for tool in &set.get(name).expect("palette").tools {
            if let Action::Command(cmd) = &tool.action {
                assert!(
                    KNOWN.iter().any(|k| k.eq_ignore_ascii_case(cmd)),
                    "{cmd} is not a registered command"
                );
            }
        }
    }
}

#[test]
fn a_palette_name_must_be_unique_and_not_blank() {
    let mut set = PaletteSet::new();
    set.add(pal("Draw")).expect("first");
    assert_eq!(
        set.add(pal("draw")).unwrap_err(),
        PaletteError::Duplicate("draw".to_string())
    );
    assert_eq!(set.add(pal("  ")).unwrap_err(), PaletteError::BlankName);
    assert_eq!(set.names(), vec!["Draw"]);
}

#[test]
fn a_palette_can_be_removed() {
    let mut set = default_palettes();
    assert!(set.remove("MODIFY"));
    assert!(!set.remove("Modify"));
    assert_eq!(set.names(), vec!["Draw", "Blocks"]);
}

#[test]
fn dropping_a_command_tool_asks_for_that_command_at_the_point() {
    let set = default_palettes();
    let req = drop_tool(&set, "Draw", 1, [10.0, 20.0], KNOWN).expect("drop");
    assert_eq!(
        req,
        DropRequest {
            command: "CIRCLE".to_string(),
            args: Vec::new(),
            point: [10.0, 20.0],
        }
    );
}

#[test]
fn dropping_a_block_tool_asks_for_an_insert_of_that_block() {
    let set = default_palettes();
    let req = drop_tool(&set, "Blocks", 0, [0.0, 0.0], KNOWN).expect("drop");
    assert_eq!(req.command, "INSERT");
    assert_eq!(req.args, vec!["SAMPLE_BLOCK".to_string()]);
}

#[test]
fn a_drop_on_a_missing_palette_or_tool_is_refused() {
    let set = default_palettes();
    assert!(matches!(
        drop_tool(&set, "Plotting", 0, [0.0, 0.0], KNOWN),
        Err(PaletteError::Unknown(_))
    ));
    assert!(matches!(
        drop_tool(&set, "Draw", 99, [0.0, 0.0], KNOWN),
        Err(PaletteError::Unknown(_))
    ));
}

#[test]
fn a_drop_of_an_unregistered_command_is_refused() {
    let mut set = PaletteSet::new();
    set.add(Palette {
        name: "Custom".to_string(),
        tools: vec![Tool {
            label: "Trim".to_string(),
            icon: "icon.trim".to_string(),
            action: Action::Command("TRIM".to_string()),
        }],
    })
    .expect("add");
    assert_eq!(
        drop_tool(&set, "Custom", 0, [0.0, 0.0], KNOWN).unwrap_err(),
        PaletteError::UnknownCommand("TRIM".to_string())
    );
}

#[test]
fn a_drop_at_a_point_that_is_not_finite_is_refused() {
    let set = default_palettes();
    assert_eq!(
        drop_tool(&set, "Draw", 0, [f64::NAN, 0.0], KNOWN).unwrap_err(),
        PaletteError::BadPoint
    );
    assert_eq!(
        drop_tool(&set, "Draw", 0, [0.0, f64::INFINITY], KNOWN).unwrap_err(),
        PaletteError::BadPoint
    );
}

#[test]
fn a_block_tool_with_a_blank_name_is_refused() {
    let mut set = PaletteSet::new();
    set.add(Palette {
        name: "Blank".to_string(),
        tools: vec![Tool {
            label: "Nothing".to_string(),
            icon: "icon.none".to_string(),
            action: Action::InsertBlock("   ".to_string()),
        }],
    })
    .expect("add");
    assert_eq!(
        drop_tool(&set, "Blank", 0, [0.0, 0.0], KNOWN).unwrap_err(),
        PaletteError::BlankBlock
    );
}
