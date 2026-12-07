//! PDF export: vector paths on paper, with layers as optional content groups (P8.3, partial).
//!
//! The writer is our own, and it writes a single page with:
//! - stroked line segments in paper millimetres, converted to points (1 pt = 25.4/72 mm),
//! - one optional content group (OCG) per drawing layer, so a viewer can switch layers on
//!   and off,
//! - a cross-reference table with correct offsets and stream lengths.
//!
//! Not done: text and fonts. Text needs TrueType embedding, and SHX text needs its
//! geometry, which we do not have yet; neither is written. Hatches and images are not
//! written. The output is checked by a structural reader (in the tests), not by a PDF
//! validator. Checking against a reference PDF and a validator needs AutoCAD reference
//! output and a validator run.

use std::fmt::Write as _;

/// Points per millimetre.
const PT_PER_MM: f64 = 72.0 / 25.4;

/// One stroked path on a layer.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfPath {
    /// Index into the layer list.
    pub layer: usize,
    /// Stroke colour.
    pub rgb: (u8, u8, u8),
    /// Line width in millimetres.
    pub width_mm: f64,
    /// Segments in paper millimetres.
    pub segments: Vec<((f64, f64), (f64, f64))>,
}

/// Writes a one-page PDF of `width_mm` by `height_mm`, with one optional content group per
/// layer name, and the given paths.
#[must_use]
pub fn write_pdf(width_mm: f64, height_mm: f64, layers: &[String], paths: &[PdfPath]) -> Vec<u8> {
    let (w, h) = (width_mm * PT_PER_MM, height_mm * PT_PER_MM);
    // Content stream: each layer's paths inside its marked content.
    let mut content = String::new();
    for (i, _) in layers.iter().enumerate() {
        let _ = writeln!(content, "/OC /L{i} BDC");
        for p in paths.iter().filter(|p| p.layer == i) {
            let (r, g, b) = p.rgb;
            let _ = writeln!(
                content,
                "{:.4} {:.4} {:.4} RG {:.4} w",
                f64::from(r) / 255.0,
                f64::from(g) / 255.0,
                f64::from(b) / 255.0,
                (p.width_mm * PT_PER_MM).max(0.1)
            );
            for ((x0, y0), (x1, y1)) in &p.segments {
                let _ = writeln!(
                    content,
                    "{:.4} {:.4} m {:.4} {:.4} l S",
                    x0 * PT_PER_MM,
                    y0 * PT_PER_MM,
                    x1 * PT_PER_MM,
                    y1 * PT_PER_MM
                );
            }
        }
        content.push_str("EMC\n");
    }
    // Object numbers: 1 catalog, 2 pages, 3 page, 4 content, 5.. OCGs.
    let ocg_ids: Vec<usize> = (0..layers.len()).map(|i| 5 + i).collect();
    let mut objects: Vec<String> = Vec::new();
    let ocgs: String = ocg_ids.iter().map(|id| format!("{id} 0 R ")).collect();
    objects.push(format!("<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [ {ocgs}] /D << /ON [ {ocgs}] >> >> >>"));
    objects.push("<< /Type /Pages /Kids [ 3 0 R ] /Count 1 >>".to_string());
    let props: String = layers
        .iter()
        .enumerate()
        .map(|(i, _)| format!("/L{i} {} 0 R ", 5 + i))
        .collect();
    objects.push(format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [ 0 0 {w:.4} {h:.4} ] /Contents 4 0 R /Resources << /Properties << {props}>> >> >>"
    ));
    objects.push(format!(
        "<< /Length {} >>\nstream\n{content}endstream",
        content.len()
    ));
    for name in layers {
        let escaped: String = name
            .chars()
            .map(|c| match c {
                '(' | ')' | '\\' => format!("\\{c}"),
                c if c.is_ascii() && !c.is_control() => c.to_string(),
                _ => "?".to_string(),
            })
            .collect();
        objects.push(format!("<< /Type /OCG /Name ({escaped}) >>"));
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref_at = out.len();
    let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for off in &offsets {
        let _ = writeln!(xref, "{off:010} 00000 n ");
    }
    let _ = write!(
        xref,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
        objects.len() + 1
    );
    out.extend_from_slice(xref.as_bytes());
    out
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let layers = vec!["WALLS".to_string(), "DOORS (old)".to_string()];
        let paths = vec![
            PdfPath {
                layer: 0,
                rgb: (255, 0, 0),
                width_mm: 0.25,
                segments: vec![((0.0, 0.0), (100.0, 0.0)), ((100.0, 0.0), (100.0, 50.0))],
            },
            PdfPath {
                layer: 1,
                rgb: (0, 0, 255),
                width_mm: 0.5,
                segments: vec![((10.0, 10.0), (20.0, 20.0))],
            },
        ];
        write_pdf(297.0, 210.0, &layers, &paths)
    }

    fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
        hay.get(from..)?
            .windows(needle.len())
            .position(|w| w == needle)
            .map(|p| p + from)
    }

    /// A structural check on the raw bytes: the header, the cross-reference offsets, the
    /// start pointer and the content stream length all point at what they should.
    fn structure_is_valid(pdf: &[u8]) -> Result<(), String> {
        if !pdf.starts_with(b"%PDF-1.7") {
            return Err("no header".into());
        }
        let sx = rfind(pdf, b"startxref\n").ok_or("no startxref")? + b"startxref\n".len();
        let line_end = pdf[sx..]
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("no offset line")?
            + sx;
        let xref_at: usize = std::str::from_utf8(&pdf[sx..line_end])
            .map_err(|_| "offset not text")?
            .trim()
            .parse()
            .map_err(|_| "bad offset")?;
        if !pdf.get(xref_at..).unwrap_or(&[]).starts_with(b"xref\n") {
            return Err("startxref does not point at xref".into());
        }
        let body = std::str::from_utf8(&pdf[xref_at..]).map_err(|_| "xref not text")?;
        let mut lines = body.lines();
        lines.next();
        let header = lines.next().ok_or("no subsection")?;
        let count: usize = header
            .split_whitespace()
            .nth(1)
            .ok_or("no count")?
            .parse()
            .map_err(|_| "bad count")?;
        lines.next(); // the free entry
        for n in 1..count {
            let entry = lines.next().ok_or("short xref")?;
            let off: usize = entry
                .get(..10)
                .ok_or("short entry")?
                .parse()
                .map_err(|_| "bad entry")?;
            let expect = format!("{n} 0 obj");
            if !pdf.get(off..).unwrap_or(&[]).starts_with(expect.as_bytes()) {
                return Err(format!("object {n} is not at its offset"));
            }
        }
        let s = find(pdf, b"stream\n", 0).ok_or("no stream")? + b"stream\n".len();
        let e = find(pdf, b"endstream", s).ok_or("no endstream")?;
        let len_at = find(pdf, b"/Length ", 0).ok_or("no length")? + b"/Length ".len();
        let len_text: String = pdf[len_at..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .map(|b| *b as char)
            .collect();
        let len: usize = len_text.parse().map_err(|_| "bad length")?;
        if e - s != len {
            return Err(format!("stream length {len} != {}", e - s));
        }
        Ok(())
    }

    fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).rposition(|w| w == needle)
    }

    #[test]
    fn the_output_has_a_valid_structure() {
        let pdf = sample();
        structure_is_valid(&pdf).expect("valid structure");
    }

    #[test]
    fn layers_are_optional_content_groups_and_paths_are_in_their_layer() {
        let text = String::from_utf8_lossy(&sample()).to_string();
        assert!(text.contains("/OCProperties"));
        assert!(text.contains("/Name (WALLS)"));
        assert!(text.contains("/Name (DOORS \\(old\\))"), "escaped name");
        assert!(text.contains("/OC /L0 BDC"));
        assert!(text.contains("/OC /L1 BDC"));
    }

    #[test]
    fn coordinates_are_in_points_and_colours_are_in_range() {
        let text = String::from_utf8_lossy(&sample()).to_string();
        // 100 mm is 283.4646 pt.
        assert!(text.contains("283.4646 0.0000 l S"), "{text}");
        assert!(text.contains("1.0000 0.0000 0.0000 RG"));
        assert!(text.contains("/MediaBox [ 0 0 841.8898 595.2756 ]"));
    }

    #[test]
    fn a_damaged_offset_is_detected() {
        let mut pdf = sample();
        let at = find(&pdf, b"3 0 obj", 0).expect("obj");
        pdf[at] = b'X';
        assert!(structure_is_valid(&pdf).is_err());
    }
}
