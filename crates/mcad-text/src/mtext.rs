//! MTEXT inline formatting codes (P3.4, partial).
//!
//! Parses the common inline codes into styled runs and paragraph breaks. The
//! codes handled are `\P` (paragraph), `\L`/`\l` (underline), `\O`/`\o`
//! (overline), `\K`/`\k` (strike-through), `\fFAMILY;` (font), `\H<n>x;` and
//! `\H<n>;` (height), `\C<n>;` (ACI colour), `\~` (non-breaking space),
//! `\\`, `\{`, `\}` (escapes), and `{...}` groups, which restore the state
//! when they close.
//!
//! Stacked fractions (`\S`), column and tab codes and width factors are read
//! as plain text here. They are not laid out yet. Parsing never panics.

/// Style state for a run of text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunStyle {
    /// Font family from `\f`, if any.
    pub font: Option<String>,
    /// Text height from `\H`, if any, in drawing units.
    pub height: Option<f64>,
    /// ACI colour from `\C`, if any.
    pub aci: Option<u8>,
    /// Underline is on.
    pub underline: bool,
    /// Overline is on.
    pub overline: bool,
    /// Strike-through is on.
    pub strike: bool,
}

/// A piece of text with one style.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The visible text, with codes removed.
    pub text: String,
    /// The style in effect for this text.
    pub style: RunStyle,
}

/// The parsed content: runs grouped into paragraphs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MText {
    /// Paragraphs, each a list of runs. Empty paragraphs are kept.
    pub paragraphs: Vec<Vec<Run>>,
}

impl MText {
    /// The plain text, with paragraphs joined by newlines and no formatting.
    #[must_use]
    pub fn plain(&self) -> String {
        self.paragraphs
            .iter()
            .map(|p| p.iter().map(|r| r.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Parses MTEXT content. Unknown codes are dropped, and the backslash is kept as text if no code follows.
#[must_use]
pub fn parse(input: &str) -> MText {
    let chars: Vec<char> = input.chars().collect();
    let mut out = MText {
        paragraphs: vec![Vec::new()],
    };
    let mut style = RunStyle::default();
    let mut stack: Vec<RunStyle> = Vec::new();
    let mut buf = String::new();

    let flush = |buf: &mut String, out: &mut MText, style: &RunStyle| {
        if !buf.is_empty() {
            let text = std::mem::take(buf);
            if let Some(par) = out.paragraphs.last_mut() {
                par.push(Run {
                    text,
                    style: style.clone(),
                });
            }
        }
    };

    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        i += 1;
        match c {
            '{' => {
                flush(&mut buf, &mut out, &style);
                stack.push(style.clone());
            }
            '}' => {
                flush(&mut buf, &mut out, &style);
                if let Some(prev) = stack.pop() {
                    style = prev;
                }
            }
            '\\' => {
                let Some(&code) = chars.get(i) else {
                    buf.push('\\');
                    break;
                };
                i += 1;
                match code {
                    'P' => {
                        flush(&mut buf, &mut out, &style);
                        out.paragraphs.push(Vec::new());
                    }
                    'L' => {
                        flush(&mut buf, &mut out, &style);
                        style.underline = true;
                    }
                    'l' => {
                        flush(&mut buf, &mut out, &style);
                        style.underline = false;
                    }
                    'O' => {
                        flush(&mut buf, &mut out, &style);
                        style.overline = true;
                    }
                    'o' => {
                        flush(&mut buf, &mut out, &style);
                        style.overline = false;
                    }
                    'K' => {
                        flush(&mut buf, &mut out, &style);
                        style.strike = true;
                    }
                    'k' => {
                        flush(&mut buf, &mut out, &style);
                        style.strike = false;
                    }
                    '~' => buf.push('\u{a0}'),
                    '\\' | '{' | '}' => buf.push(code),
                    'f' | 'F' => {
                        let (arg, next) = read_until_semicolon(&chars, i);
                        i = next;
                        flush(&mut buf, &mut out, &style);
                        let family = arg.split('|').next().unwrap_or("").trim().to_string();
                        style.font = if family.is_empty() {
                            None
                        } else {
                            Some(family)
                        };
                    }
                    'H' => {
                        let (arg, next) = read_until_semicolon(&chars, i);
                        i = next;
                        flush(&mut buf, &mut out, &style);
                        // `\H2x;` is a factor of the current height, which we cannot resolve here.
                        let number = arg.trim_end_matches('x');
                        if !arg.ends_with('x') {
                            style.height = number
                                .trim()
                                .parse::<f64>()
                                .ok()
                                .filter(|v| v.is_finite() && *v > 0.0);
                        }
                    }
                    'C' => {
                        let (arg, next) = read_until_semicolon(&chars, i);
                        i = next;
                        flush(&mut buf, &mut out, &style);
                        style.aci = arg.trim().parse::<u8>().ok();
                    }
                    _ => {
                        // Unknown or unsupported code: drop it, and skip to its terminator if it has one.
                        if code.is_alphabetic() {
                            let (_, next) = read_until_semicolon(&chars, i);
                            i = next;
                        }
                    }
                }
            }
            _ => buf.push(c),
        }
    }
    flush(&mut buf, &mut out, &style);
    out
}

/// Reads characters up to and including the next `;`, starting at `from`.
/// Returns the text read (without the `;`) and the index after it. If there is no `;`, reads to the end.
fn read_until_semicolon(chars: &[char], from: usize) -> (String, usize) {
    let mut arg = String::new();
    let mut i = from;
    while let Some(&c) = chars.get(i) {
        i += 1;
        if c == ';' {
            return (arg, i);
        }
        arg.push(c);
    }
    (arg, i)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_one_run() {
        let m = parse("Hello");
        assert_eq!(m.plain(), "Hello");
        assert_eq!(m.paragraphs.len(), 1);
    }

    #[test]
    fn paragraph_break_splits_paragraphs() {
        let m = parse("one\\Ptwo");
        assert_eq!(m.plain(), "one\ntwo");
        assert_eq!(m.paragraphs.len(), 2);
    }

    #[test]
    fn underline_applies_until_turned_off() {
        let m = parse("a\\Lb\\lc");
        let runs = &m.paragraphs[0];
        assert_eq!(runs.len(), 3);
        assert!(!runs[0].style.underline);
        assert!(runs[1].style.underline && runs[1].text == "b");
        assert!(!runs[2].style.underline);
    }

    #[test]
    fn groups_restore_style_on_close() {
        let m = parse("{\\Lx}y");
        let runs = &m.paragraphs[0];
        assert!(runs[0].style.underline);
        assert!(!runs[1].style.underline);
        assert_eq!(runs[1].text, "y");
    }

    #[test]
    fn font_height_and_colour_codes_are_read() {
        let m = parse("\\fArial|b0;\\H2.5;\\C1;text");
        let style = &m.paragraphs[0][0].style;
        assert_eq!(style.font.as_deref(), Some("Arial"));
        assert_eq!(style.height, Some(2.5));
        assert_eq!(style.aci, Some(1));
    }

    #[test]
    fn escapes_and_unknown_codes() {
        assert_eq!(parse("a\\\\b\\{c\\}").plain(), "a\\b{c}");
        assert_eq!(parse("x\\Qy;z").plain(), "xz");
        assert_eq!(parse("tail\\").plain(), "tail\\");
    }

    #[test]
    fn unterminated_arguments_do_not_panic() {
        let _ = parse("\\fArial");
        let _ = parse("\\H");
        let _ = parse("{");
        let _ = parse("}");
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Arbitrary input never panics the MTEXT parser.
        #[test]
        fn arbitrary_input_never_panics(s in "[ -~\\\\{}\n]{0,200}") {
            let _ = parse(&s);
        }
    }
}

/// Escapes text so that MTEXT reads it back as plain text.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            other => out.push(other),
        }
    }
    out
}

