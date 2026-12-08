//! File commands: NEW, OPEN, QSAVE, SAVE, SAVEAS. Drawings are read and written as DXF or DWG. The file type follows the extension: `.dwg` is a 2018-format drawing (not yet checked in a reference application), `.dxf` is DXF.
//!
//! The application owns the prompts, as the reference application does with FILEDIA set to 0: the file name is typed
//! on the command line. Moving bytes is the host's job. On native targets the application reads and
//! writes the file itself. In the browser it asks the host, through [`FileRequest`], to show a file
//! picker (OPEN) or to download the bytes (SAVE). Native dialogs need a dependency and a licence
//! check, so they are not built yet (docs/STATUS.md).

use mcad_db::Database;

use super::{App, Pending};

/// What a browser host does for the application, taken with [`App::take_file_request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRequest {
    /// Show a file picker, then give the chosen file to [`App::open_bytes`].
    Open,
    /// Offer these bytes to the user as a download named `name`.
    Download {
        /// File name, with extension.
        name: String,
        /// File contents.
        bytes: Vec<u8>,
    },
}

/// What to do after the "save changes?" question is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    New,
    Open,
    Quit,
}

/// State of the drawing's file.
#[derive(Debug, Default)]
pub(crate) struct FileState {
    /// Name the drawing was last opened from or saved to.
    pub name: Option<String>,
    /// The drawing as last opened or saved, to tell whether it changed.
    pub saved: Option<Database>,
    /// A request for the browser host.
    pub request: Option<FileRequest>,
}

/// Parses DXF bytes, ASCII or binary, into a database. The second value is a note for the log when
/// parts of the file were kept as opaque data.
///
/// # Errors
///
/// Returns a message when the file is not valid DXF.
pub fn read_dxf(bytes: &[u8]) -> Result<(Database, String), String> {
    let pairs = if bytes.starts_with(mcad_dxf::binary::SENTINEL) {
        mcad_dxf::binary::parse(bytes).map_err(|e| e.to_string())?
    } else {
        let text = String::from_utf8_lossy(bytes);
        mcad_dxf::ascii::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?
    };
    let doc = mcad_dxf::reader::read_pairs(&pairs).map_err(|e| e.to_string())?;
    let r = &doc.report;
    let mut note = String::new();
    if r.unknown_objects > 0 {
        note.push_str(&format!(
            "{} objects of types not supported yet were kept unchanged. ",
            r.unknown_objects
        ));
    }
    if !r.warnings.is_empty() {
        note.push_str(&format!("{} warnings while reading.", r.warnings.len()));
    }
    // Hatches and multiline text come out of the file as records; draw them.
    let mut db = doc.db;
    mcad_cmd::annotgeom::draw_missing(&mut db, 4);
    Ok((db, note.trim().to_string()))
}

/// Reads a DWG file (AC1024 and later) into a database, with a note for the log about what was
/// left out.
///
/// # Errors
///
/// Returns a message when the file is not a supported DWG.
pub fn read_dwg(bytes: &[u8]) -> Result<(Database, String), String> {
    let (mut db, report) = mcad_dwg::read_dwg(bytes).map_err(|e| e.to_string())?;
    // Multiline text comes out of the file as a record; draw it, as for DXF.
    mcad_cmd::annotgeom::draw_missing(&mut db, 4);
    Ok((db, report.note()))
}

/// True when `name` ends in `.dwg`, ignoring case.
fn is_dwg_name(name: &str) -> bool {
    name.trim()
        .trim_matches('"')
        .to_ascii_lowercase()
        .ends_with(".dwg")
}

/// The name with `default_ext` added when it has no extension.
fn with_extension(name: &str, default_ext: &str) -> String {
    let name = name.trim().trim_matches('"');
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    if last.contains('.') {
        name.to_string()
    } else {
        format!("{name}.{default_ext}")
    }
}

fn display_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

