//! PLOT, EXPORT and EXPORTPDF: write the drawing as a one-page PDF with `mcad-plot`. The page is
//! A4 landscape with the drawing extents fitted inside 10 mm margins; layers become PDF layers.
//! Text is not written yet (the PDF writer has no fonts). The app asks for a file name on the
//! command line, as SAVEAS does. In the browser the PDF is offered as a download.

#[cfg(target_arch = "wasm32")]
use super::file::FileRequest;
use super::{App, Pending, pick};
use mcad_db::ObjectKind;
use mcad_geom::Point2;
use mcad_plot::PageSetup;
use mcad_plot::pdf::{PdfPath, write_pdf};

impl App {
    /// The drawing as PDF bytes, or a message saying why there is nothing to plot.
    ///
    /// # Errors
    ///
    /// Returns a message when no drawing is open or it has nothing to plot.
    pub fn plot_pdf(&self) -> Result<Vec<u8>, String> {
        let doc = self.document().ok_or("No drawing is open.")?;
        let mut layers: Vec<String> = Vec::new();
        let mut shapes: Vec<(usize, Vec<[f64; 2]>)> = Vec::new();
        for (_, o) in doc.db.objects().map(|o| (o.handle, o)) {
            let ObjectKind::Entity {
                geometry, layer, ..
            } = &o.kind
            else {
                continue;
            };
            let pts = pick::outline(geometry);
            if pts.len() < 2 {
                continue;
            }
            let i = layers.iter().position(|l| l == layer).unwrap_or_else(|| {
                layers.push(layer.clone());
                layers.len() - 1
            });
            shapes.push((i, pts));
        }
        let (mut min, mut max) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in shapes.iter().flat_map(|(_, pts)| pts) {
            min = [min[0].min(p[0]), min[1].min(p[1])];
            max = [max[0].max(p[0]), max[1].max(p[1])];
        }
        if min[0] > max[0] {
            return Err("There is nothing to plot.".to_string());
        }
        let setup = PageSetup::new("Model");
        let plan = setup
            .plan((Point2::new(min[0], min[1]), Point2::new(max[0], max[1])))
            .map_err(|e| e.to_string())?;
        let paths: Vec<PdfPath> = shapes
            .into_iter()
            .map(|(layer, pts)| PdfPath {
                layer,
                rgb: (0, 0, 0),
                width_mm: 0.25,
                segments: pts
                    .windows(2)
                    .map(|w| {
                        let a = plan.to_paper(Point2::new(w[0][0], w[0][1]));
                        let b = plan.to_paper(Point2::new(w[1][0], w[1][1]));
                        ((a.x, a.y), (b.x, b.y))
                    })
                    .collect(),
            })
            .collect();
        let (w, h) = setup.oriented_paper();
        Ok(write_pdf(w, h, &layers, &paths))
    }

    /// Starts PLOT or EXPORT: asks for the PDF's name.
    pub(crate) fn start_plot(&mut self) {
        if let Err(e) = self.plot_pdf() {
            self.log.push(e);
            return;
        }
        let default = self.default_pdf_name();
        self.prompt = format!("Enter file name for the PDF <{default}>:");
        self.pending = Some(Pending::PlotName);
    }

    fn default_pdf_name(&self) -> String {
        let stem = self.file_name().map_or("Drawing1", |n| {
            n.rsplit_once('.').map_or(n, |(stem, _)| stem)
        });
        format!("{stem}.pdf")
    }

    /// The typed file name for the PDF.
    pub(crate) fn plot_input(&mut self, text: &str) {
        self.prompt.clear();
        let text = text.trim().trim_matches('"');
        let name = if text.is_empty() {
            self.default_pdf_name()
        } else if text
            .rsplit(['/', '\\'])
            .next()
            .is_some_and(|l| l.contains('.'))
        {
            text.to_string()
        } else {
            format!("{text}.pdf")
        };
        let bytes = match self.plot_pdf() {
            Ok(b) => b,
            Err(e) => {
                self.log.push(e);
                return;
            }
        };
        let shown = name.rsplit(['/', '\\']).next().unwrap_or(&name).to_string();
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(e) = std::fs::write(&name, &bytes) {
            self.log.push(format!("Cannot write {name}: {e}"));
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.file.request = Some(FileRequest::Download {
                name: shown.clone(),
                bytes,
            });
        }
        self.log.push(format!("Plotted {shown}."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_drawing_has_nothing_to_plot() {
        let mut app = App::new();
        app.submit("PLOT");
        assert!(app.log.iter().any(|l| l.contains("nothing to plot")));
    }

    #[test]
    fn plot_writes_a_pdf_with_the_drawing() {
        let mut app = App::new();
        for l in ["LINE", "0,0", "100,50", ""] {
            app.submit(l);
        }
        let pdf = app.plot_pdf().expect("pdf");
        assert!(pdf.starts_with(b"%PDF-"));
        let dir = std::env::temp_dir().join("mcad-plot-test.pdf");
        app.submit("PLOT");
        app.submit(&dir.to_string_lossy());
        assert!(std::fs::read(&dir).expect("file").starts_with(b"%PDF-"));
        let _ = std::fs::remove_file(dir);
    }
}
