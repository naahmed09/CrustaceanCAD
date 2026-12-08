//! A software rasteriser for egui's tessellated output, used for headless screenshots and tests.
//!
//! It takes the clipped meshes that egui produces, and paints them into an RGBA buffer on the CPU.
//! It handles triangles with per-vertex colour and texture coordinates, nearest-neighbour texture
//! sampling, and clip rectangles. It does not handle anything else egui can produce, such as
//! callbacks, which are skipped. The code is our own and depends on nothing beyond egui.
//!
//! This is for looking at the shell without a GPU. It is not the drawing renderer, and its output
//! has not been compared with what the GPU renderer produces.

use std::collections::HashMap;

use egui::epaint::{ClippedPrimitive, Primitive};
use egui::{ImageData, TextureId, TexturesDelta};

/// A decoded texture: premultiplied RGBA, row by row.
struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
}

/// An opaque RGBA image produced by [`SoftRenderer::paint`].
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Row-major RGBA bytes, four per pixel, opaque.
    pub rgba: Vec<u8>,
}

impl Image {
    /// The colour of one pixel, or `None` outside the image.
    #[must_use]
    pub fn pixel(&self, x: usize, y: usize) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (y * self.width + x) * 4;
        let s = self.rgba.get(i..i + 4)?;
        Some([s[0], s[1], s[2], s[3]])
    }

    /// Number of pixels whose colour is not `background`.
    #[must_use]
    pub fn count_not(&self, background: [u8; 4]) -> usize {
        self.rgba
            .chunks_exact(4)
            .filter(|p| *p != background)
            .count()
    }
}

/// Holds the textures egui has sent, and paints meshes into images.
#[derive(Default)]
pub struct SoftRenderer {
    textures: HashMap<TextureId, Texture>,
}

