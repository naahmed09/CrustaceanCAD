//! Raster images and wipeouts (P3.8, partial).
//!
//! An image is an RGBA pixel buffer placed by three world points: the origin of
//! its lower-left corner and the vectors that span its full width and height,
//! as the IMAGE entity stores them. Sampling is nearest-neighbour. A boundary
//! polygon clips the image, and a wipeout is a filled polygon that masks what is
//! behind it.
//!
//! The pixel buffer comes from the caller. This module does not decode files,
//! so no image-format crate is needed here. PDF underlays are not implemented
//! and need a separate dependency decision.

use mcad_geom::Point2;

use crate::viewport::point_in_polygon;

/// Why an image is invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RasterError {
    /// The pixel buffer length is not `width * height * 4`.
    BadBufferLength {
        /// Expected bytes.
        expected: usize,
        /// Bytes given.
        found: usize,
    },
    /// A dimension is zero.
    EmptyImage,
    /// The width or height vector is zero or not finite.
    DegenerateAxes,
}

impl std::fmt::Display for RasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadBufferLength { expected, found } => {
                write!(
                    f,
                    "pixel buffer should hold {expected} bytes, found {found}"
                )
            }
            Self::EmptyImage => write!(f, "image has no pixels"),
            Self::DegenerateAxes => write!(f, "image width or height vector is zero or not finite"),
        }
    }
}

impl std::error::Error for RasterError {}

/// An image placed in world space.
#[derive(Debug, Clone, PartialEq)]
pub struct RasterImage {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    origin: Point2,
    u_full: (f64, f64),
    v_full: (f64, f64),
    boundary: Option<Vec<Point2>>,
}

impl RasterImage {
    /// Builds an image. `rgba` holds `width * height` pixels, row 0 at the top.
    /// `origin` is the lower-left corner, and `u_full` and `v_full` span the full width and height in world units.
    ///
    /// # Errors
    /// See [`RasterError`].
    pub fn new(
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        origin: Point2,
        u_full: (f64, f64),
        v_full: (f64, f64),
    ) -> Result<Self, RasterError> {
        if width == 0 || height == 0 {
            return Err(RasterError::EmptyImage);
        }
        let expected = width * height * 4;
        if rgba.len() != expected {
            return Err(RasterError::BadBufferLength {
                expected,
                found: rgba.len(),
            });
        }
        let finite = |v: (f64, f64)| v.0.is_finite() && v.1.is_finite();
        let len2 = |v: (f64, f64)| v.0 * v.0 + v.1 * v.1;
        let cross = u_full.0 * v_full.1 - u_full.1 * v_full.0;
        if !finite(u_full)
            || !finite(v_full)
            || len2(u_full) == 0.0
            || len2(v_full) == 0.0
            || cross.abs() < 1e-18
        {
            return Err(RasterError::DegenerateAxes);
        }
        Ok(Self {
            width,
            height,
            rgba,
            origin,
            u_full,
            v_full,
            boundary: None,
        })
    }

    /// Clips the image to a polygon in world space. Points outside it are not sampled.
    #[must_use]
    pub fn with_boundary(mut self, polygon: Vec<Point2>) -> Self {
        self.boundary = Some(polygon);
        self
    }

    /// The pixel under world point `p`, as `(x, y)` with row 0 at the top, or `None` outside the image or boundary.
    #[must_use]
    pub fn pixel_at(&self, p: Point2) -> Option<(usize, usize)> {
        if let Some(poly) = &self.boundary {
            if !point_in_polygon(p, poly) {
                return None;
            }
        }
        let d = (p.x - self.origin.x, p.y - self.origin.y);
        let ulen2 = self.u_full.0 * self.u_full.0 + self.u_full.1 * self.u_full.1;
        let vlen2 = self.v_full.0 * self.v_full.0 + self.v_full.1 * self.v_full.1;
        // Solve d = s*u + t*v for s and t, using the dot products with each axis.
        let s = (d.0 * self.u_full.0 + d.1 * self.u_full.1) / ulen2;
        let t = (d.0 * self.v_full.0 + d.1 * self.v_full.1) / vlen2;
        if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
            return None;
        }
        let x = ((s * self.width as f64) as usize).min(self.width - 1);
        // Row 0 is at the top, so flip t.
        let y = (((1.0 - t) * self.height as f64) as usize).min(self.height - 1);
        Some((x, y))
    }

    /// The RGBA colour under world point `p`, or `None` outside the image.
    #[must_use]
    pub fn sample(&self, p: Point2) -> Option<[u8; 4]> {
        let (x, y) = self.pixel_at(p)?;
        let i = (y * self.width + x) * 4;
        let px = self.rgba.get(i..i + 4)?;
        Some([*px.first()?, *px.get(1)?, *px.get(2)?, *px.get(3)?])
    }
}

