//! SVG and PNG export from the same paper paths as the PDF writer (P8.4, partial).
//!
//! Both formats take the [`PdfPath`] list (paper millimetres, one layer
//! index per path), so every output shares one backend:
//! - [`write_svg`] writes an SVG with one group per layer, in the same orientation as the
//!   PDF (the paper origin at the bottom left).
//! - [`write_png`] rasterises the paths at a resolution in dots per inch and encodes a PNG
//!   (8-bit RGB, stored deflate blocks, so no compression library is needed). Lines are drawn
//!   with a round pen as wide as their width, at least one pixel.
//!
//! Golden tests compare the rasterised pixels at known points, and check the PNG and SVG
//! structure. They do not compare against reference images from a reference application, which need the reference application
//! files and reference renders. Anti-aliasing is not done, so edges are hard.

use std::fmt::Write as _;

use crate::pdf::PdfPath;

/// Millimetres per inch.
const MM_PER_INCH: f64 = 25.4;

/// Writes the paths as SVG. Each layer becomes a group with its layer name as the id.
#[must_use]
pub fn write_svg(width_mm: f64, height_mm: f64, layers: &[String], paths: &[PdfPath]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width_mm}mm" height="{height_mm}mm" viewBox="0 0 {width_mm} {height_mm}">"#
    );
    for (i, name) in layers.iter().enumerate() {
        let _ = writeln!(
            out,
            r#"<g id="{}" transform="translate(0 {height_mm}) scale(1 -1)" fill="none">"#,
            escape_attr(name)
        );
        for p in paths.iter().filter(|p| p.layer == i) {
            let (r, g, b) = p.rgb;
            for ((x0, y0), (x1, y1)) in &p.segments {
                let _ = writeln!(
                    out,
                    r#"<line x1="{x0}" y1="{y0}" x2="{x1}" y2="{y1}" stroke="rgb({r},{g},{b})" stroke-width="{}"/>"#,
                    p.width_mm.max(0.01)
                );
            }
        }
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    out
}

fn escape_attr(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// An RGB raster on a white background.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Pixels, row by row from the top, three bytes each.
    pub pixels: Vec<u8>,
}

impl Raster {
    /// A white raster.
    #[must_use]
    pub fn white(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![255; width * height * 3],
        }
    }

    /// The colour at a pixel (x from the left, y from the top).
    #[must_use]
    pub fn at(&self, x: usize, y: usize) -> Option<(u8, u8, u8)> {
        let i = (y * self.width + x) * 3;
        Some((
            *self.pixels.get(i)?,
            *self.pixels.get(i + 1)?,
            *self.pixels.get(i + 2)?,
        ))
    }

    fn put(&mut self, x: i64, y: i64, rgb: (u8, u8, u8)) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let i = (y as usize * self.width + x as usize) * 3;
        if let Some(px) = self.pixels.get_mut(i..i + 3) {
            px.copy_from_slice(&[rgb.0, rgb.1, rgb.2]);
        }
    }
}

/// Rasterises paper paths at `dpi`. The paper is `width_mm` by `height_mm`, with the origin at
/// the bottom left, as in the PDF and SVG output.
#[must_use]
pub fn rasterise(width_mm: f64, height_mm: f64, dpi: f64, paths: &[PdfPath]) -> Raster {
    let scale = dpi / MM_PER_INCH;
    let w = (width_mm * scale).round().max(1.0) as usize;
    let h = (height_mm * scale).round().max(1.0) as usize;
    let mut img = Raster::white(w, h);
    for p in paths {
        let radius = (p.width_mm * scale / 2.0).max(0.5);
        for ((x0, y0), (x1, y1)) in &p.segments {
            let (ax, ay) = (x0 * scale, height_mm * scale - y0 * scale);
            let (bx, by) = (x1 * scale, height_mm * scale - y1 * scale);
            let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
            let steps = (len * 2.0).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                let (cx, cy) = (ax + (bx - ax) * t, ay + (by - ay) * t);
                let r = radius.ceil() as i64;
                for dy in -r..=r {
                    for dx in -r..=r {
                        let (px, py) = (dx as f64, dy as f64);
                        if px * px + py * py <= radius * radius {
                            img.put((cx + px).round() as i64, (cy + py).round() as i64, p.rgb);
                        }
                    }
                }
            }
        }
    }
    img
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let mut typed = kind.to_vec();
    typed.extend_from_slice(body);
    out.extend_from_slice(&typed);
    out.extend_from_slice(&crc32(&typed).to_be_bytes());
}

