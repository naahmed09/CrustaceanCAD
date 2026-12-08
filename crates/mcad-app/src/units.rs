//! UNITS: choose how lengths are shown in the coordinate readout. The same setting is on the
//! status bar's units button.

use super::{App, Pending};
use mcad_ui::drafting::Units;

impl App {
    /// Starts UNITS: asks for a format.
    pub(crate) fn start_units(&mut self) {
        let now = self.shell.cad.draft.units;
        self.prompt = format!(
            "Enter units type [Decimal/Scientific/Engineering/Architectural/Fractional] <{}>:",
            now.name()
        );
        self.pending = Some(Pending::Units);
    }

    /// The typed answer: a name, or its first letters. Enter keeps the current format.
    pub(crate) fn units_input(&mut self, text: &str) {
        self.prompt.clear();
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        let found: Vec<Units> = Units::ALL
            .into_iter()
            .filter(|u| {
                u.name()
                    .to_ascii_lowercase()
                    .starts_with(&t.to_ascii_lowercase())
            })
            .collect();
        if let [u] = found[..] {
            self.shell.cad.draft.units = u;
            self.log.push(format!("Units: {}.", u.name()));
        } else {
            self.log.push(format!(
                "\"{t}\" is not a units type. Use the first letters of a name."
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_takes_a_name_or_its_start() {
        let mut app = App::new();
        app.submit("UNITS");
        assert!(app.prompt.contains("<Decimal>"));
        app.submit("arch");
        assert_eq!(app.shell.cad.draft.units, Units::Architectural);
        app.submit("UNITS");
        app.submit("");
        assert_eq!(app.shell.cad.draft.units, Units::Architectural);
        app.submit("UNITS");
        app.submit("zzz");
        assert_eq!(app.shell.cad.draft.units, Units::Architectural);
    }
}
