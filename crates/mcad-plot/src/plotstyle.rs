//! Plot styles: colour-dependent (CTB) and named (STB) styles, colour mapping, screening and
//! lineweights (P8.2, partial).
//!
//! A [`PlotStyle`] maps a colour key to a [`StyleEntry`]. A CTB style is keyed by the reference application
//! colour index (1 to 255). An STB style is keyed by name. The text form is our own
//! line-based reading of the public description of these styles:
//!
//! ```text
//! kind ctb
//! aci 1 color 255 0 0 screen 100 lineweight 0.25
//! aci 2 object-colour screen 50
//! ```
//!
//! - `color R G B` sets the plotted colour. `object-colour` keeps the object's colour.
//! - `screen P` sets the screening in percent (100 is full strength, 0 is white).
//! - `lineweight W` sets the lineweight in millimetres.
//!
//! The mapping and the defaults (screening blends towards white, a default lineweight of
//! 0.25 mm) are our rules. Real CTB and STB files are **unvalidated against a reference application**, and
//! checking them needs reference files and reference output.
//!
//! Not done: the binary CTB and STB files, the plot style manager, the end and join styles,
//! and the lineweight-to-pen mapping of a particular plotter.

use std::collections::BTreeMap;

/// Default lineweight in millimetres when a style does not set one.
pub const DEFAULT_LINEWEIGHT_MM: f64 = 0.25;

/// Whether a style is keyed by colour index or by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    /// Colour-dependent: keyed by DXF colour index (ACI).
    Ctb,
    /// Named: keyed by name.
    Stb,
}

/// The key of a style entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum StyleKey {
    /// An DXF colour index (ACI), 1 to 255.
    Aci(u8),
    /// A style name.
    Name(String),
}

/// What one colour key plots as.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleEntry {
    /// The plotted colour. None means the object's own colour is kept.
    pub color: Option<(u8, u8, u8)>,
    /// Screening in percent, 0 to 100.
    pub screening: u8,
    /// Lineweight in millimetres, if set.
    pub lineweight_mm: Option<f64>,
}

impl Default for StyleEntry {
    fn default() -> Self {
        Self {
            color: None,
            screening: 100,
            lineweight_mm: None,
        }
    }
}

/// Errors from plot style reading and mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StyleError {
    /// A line does not read.
    BadLine(String),
    /// A colour index outside 1 to 255, or a screening above 100, or a lineweight not positive.
    BadValue(String),
    /// The style has no `kind` line.
    MissingKind,
    /// A key appears twice.
    Duplicate(String),
}

impl std::fmt::Display for StyleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadLine(l) => write!(f, "cannot read plot style line: {l}"),
            Self::BadValue(v) => write!(f, "{v} is not a valid plot style value"),
            Self::MissingKind => write!(f, "the plot style needs a kind line (ctb or stb)"),
            Self::Duplicate(k) => write!(f, "plot style key {k} appears twice"),
        }
    }
}

impl std::error::Error for StyleError {}

/// A plot style.
#[derive(Debug, Clone, PartialEq)]
pub struct PlotStyle {
    /// Colour-dependent or named.
    pub kind: StyleKind,
    /// The entries.
    pub entries: BTreeMap<StyleKey, StyleEntry>,
}

fn parse_u8_in(text: &str, lo: u8, hi: u8) -> Result<u8, StyleError> {
    text.parse::<u8>()
        .ok()
        .filter(|v| *v >= lo && *v <= hi)
        .ok_or_else(|| StyleError::BadValue(text.to_string()))
}

impl PlotStyle {
    /// An empty style of a kind.
    #[must_use]
    pub fn new(kind: StyleKind) -> Self {
        Self {
            kind,
            entries: BTreeMap::new(),
        }
    }

