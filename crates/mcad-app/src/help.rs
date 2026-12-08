//! HELP and ABOUT, shown on the command line.

use super::App;

impl App {
    /// HELP: a short guide to the command line, with the keys that work today.
    pub(crate) fn show_help(&mut self) {
        for line in [
            "RustCad help",
            "  Type a command name or its short form (L for LINE, C for CIRCLE, M for MOVE) and press Enter or Space.",
            "  Right-click acts as Enter while a command runs. Esc cancels. Enter alone repeats the last command.",
            "  File: NEW, OPEN, QSAVE, SAVEAS (DXF), PLOT or EXPORT (PDF), CLOSE, QUIT.",
            "  Edit: Ctrl+Z undo, Ctrl+Y redo, Ctrl+C copy, Ctrl+X cut, Ctrl+V paste, Ctrl+A select all, Delete erases.",
            "  Drafting aids: F3 object snap, F7 grid, F8 ortho, F9 snap, F10 polar, F11 snap tracking, F12 dynamic input.",
            "  Middle-drag pans, the wheel zooms, ZOOM E fits the drawing.",
        ] {
            self.log.push(line.to_string());
        }
    }

    /// ABOUT: the product name and what it is.
    pub(crate) fn show_about(&mut self) {
        self.log.push(format!(
            "RustCad {}. A drafting program written in Rust that runs on Windows, macOS and in the browser.",
            env!("CARGO_PKG_VERSION")
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_and_about_print_to_the_command_line() {
        let mut app = App::new();
        app.submit("HELP");
        assert!(app.log.iter().any(|l| l.contains("RustCad help")));
        app.submit("ABOUT");
        assert!(app.log.iter().any(|l| l.starts_with("RustCad 0.")));
    }

    #[test]
    fn close_on_an_unchanged_drawing_makes_a_new_one_and_quit_asks_to_exit() {
        let mut app = App::new();
        app.submit("CLOSE");
        assert!(app.log.iter().any(|l| l == "New drawing."));
        app.submit("QUIT");
        #[cfg(not(target_arch = "wasm32"))]
        assert!(app.quit);
    }

    #[test]
    fn quit_with_unsaved_changes_asks_first() {
        let mut app = App::new();
        for l in ["LINE", "0,0", "5,5", ""] {
            app.submit(l);
        }
        app.submit("QUIT");
        assert!(app.prompt.starts_with("Save changes"));
        assert!(!app.quit);
        app.submit("N");
        #[cfg(not(target_arch = "wasm32"))]
        assert!(app.quit);
    }
}