impl SoftRenderer {
    /// An empty renderer with no textures.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies the texture changes from one egui frame: uploads, partial updates and frees.
    pub fn apply_textures(&mut self, delta: &TexturesDelta) {
        for (id, image_delta) in &delta.set {
            let (w, h, src): (usize, usize, Vec<[f32; 4]>) = match &image_delta.image {
                ImageData::Color(img) => (
                    img.size[0],
                    img.size[1],
                    img.pixels
                        .iter()
                        .map(|c| {
                            let [r, g, b, a] = c.to_array();
                            [
                                f32::from(r) / 255.0,
                                f32::from(g) / 255.0,
                                f32::from(b) / 255.0,
                                f32::from(a) / 255.0,
                            ]
                        })
                        .collect(),
                ),
            };
            let offset = image_delta.pos.unwrap_or([0, 0]);
            match (self.textures.get_mut(id), image_delta.pos) {
                (Some(tex), Some(_)) => {
                    for y in 0..h {
                        for x in 0..w {
                            let dx = offset[0] + x;
                            let dy = offset[1] + y;
                            if dx < tex.width && dy < tex.height {
                                if let (Some(d), Some(s)) =
                                    (tex.pixels.get_mut(dy * tex.width + dx), src.get(y * w + x))
                                {
                                    *d = *s;
                                }
                            }
                        }
                    }
                }
                _ => {
                    self.textures.insert(
                        *id,
                        Texture {
                            width: w,
                            height: h,
                            pixels: src,
                        },
                    );
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    /// Paints the clipped primitives onto a background of `background` (RGB, 0 to 255).
    #[must_use]
    pub fn paint(
        &self,
        prims: &[ClippedPrimitive],
        width: usize,
        height: usize,
        pixels_per_point: f32,
        background: [u8; 3],
    ) -> Image {
        let bg = [
            f32::from(background[0]) / 255.0,
            f32::from(background[1]) / 255.0,
            f32::from(background[2]) / 255.0,
            1.0,
        ];
        let mut buf: Vec<[f32; 4]> = vec![bg; width * height];
        for cp in prims {
            let Primitive::Mesh(mesh) = &cp.primitive else {
                continue;
            };
            let tex = self.textures.get(&mesh.texture_id);
            let clip = [
                cp.clip_rect.min.x * pixels_per_point,
                cp.clip_rect.min.y * pixels_per_point,
                cp.clip_rect.max.x * pixels_per_point,
                cp.clip_rect.max.y * pixels_per_point,
            ];
            for tri in mesh.indices.chunks_exact(3) {
                let vs: Vec<&egui::epaint::Vertex> = tri
                    .iter()
                    .filter_map(|&i| mesh.vertices.get(i as usize))
                    .collect();
                if vs.len() != 3 {
                    continue;
                }
                let (Some(v0), Some(v1), Some(v2)) = (vs.first(), vs.get(1), vs.get(2)) else {
                    continue;
                };
                let p = [
                    [v0.pos.x * pixels_per_point, v0.pos.y * pixels_per_point],
                    [v1.pos.x * pixels_per_point, v1.pos.y * pixels_per_point],
                    [v2.pos.x * pixels_per_point, v2.pos.y * pixels_per_point],
                ];
                let min_x = p
                    .iter()
                    .map(|q| q[0])
                    .fold(f32::INFINITY, f32::min)
                    .max(clip[0])
                    .max(0.0);
                let min_y = p
                    .iter()
                    .map(|q| q[1])
                    .fold(f32::INFINITY, f32::min)
                    .max(clip[1])
                    .max(0.0);
                let max_x = p
                    .iter()
                    .map(|q| q[0])
                    .fold(f32::NEG_INFINITY, f32::max)
                    .min(clip[2])
                    .min(width as f32);
                let max_y = p
                    .iter()
                    .map(|q| q[1])
                    .fold(f32::NEG_INFINITY, f32::max)
                    .min(clip[3])
                    .min(height as f32);
                let det = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
                if det.abs() < 1e-9 || min_x >= max_x || min_y >= max_y {
                    continue;
                }
                let x0 = min_x.floor() as usize;
                let y0 = min_y.floor() as usize;
                let x1 = (max_x.ceil() as usize).min(width);
                let y1 = (max_y.ceil() as usize).min(height);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let px = x as f32 + 0.5;
                        let py = y as f32 + 0.5;
                        let w1 = ((px - p[0][0]) * (p[2][1] - p[0][1])
                            - (p[2][0] - p[0][0]) * (py - p[0][1]))
                            / det;
                        let w2 = ((p[1][0] - p[0][0]) * (py - p[0][1])
                            - (px - p[0][0]) * (p[1][1] - p[0][1]))
                            / det;
                        let w0 = 1.0 - w1 - w2;
                        let eps = -1e-4;
                        if w0 < eps || w1 < eps || w2 < eps {
                            continue;
                        }
                        let vc = interp_color(v0.color, v1.color, v2.color, w0, w1, w2);
                        let mut src = vc;
                        if let Some(t) = tex {
                            let u = w0 * v0.uv.x + w1 * v1.uv.x + w2 * v2.uv.x;
                            let v = w0 * v0.uv.y + w1 * v1.uv.y + w2 * v2.uv.y;
                            let tx = ((u * t.width as f32) as usize).min(t.width.saturating_sub(1));
                            let ty =
                                ((v * t.height as f32) as usize).min(t.height.saturating_sub(1));
                            let texel =
                                t.pixels.get(ty * t.width + tx).copied().unwrap_or([0.0; 4]);
                            src = [
                                src[0] * texel[0],
                                src[1] * texel[1],
                                src[2] * texel[2],
                                src[3] * texel[3],
                            ];
                        }
                        if let Some(dst) = buf.get_mut(y * width + x) {
                            let k = 1.0 - src[3];
                            *dst = [
                                src[0] + dst[0] * k,
                                src[1] + dst[1] * k,
                                src[2] + dst[2] * k,
                                1.0,
                            ];
                        }
                    }
                }
            }
        }
        let mut rgba = Vec::with_capacity(width * height * 4);
        for p in &buf {
            for c in &p[..3] {
                rgba.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            rgba.push(255);
        }
        Image {
            width,
            height,
            rgba,
        }
    }
}

fn interp_color(
    c0: egui::Color32,
    c1: egui::Color32,
    c2: egui::Color32,
    w0: f32,
    w1: f32,
    w2: f32,
) -> [f32; 4] {
    let a = c0.to_array();
    let b = c1.to_array();
    let c = c2.to_array();
    let mut out = [0.0f32; 4];
    for (i, o) in out.iter_mut().enumerate() {
        let va = f32::from(a[i]) / 255.0;
        let vb = f32::from(b[i]) / 255.0;
        let vc = f32::from(c[i]) / 255.0;
        *o = w0 * va + w1 * vb + w2 * vc;
    }
    out
}

/// Runs `frames` egui frames with `ui` and returns the last frame painted into an image of
/// `width` by `height` logical points at `pixels_per_point`.
///
/// Textures are applied for every frame, so text and icons uploaded in the first frame are present
/// in the last. egui can need more than one frame before layout settles, so `frames` should be at
/// least two.
pub fn screenshot(
    mut ui: impl FnMut(&egui::Context),
    width: f32,
    height: f32,
    pixels_per_point: f32,
    frames: usize,
    background: [u8; 3],
) -> Image {
    let ctx = egui::Context::default();
    crate::shell::install_fonts(&ctx);
    let mut renderer = SoftRenderer::new();
    let mut last: Option<(Vec<egui::epaint::ClippedShape>, f32)> = None;
    for _ in 0..frames.max(1) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..egui::RawInput::default()
        };
        let output = ctx.run(raw, |c| ui(c));
        renderer.apply_textures(&output.textures_delta);
        last = Some((output.shapes, output.pixels_per_point));
    }
    let Some((shapes, _)) = last else {
        return Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
    };
    let prims = ctx.tessellate(shapes, pixels_per_point);
    renderer.paint(
        &prims,
        (width * pixels_per_point).round() as usize,
        (height * pixels_per_point).round() as usize,
        pixels_per_point,
        background,
    )
}

/// Like [`screenshot`], but feeds each frame its own input events, so a pointer position or a
/// held button can be shown. The last frame is the one drawn.
pub fn screenshot_with_input(
    mut ui: impl FnMut(&egui::Context),
    width: f32,
    height: f32,
    pixels_per_point: f32,
    frames: Vec<Vec<egui::Event>>,
    background: [u8; 3],
) -> Image {
    let ctx = egui::Context::default();
    crate::shell::install_fonts(&ctx);
    let mut renderer = SoftRenderer::new();
    let mut last: Option<Vec<egui::epaint::ClippedShape>> = None;
    for events in frames {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            events,
            ..egui::RawInput::default()
        };
        let output = ctx.run(raw, |c| ui(c));
        renderer.apply_textures(&output.textures_delta);
        last = Some(output.shapes);
    }
    let Some(shapes) = last else {
        return Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
    };
    let prims = ctx.tessellate(shapes, pixels_per_point);
    renderer.paint(
        &prims,
        (width * pixels_per_point).round() as usize,
        (height * pixels_per_point).round() as usize,
        pixels_per_point,
        background,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filled_rectangle_paints_its_colour() {
        let img = screenshot(
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(200, 0, 0)))
                    .show(ctx, |_| {});
            },
            40.0,
            30.0,
            1.0,
            2,
            [0, 0, 255],
        );
        assert_eq!((img.width, img.height), (40, 30));
        assert_eq!(img.pixel(20, 15), Some([200, 0, 0, 255]));
    }

    #[test]
    fn an_empty_image_has_no_pixels_outside_its_size() {
        let img = screenshot(|_| {}, 4.0, 4.0, 1.0, 1, [9, 9, 9]);
        assert_eq!(img.pixel(10, 10), None);
        assert_eq!(img.pixel(0, 0), Some([9, 9, 9, 255]));
    }
}