impl App {
    /// True when the drawing differs from the last opened or saved state.
    #[must_use]
    pub fn is_modified(&self) -> bool {
        match (self.document(), &self.file.saved) {
            (Some(doc), Some(saved)) => doc.db != *saved,
            (Some(doc), None) => !doc.db.is_empty(),
            _ => false,
        }
    }

    /// The file name of the drawing, if it has one.
    #[must_use]
    pub fn file_name(&self) -> Option<&str> {
        self.file.name.as_deref()
    }

    /// Takes the request for the browser host, if one is waiting.
    pub fn take_file_request(&mut self) -> Option<FileRequest> {
        self.file.request.take()
    }

    /// The drawing as file bytes for the current file name: DWG for a `.dwg` name, DXF text
    /// otherwise. `None` when no drawing is open.
    #[must_use]
    pub fn save_bytes(&self) -> Option<Vec<u8>> {
        self.save_bytes_as(self.file.name.as_deref().unwrap_or("Drawing1.dxf"))
            .and_then(Result::ok)
            .map(|(bytes, _)| bytes)
    }

    /// The drawing as file bytes for `name`, with a note for the log about what was left out.
    /// `None` when no drawing is open.
    pub fn save_bytes_as(&self, name: &str) -> Option<Result<(Vec<u8>, String), String>> {
        let doc = self.document()?;
        Some(if is_dwg_name(name) {
            mcad_dwg::write::write_dwg(&doc.db)
                .map(|(bytes, report)| (bytes, report.note()))
                .map_err(|e| e.to_string())
        } else {
            Ok((
                mcad_dxf::writer::write_ascii(&doc.db).into_bytes(),
                String::new(),
            ))
        })
    }

    /// Replaces the drawing with an empty one.
    pub fn new_drawing(&mut self) {
        self.install(Database::new(), None);
        self.log.push("New drawing.".to_string());
    }

    /// Opens a drawing from DXF bytes, as the OPEN command does once it has the file's contents.
    pub fn open_bytes(&mut self, name: &str, bytes: &[u8]) {
        let is_dwg = matches!(mcad_dwg::sniff(bytes), mcad_dwg::FileKind::Dwg { .. });
        let read = if is_dwg {
            read_dwg(bytes)
        } else {
            read_dxf(bytes)
        };
        match read {
            Ok((db, note)) => {
                let n = db.objects().count();
                let file_name = display_name(name).to_string();
                self.install(db, Some(file_name));
                self.log
                    .push(format!("Opened {} ({n} objects).", display_name(name)));
                if !note.is_empty() {
                    self.log.push(note);
                }
                self.zoom_extents();
            }
            Err(e) => self
                .log
                .push(format!("Cannot open {}: {e}", display_name(name))),
        }
    }

    fn install(&mut self, db: Database, name: Option<String>) {
        self.session.attach_document(db);
        self.collab = mcad_cmd::collab::Collab::new(2);
        self.selection = None;
        self.selected.clear();
        self.grip_drag = None;
        self.window_start = None;
        self.last_point = None;
        self.prompt.clear();
        self.pending = None;
        self.lay.reset();
        self.file.saved = self.document().map(|d| d.db.clone());
        self.file.name = name;
        self.view = super::View::default();
        self.refresh_conflicts();
        self.sync_tab();
    }

    /// Shows the file name in the document tab, with `*` while there are unsaved changes.
    pub(crate) fn sync_tab(&mut self) {
        let base = self
            .file
            .name
            .as_deref()
            .map_or("Drawing1".to_string(), |n| {
                n.rsplit_once('.').map_or(n, |(stem, _)| stem).to_string()
            });
        let title = if self.is_modified() {
            format!("{base}*")
        } else {
            base
        };
        let idx = self.shell.cad.active_doc;
        if idx > 0 {
            if let Some(tab) = self.shell.cad.docs.get_mut(idx) {
                *tab = title;
            }
        }
    }

