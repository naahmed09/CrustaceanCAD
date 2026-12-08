//! The object map and the per-object bit streams (AC1024 and later).
//!
//! Each object in `AcDb:AcDbObjects` is a byte size (`MS`), the size in bits of its handle
//! stream (an unsigned modular char), then bits split into three streams: the main data, an
//! optional string stream (UTF-16 text) packed against the start of the handle stream, and the
//! handle stream itself. Layout follows the public ODA specification; the bit sizes were
//! checked against the AC1032 corpus sample.

use crate::bits::BitReader;
use crate::error::{DwgError, corrupt};
use crate::version::Version;
use std::collections::BTreeMap;

/// Reads `AcDb:Handles`: handle to byte offset inside `AcDb:AcDbObjects`.
///
/// # Errors
/// [`DwgError::Corrupt`] when a page is cut short.
pub fn parse_object_map(section: &[u8]) -> Result<BTreeMap<u64, usize>, DwgError> {
    let mut map = BTreeMap::new();
    let mut at = 0usize;
    while let (Some(&hi), Some(&lo)) = (section.get(at), section.get(at + 1)) {
        let size = (usize::from(hi) << 8) | usize::from(lo);
        if size <= 2 {
            break;
        }
        let end = at + size;
        let page = section
            .get(at + 2..end)
            .map_or_else(|| corrupt("object map page runs past its section"), Ok)?;
        let mut r = BitReader::new(page);
        let (mut handle, mut loc) = (0u64, 0i64);
        while r.bits_left() >= 16 {
            let dh = read_umc(&mut r)?;
            let dl = r.read_mc()?;
            handle = handle.wrapping_add(dh);
            loc = loc.saturating_add(dl);
            if let Ok(offset) = usize::try_from(loc) {
                map.insert(handle, offset);
            }
        }
        at = end + 2; // skip the page CRC
    }
    Ok(map)
}

/// An unsigned modular char: seven value bits per byte, high bit continues.
pub(crate) fn read_umc(r: &mut BitReader<'_>) -> Result<u64, DwgError> {
    let (mut value, mut shift) = (0u64, 0u32);
    loop {
        let b = r.read_rc()?;
        if shift >= 63 {
            return corrupt("modular value too long");
        }
        value |= u64::from(b & 0x7F) << shift;
        shift += 7;
        if b & 0x80 == 0 {
            return Ok(value);
        }
    }
}

/// One object, split into its streams.
pub struct RawObject<'a> {
    /// Object type code (fixed types below 500, class numbers above).
    pub kind: u32,
    /// Main data stream, positioned just after the type code.
    pub main: BitReader<'a>,
    /// Bit position where the main data stream must stop (start of the string stream or, when
    /// there is none, of the handle stream).
    pub main_end: usize,
    /// String stream, if the object has one.
    pub strings: Option<BitReader<'a>>,
    /// Length of the string stream in bits (0 when there is none).
    pub string_bits: usize,
    /// Handle stream.
    pub handles: BitReader<'a>,
    /// File version the object was read as.
    pub version: Version,
}

impl RawObject<'_> {
    /// Reads the next text field: from the string stream (2010 and later) or inline (2004).
    ///
    /// # Errors
    /// [`DwgError::Bits`] when the stream is short.
    pub fn text(&mut self) -> Result<String, DwgError> {
        match self.strings.as_mut() {
            Some(s) => read_tu(s),
            None if !self.version.has_string_stream() => Ok(self.main.read_tv()?),
            None => Ok(String::new()),
        }
    }
}

/// Opens the object at byte `offset` of the objects section.
///
/// # Errors
/// [`DwgError::Corrupt`] or [`DwgError::Bits`] when the object header is damaged.
pub fn open_object(data: &[u8], offset: usize) -> Result<RawObject<'_>, DwgError> {
    open_object_v(data, offset, Version::R2018)
}

