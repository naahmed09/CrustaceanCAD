//! Batch publish: a sheet list, output names and a report that carries on past failures
//! (P8.6, partial).
//!
//! A [`SheetList`] holds sheets, each with a page setup. [`publish`] renders every sheet with
//! the caller's renderer and collects the outputs. A sheet that fails does not stop the batch.
//! The report lists what was written and what failed, and why.
//!
//! - Output names come from the sheet name. Characters that are not allowed in file names are
//!   replaced with `_`. A name used twice gets `-2`, `-3` and so on.
//! - Outputs go into a map from file name to bytes (a virtual folder). Writing them to a real
//!   folder, the PUBLISH dialog, and the sheet-list file format are not done.
//!
//! The renderer is the caller's, so the same batch code serves PDF, SVG and PNG output.

use std::collections::{BTreeMap, BTreeSet};

use crate::PageSetup;

/// One sheet to publish.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// The sheet's name, which becomes the output file name.
    pub name: String,
    /// The page setup used to plot it.
    pub setup: PageSetup,
}

/// The sheets of one publish.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SheetList {
    sheets: Vec<Sheet>,
}

impl SheetList {
    /// Adds a sheet.
    pub fn push(&mut self, name: &str, setup: PageSetup) {
        self.sheets.push(Sheet {
            name: name.to_string(),
            setup,
        });
    }

    /// The sheets, in order.
    #[must_use]
    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }
}

/// What a publish produced.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublishReport {
    /// The output file names written, in order.
    pub written: Vec<String>,
    /// Failed sheets: the sheet name and the reason.
    pub failed: Vec<(String, String)>,
}

impl PublishReport {
    /// True when every sheet was written.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty()
    }
}

/// Turns a sheet name into a file name: characters that are not allowed in file names become
/// `_`, and an empty name becomes `sheet`.
#[must_use]
pub fn file_name(name: &str, extension: &str) -> String {
    format!("{}.{extension}", stem(name))
}

/// The file name without its extension: cleaned, and `sheet` when nothing is left.
fn stem(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if cleaned.is_empty() {
        "sheet".to_string()
    } else {
        cleaned
    }
}

/// Publishes every sheet. `render` returns the bytes for one sheet, or a reason it failed.
/// Outputs are added to `out`, a virtual folder keyed by file name.
pub fn publish(
    list: &SheetList,
    extension: &str,
    out: &mut BTreeMap<String, Vec<u8>>,
    render: impl Fn(&Sheet) -> Result<Vec<u8>, String>,
) -> PublishReport {
    let mut report = PublishReport::default();
    let mut used: BTreeSet<String> = out.keys().cloned().collect();
    for sheet in list.sheets() {
        match render(sheet) {
            Ok(bytes) => {
                let base = stem(&sheet.name);
                let mut candidate = format!("{base}.{extension}");
                let mut n = 2;
                while used.contains(&candidate) {
                    candidate = format!("{base}-{n}.{extension}");
                    n += 1;
                }
                used.insert(candidate.clone());
                out.insert(candidate.clone(), bytes);
                report.written.push(candidate);
            }
            Err(reason) => report.failed.push((sheet.name.clone(), reason)),
        }
    }
    report
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::PlotArea;
    use crate::pdf::{PdfPath, write_pdf};
    use mcad_geom::Point2;

    fn setup(name: &str) -> PageSetup {
        let mut ps = PageSetup::new(name);
        ps.area = PlotArea::Window(Point2::new(0.0, 0.0), Point2::new(10.0, 10.0));
        ps
    }

    fn render(sheet: &Sheet) -> Result<Vec<u8>, String> {
        let extents = (Point2::new(0.0, 0.0), Point2::new(100.0, 50.0));
        let plan = sheet.setup.plan(extents).map_err(|e| e.to_string())?;
        let (w, h) = sheet.setup.oriented_paper();
        let path = PdfPath {
            layer: 0,
            rgb: (0, 0, 0),
            width_mm: 0.25,
            segments: vec![(
                (plan.origin.x, plan.origin.y),
                (plan.origin.x + 10.0, plan.origin.y),
            )],
        };
        Ok(write_pdf(w, h, &["0".to_string()], &[path]))
    }

    #[test]
    fn twenty_sheets_publish_without_errors() {
        let mut list = SheetList::default();
        for i in 1..=20 {
            list.push(&format!("Sheet {i:02}"), setup("ps"));
        }
        let mut out = BTreeMap::new();
        let report = publish(&list, "pdf", &mut out, render);
        assert!(report.is_clean(), "failures: {:?}", report.failed);
        assert_eq!(report.written.len(), 20);
        assert_eq!(out.len(), 20);
        assert!(out.values().all(|b| b.starts_with(b"%PDF-")));
    }

    #[test]
    fn a_failing_sheet_does_not_stop_the_batch() {
        let mut list = SheetList::default();
        list.push("A", setup("ok"));
        let mut bad = setup("bad");
        bad.margins = [200.0, 0.0, 200.0, 0.0];
        list.push("B", bad);
        list.push("C", setup("ok"));
        let mut out = BTreeMap::new();
        let report = publish(&list, "pdf", &mut out, render);
        assert_eq!(
            report.written,
            vec!["A.pdf".to_string(), "C.pdf".to_string()]
        );
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, "B");
        assert!(report.failed[0].1.contains("printable"));
    }

    #[test]
    fn names_are_cleaned_and_repeats_get_numbers() {
        assert_eq!(file_name("Level 1/Plan", "pdf"), "Level 1_Plan.pdf");
        assert_eq!(file_name("   ", "svg"), "sheet.svg");
        let mut list = SheetList::default();
        list.push("Plan", setup("ps"));
        list.push("Plan", setup("ps"));
        list.push("Plan", setup("ps"));
        let mut out = BTreeMap::new();
        let report = publish(&list, "pdf", &mut out, render);
        assert_eq!(
            report.written,
            vec![
                "Plan.pdf".to_string(),
                "Plan-2.pdf".to_string(),
                "Plan-3.pdf".to_string()
            ]
        );
    }

    #[test]
    fn a_name_already_in_the_folder_is_not_overwritten() {
        let mut out = BTreeMap::new();
        out.insert("Plan.pdf".to_string(), b"old".to_vec());
        let mut list = SheetList::default();
        list.push("Plan", setup("ps"));
        let report = publish(&list, "pdf", &mut out, render);
        assert_eq!(report.written, vec!["Plan-2.pdf".to_string()]);
        assert_eq!(
            out.get("Plan.pdf").map(Vec::as_slice),
            Some(b"old".as_slice())
        );
    }
}