/// Encodes a raster as a PNG (8-bit RGB, no filtering, stored deflate blocks).
#[must_use]
pub fn write_png(img: &Raster) -> Vec<u8> {
    let mut raw = Vec::with_capacity((img.width * 3 + 1) * img.height);
    for row in img.pixels.chunks(img.width * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    // zlib header (deflate, 32K window, no preset dictionary), stored blocks, Adler-32.
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65_535).peekable();
    if raw.is_empty() {
        z.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(block) = chunks.next() {
        let last = chunks.peek().is_none();
        z.push(u8::from(last));
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(img.width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(img.height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn paths() -> Vec<PdfPath> {
        vec![PdfPath {
            layer: 0,
            rgb: (255, 0, 0),
            width_mm: 1.0,
            segments: vec![((10.0, 10.0), (90.0, 10.0))],
        }]
    }

    #[test]
    fn golden_pixels_show_the_line_where_it_should_be() {
        // 25.4 dpi is one pixel per mm, so the geometry maps one to one.
        let img = rasterise(100.0, 50.0, 25.4, &paths());
        assert_eq!((img.width, img.height), (100, 50));
        // The line at y = 10 mm is 40 pixels from the top (50 - 10).
        assert_eq!(img.at(50, 40), Some((255, 0, 0)));
        assert_eq!(
            img.at(50, 10),
            Some((255, 255, 255)),
            "the background is white"
        );
        assert_eq!(
            img.at(5, 40),
            Some((255, 255, 255)),
            "outside the segment stays white"
        );
    }

    #[test]
    fn png_has_a_valid_structure_and_decodes_to_the_raster() {
        let img = rasterise(20.0, 10.0, 25.4, &paths());
        let png = write_png(&img);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        // IHDR is first: 13 bytes of data, with width and height.
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(
            u32::from_be_bytes(png[16..20].try_into().expect("w")) as usize,
            img.width
        );
        assert_eq!(
            u32::from_be_bytes(png[20..24].try_into().expect("h")) as usize,
            img.height
        );
        // Every chunk's CRC matches its type and data.
        let mut at = 8;
        let mut kinds = Vec::new();
        let mut idat = Vec::new();
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().expect("len")) as usize;
            let kind = &png[at + 4..at + 8];
            let body = &png[at + 8..at + 8 + len];
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().expect("crc"));
            assert_eq!(crc, crc32(&png[at + 4..at + 8 + len]), "crc of {kind:?}");
            kinds.push(String::from_utf8_lossy(kind).to_string());
            if kind == b"IDAT" {
                idat = body.to_vec();
            }
            at += 12 + len;
        }
        assert_eq!(kinds, vec!["IHDR", "IDAT", "IEND"]);
        // Inflate the stored blocks and check the scanlines and the Adler-32.
        assert_eq!(&idat[..2], &[0x78, 0x01]);
        let mut raw = Vec::new();
        let mut p = 2;
        loop {
            let final_block = idat[p] & 1 == 1;
            let len = u16::from_le_bytes([idat[p + 1], idat[p + 2]]) as usize;
            raw.extend_from_slice(&idat[p + 5..p + 5 + len]);
            p += 5 + len;
            if final_block {
                break;
            }
        }
        let check = u32::from_be_bytes(idat[p..p + 4].try_into().expect("adler"));
        assert_eq!(check, adler32(&raw));
        assert_eq!(raw.len(), (img.width * 3 + 1) * img.height);
        assert_eq!(raw[0], 0, "filter byte of the first row");
        assert_eq!(&raw[1..4], &[255, 255, 255]);
    }

    #[test]
    fn crc_and_adler_match_known_values() {
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn svg_has_one_group_per_layer_in_paper_orientation() {
        let layers = vec!["WALLS & <DOORS>".to_string()];
        let svg = write_svg(100.0, 50.0, &layers, &paths());
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains(r#"id="WALLS &amp; &lt;DOORS&gt;""#));
        assert!(svg.contains("translate(0 50) scale(1 -1)"));
        assert!(svg.contains(r#"x1="10" y1="10" x2="90" y2="10" stroke="rgb(255,0,0)""#));
        assert!(svg.trim_end().ends_with("</svg>"));
    }
}
