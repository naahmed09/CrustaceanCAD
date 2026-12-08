//! Decoders for the common object header and the entity types the application draws.
//!
//! Field orders follow the public ODA specification for R2013 and later (AC1027, AC1032) and,
//! for the fields the corpus sample exercises, were checked against it. Types the sample does not
//! contain (CIRCLE, ARC, POINT, TEXT, LWPOLYLINE) are decoded from the specification alone and
//! have only synthetic tests; see docs/COMPATIBILITY.md.

use crate::bits::BitReader;
use crate::error::DwgError;
use crate::objects::{RawObject, read_handle_ref};
use mcad_db::Entity;
use mcad_geom::{Circle2, LineSeg, Point2, Polyline2, Vertex2};

/// Fixed object type codes.
pub mod kind {
    /// TEXT.
    pub const TEXT: u32 = 1;
    /// BLOCK header record.
    pub const BLOCK_HEADER: u32 = 49;
    /// LAYER table record.
    pub const LAYER: u32 = 51;
    /// ARC.
    pub const ARC: u32 = 17;
    /// CIRCLE.
    pub const CIRCLE: u32 = 18;
    /// LINE.
    pub const LINE: u32 = 19;
    /// POINT.
    pub const POINT: u32 = 27;
    /// MTEXT.
    pub const MTEXT: u32 = 44;
    /// LWPOLYLINE.
    pub const LWPOLYLINE: u32 = 77;

    /// Fixed types that are entities (drawn objects), supported or not.
    pub const ENTITIES: &[u32] = &[
        1, 2, 3, 7, 8, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28,
        29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 44, 45, 46, 47, 77,
    ];
}

/// Where an entity lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Space {
    /// Owned by a block record found through the owner handle.
    Owned,
    /// Paper space.
    Paper,
    /// Model space.
    Model,
}

/// What every entity carries before its own fields.
#[derive(Debug, Clone)]
pub struct EntityHeader {
    /// The entity's handle.
    pub handle: u64,
    /// Space flag.
    pub space: Space,
    /// Owner block record handle, when the space flag does not imply one.
    pub owner: Option<u64>,
    /// Layer table record handle.
    pub layer: u64,
    /// The colour field says a colour-book handle follows, which this reader does not parse.
    pub complex_color: bool,
}

fn read_eed(r: &mut BitReader<'_>) -> Result<(), DwgError> {
    loop {
        let n = r.read_bs()?;
        if n == 0 {
            return Ok(());
        }
        let _app = r.read_h()?;
        for _ in 0..n {
            r.read_rc()?;
        }
    }
}

/// Reads the object handle and extended data that start every object.
fn read_object_prefix(obj: &mut RawObject<'_>) -> Result<u64, DwgError> {
    let (_, handle) = obj.main.read_h()?;
    read_eed(&mut obj.main)?;
    Ok(handle)
}

/// Reads the common entity data from the main stream and the matching handles from the handle
/// stream. The main stream is left at the start of the entity's own fields.
///
/// # Errors
/// Bit-level read errors.
pub fn read_entity_header(obj: &mut RawObject<'_>) -> Result<EntityHeader, DwgError> {
    let handle = read_object_prefix(obj)?;
    let version = obj.version;
    let r = &mut obj.main;
    if r.read_bit()? {
        // Proxy graphics: a length and that many bytes.
        let n = r.read_rl()?;
        for _ in 0..n {
            r.read_rc()?;
        }
    }
    let entmode = r.read_bb()?;
    let reactors = r.read_bl()?;
    let xdic_missing = r.read_bit()?;
    if version.has_ds_flag() {
        r.read_bit()?; // binary data flag
    }
    if version < crate::version::Version::R2010 {
        r.read_bit()?; // "no links" flag, 2004 only (unverified)
    }
    let colour = r.read_bs()?;
    if colour & 0x8000 != 0 {
        r.read_bl()?;
    }
    if colour & 0x2000 != 0 {
        r.read_bl()?;
    }
    let _ltscale = r.read_bd()?;
    let lt_flags = r.read_bb()?;
    let plot_flags = r.read_bb()?;
    let material_flags = if version >= crate::version::Version::R2010 {
        let m = r.read_bb()?;
        r.read_rc()?; // shadow flags
        m
    } else {
        0
    };
    if version >= crate::version::Version::R2010 {
        for _ in 0..3 {
            r.read_bit()?; // full, face and edge visual style flags
        }
    }
    let _invisible = r.read_bs()?;
    let _lineweight = r.read_rc()?;

    let h = &mut obj.handles;
    let space = match entmode {
        0 => Space::Owned,
        1 => Space::Paper,
        _ => Space::Model,
    };
    let owner = if entmode == 0 {
        Some(read_handle_ref(h, handle)?)
    } else {
        None
    };
    for _ in 0..reactors.min(4096) {
        read_handle_ref(h, handle)?;
    }
    if !xdic_missing {
        read_handle_ref(h, handle)?;
    }
    let complex_color = colour & 0x4000 != 0;
    let layer = read_handle_ref(h, handle)?;
    let _ = (lt_flags, plot_flags, material_flags);
    Ok(EntityHeader {
        handle,
        space,
        owner,
        layer,
        complex_color,
    })
}