    /// Writes the drawing to `name`.
    fn write_named(&mut self, name: &str) {
        let default_ext = if self.file.name.as_deref().is_some_and(is_dwg_name) {
            "dwg"
        } else {
            "dxf"
        };
        let name = with_extension(name, default_ext);
        let (bytes, note) = match self.save_bytes_as(&name) {
            None => {
                self.log.push("No drawing is open.".to_string());
                return;
            }
            Some(Err(e)) => {
                self.log.push(format!("Cannot save {name}: {e}"));
                return;
            }
            Some(Ok(done)) => done,
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(e) = std::fs::write(&name, &bytes) {
            self.log.push(format!("Cannot save {name}: {e}"));
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.file.request = Some(FileRequest::Download {
                name: display_name(&name).to_string(),
                bytes,
            });
        }
        self.file.saved = self.document().map(|d| d.db.clone());
        self.file.name = Some(display_name(&name).to_string());
        self.log.push(format!("Saved {}.", display_name(&name)));
        if is_dwg_name(&name) {
            self.log.push(
                "Saved as a 2018-format DWG. Not yet checked in a reference application; keep a DXF copy for important work."
                    .to_string(),
            );
        }
        if !note.is_empty() {
            self.log.push(note);
        }
        self.sync_tab();
    }

    /// Starts SAVEAS: asks for a name.
    pub(crate) fn start_save_as(&mut self) {
        let default = self
            .file
            .name
            .clone()
            .unwrap_or_else(|| "Drawing1.dxf".to_string());
        self.prompt =
            format!("Save drawing as <{default}> (type .dwg for 2018-format DWG, .dxf for DXF):");
        self.pending = Some(Pending::SaveAs);
    }

    /// QSAVE: saves under the current name, or asks for one.
    pub(crate) fn quick_save(&mut self) {
        match self.file.name.clone() {
            Some(name) => self.write_named(&name),
            None => self.start_save_as(),
        }
    }

    /// Starts OPEN. In the browser a file picker is shown; on a desktop the path is typed.
    fn start_open(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            self.file.request = Some(FileRequest::Open);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.prompt = "Enter file name to open:".to_string();
            self.pending = Some(Pending::OpenName);
        }
    }

    /// Starts NEW or OPEN, first asking about unsaved changes.
    pub(crate) fn begin_replace(&mut self, then: Then) {
        if self.is_modified() {
            let name = self
                .file
                .name
                .clone()
                .unwrap_or_else(|| "Drawing1".to_string());
            self.prompt = format!("Save changes to {name}? [Yes/No/Cancel] <Yes>:");
            self.pending = Some(Pending::ConfirmSave(then));
        } else {
            self.finish_replace(then);
        }
    }

