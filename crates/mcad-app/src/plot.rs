//! PLOT, EXPORT, EXPORTPDF, SVGOUT and PNGOUT: write the drawing as a PDF, SVG or PNG with
//! `mcad-plot`. The page is A4 landscape with the drawing extents fitted inside 10 mm margins;
//! layers become PDF layers or SVG groups. The PNG is drawn at 150 dpi. Text is not written yet
//! (the writers have no fonts). The app asks for a file name on the command line, as SAVEAS
//! does, and the extension picks the format for PLOT and EXPORT. In the browser the file is
//! offered as a download.

#[cfg(target_arch = "wasm32")]
use super::file::FileRequest;
use super::{App, Pending, pick};
use mcad_db::ObjectKind;
use mcad_geom::Point2;
use mcad_plot::PageSetup;
use mcad_plot::pdf::{PdfPath, write_pdf};
use mcad_plot::raster::{rasterise, write_png, write_svg};

/// A file format a drawing can be plotted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Pdf,
    Svg,
    Png,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Svg => "svg",
            Self::Png => "png",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "svg" => Some(Self::Svg),
            "png" => Some(Self::Png),
            _ => None,
        }
    }
}

/// Resolution of PNG output.
const PNG_DPI: f64 = 150.0;

impl App {
    /// The drawing as PDF bytes, or a message saying why there is nothing to plot.
    ///
    /// # Errors
    ///
    /// Returns a message when no drawing is open or it has nothing to plot.
    pub fn plot_pdf(&self) -> Result<Vec<u8>, String> {
        self.plot_bytes(Format::Pdf)
    }

    /// The drawing as SVG text bytes.
    ///
    /// # Errors
    ///
    /// Returns a message when no drawing is open or it has nothing to plot.
    pub fn plot_svg(&self) -> Result<Vec<u8>, String> {
        self.plot_bytes(Format::Svg)
    }

    /// The drawing as PNG bytes.
    ///
    /// # Errors
    ///
    /// Returns a message when no drawing is open or it has nothing to plot.
    pub fn plot_png(&self) -> Result<Vec<u8>, String> {
        self.plot_bytes(Format::Png)
    }

    fn plot_bytes(&self, format: Format) -> Result<Vec<u8>, String> {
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
        Ok(match format {
            Format::Pdf => write_pdf(w, h, &layers, &paths),
            Format::Svg => write_svg(w, h, &layers, &paths).into_bytes(),
            Format::Png => write_png(&rasterise(w, h, PNG_DPI, &paths)),
        })
    }

    /// Starts PLOT, EXPORT or one of the format commands: asks for the file's name.
    pub(crate) fn start_plot(&mut self, format: Format) {
        if let Err(e) = self.plot_bytes(format) {
            self.log.push(e);
            return;
        }
        let default = self.default_plot_name(format);
        self.prompt = format!("Enter file name <{default}>:");
        self.pending = Some(Pending::PlotName(format));
    }

    fn default_plot_name(&self, format: Format) -> String {
        let stem = self.file_name().map_or("Drawing1", |n| {
            n.rsplit_once('.').map_or(n, |(stem, _)| stem)
        });
        format!("{stem}.{}", format.extension())
    }

    /// The typed file name.
    pub(crate) fn plot_input(&mut self, format: Format, text: &str) {
        self.prompt.clear();
        let text = text.trim().trim_matches('"');
        let name = if text.is_empty() {
            self.default_plot_name(format)
        } else if Format::from_name(text).is_some() {
            text.to_string()
        } else {
            format!("{text}.{}", format.extension())
        };
        // A typed extension picks the format, so EXPORT can write any of the three.
        let format = Format::from_name(&name).unwrap_or(format);
        let bytes = match self.plot_bytes(format) {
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
        self.log.push(format!("Wrote {shown}."));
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

    #[test]
    fn svg_and_png_come_from_the_same_plot_and_the_extension_picks_the_format() {
        let mut app = App::new();
        for l in ["LINE", "0,0", "100,50", ""] {
            app.submit(l);
        }
        let svg = String::from_utf8(app.plot_svg().expect("svg")).expect("utf8");
        assert!(svg.contains("<svg") && svg.contains("<line"));
        assert!(
            app.plot_png()
                .expect("png")
                .starts_with(&[0x89, b'P', b'N', b'G'])
        );
        let path = std::env::temp_dir().join("mcad-export-test.svg");
        app.submit("EXPORT");
        app.submit(&path.to_string_lossy());
        let written = std::fs::read_to_string(&path).expect("file");
        assert!(written.contains("<svg"));
        let _ = std::fs::remove_file(path);
        let png = std::env::temp_dir().join("mcad-pngout-test");
        app.submit("PNGOUT");
        app.submit(&png.to_string_lossy());
        let png = png.with_extension("png");
        assert!(
            std::fs::read(&png)
                .expect("file")
                .starts_with(&[0x89, b'P'])
        );
        let _ = std::fs::remove_file(png);
    }
}
