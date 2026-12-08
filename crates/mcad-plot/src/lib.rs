//! mcad-plot: the plot pipeline and page setups (P8.1, partial).
//!
//! A [`PageSetup`] says what to plot and how: paper, orientation, margins, the plot
//! area, the scale, the offset and the rotation. [`PageSetup::plan`] turns it and the
//! drawing extents into a [`PlotPlan`]: the printable area on paper, the transform from
//! model units to paper millimetres, and the scale. [`PlotPlan::plot_lines`] clips and
//! maps drawing segments to paper, which is the geometry every output backend (PDF, SVG,
//! PNG, printing) will consume.
//!
//! - Scale `Fit` fills the printable area. A ratio is paper millimetres per model unit.
//! - The offset moves the plot from its corner, or centres it when `centre` is set.
//! - A page setup can be saved to and read from a simple text form (our format). Importing
//!   `.pc3` files is not done.
//!
//! Paper sizes are the usual ISO and US sizes. They are our table, not a device's, and the
//! plot rules (what fits, the offset origin, rotation) follow the public conventions. They
//! are **unvalidated against a reference application**. Output that matches a reference application needs
//! reference files and reference output.

pub mod pdf;
pub mod plotstyle;
pub mod publish;
pub mod raster;
pub mod sheetset;

use mcad_geom::{LineSeg, Point2};

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-plot";

/// A paper size in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaperSize {
    /// Width in millimetres (short edge for portrait).
    pub width: f64,
    /// Height in millimetres.
    pub height: f64,
}

impl PaperSize {
    /// A named standard size: A4, A3, A2, A1, A0 or LETTER.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let (w, h) = match name.to_ascii_uppercase().as_str() {
            "A4" => (210.0, 297.0),
            "A3" => (297.0, 420.0),
            "A2" => (420.0, 594.0),
            "A1" => (594.0, 841.0),
            "A0" => (841.0, 1189.0),
            "LETTER" => (215.9, 279.4),
            _ => return None,
        };
        Some(Self {
            width: w,
            height: h,
        })
    }
}

/// Paper orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// Short edge across.
    Portrait,
    /// Long edge across.
    Landscape,
}

/// What part of the drawing to plot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlotArea {
    /// All drawn objects.
    Extents,
    /// A window of model space, from corner to corner.
    Window(Point2, Point2),
}

/// The plot scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlotScale {
    /// Fill the printable area.
    Fit,
    /// Paper millimetres per model unit (`1:50` is 0.02).
    Ratio(f64),
}

/// A page setup.
#[derive(Debug, Clone, PartialEq)]
pub struct PageSetup {
    /// The setup's name.
    pub name: String,
    /// The paper.
    pub paper: PaperSize,
    /// The orientation.
    pub orientation: Orientation,
    /// Margins in millimetres: left, bottom, right, top.
    pub margins: [f64; 4],
    /// What to plot.
    pub area: PlotArea,
    /// The scale.
    pub scale: PlotScale,
    /// Offset from the printable corner in millimetres (ignored when centred).
    pub offset: Point2,
    /// Centre the plot in the printable area.
    pub centre: bool,
    /// Rotation in degrees: 0, 90, 180 or 270.
    pub rotation_deg: u16,
}

/// Errors from page setups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlotError {
    /// The margins leave no printable area.
    NoPrintableArea,
    /// The rotation is not 0, 90, 180 or 270.
    BadRotation(u16),
    /// The plot area or the drawing has no size to plot.
    EmptyArea,
    /// The ratio is not positive and finite.
    BadRatio,
    /// A saved setup line could not be read.
    BadLine(String),
}

impl std::fmt::Display for PlotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPrintableArea => write!(f, "the margins leave no printable area"),
            Self::BadRotation(r) => write!(f, "rotation {r} is not 0, 90, 180 or 270"),
            Self::EmptyArea => write!(f, "there is nothing to plot"),
            Self::BadRatio => write!(f, "the scale ratio must be positive"),
            Self::BadLine(l) => write!(f, "cannot read setup line: {l}"),
        }
    }
}

impl std::error::Error for PlotError {}

/// The result of planning a plot: where it lands on paper and at what scale.
#[derive(Debug, Clone, PartialEq)]
pub struct PlotPlan {
    /// The printable rectangle on paper, in millimetres, as (min, max).
    pub printable: (Point2, Point2),
    /// The model-space rectangle plotted, as (min, max).
    pub model_window: (Point2, Point2),
    /// Paper millimetres per model unit.
    pub scale: f64,
    /// Rotation in degrees.
    pub rotation_deg: u16,
    /// Paper position of the model window's minimum corner, before rotation.
    pub origin: Point2,
}