    fn finish_replace(&mut self, then: Then) {
        match then {
            Then::New => self.new_drawing(),
            Then::Open => self.start_open(),
            Then::Quit => {
                #[cfg(target_arch = "wasm32")]
                self.log.push(
                    "A browser tab cannot be closed from the page. Close the tab to exit."
                        .to_string(),
                );
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.quit = true;
                }
            }
        }
    }

    /// The file commands. Returns true when `name` was one.
    pub(crate) fn run_file_command(&mut self, name: &str) -> bool {
        match name {
            "NEW" => self.begin_replace(Then::New),
            "OPEN" => self.begin_replace(Then::Open),
            "QSAVE" | "SAVE" => self.quick_save(),
            "SAVEAS" => self.start_save_as(),
            _ => return false,
        }
        true
    }

    /// Handles a line typed for a file prompt.
    pub(crate) fn file_input(&mut self, p: Pending, text: &str) {
        self.prompt.clear();
        let text = text.trim();
        match p {
            Pending::SaveAs => {
                let name = if text.is_empty() {
                    self.file
                        .name
                        .clone()
                        .unwrap_or_else(|| "Drawing1.dxf".to_string())
                } else {
                    text.to_string()
                };
                self.write_named(&name);
            }
            Pending::OpenName => {
                if text.is_empty() {
                    return;
                }
                #[cfg(not(target_arch = "wasm32"))]
                match std::fs::read(text.trim_matches('"')) {
                    Ok(bytes) => self.open_bytes(text.trim_matches('"'), &bytes),
                    Err(e) => self.log.push(format!("Cannot open {text}: {e}")),
                }
            }
            Pending::ConfirmSave(then) => match text.to_ascii_uppercase().as_str() {
                "" | "Y" | "YES" => {
                    if self.file.name.is_some() {
                        self.quick_save();
                        self.finish_replace(then);
                    } else {
                        self.log
                            .push("Name the drawing, then run the command again.".to_string());
                        self.start_save_as();
                    }
                }
                "N" | "NO" => self.finish_replace(then),
                _ => self.log.push("Cancelled.".to_string()),
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("mcad-file-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn count(app: &App) -> usize {
        app.document().map_or(0, |d| d.db.objects().count())
    }

    #[test]
    fn save_then_open_round_trips_the_drawing() {
        let path = dir().join("room.dxf");
        let path = path.to_string_lossy().to_string();
        let mut app = App::new();
        app.load_sample_drawing();
        let before = count(&app);
        assert!(app.is_modified());
        app.submit("SAVEAS");
        app.submit(&path);
        assert!(!app.is_modified());
        assert_eq!(app.file_name(), Some("room.dxf"));

        let mut other = App::new();
        other.submit("OPEN");
        other.submit(&path);
        assert_eq!(count(&other), before);
        assert!(!other.is_modified());
        assert_eq!(other.shell.cad.docs[1], "room");
    }

    #[test]
    fn layers_survive_a_round_trip() {
        let mut app = App::new();
        app.submit("LAYER");
        let layers = |a: &App| {
            a.document()
                .map(|d| {
                    d.db.objects()
                        .filter(|o| matches!(o.kind, mcad_db::ObjectKind::TableRecord { .. }))
                        .count()
                })
                .unwrap_or(0)
        };
        app.submit("");
        app.load_sample_drawing();
        let bytes = app.save_bytes().expect("bytes");
        let mut other = App::new();
        other.open_bytes("x.dxf", &bytes);
        assert_eq!(layers(&other), layers(&app));
        assert_eq!(count(&other), count(&app));
    }

    #[test]
    fn new_asks_about_unsaved_changes() {
        let mut app = App::new();
        app.load_sample_drawing();
        app.submit("NEW");
        assert!(app.prompt.contains("Save changes"));
        app.submit("N");
        assert_eq!(count(&app), 0);
        assert!(!app.is_modified());
    }

    #[test]
    fn cancel_keeps_the_drawing() {
        let mut app = App::new();
        app.load_sample_drawing();
        let n = count(&app);
        app.submit("NEW");
        app.submit("C");
        assert_eq!(count(&app), n);
    }

    #[test]
    fn unsaved_tab_shows_a_star() {
        let mut app = App::new();
        app.load_sample_drawing();
        app.submit("NEW");
        app.submit("N");
        app.submit("LINE");
        app.submit("0,0");
        app.submit("5,0");
        app.submit("");
        assert!(app.shell.cad.docs[1].ends_with('*'));
    }

    #[test]
    fn garbage_is_reported_not_opened() {
        let mut app = App::new();
        app.load_sample_drawing();
        let n = count(&app);
        app.open_bytes("bad.dxf", b"this is not dxf");
        assert_eq!(count(&app), n);
        assert!(app.log.last().is_some_and(|l| l.contains("Cannot open")));
    }

    #[test]
    fn a_hatch_and_multiline_text_survive_save_and_open() {
        let mut app = App::new();
        for line in ["RECTANG", "0,0", "20,20", "HATCH", "10,10", ""] {
            app.submit(line);
        }
        for line in ["MTEXT", "30,20", "H", "1", "40,10", "first\\Psecond"] {
            app.submit(line);
        }
        let drawn = |a: &App| {
            a.document().map_or(0, |d| {
                d.db.objects()
                    .filter(|r| {
                        r.owner.is_some() && matches!(r.kind, mcad_db::ObjectKind::Entity { .. })
                    })
                    .count()
            })
        };
        let before = drawn(&app);
        assert!(before > 3, "the hatch and text draw entities");
        let bytes = mcad_dxf::writer::write_ascii(&app.document().expect("doc").db);
        let mut other = App::new();
        other.open_bytes("h.dxf", bytes.as_bytes());
        assert_eq!(drawn(&other), before);
        let kinds = other.document().map_or(0, |d| {
            d.db.objects()
                .filter(|r| matches!(r.kind, mcad_db::ObjectKind::Annotation(_)))
                .count()
        });
        assert_eq!(kinds, 2);
    }

    #[test]
    fn erasing_every_line_of_a_hatch_removes_the_hatch_and_undo_brings_it_back() {
        let mut app = App::new();
        for line in ["RECTANG", "0,0", "20,20", "HATCH", "10,10", ""] {
            app.submit(line);
        }
        let hatches = |a: &App| {
            a.document().map_or(0, |d| {
                d.db.objects()
                    .filter(|r| matches!(r.kind, mcad_db::ObjectKind::Annotation(_)))
                    .count()
            })
        };
        assert_eq!(hatches(&app), 1);
        app.select_all();
        app.submit("ERASE");
        assert_eq!(hatches(&app), 0);
        assert_eq!(count(&app), 0);
        app.submit("UNDO");
        assert_eq!(hatches(&app), 1);
    }

    #[test]
    fn dwg_sample_opens_and_saves_back_as_dwg() {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/dwg/drawing-sample-ac1032.dwg"
        ))
        .expect("corpus sample");
        let mut app = App::new();
        app.open_bytes("C:\\work\\sample.dwg", &bytes);
        assert_eq!(app.file_name(), Some("sample.dwg"));
        let saved = app.save_bytes().expect("bytes");
        assert!(matches!(
            mcad_dwg::sniff(&saved),
            mcad_dwg::FileKind::Dwg { .. }
        ));
        let mut again = App::new();
        again.open_bytes("copy.dwg", &saved);
        assert_eq!(
            again.document().expect("doc").db.objects().count(),
            app.document().expect("doc").db.objects().count()
        );
        let lines = app
            .document()
            .expect("doc")
            .db
            .objects()
            .filter(|r| matches!(&r.kind, mcad_db::ObjectKind::Entity { .. }))
            .count();
        // Four lines, plus whatever draws the multiline text.
        assert!(lines >= 5, "{lines}");
    }

    #[test]
    fn a_table_multileader_and_angular_dimension_reopen_as_annotations() {
        let mut app = App::new();
        for line in ["TABLE", "0,0", "2", "2", "10", "5", "a", "b", "c", ""] {
            app.submit(line);
        }
        for line in ["MLEADER", "20,0", "30,10", "note"] {
            app.submit(line);
        }
        for line in ["DIMANGULAR", "40,0", "50,0", "40,10", "46,6"] {
            app.submit(line);
        }
        let stats = |a: &App| {
            a.document().map_or((0, 0), |d| {
                let notes =
                    d.db.objects()
                        .filter(|r| matches!(r.kind, mcad_db::ObjectKind::Annotation(_)))
                        .count();
                let drawn = d
                    .db
                    .objects()
                    .filter(|r| {
                        r.owner.is_some() && matches!(r.kind, mcad_db::ObjectKind::Entity { .. })
                    })
                    .count();
                (notes, drawn)
            })
        };
        let before = stats(&app);
        assert_eq!(before.0, 3);
        let bytes = mcad_dxf::writer::write_ascii(&app.document().expect("doc").db);
        let mut other = App::new();
        other.open_bytes("t.dxf", bytes.as_bytes());
        assert_eq!(
            stats(&other),
            before,
            "same annotations, same drawn entities"
        );
    }

    #[test]
    fn binary_dxf_opens() {
        let mut app = App::new();
        app.load_sample_drawing();
        let bin = mcad_dxf::writer::write_binary(&app.document().expect("doc").db);
        let mut other = App::new();
        other.open_bytes("b.dxf", &bin);
        assert_eq!(count(&other), count(&app));
    }
}