    /// Reads a style from its text form.
    ///
    /// # Errors
    /// See [`StyleError`].
    pub fn parse(text: &str) -> Result<Self, StyleError> {
        let mut kind = None;
        let mut entries = BTreeMap::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let bad = || StyleError::BadLine(line.to_string());
            let mut words = line.split_whitespace();
            match words.next() {
                Some("kind") => {
                    kind = Some(match words.next() {
                        Some("ctb") => StyleKind::Ctb,
                        Some("stb") => StyleKind::Stb,
                        _ => return Err(bad()),
                    });
                }
                Some(head @ ("aci" | "style")) => {
                    let key = if head == "aci" {
                        StyleKey::Aci(parse_u8_in(words.next().ok_or_else(bad)?, 1, 255)?)
                    } else {
                        // The name is the rest of the line up to the first option keyword.
                        let rest: Vec<&str> = words.collect();
                        let end = rest
                            .iter()
                            .position(|w| {
                                matches!(*w, "color" | "object-colour" | "screen" | "lineweight")
                            })
                            .unwrap_or(rest.len());
                        let name = rest
                            .get(..end)
                            .ok_or_else(bad)?
                            .join(" ")
                            .trim_matches('"')
                            .to_string();
                        if name.is_empty() {
                            return Err(bad());
                        }
                        // Re-read the options that follow the name.
                        let mut entry = StyleEntry::default();
                        Self::read_options(&rest[end..], &mut entry, line)?;
                        if entries
                            .insert(StyleKey::Name(name.clone()), entry)
                            .is_some()
                        {
                            return Err(StyleError::Duplicate(name));
                        }
                        continue;
                    };
                    let mut entry = StyleEntry::default();
                    let rest: Vec<&str> = words.collect();
                    Self::read_options(&rest, &mut entry, line)?;
                    if entries.insert(key.clone(), entry).is_some() {
                        return Err(StyleError::Duplicate(format!("{key:?}")));
                    }
                }
                _ => return Err(bad()),
            }
        }
        let kind = kind.ok_or(StyleError::MissingKind)?;
        Ok(Self { kind, entries })
    }

    fn read_options(words: &[&str], entry: &mut StyleEntry, line: &str) -> Result<(), StyleError> {
        let bad = || StyleError::BadLine(line.to_string());
        let mut i = 0;
        while let Some(w) = words.get(i) {
            match *w {
                "color" => {
                    let r = parse_u8_in(words.get(i + 1).ok_or_else(bad)?, 0, 255)?;
                    let g = parse_u8_in(words.get(i + 2).ok_or_else(bad)?, 0, 255)?;
                    let b = parse_u8_in(words.get(i + 3).ok_or_else(bad)?, 0, 255)?;
                    entry.color = Some((r, g, b));
                    i += 4;
                }
                "object-colour" => {
                    entry.color = None;
                    i += 1;
                }
                "screen" => {
                    entry.screening = parse_u8_in(words.get(i + 1).ok_or_else(bad)?, 0, 100)?;
                    i += 2;
                }
                "lineweight" => {
                    let v: f64 = words
                        .get(i + 1)
                        .and_then(|x| x.parse().ok())
                        .ok_or_else(bad)?;
                    if !v.is_finite() || v <= 0.0 {
                        return Err(StyleError::BadValue(v.to_string()));
                    }
                    entry.lineweight_mm = Some(v);
                    i += 2;
                }
                _ => return Err(bad()),
            }
        }
        Ok(())
    }

    /// Writes the style in its text form. Parsing the result gives the same style.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "kind {}\n",
            match self.kind {
                StyleKind::Ctb => "ctb",
                StyleKind::Stb => "stb",
            }
        );
        for (key, e) in &self.entries {
            let head = match key {
                StyleKey::Aci(n) => format!("aci {n}"),
                StyleKey::Name(name) => format!("style \"{name}\""),
            };
            out.push_str(&head);
            match e.color {
                Some((r, g, b)) => out.push_str(&format!(" color {r} {g} {b}")),
                None => out.push_str(" object-colour"),
            }
            out.push_str(&format!(" screen {}", e.screening));
            if let Some(w) = e.lineweight_mm {
                out.push_str(&format!(" lineweight {w}"));
            }
            out.push('\n');
        }
        out
    }

    /// The entry for an DXF colour index (ACI), or the default entry if none is set.
    #[must_use]
    pub fn entry_for_aci(&self, aci: u8) -> StyleEntry {
        self.entries
            .get(&StyleKey::Aci(aci))
            .cloned()
            .unwrap_or_default()
    }

    /// Maps an object's colour to the colour it plots as. `object_rgb` is the object's own
    /// colour (used when the entry keeps the object colour). Screening blends the colour
    /// towards white.
    #[must_use]
    pub fn map_colour(&self, aci: u8, object_rgb: (u8, u8, u8)) -> (u8, u8, u8) {
        let e = self.entry_for_aci(aci);
        let base = e.color.unwrap_or(object_rgb);
        let s = f64::from(e.screening) / 100.0;
        let blend = |c: u8| (f64::from(c) * s + 255.0 * (1.0 - s)).round() as u8;
        (blend(base.0), blend(base.1), blend(base.2))
    }

    /// The lineweight in millimetres for an DXF colour index (ACI).
    #[must_use]
    pub fn lineweight_mm(&self, aci: u8) -> f64 {
        self.entry_for_aci(aci)
            .lineweight_mm
            .unwrap_or(DEFAULT_LINEWEIGHT_MM)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const CTB: &str = "# a colour-dependent style\nkind ctb\naci 1 color 255 0 0 screen 100 lineweight 0.5\naci 2 object-colour screen 50\naci 3 color 0 0 255\n";

    #[test]
    fn a_ctb_style_reads_its_entries() {
        let s = PlotStyle::parse(CTB).expect("parse");
        assert_eq!(s.kind, StyleKind::Ctb);
        assert_eq!(s.entry_for_aci(1).color, Some((255, 0, 0)));
        assert_eq!(s.lineweight_mm(1), 0.5);
        assert_eq!(s.entry_for_aci(2).color, None);
        assert_eq!(s.entry_for_aci(3).screening, 100);
    }

    #[test]
    fn colour_mapping_applies_the_colour_and_the_screening() {
        let s = PlotStyle::parse(CTB).expect("parse");
        // Red at full strength.
        assert_eq!(s.map_colour(1, (9, 9, 9)), (255, 0, 0));
        // Object colour kept, at 50 % screening: blended with white.
        assert_eq!(s.map_colour(2, (0, 0, 255)), (128, 128, 255));
        // No entry: the object colour at full strength, default lineweight.
        assert_eq!(s.map_colour(7, (10, 20, 30)), (10, 20, 30));
        assert_eq!(s.lineweight_mm(7), DEFAULT_LINEWEIGHT_MM);
    }

    #[test]
    fn an_stb_style_is_keyed_by_name() {
        let text = "kind stb\nstyle \"Fine Lines\" color 0 0 0 screen 100 lineweight 0.13\nstyle Grey color 128 128 128 screen 100\n";
        let s = PlotStyle::parse(text).expect("parse");
        assert_eq!(s.kind, StyleKind::Stb);
        assert_eq!(
            s.entries
                .get(&StyleKey::Name("Fine Lines".into()))
                .and_then(|e| e.lineweight_mm),
            Some(0.13)
        );
        assert!(s.entries.contains_key(&StyleKey::Name("Grey".into())));
    }

    #[test]
    fn writing_and_reading_round_trip() {
        let s = PlotStyle::parse(CTB).expect("parse");
        assert_eq!(PlotStyle::parse(&s.to_text()).expect("read back"), s);
        let stb =
            PlotStyle::parse("kind stb\nstyle \"A B\" color 1 2 3 screen 40\n").expect("parse");
        assert_eq!(PlotStyle::parse(&stb.to_text()).expect("read back"), stb);
    }

    #[test]
    fn bad_styles_are_refused() {
        assert_eq!(
            PlotStyle::parse("aci 1 color 1 2 3\n"),
            Err(StyleError::MissingKind)
        );
        assert!(matches!(
            PlotStyle::parse("kind ctb\naci 0 color 1 1 1\n"),
            Err(StyleError::BadValue(_))
        ));
        assert!(matches!(
            PlotStyle::parse("kind ctb\naci 1 screen 101\n"),
            Err(StyleError::BadValue(_))
        ));
        assert!(matches!(
            PlotStyle::parse("kind ctb\naci 1 lineweight -1\n"),
            Err(StyleError::BadValue(_))
        ));
        assert!(matches!(
            PlotStyle::parse("kind ctb\naci 1 nonsense\n"),
            Err(StyleError::BadLine(_))
        ));
        assert!(matches!(
            PlotStyle::parse("kind ctb\naci 1\naci 1\n"),
            Err(StyleError::Duplicate(_))
        ));
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod fuzz_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn arbitrary_style_text_never_panics(s in "[ -~\\n]{0,200}") {
            let _ = PlotStyle::parse(&s);
        }
    }
}