impl PlotPlan {
    /// Maps a model point to paper millimetres, applying scale, placement and rotation.
    #[must_use]
    pub fn to_paper(&self, p: Point2) -> Point2 {
        let (min, _) = self.model_window;
        let x = (p.x - min.x) * self.scale;
        let y = (p.y - min.y) * self.scale;
        let (x, y) = match self.rotation_deg {
            90 => (-y, x),
            180 => (-x, -y),
            270 => (y, -x),
            _ => (x, y),
        };
        Point2::new(self.origin.x + x, self.origin.y + y)
    }

    /// Clips the drawing segments to the model window and maps them to paper. Segments
    /// outside the window are dropped, and segments crossing it are cut at its edges.
    #[must_use]
    pub fn plot_lines(&self, lines: &[LineSeg]) -> Vec<LineSeg> {
        let (min, max) = self.model_window;
        let mut out = Vec::new();
        for s in lines {
            for (a, b) in clip_to_window(s.a, s.b, min, max) {
                out.push(LineSeg {
                    a: self.to_paper(a),
                    b: self.to_paper(b),
                });
            }
        }
        out
    }
}

fn clip_to_window(a: Point2, b: Point2, min: Point2, max: Point2) -> Vec<(Point2, Point2)> {
    // Liang-Barsky clipping to an axis-aligned window.
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.x - min.x),
        (dx, max.x - a.x),
        (-dy, a.y - min.y),
        (dy, max.y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return Vec::new();
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return Vec::new();
                }
                t0 = t0.max(r);
            } else {
                if r < t0 {
                    return Vec::new();
                }
                t1 = t1.min(r);
            }
        }
    }
    if t0 >= t1 {
        return Vec::new();
    }
    vec![(
        Point2::new(a.x + dx * t0, a.y + dy * t0),
        Point2::new(a.x + dx * t1, a.y + dy * t1),
    )]
}