/// Writes parsed content back as MTEXT source. Each run is its own group, so the
/// style is restored after it. Parsing the result gives the same content (P6.5 round trip).
#[must_use]
pub fn serialize(content: &MText) -> String {
    let mut out = String::new();
    for (i, paragraph) in content.paragraphs.iter().enumerate() {
        if i > 0 {
            out.push_str("\\P");
        }
        for run in paragraph {
            if run.text.is_empty() {
                continue;
            }
            out.push('{');
            let s = &run.style;
            if let Some(font) = &s.font {
                out.push_str("\\f");
                out.push_str(font);
                out.push(';');
            }
            if let Some(h) = s.height {
                out.push_str(&format!("\\H{h};"));
            }
            if let Some(c) = s.aci {
                out.push_str(&format!("\\C{c};"));
            }
            if s.underline {
                out.push_str("\\L");
            }
            if s.overline {
                out.push_str("\\O");
            }
            if s.strike {
                out.push_str("\\K");
            }
            out.push_str(&escape(&run.text));
            out.push('}');
        }
    }
    out
}

#[cfg(test)]
mod serialize_tests {
    use super::*;

    #[test]
    fn serialized_content_parses_back_to_the_same_content() {
        for src in [
            "plain",
            "\\L under\\l and {\\O over\\o}",
            "a\\Pb",
            "\\H2.5;big \\C1;red\\C7; \\\\ \\{x\\}",
            "{\\fArial;\\K strike\\k} end",
        ] {
            let m = parse(src);
            assert_eq!(parse(&serialize(&m)), m, "source {src:?}");
        }
    }

    #[test]
    fn text_with_codes_characters_is_escaped() {
        let m = MText {
            paragraphs: vec![vec![Run {
                text: "a\\b{c}".into(),
                style: RunStyle::default(),
            }]],
        };
        assert_eq!(parse(&serialize(&m)), m);
    }
}

#[cfg(test)]
mod fuzz_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn parse_then_serialize_is_stable(s in "[ -~\\\\{}\n]{0,120}") {
            let m = parse(&s);
            prop_assert_eq!(parse(&serialize(&m)), m);
        }
    }
}
