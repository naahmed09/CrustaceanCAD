//! Software rasterizer for triangle meshes (P10.6): visual styles with a z-buffer, on the CPU.
//!
//! Styles:
//! - [`Style::Wireframe`]: feature edges (boundary edges and creases), drawn without occlusion.
//! - [`Style::HiddenLine`]: white faces fill the depth buffer, and feature edges are drawn only
//!   where they are not hidden.
//! - [`Style::Shaded`]: flat-shaded faces with a fixed world light.
//!
//! Edges are drawn with a 1% depth bias, so an edge on the boundary of a visible face is not hidden
//! by that face. A hidden edge closer than 1% of its depth to a face in front of it would show.
//!
//! Triangulation diagonals are not drawn, because only edges between faces with different normals
//! are feature edges. Triangles that touch the camera's plane are skipped, since near-plane
//! clipping is not done. Nothing here is compared with a reference renderer: the golden test
//! compares this renderer with its own earlier output.

use std::collections::HashMap;

use crate::view3::{Camera3, Projection, ScreenPoint, cross, dot, sub, unit};

/// A triangle as three world-space corners.
pub type Triangle3 = [[f64; 3]; 3];

/// A visual style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Feature edges only, with no occlusion.
    Wireframe,
    /// Hidden-line view: edges hidden behind faces are removed.
    HiddenLine,
    /// Flat-shaded faces.
    Shaded,
}

/// An RGBA image, with the origin at the top left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Pixels, row by row, four bytes each.
    pub rgba: Vec<u8>,
}

/// The background of a frame, and the fill of hidden-line faces.
pub const WHITE: [u8; 4] = [255, 255, 255, 255];
/// The colour edges are drawn in.
pub const INK: [u8; 4] = [0, 0, 0, 255];
/// Edges lying on a face's boundary are sampled at a slightly different depth than the face, so
/// they are drawn when they are within this relative depth of the surface (a polygon-offset bias).
const EDGE_BIAS: f64 = 1e-2;
const BASE: [f64; 3] = [190.0, 200.0, 215.0];

/// Renders `triangles` from `camera` into a `width` by `height` frame.
#[must_use]
pub fn render(
    triangles: &[Triangle3],
    camera: &Camera3,
    width: usize,
    height: usize,
    style: Style,
) -> Frame {
    render_edges(
        triangles,
        &feature_edges(triangles),
        camera,
        width,
        height,
        style,
    )
}

/// Like [`render`], with the wireframe edges given by the caller. A caller that knows which
/// edges matter (the sides of a faceted cylinder are not creases to show) passes just those.
#[must_use]
pub fn render_edges(
    triangles: &[Triangle3],
    edges: &[([f64; 3], [f64; 3])],
    camera: &Camera3,
    width: usize,
    height: usize,
    style: Style,
) -> Frame {
    let (w, h) = (width as f64, height as f64);
    let perspective = matches!(camera.projection(), Projection::Perspective { .. });
    let mut canvas = Canvas {
        width,
        height,
        perspective,
        color: vec![WHITE; width * height],
        depth: vec![f64::INFINITY; width * height],
        edge_slack: 0.0,
    };
    // A parallel camera may sit very far from the model, so a bias relative to depth would
    // be huge. Its bias is a fraction of the depth the model spans.
    if !perspective {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for t in triangles {
            for p in t {
                if let Some(s) = camera.project(*p, w, h) {
                    lo = lo.min(s.depth);
                    hi = hi.max(s.depth);
                }
            }
        }
        if hi >= lo {
            canvas.edge_slack = EDGE_BIAS * (hi - lo);
        }
    }
    let light = unit([0.3, -0.5, 0.8]);
    for t in triangles {
        let pts = [
            camera.project(t[0], w, h),
            camera.project(t[1], w, h),
            camera.project(t[2], w, h),
        ];
        let (Some(p0), Some(p1), Some(p2)) = (pts[0], pts[1], pts[2]) else {
            continue;
        };
        let fill = match style {
            Style::Shaded => shade(normal(*t), light),
            Style::HiddenLine => WHITE,
            Style::Wireframe => continue,
        };
        canvas.fill(&[p0, p1, p2], fill);
    }
    if matches!(style, Style::Wireframe | Style::HiddenLine) {
        let occluded = style == Style::HiddenLine;
        for &(a, b) in edges {
            if let (Some(pa), Some(pb)) = (camera.project(a, w, h), camera.project(b, w, h)) {
                canvas.line(pa, pb, occluded);
            }
        }
    }
    Frame {
        width,
        height,
        rgba: canvas.color.iter().flatten().copied().collect(),
    }
}

/// The RGB PPM bytes of a frame, for viewing outside the program.
#[must_use]
pub fn to_ppm(frame: &Frame) -> Vec<u8> {
    let mut out = format!("P6\n{} {}\n255\n", frame.width, frame.height).into_bytes();
    for px in frame.rgba.chunks_exact(4) {
        out.extend_from_slice(&px[..3]);
    }
    out
}