impl PageSetup {
    /// A setup on A4 landscape with fit scale, no margins beyond 10 mm, and plotting extents.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            paper: PaperSize {
                width: 210.0,
                height: 297.0,
            },
            orientation: Orientation::Landscape,
            margins: [10.0; 4],
            area: PlotArea::Extents,
            scale: PlotScale::Fit,
            offset: Point2::new(0.0, 0.0),
            centre: true,
            rotation_deg: 0,
        }
    }

    /// The paper as it is oriented.
    #[must_use]
    pub fn oriented_paper(&self) -> (f64, f64) {
        match self.orientation {
            Orientation::Portrait => (self.paper.width, self.paper.height),
            Orientation::Landscape => (self.paper.height, self.paper.width),
        }
    }

    /// Plans a plot of the drawing extents (min and max corners in model units).
    ///
    /// # Errors
    /// See [`PlotError`].
    pub fn plan(&self, extents: (Point2, Point2)) -> Result<PlotPlan, PlotError> {
        if !matches!(self.rotation_deg, 0 | 90 | 180 | 270) {
            return Err(PlotError::BadRotation(self.rotation_deg));
        }
        let (pw, ph) = self.oriented_paper();
        let [l, b, r, t] = self.margins;
        let (x0, y0, x1, y1) = (l, b, pw - r, ph - t);
        if x1 <= x0 || y1 <= y0 {
            return Err(PlotError::NoPrintableArea);
        }
        let window = match self.area {
            PlotArea::Extents => extents,
            PlotArea::Window(a, b) => (
                Point2::new(a.x.min(b.x), a.y.min(b.y)),
                Point2::new(a.x.max(b.x), a.y.max(b.y)),
            ),
        };
        let (min, max) = window;
        let (mw, mh) = (max.x - min.x, max.y - min.y);
        if mw <= 0.0 && mh <= 0.0 {
            return Err(PlotError::EmptyArea);
        }
        // Size of the plotted area on paper for the chosen rotation.
        let (rw, rh) = match self.rotation_deg {
            90 | 270 => (mh, mw),
            _ => (mw, mh),
        };
        let scale = match self.scale {
            PlotScale::Ratio(s) => {
                if !s.is_finite() || s <= 0.0 {
                    return Err(PlotError::BadRatio);
                }
                s
            }
            PlotScale::Fit => {
                let fx = if rw > 0.0 {
                    (x1 - x0) / rw
                } else {
                    f64::INFINITY
                };
                let fy = if rh > 0.0 {
                    (y1 - y0) / rh
                } else {
                    f64::INFINITY
                };
                let s = fx.min(fy);
                if !s.is_finite() || s <= 0.0 {
                    return Err(PlotError::EmptyArea);
                }
                s
            }
        };
        let (paper_w, paper_h) = (rw * scale, rh * scale);
        let origin = if self.centre {
            Point2::new(
                x0 + (x1 - x0 - paper_w) / 2.0,
                y0 + (y1 - y0 - paper_h) / 2.0,
            )
        } else {
            Point2::new(x0 + self.offset.x, y0 + self.offset.y)
        };
        Ok(PlotPlan {
            printable: (Point2::new(x0, y0), Point2::new(x1, y1)),
            model_window: (min, max),
            scale,
            rotation_deg: self.rotation_deg,
            origin,
        })
    }

    /// Writes the setup as `key = value` lines (our format).
    #[must_use]
    pub fn to_text(&self) -> String {
        let area = match self.area {
            PlotArea::Extents => "extents".to_string(),
            PlotArea::Window(a, b) => format!("window {} {} {} {}", a.x, a.y, b.x, b.y),
        };
        let scale = match self.scale {
            PlotScale::Fit => "fit".to_string(),
            PlotScale::Ratio(s) => format!("{s}"),
        };
        format!(
            "name = {}\npaper = {} {}\norientation = {}\nmargins = {} {} {} {}\narea = {}\nscale = {}\noffset = {} {}\ncentre = {}\nrotation = {}\n",
            self.name,
            self.paper.width,
            self.paper.height,
            match self.orientation {
                Orientation::Portrait => "portrait",
                Orientation::Landscape => "landscape",
            },
            self.margins[0],
            self.margins[1],
            self.margins[2],
            self.margins[3],
            area,
            scale,
            self.offset.x,
            self.offset.y,
            self.centre,
            self.rotation_deg,
        )
    }

    /// Reads a setup written by [`PageSetup::to_text`].
    ///
    /// # Errors
    /// [`PlotError::BadLine`] for a line that does not read.
    pub fn from_text(text: &str) -> Result<Self, PlotError> {
        let mut ps = Self::new("");
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let bad = || PlotError::BadLine(line.to_string());
            let (key, value) = line.split_once('=').ok_or_else(bad)?;
            let v: Vec<&str> = value.split_whitespace().collect();
            let nums = |n: usize| -> Result<Vec<f64>, PlotError> {
                let parsed: Vec<f64> = v.iter().filter_map(|x| x.parse().ok()).collect();
                if parsed.len() == n && v.len() == n {
                    Ok(parsed)
                } else {
                    Err(bad())
                }
            };
            match key.trim() {
                "name" => ps.name = value.trim().to_string(),
                "paper" => {
                    let n = nums(2)?;
                    ps.paper = PaperSize {
                        width: n[0],
                        height: n[1],
                    };
                }
                "orientation" => {
                    ps.orientation = match value.trim() {
                        "portrait" => Orientation::Portrait,
                        "landscape" => Orientation::Landscape,
                        _ => return Err(bad()),
                    }
                }
                "margins" => {
                    let n = nums(4)?;
                    ps.margins = [n[0], n[1], n[2], n[3]];
                }
                "area" => {
                    ps.area = if value.trim() == "extents" {
                        PlotArea::Extents
                    } else {
                        let n = match v.split_first() {
                            Some((first, rest)) if *first == "window" && rest.len() == 4 => rest
                                .iter()
                                .map(|x| x.parse::<f64>().map_err(|_| bad()))
                                .collect::<Result<Vec<f64>, _>>()?,
                            _ => return Err(bad()),
                        };
                        PlotArea::Window(Point2::new(n[0], n[1]), Point2::new(n[2], n[3]))
                    };
                }
                "scale" => {
                    ps.scale = if value.trim() == "fit" {
                        PlotScale::Fit
                    } else {
                        PlotScale::Ratio(value.trim().parse().map_err(|_| bad())?)
                    };
                }
                "offset" => {
                    let n = nums(2)?;
                    ps.offset = Point2::new(n[0], n[1]);
                }
                "centre" => ps.centre = value.trim().parse().map_err(|_| bad())?,
                "rotation" => ps.rotation_deg = value.trim().parse().map_err(|_| bad())?,
                _ => return Err(bad()),
            }
        }
        Ok(ps)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn extents() -> (Point2, Point2) {
        (Point2::new(0.0, 0.0), Point2::new(100.0, 50.0))
    }

    #[test]
    fn fit_fills_the_printable_area_in_one_direction() {
        let ps = PageSetup::new("fit");
        // A4 landscape: 297 x 210 mm, 10 mm margins: 277 x 190 mm printable.
        let plan = ps.plan(extents()).expect("plan");
        assert!(close(plan.scale, 2.77), "scale {}", plan.scale);
        // 100 model units across is 277 mm; 50 units is 138.5 mm, centred vertically.
        let corner = plan.to_paper(Point2::new(100.0, 50.0));
        assert!(close(corner.x, 10.0 + 277.0), "x {}", corner.x);
        assert!(
            (corner.y - (10.0 + (190.0 - 138.5) / 2.0 + 138.5)).abs() < 1e-9,
            "y {}",
            corner.y
        );
    }

    #[test]
    fn a_ratio_scale_and_an_offset_place_the_plot() {
        let mut ps = PageSetup::new("ratio");
        ps.scale = PlotScale::Ratio(0.02);
        ps.centre = false;
        ps.offset = Point2::new(5.0, 7.0);
        let plan = ps.plan(extents()).expect("plan");
        assert!(close(plan.scale, 0.02));
        let p = plan.to_paper(Point2::new(50.0, 25.0));
        assert!(close(p.x, 10.0 + 5.0 + 1.0));
        assert!(close(p.y, 10.0 + 7.0 + 0.5));
    }

    #[test]
    fn rotation_turns_the_plot_about_its_origin() {
        let mut ps = PageSetup::new("rot");
        ps.scale = PlotScale::Ratio(1.0);
        ps.centre = false;
        ps.rotation_deg = 90;
        let plan = ps.plan(extents()).expect("plan");
        let a = plan.to_paper(Point2::new(0.0, 0.0));
        let b = plan.to_paper(Point2::new(10.0, 0.0));
        // Moving 10 units along +X moves the paper point 10 mm along +Y after a quarter turn.
        assert!(close(b.x, a.x) && close(b.y - a.y, 10.0), "a {a:?} b {b:?}");
    }

    #[test]
    fn lines_outside_the_window_are_dropped_and_crossing_ones_are_cut() {
        let mut ps = PageSetup::new("w");
        ps.area = PlotArea::Window(Point2::new(0.0, 0.0), Point2::new(10.0, 10.0));
        ps.scale = PlotScale::Ratio(1.0);
        let plan = ps.plan(extents()).expect("plan");
        let lines = vec![
            LineSeg {
                a: Point2::new(-5.0, 5.0),
                b: Point2::new(15.0, 5.0),
            },
            LineSeg {
                a: Point2::new(20.0, 20.0),
                b: Point2::new(30.0, 30.0),
            },
        ];
        let out = plan.plot_lines(&lines);
        assert_eq!(out.len(), 1);
        assert!(close(out[0].a.x, plan.to_paper(Point2::new(0.0, 5.0)).x));
        assert!(close(out[0].b.x, plan.to_paper(Point2::new(10.0, 5.0)).x));
    }

    #[test]
    fn bad_setups_are_refused() {
        let mut ps = PageSetup::new("bad");
        ps.margins = [200.0, 0.0, 200.0, 0.0];
        assert_eq!(ps.plan(extents()), Err(PlotError::NoPrintableArea));
        let mut ps = PageSetup::new("rot");
        ps.rotation_deg = 45;
        assert_eq!(ps.plan(extents()), Err(PlotError::BadRotation(45)));
        let mut ps = PageSetup::new("ratio");
        ps.scale = PlotScale::Ratio(0.0);
        assert_eq!(ps.plan(extents()), Err(PlotError::BadRatio));
        assert_eq!(
            PageSetup::new("empty").plan((Point2::new(1.0, 1.0), Point2::new(1.0, 1.0))),
            Err(PlotError::EmptyArea)
        );
    }

    #[test]
    fn a_setup_round_trips_through_its_text_form() {
        let mut ps = PageSetup::new("Plan A3");
        ps.paper = PaperSize::named("A3").expect("A3");
        ps.orientation = Orientation::Portrait;
        ps.area = PlotArea::Window(Point2::new(1.0, 2.0), Point2::new(3.0, 4.0));
        ps.scale = PlotScale::Ratio(0.02);
        ps.centre = false;
        ps.offset = Point2::new(2.5, 3.5);
        ps.rotation_deg = 180;
        let back = PageSetup::from_text(&ps.to_text()).expect("read back");
        assert_eq!(back, ps);
        assert!(PageSetup::from_text("nonsense = 1").is_err());
        assert!(PageSetup::from_text("paper = 1").is_err());
    }

    #[test]
    fn standard_paper_names_are_known() {
        assert_eq!(
            PaperSize::named("a4"),
            Some(PaperSize {
                width: 210.0,
                height: 297.0
            })
        );
        assert_eq!(PaperSize::named("B7"), None);
    }
}