/// Whether a wipeout polygon covers world point `p`.
#[must_use]
pub fn wipeout_covers(polygon: &[Point2], p: Point2) -> bool {
    point_in_polygon(p, polygon)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    /// 2 by 2 image, 2 world units wide and tall, with its origin at (0, 0).
    /// Top row: red, green. Bottom row: blue, white.
    fn image() -> RasterImage {
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, // top row: red, green
            0, 0, 255, 255, 255, 255, 255, 255, // bottom row: blue, white
        ];
        RasterImage::new(2, 2, rgba, Point2::new(0.0, 0.0), (2.0, 0.0), (0.0, 2.0)).expect("valid")
    }

    #[test]
    fn corners_sample_the_expected_pixels() {
        let img = image();
        assert_eq!(img.sample(Point2::new(0.5, 1.5)), Some([255, 0, 0, 255])); // top left
        assert_eq!(img.sample(Point2::new(1.5, 1.5)), Some([0, 255, 0, 255])); // top right
        assert_eq!(img.sample(Point2::new(0.5, 0.5)), Some([0, 0, 255, 255])); // bottom left
        assert_eq!(
            img.sample(Point2::new(1.5, 0.5)),
            Some([255, 255, 255, 255])
        ); // bottom right
    }

    #[test]
    fn points_outside_the_image_are_not_sampled() {
        let img = image();
        assert_eq!(img.sample(Point2::new(-0.1, 1.0)), None);
        assert_eq!(img.sample(Point2::new(2.0, 1.0)), None);
        assert_eq!(img.sample(Point2::new(1.0, 2.5)), None);
    }

    #[test]
    fn boundary_polygon_clips_the_image() {
        // Clip to the left half only.
        let left = vec![
            Point2::new(0.0, 0.0),
            Point2::new(1.0, 0.0),
            Point2::new(1.0, 2.0),
            Point2::new(0.0, 2.0),
        ];
        let img = image().with_boundary(left);
        assert!(img.sample(Point2::new(0.5, 1.5)).is_some());
        assert_eq!(img.sample(Point2::new(1.5, 1.5)), None);
    }

    #[test]
    fn invalid_images_are_rejected() {
        let origin = Point2::new(0.0, 0.0);
        assert_eq!(
            RasterImage::new(2, 2, vec![0; 3], origin, (1.0, 0.0), (0.0, 1.0)),
            Err(RasterError::BadBufferLength {
                expected: 16,
                found: 3
            })
        );
        assert_eq!(
            RasterImage::new(0, 2, Vec::new(), origin, (1.0, 0.0), (0.0, 1.0)),
            Err(RasterError::EmptyImage)
        );
        assert_eq!(
            RasterImage::new(1, 1, vec![0; 4], origin, (0.0, 0.0), (0.0, 1.0)),
            Err(RasterError::DegenerateAxes)
        );
        // Parallel width and height vectors cannot place an image.
        assert_eq!(
            RasterImage::new(1, 1, vec![0; 4], origin, (1.0, 0.0), (2.0, 0.0)),
            Err(RasterError::DegenerateAxes)
        );
    }

    #[test]
    fn wipeout_masks_points_inside_its_polygon() {
        let tri = vec![
            Point2::new(0.0, 0.0),
            Point2::new(4.0, 0.0),
            Point2::new(2.0, 4.0),
        ];
        assert!(wipeout_covers(&tri, Point2::new(2.0, 1.0)));
        assert!(!wipeout_covers(&tri, Point2::new(5.0, 1.0)));
    }
}