/// Name and colour of a layer table record.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerRecord {
    /// Layer name.
    pub name: String,
    /// DXF colour index (ACI), 0 when the layer colour is not an index.
    pub color: i16,
    /// The layer's flag word as stored. Bit meanings are not validated yet.
    pub flags: u16,
}

/// Reads a LAYER record.
///
/// # Errors
/// Bit-level read errors.
pub fn read_layer(obj: &mut RawObject<'_>) -> Result<(u64, LayerRecord), DwgError> {
    let handle = read_object_prefix(obj)?;
    let version = obj.version;
    obj.main.read_bl()?; // reactors
    obj.main.read_bit()?; // extension dictionary missing
    if version.has_ds_flag() {
        obj.main.read_bit()?;
    }
    let name = obj.text()?;
    let r = &mut obj.main;
    if version < crate::version::Version::R2010 {
        r.read_bit()?; // 64-flag, 2004 layout (unverified)
    }
    let _xref_index = r.read_bs()?;
    let flags = r.read_bs()?;
    let index = r.read_bs()?;
    let rgb = r.read_bl()?;
    let color = if index != 0 && index < 256 {
        index as i16
    } else if rgb >> 24 == 0xC2 {
        (rgb & 0xFF) as i16
    } else {
        7
    };
    Ok((handle, LayerRecord { name, color, flags }))
}

/// Reads a BLOCK_HEADER record's name.
///
/// # Errors
/// Bit-level read errors.
pub fn read_block_header_name(obj: &mut RawObject<'_>) -> Result<(u64, String), DwgError> {
    let handle = read_object_prefix(obj)?;
    let _reactors = obj.main.read_bl()?;
    let _xdic_missing = obj.main.read_bit()?;
    if obj.version.has_ds_flag() {
        obj.main.read_bit()?;
    }
    let name = obj.text()?;
    Ok((handle, name))
}

fn point2(r: &mut BitReader<'_>) -> Result<Point2, DwgError> {
    Ok(Point2::new(r.read_rd()?, r.read_rd()?))
}

fn point3_bd(r: &mut BitReader<'_>) -> Result<(f64, f64, f64), DwgError> {
    Ok((r.read_bd()?, r.read_bd()?, r.read_bd()?))
}

/// `DD`: a double that is either the default, a default with some bytes replaced, or a full double.
fn read_dd(r: &mut BitReader<'_>, default: f64) -> Result<f64, DwgError> {
    let mut bytes = default.to_le_bytes();
    match r.read_bb()? {
        0 => return Ok(default),
        1 => {
            for b in bytes.iter_mut().take(4) {
                *b = r.read_rc()?;
            }
        }
        2 => {
            for i in [4usize, 5, 0, 1, 2, 3] {
                if let Some(b) = bytes.get_mut(i) {
                    *b = r.read_rc()?;
                }
            }
        }
        _ => return Ok(r.read_rd()?),
    }
    Ok(f64::from_le_bytes(bytes))
}

/// A decoded drawing entity.
#[derive(Debug, Clone, PartialEq)]
pub enum Decoded {
    /// Geometry the application model holds directly.
    Geometry(Entity),
    /// Multiline text, kept as an annotation so it is drawn like MTEXT read from DXF.
    MText {
        /// Insertion point.
        at: Point2,
        /// Box width, 0 for none.
        width: f64,
        /// Text height.
        height: f64,
        /// Contents with the DWG's own formatting codes.
        text: String,
    },
}

