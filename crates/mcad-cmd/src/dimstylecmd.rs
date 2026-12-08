//! DIMSTYLE on the command line: list the styles, create one from the current style, make one
//! current, or set a variable in the current style (ADR-0016, ADR-0017).
//!
//! Styles are database objects. Changing a variable regenerates the stored dimensions that use
//! the style, as one undo step.

use mcad_db::dimstyle::{DimStyle, parse_value, var};

use crate::dimcmd::regenerate_style;
use crate::{Document, Outcome, Session};

/// Registers DIMSTYLE.
pub fn install(session: &mut Session) {
    session.register("DIMSTYLE", dimstyle_cmd);
}

const ASK_OPTION: &str = "Enter a dimension style option [Create/Set/Variable/List] <List>:";

fn set_stage(s: &mut Session, stage: &str) {
    let scratch = s.scratch();
    scratch.clear();
    scratch.push(stage.to_string());
}

fn dimstyle_cmd(s: &mut Session, text: &str) -> Outcome {
    if s.is_starting() {
        if s.document().is_none() {
            return Outcome::Error("no drawing is open".to_string());
        }
        set_stage(s, "option");
        return Outcome::Ask(ASK_OPTION.to_string());
    }
    let stage = s.scratch().first().cloned().unwrap_or_default();
    let text = text.trim();
    match stage.as_str() {
        "option" => option(s, text),
        "create" => create(s, text),
        "set" => set_current(s, text),
        "variable" => variable_name(s, text),
        "value" => variable_value(s, text),
        _ => Outcome::Error("DIMSTYLE lost its place. Start the command again.".to_string()),
    }
}

fn option(s: &mut Session, text: &str) -> Outcome {
    match text.to_ascii_uppercase().as_str() {
        "" | "L" | "LIST" => {
            list(s);
            Outcome::Done
        }
        "C" | "CREATE" => {
            set_stage(s, "create");
            Outcome::Ask("Enter new dimension style name:".to_string())
        }
        "S" | "SET" => {
            set_stage(s, "set");
            Outcome::Ask("Enter name of the style to make current:".to_string())
        }
        "V" | "VARIABLE" => {
            set_stage(s, "variable");
            Outcome::Ask("Enter the variable name, such as DIMASZ:".to_string())
        }
        _ => Outcome::Ask(format!("{text} is not an option. {ASK_OPTION}")),
    }
}

/// Lists every style with the variables it sets itself. The current style is marked.
fn list(s: &mut Session) {
    let Some(doc) = s.document() else {
        return;
    };
    let current = doc.current_dim_style();
    let mut lines = Vec::new();
    for style in doc.dim_styles().iter() {
        let mark = if style.name == current {
            " (current)"
        } else {
            ""
        };
        lines.push(format!("{}{mark}", style.name));
        for (name, value) in style.own_values() {
            lines.push(format!("  {name} = {value}"));
        }
    }
    for line in lines {
        s.note(&line);
    }
}

fn create(s: &mut Session, text: &str) -> Outcome {
    let name = text.to_ascii_uppercase();
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    if name.is_empty() {
        return Outcome::Ask("Enter new dimension style name:".to_string());
    }
    if doc.dim_styles().get(&name).is_some() {
        return Outcome::Ask(format!(
            "Style {name} already exists. Enter new dimension style name:"
        ));
    }
    // A new style inherits every value it does not set from the current one.
    let current = doc.current_dim_style();
    let mut style = DimStyle::new(&name);
    style.parent = Some(current);
    if let Err(e) = doc.store_dim_style(style) {
        return Outcome::Error(e);
    }
    if let Err(e) = doc.set_current_dim_style(&name) {
        return Outcome::Error(e);
    }
    Outcome::Done
}

fn set_current(s: &mut Session, text: &str) -> Outcome {
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    match doc.set_current_dim_style(text) {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Ask(format!("{e}. Enter name of the style to make current:")),
    }
}

fn variable_name(s: &mut Session, text: &str) -> Outcome {
    let name = text.to_ascii_uppercase();
    if var(&name).is_none() {
        return Outcome::Ask(format!(
            "{name} is not a modelled dimension variable. Enter the variable name, such as DIMASZ:"
        ));
    }
    let scratch = s.scratch();
    scratch.clear();
    scratch.push("value".to_string());
    scratch.push(name.clone());
    Outcome::Ask(format!("Enter new value for {name}:"))
}

fn variable_value(s: &mut Session, text: &str) -> Outcome {
    let Some(name) = s.scratch().get(1).cloned() else {
        return Outcome::Error("DIMSTYLE lost the variable name. Start again.".to_string());
    };
    let Some(v) = var(&name) else {
        return Outcome::Error(format!("{name} is not a dimension variable"));
    };
    let value = match parse_value(v.kind, text) {
        Ok(value) => value,
        Err(e) => return Outcome::Ask(format!("{e}. Enter new value for {name}:")),
    };
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    match set_value(doc, &name, value) {
        Ok(count) => {
            s.note(&format!("Regenerated {count} dimension(s)."));
            Outcome::Done
        }
        Err(e) => Outcome::Error(e),
    }
}