/// Opens the object at byte `offset`, laid out as `version` stores it.
///
/// # Errors
/// [`DwgError::Corrupt`] or [`DwgError::Bits`] when the object header is damaged.
pub fn open_object_v(
    data: &[u8],
    offset: usize,
    version: Version,
) -> Result<RawObject<'_>, DwgError> {
    if !version.has_string_stream() {
        return open_object_2004(data, offset, version);
    }
    let mut r = BitReader::new(data);
    r.seek_bit(offset * 8);
    let size = usize::try_from(r.read_ms()?).map_err(|_| DwgError::Corrupt("size".into()))?;
    let handle_bits = usize::try_from(read_umc(&mut r)?)
        .map_err(|_| DwgError::Corrupt("handle stream size".into()))?;
    let end = r.bit_pos() + size * 8;
    if end > r.len_bits() || handle_bits > size * 8 {
        return corrupt("object runs past its section");
    }
    let handle_start = end - handle_bits;
    let kind = match r.read_bb()? {
        0 => u32::from(r.read_rc()?),
        1 => u32::from(r.read_rc()?) + 0x1F0,
        _ => u32::from(r.read_rs()?),
    };
    // String stream: a flag bit just before the handle stream says whether one exists. If so, the
    // 16 bits before the flag hold its size in bits; a set top bit adds 16 more bits of high part.
    let mut main_end = handle_start;
    let mut strings = None;
    let mut string_bits = 0usize;
    if handle_start >= 1 {
        let mut f = BitReader::new(data);
        f.seek_bit(handle_start - 1);
        if f.read_bit()? {
            let mut size_at = handle_start.saturating_sub(17);
            let mut f = BitReader::new(data);
            f.seek_bit(size_at);
            let lo = u64::from(f.read_rs()?);
            let mut str_bits = lo;
            if lo & 0x8000 != 0 {
                size_at = size_at.saturating_sub(16);
                let mut f = BitReader::new(data);
                f.seek_bit(size_at);
                let hi = u64::from(f.read_rs()?);
                str_bits = (hi << 15) | (lo & 0x7FFF);
            }
            let start = usize::try_from(str_bits)
                .ok()
                .and_then(|b| size_at.checked_sub(b))
                .map_or_else(|| corrupt("string stream starts before its object"), Ok)?;
            let mut s = BitReader::new(data);
            s.seek_bit(start);
            strings = Some(s);
            string_bits = usize::try_from(str_bits).unwrap_or(0);
            main_end = start;
        }
    }
    let mut handles = BitReader::new(data);
    handles.seek_bit(handle_start);
    Ok(RawObject {
        kind,
        main: r,
        main_end,
        strings,
        string_bits,
        handles,
        version,
    })
}

/// AC1018 objects: size, type, the size in bits of the data before the handle stream, data, then
/// handles. Strings are inline. Unverified against a real file.
fn open_object_2004(
    data: &[u8],
    offset: usize,
    version: Version,
) -> Result<RawObject<'_>, DwgError> {
    let mut r = BitReader::new(data);
    r.seek_bit(offset * 8);
    let size = usize::try_from(r.read_ms()?).map_err(|_| DwgError::Corrupt("size".into()))?;
    let start = r.bit_pos();
    if start + size * 8 > r.len_bits() {
        return corrupt("object runs past its section");
    }
    let kind = match r.read_bb()? {
        0 => u32::from(r.read_rc()?),
        1 => u32::from(r.read_rc()?) + 0x1F0,
        _ => u32::from(r.read_rs()?),
    };
    let data_bits = r.read_rl()? as usize;
    let handle_start = r.bit_pos() + data_bits;
    if handle_start > start + size * 8 {
        return corrupt("object data is longer than the object");
    }
    let mut handles = BitReader::new(data);
    handles.seek_bit(handle_start);
    Ok(RawObject {
        kind,
        main: r,
        main_end: handle_start,
        strings: None,
        string_bits: 0,
        handles,
        version,
    })
}

/// Reads a `TU` string (a `BS` length and that many UTF-16 code units) from the string stream.
///
/// # Errors
/// [`DwgError::Bits`] when the stream is short.
pub fn read_tu(r: &mut BitReader<'_>) -> Result<String, DwgError> {
    let len = usize::from(r.read_bs()?);
    let mut units = Vec::with_capacity(len);
    for _ in 0..len {
        units.push(r.read_rs()?);
    }
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    Ok(String::from_utf16_lossy(units.get(..end).unwrap_or(&[])))
}

/// Reads one handle reference and resolves it against the object's own handle.
///
/// # Errors
/// [`DwgError::Bits`] when the stream is short.
pub fn read_handle_ref(r: &mut BitReader<'_>, own: u64) -> Result<u64, DwgError> {
    let (code, value) = r.read_h()?;
    Ok(match code {
        6 => own.wrapping_add(1),
        8 => own.wrapping_sub(1),
        0xA => own.wrapping_add(value),
        0xC => own.wrapping_sub(value),
        _ => value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_short_object_maps() {
        assert_eq!(parse_object_map(&[]).map(|m| m.len()), Ok(0));
        assert!(parse_object_map(&[0x00, 0x20, 1, 2]).is_err());
    }

    #[test]
    fn object_map_deltas() {
        // One page of size 6: handle +1 at offset 4, handle +2 at offset 10, then a 2-byte CRC.
        let m =
            parse_object_map(&[0x00, 0x06, 0x01, 0x04, 0x02, 0x06, 0x00, 0x00]).unwrap_or_default();
        assert_eq!(m.get(&1), Some(&4));
        assert_eq!(m.get(&3), Some(&10));
    }
}