/// Decodes the entity fields for `kind` from `obj.main`, after [`read_entity_header`].
/// Returns `None` for entity types this reader does not decode.
///
/// # Errors
/// Bit-level read errors.
pub fn read_entity_body(obj: &mut RawObject<'_>, kind: u32) -> Result<Option<Decoded>, DwgError> {
    let r = &mut obj.main;
    Ok(Some(Decoded::Geometry(match kind {
        kind::LINE => {
            let z_zero = r.read_bit()?;
            let x1 = r.read_rd()?;
            let x2 = read_dd(r, x1)?;
            let y1 = r.read_rd()?;
            let y2 = read_dd(r, y1)?;
            if !z_zero {
                let z1 = r.read_rd()?;
                read_dd(r, z1)?;
            }
            Entity::Line(LineSeg {
                a: Point2::new(x1, y1),
                b: Point2::new(x2, y2),
            })
        }
        kind::CIRCLE => {
            let (x, y, _z) = point3_bd(r)?;
            let radius = r.read_bd()?;
            if radius.is_nan() || radius <= 0.0 {
                return Ok(None);
            }
            Entity::Circle(Circle2 {
                center: Point2::new(x, y),
                radius,
            })
        }
        kind::ARC => {
            let (x, y, _z) = point3_bd(r)?;
            let radius = r.read_bd()?;
            let _thickness = r.read_bt()?;
            let _extrusion = r.read_be()?;
            let start = r.read_bd()?;
            let end = r.read_bd()?;
            if radius.is_nan() || radius <= 0.0 {
                return Ok(None);
            }
            let start_deg = start.to_degrees();
            let end_deg = end.to_degrees();
            let mut stop = end;
            while stop <= start {
                stop += std::f64::consts::TAU;
            }
            let e = stop.min(start + std::f64::consts::TAU);
            Entity::Arc {
                arc: mcad_geom::Arc2 {
                    center: Point2::new(x, y),
                    radius,
                    start,
                    end: e,
                },
                start_deg,
                end_deg,
            }
        }
        kind::POINT => {
            let (x, y, _z) = point3_bd(r)?;
            Entity::Point(Point2::new(x, y))
        }
        kind::TEXT => {
            let flags = r.read_rc()?;
            if flags & 0x01 == 0 {
                r.read_rd()?; // elevation
            }
            let at = point2(r)?;
            if flags & 0x02 == 0 {
                read_dd(r, at.x)?;
                read_dd(r, at.y)?;
            }
            let _extrusion = r.read_be()?;
            let _thickness = r.read_bt()?;
            if flags & 0x04 == 0 {
                r.read_rd()?; // oblique
            }
            let rotation = if flags & 0x08 == 0 { r.read_rd()? } else { 0.0 };
            let height = r.read_rd()?;
            let value = obj.text()?;
            Entity::Text {
                at,
                value,
                height: if height > 0.0 { height } else { 1.0 },
                rotation_deg: rotation.to_degrees(),
            }
        }
        kind::MTEXT => {
            let (x, y, _z) = point3_bd(r)?;
            let _extrusion = point3_bd(r)?;
            let _x_axis = point3_bd(r)?;
            let width = r.read_bd()?;
            let _rect_height = r.read_bd()?;
            let height = r.read_bd()?;
            let _attachment = r.read_bs()?;
            let _direction = r.read_bs()?;
            let _ext_h = r.read_bd()?;
            let _ext_w = r.read_bd()?;
            let text = obj.text()?;
            return Ok(Some(Decoded::MText {
                at: Point2::new(x, y),
                width: width.max(0.0),
                height: if height > 0.0 { height } else { 1.0 },
                text,
            }));
        }
        kind::LWPOLYLINE => {
            let flag = r.read_bs()?;
            if flag & 4 != 0 {
                r.read_bd()?; // constant width
            }
            if flag & 8 != 0 {
                r.read_bd()?; // elevation
            }
            if flag & 2 != 0 {
                r.read_bd()?; // thickness
            }
            if flag & 1 != 0 {
                point3_bd(r)?; // extrusion
            }
            let n = r.read_bl()? as usize;
            let n_bulges = if flag & 16 != 0 {
                r.read_bl()? as usize
            } else {
                0
            };
            if flag & 1024 != 0 {
                r.read_bl()?; // vertex id count
            }
            let n_widths = if flag & 32 != 0 {
                r.read_bl()? as usize
            } else {
                0
            };
            if n > r.bits_left() || n_bulges > r.bits_left() || n_widths > r.bits_left() {
                return Ok(None);
            }
            let mut pts: Vec<Point2> = Vec::with_capacity(n);
            for i in 0..n {
                let p = match pts.last() {
                    Some(prev) if i > 0 => Point2::new(read_dd(r, prev.x)?, read_dd(r, prev.y)?),
                    _ => point2(r)?,
                };
                pts.push(p);
            }
            let mut bulges = Vec::with_capacity(n_bulges);
            for _ in 0..n_bulges {
                bulges.push(r.read_bd()?);
            }
            let vertices = pts
                .into_iter()
                .enumerate()
                .map(|(i, point)| Vertex2 {
                    point,
                    bulge: bulges.get(i).copied().unwrap_or(0.0),
                })
                .collect();
            Entity::Polyline(Polyline2 {
                vertices,
                closed: flag & 512 != 0,
            })
        }
        _ => return Ok(None),
    })))
}