/// Sets a variable in the current style, stores it, and regenerates the dimensions using it.
fn set_value(
    doc: &mut Document,
    name: &str,
    value: mcad_db::dimstyle::DimValue,
) -> Result<usize, String> {
    let current = doc.current_dim_style();
    let mut style = match doc.dim_styles().get(&current) {
        Some(style) => style.clone(),
        None => DimStyle::new(&current),
    };
    style.set_value(name, value).map_err(|e| e.to_string())?;
    doc.store_dim_style(style)?;
    regenerate_style(doc, &current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_db::{Database, Entity};

    fn session() -> Session {
        let mut s = Session::new();
        crate::dbcmd::install(&mut s);
        s.attach_document(Database::new());
        s
    }

    fn typed(s: &mut Session, script: &str) -> Vec<Outcome> {
        script.lines().map(|l| s.input(l)).collect()
    }

    fn texts(s: &Session) -> Vec<String> {
        let Some(doc) = s.document() else {
            return Vec::new();
        };
        doc.db
            .objects()
            .filter_map(|r| match &r.kind {
                mcad_db::ObjectKind::Entity {
                    geometry: Entity::Text { value, .. },
                    ..
                } => Some(value.clone()),
                _ => None,
            })
            .collect()
    }

    fn dimension_count(s: &Session) -> usize {
        s.document().map_or(0, |d| {
            d.db.objects()
                .filter(|r| matches!(r.kind, mcad_db::ObjectKind::Dimension(_)))
                .count()
        })
    }

    #[test]
    fn changing_a_variable_regenerates_the_dimensions_that_use_the_style() {
        let mut s = session();
        typed(&mut s, "DIMLINEAR\n0,0\n3.14159,0\n0,2\n");
        assert!(texts(&s).iter().any(|t| t == "3.1416"), "{:?}", texts(&s));
        typed(&mut s, "DIMSTYLE\nV\nDIMDEC\n1\n");
        assert!(texts(&s).iter().any(|t| t == "3.1"), "{:?}", texts(&s));
        assert!(!texts(&s).iter().any(|t| t == "3.1416"));
        assert_eq!(dimension_count(&s), 1, "the dimension is still one object");
    }

    #[test]
    fn a_style_change_is_one_undo_step_and_undo_restores_the_label() {
        let mut s = session();
        typed(&mut s, "DIMLINEAR\n0,0\n3.14159,0\n0,2\n");
        typed(&mut s, "DIMSTYLE\nV\nDIMDEC\n1\n");
        typed(&mut s, "UNDO");
        assert!(texts(&s).iter().any(|t| t == "3.1416"), "{:?}", texts(&s));
    }

    #[test]
    fn create_and_set_make_a_style_current_and_the_new_style_inherits() {
        let mut s = session();
        typed(&mut s, "DIMSTYLE\nC\nARCH\n");
        assert_eq!(
            s.document().map(Document::current_dim_style).as_deref(),
            Some("ARCH")
        );
        let Some(doc) = s.document() else {
            return;
        };
        assert_eq!(
            doc.dim_styles().resolve("ARCH", "DIMASZ").ok(),
            doc.dim_styles().resolve("STANDARD", "DIMASZ").ok(),
            "a new style inherits unset values"
        );
        typed(&mut s, "DIMSTYLE\nS\nSTANDARD\n");
        assert_eq!(
            s.document().map(Document::current_dim_style).as_deref(),
            Some("STANDARD")
        );
    }

    #[test]
    fn setting_an_unknown_style_asks_again() {
        let mut s = session();
        let out = typed(&mut s, "DIMSTYLE\nS\nNOPE\n");
        assert!(
            matches!(out.last(), Some(Outcome::Ask(p)) if p.contains("no dimension style named NOPE")),
            "{out:?}"
        );
    }

    #[test]
    fn list_reports_the_styles_and_marks_the_current_one() {
        let mut s = session();
        typed(&mut s, "DIMSTYLE\nV\nDIMDEC\n2\n");
        typed(&mut s, "DIMSTYLE\nL\n");
        assert!(s.transcript().iter().any(|l| l == "STANDARD (current)"));
        assert!(s.transcript().iter().any(|l| l == "  DIMDEC = 2"));
    }

    #[test]
    fn an_unknown_variable_asks_again_and_a_bad_value_asks_again() {
        let mut s = session();
        let out = typed(&mut s, "DIMSTYLE\nV\nDIMFOO\n");
        assert!(matches!(out.last(), Some(Outcome::Ask(_))));
        let out = typed(&mut s, "DIMASZ\nabc\n");
        assert!(
            matches!(out.last(), Some(Outcome::Ask(p)) if p.contains("DIMASZ")),
            "{out:?}"
        );
    }
}
