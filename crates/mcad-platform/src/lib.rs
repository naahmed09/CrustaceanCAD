//! mcad-platform: traits for services that differ per OS or per browser.
//!
//! Each trait has default methods that return [`PlatformError::Unsupported`], so an app
//! shell implements only what it supports and nothing fails silently (brief §5, "No
//! silent stubs").
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod cloud;

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-platform";

/// Error returned by platform services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    /// This edition does not implement the service yet. The string names the operation.
    Unsupported(&'static str),
    /// The service exists but failed, for example a file could not be read.
    Failed(String),
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlatformError::Unsupported(op) => write!(f, "unsupported on this platform: {op}"),
            PlatformError::Failed(msg) => write!(f, "platform error: {msg}"),
        }
    }
}

impl std::error::Error for PlatformError {}

/// Result alias for platform services.
pub type PlatformResult<T> = Result<T, PlatformError>;

/// Reading and writing files chosen by the user.
pub trait FileSystem {
    /// Reads the full contents of a file.
    fn read(&self, _path: &str) -> PlatformResult<Vec<u8>> {
        Err(PlatformError::Unsupported("FileSystem::read"))
    }
    /// Writes bytes to a file, replacing it.
    fn write(&self, _path: &str, _bytes: &[u8]) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("FileSystem::write"))
    }
}

/// Native open and save dialogs (web: File System Access API).
pub trait FileDialogs {
    /// Asks the user to pick a file to open. `None` means the user cancelled.
    fn pick_open(&self, _filter: &str) -> PlatformResult<Option<String>> {
        Err(PlatformError::Unsupported("FileDialogs::pick_open"))
    }
}

/// System clipboard.
pub trait Clipboard {
    /// Returns clipboard text, if any.
    fn read_text(&self) -> PlatformResult<Option<String>> {
        Err(PlatformError::Unsupported("Clipboard::read_text"))
    }
    /// Replaces clipboard text.
    fn write_text(&self, _text: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("Clipboard::write_text"))
    }
}

/// Input method (IME) for in-place text editing (P6.5). The platform shows the
/// composition (marked) text and commits the final text. No edition implements this yet.
pub trait ImeInput {
    /// Shows `text` as the uncommitted composition at the caret.
    fn set_marked_text(&self, _text: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("ImeInput::set_marked_text"))
    }
    /// Commits `text` and clears the composition.
    fn commit_text(&self, _text: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("ImeInput::commit_text"))
    }
    /// Clears the composition without committing anything.
    fn cancel_marked_text(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("ImeInput::cancel_marked_text"))
    }
}

/// Settings storage: registry or profile for system variables later.
pub trait Settings {
    /// Reads a setting by key.
    fn get(&self, _key: &str) -> PlatformResult<Option<String>> {
        Err(PlatformError::Unsupported("Settings::get"))
    }
    /// Stores a setting.
    fn set(&self, _key: &str, _value: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("Settings::set"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;
    impl FileSystem for Nothing {}
    impl Clipboard for Nothing {}
    impl Settings for Nothing {}

    #[test]
    fn default_methods_report_unsupported() {
        assert_eq!(
            Nothing.read("a.dxf"),
            Err(PlatformError::Unsupported("FileSystem::read"))
        );
        assert_eq!(
            Nothing.write_text("x"),
            Err(PlatformError::Unsupported("Clipboard::write_text"))
        );
        assert_eq!(
            Nothing.get("k"),
            Err(PlatformError::Unsupported("Settings::get"))
        );
    }

    #[test]
    fn error_messages_name_the_operation() {
        let msg = PlatformError::Unsupported("FileDialogs::pick_open").to_string();
        assert!(msg.contains("pick_open"));
    }
}

/// A print job: a finished PDF and how many copies to print (P8.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJob {
    /// The PDF to print, as written by the plot pipeline.
    pub pdf: Vec<u8>,
    /// Copies, at least one.
    pub copies: u32,
    /// The printer name, or `None` for the default printer.
    pub printer: Option<String>,
}

impl PrintJob {
    /// Checks the job before it is sent: a PDF header and at least one copy.
    ///
    /// # Errors
    /// [`PlatformError::Failed`] for an empty or non-PDF job, or zero copies.
    pub fn validate(&self) -> PlatformResult<()> {
        if self.copies == 0 {
            return Err(PlatformError::Failed(
                "a print job needs at least one copy".into(),
            ));
        }
        if !self.pdf.starts_with(b"%PDF-") {
            return Err(PlatformError::Failed("a print job must be a PDF".into()));
        }
        Ok(())
    }
}

/// The system print service. Each edition implements it with its own print system: the
/// macOS and Windows print dialogs and queues, and the browser's print on web. No edition
/// implements it yet, so each method reports `Unsupported` by default.
pub trait Printer {
    /// The printers the system offers, by name.
    fn list_printers(&self) -> PlatformResult<Vec<String>> {
        Err(PlatformError::Unsupported("Printer::list_printers"))
    }
    /// Sends a job to the printer.
    fn print(&self, _job: &PrintJob) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("Printer::print"))
    }
}