/// A 64-bit FNV-1a digest of the pixels, for golden tests.
#[must_use]
pub fn digest(frame: &Frame) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in &frame.rgba {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

struct Canvas {
    width: usize,
    height: usize,
    perspective: bool,
    color: Vec<[u8; 4]>,
    depth: Vec<f64>,
    /// For a parallel camera: how far behind a face an edge still counts as visible.
    edge_slack: f64,
}

impl Canvas {
    /// Fills a projected triangle, keeping the nearest sample at each pixel.
    fn fill(&mut self, p: &[ScreenPoint; 3], colour: [u8; 4]) {
        let (x0, y0) = (p[0].x, p[0].y);
        let (x1, y1) = (p[1].x, p[1].y);
        let (x2, y2) = (p[2].x, p[2].y);
        let denom = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
        if denom.abs() < 1e-12 {
            return;
        }
        let min_x = x0.min(x1).min(x2).floor().max(0.0) as usize;
        let min_y = y0.min(y1).min(y2).floor().max(0.0) as usize;
        let max_x = (x0.max(x1).max(x2).ceil().max(0.0) as usize).min(self.width.saturating_sub(1));
        let max_y =
            (y0.max(y1).max(y2).ceil().max(0.0) as usize).min(self.height.saturating_sub(1));
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let cx = px as f64 + 0.5;
                let cy = py as f64 + 0.5;
                let b1 = ((cx - x0) * (y2 - y0) - (x2 - x0) * (cy - y0)) / denom;
                let b2 = ((x1 - x0) * (cy - y0) - (cx - x0) * (y1 - y0)) / denom;
                let b0 = 1.0 - b1 - b2;
                if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                    continue;
                }
                let z = self.pixel_depth([p[0].depth, p[1].depth, p[2].depth], [b0, b1, b2]);
                let idx = py * self.width + px;
                if z < self.depth[idx] {
                    self.depth[idx] = z;
                    self.color[idx] = colour;
                }
            }
        }
    }

    /// Depth at a point with barycentric weights `b`. Perspective depth is interpolated in 1/z,
    /// which is exact on screen; orthographic depth is linear.
    fn pixel_depth(&self, z: [f64; 3], b: [f64; 3]) -> f64 {
        if self.perspective {
            1.0 / (b[0] / z[0] + b[1] / z[1] + b[2] / z[2])
        } else {
            b[0] * z[0] + b[1] * z[1] + b[2] * z[2]
        }
    }

    /// Draws a line in ink. When `occluded` is set, pixels behind the depth buffer are skipped.
    fn line(&mut self, a: ScreenPoint, b: ScreenPoint, occluded: bool) {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as usize;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let x = a.x + dx * t;
            let y = a.y + dy * t;
            let z = if self.perspective {
                1.0 / ((1.0 - t) / a.depth + t / b.depth)
            } else {
                a.depth + (b.depth - a.depth) * t
            };
            if x < 0.0 || y < 0.0 {
                continue;
            }
            let (px, py) = (x.floor() as usize, y.floor() as usize);
            if px >= self.width || py >= self.height {
                continue;
            }
            let idx = py * self.width + px;
            let limit = if self.perspective {
                self.depth[idx] * (1.0 + EDGE_BIAS)
            } else {
                self.depth[idx] + self.edge_slack
            };
            if !occluded || z <= limit {
                self.color[idx] = INK;
            }
        }
    }
}

fn normal(t: Triangle3) -> [f64; 3] {
    unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

/// Flat shading: a base colour scaled by the light's angle to the face, two-sided.
fn shade(n: [f64; 3], light: [f64; 3]) -> [u8; 4] {
    let k = 0.3 + 0.7 * dot(n, light).abs();
    [
        (BASE[0] * k).round().clamp(0.0, 255.0) as u8,
        (BASE[1] * k).round().clamp(0.0, 255.0) as u8,
        (BASE[2] * k).round().clamp(0.0, 255.0) as u8,
        255,
    ]
}

/// Edges that are boundary edges (one triangle) or creases (two triangles whose normals differ).
/// Corners are welded to a grid of 1e-6 world units.
fn feature_edges(triangles: &[Triangle3]) -> Vec<([f64; 3], [f64; 3])> {
    type Key = [i64; 3];
    fn key(p: [f64; 3]) -> Key {
        [
            (p[0] * 1e6).round() as i64,
            (p[1] * 1e6).round() as i64,
            (p[2] * 1e6).round() as i64,
        ]
    }
    type Entry = (([f64; 3], [f64; 3]), Vec<[f64; 3]>);
    let mut map: HashMap<(Key, Key), Entry> = HashMap::new();
    for t in triangles {
        let n = normal(*t);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (ka, kb) = (key(a), key(b));
            let (lo, hi) = if ka <= kb { (ka, kb) } else { (kb, ka) };
            let entry = map.entry((lo, hi)).or_insert_with(|| ((a, b), Vec::new()));
            entry.1.push(n);
        }
    }
    let mut keys: Vec<_> = map.keys().copied().collect();
    keys.sort();
    keys.into_iter()
        .filter_map(|k| {
            let (points, normals) = &map[&k];
            let feature = normals.len() != 2 || dot(normals[0], normals[1]) < 1.0 - 1e-9;
            feature.then_some(*points)
        })
        .collect()
}