/// A test double for [`Printer`]: it keeps the jobs it was given, and checks them the same way
/// a real printer would. It stands in for the system print service in tests and for the
/// virtual printer on the manual checklist.
#[derive(Debug, Default)]
pub struct VirtualPrinter {
    names: Vec<String>,
    jobs: std::cell::RefCell<Vec<PrintJob>>,
}

impl VirtualPrinter {
    /// A virtual printer offering the given names.
    #[must_use]
    pub fn new(names: &[&str]) -> Self {
        Self {
            names: names.iter().map(|n| (*n).to_string()).collect(),
            jobs: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// The jobs printed so far.
    #[must_use]
    pub fn jobs(&self) -> Vec<PrintJob> {
        self.jobs.borrow().clone()
    }
}

impl Printer for VirtualPrinter {
    fn list_printers(&self) -> PlatformResult<Vec<String>> {
        Ok(self.names.clone())
    }

    fn print(&self, job: &PrintJob) -> PlatformResult<()> {
        job.validate()?;
        if let Some(name) = &job.printer {
            if !self.names.contains(name) {
                return Err(PlatformError::Failed(format!("no printer named {name}")));
            }
        }
        self.jobs.borrow_mut().push(job.clone());
        Ok(())
    }
}

#[cfg(test)]
mod printing_tests {
    use super::*;

    struct NoPrinter;
    impl Printer for NoPrinter {}

    fn pdf() -> Vec<u8> {
        b"%PDF-1.7\n%%EOF\n".to_vec()
    }

    #[test]
    fn an_edition_without_a_print_service_reports_unsupported() {
        assert_eq!(
            NoPrinter.list_printers(),
            Err(PlatformError::Unsupported("Printer::list_printers"))
        );
        let job = PrintJob {
            pdf: pdf(),
            copies: 1,
            printer: None,
        };
        assert_eq!(
            NoPrinter.print(&job),
            Err(PlatformError::Unsupported("Printer::print"))
        );
    }

    #[test]
    fn the_virtual_printer_checks_and_keeps_jobs() {
        let vp = VirtualPrinter::new(&["Office A3", "Plotter"]);
        assert_eq!(
            vp.list_printers(),
            Ok(vec!["Office A3".to_string(), "Plotter".to_string()])
        );
        let job = PrintJob {
            pdf: pdf(),
            copies: 2,
            printer: Some("Plotter".into()),
        };
        assert!(vp.print(&job).is_ok());
        assert_eq!(vp.jobs(), vec![job]);
    }

    #[test]
    fn bad_jobs_are_refused_before_they_are_sent() {
        let vp = VirtualPrinter::new(&["Office A3"]);
        assert!(
            vp.print(&PrintJob {
                pdf: pdf(),
                copies: 0,
                printer: None
            })
            .is_err()
        );
        assert!(
            vp.print(&PrintJob {
                pdf: b"PNG".to_vec(),
                copies: 1,
                printer: None
            })
            .is_err()
        );
        assert!(
            vp.print(&PrintJob {
                pdf: pdf(),
                copies: 1,
                printer: Some("Nowhere".into())
            })
            .is_err()
        );
        assert!(vp.jobs().is_empty());
    }
}
