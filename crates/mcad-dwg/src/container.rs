//! The file container of AC1018-family files (AC1018, AC1024, AC1027, AC1032).
//!
//! Layout, from the public ODA specification: a plain 0x80-byte preamble, a 0x6C-byte block
//! masked with a fixed pseudo-random sequence, a system page holding the page map, a system page
//! holding the section map, and data pages whose 32-byte headers are masked with their own
//! address. Sections are rebuilt by decompressing their pages and placing each at its start
//! offset. Page checksums are not verified yet.

use crate::error::{DwgError, corrupt};
use crate::lz77;
use std::collections::BTreeMap;

const MAX_SECTION: u64 = 512 * 1024 * 1024;
const MAX_PAGE: usize = 0x7400 * 4;

/// A DWG file split into its named sections.
#[derive(Debug, Clone)]
pub struct Container {
    /// Version code such as `AC1032`.
    pub version: String,
    /// Code page number from the file preamble.
    pub codepage: u16,
    /// Decompressed section contents by name, such as `AcDb:AcDbObjects`.
    pub sections: BTreeMap<String, Vec<u8>>,
}

fn u32_at(d: &[u8], at: usize) -> Result<u32, DwgError> {
    let b = d
        .get(at..at + 4)
        .map_or_else(|| corrupt("structure cut short"), Ok)?;
    Ok(u32::from_le_bytes([
        *b.first().unwrap_or(&0),
        *b.get(1).unwrap_or(&0),
        *b.get(2).unwrap_or(&0),
        *b.get(3).unwrap_or(&0),
    ]))
}

fn u64_at(d: &[u8], at: usize) -> Result<u64, DwgError> {
    Ok(u64::from(u32_at(d, at)?) | (u64::from(u32_at(d, at + 4)?) << 32))
}

/// Undoes the masking of the 0x6C-byte header block.
fn unmask_header(block: &[u8]) -> Vec<u8> {
    let mut seed: u32 = 1;
    block
        .iter()
        .map(|b| {
            seed = seed.wrapping_mul(0x0003_43FD).wrapping_add(0x0026_9EC3);
            b ^ ((seed >> 16) as u8)
        })
        .collect()
}

/// Reads a system page (page map or section map) at `addr` and returns its decompressed bytes.
fn system_page(d: &[u8], addr: usize, expect_type: u32) -> Result<Vec<u8>, DwgError> {
    if u32_at(d, addr)? != expect_type {
        return corrupt("system page has the wrong type");
    }
    let decompressed = u32_at(d, addr + 4)? as usize;
    let compressed = u32_at(d, addr + 8)? as usize;
    let method = u32_at(d, addr + 12)?;
    let body = d
        .get(addr + 20..addr + 20 + compressed)
        .map_or_else(|| corrupt("system page runs past the file"), Ok)?;
    if decompressed > MAX_PAGE * 64 {
        return corrupt("system page is implausibly large");
    }
    if method == 2 {
        lz77::decompress(body, decompressed)
    } else {
        Ok(body.to_vec())
    }
}

struct SectionDesc {
    size: u64,
    compressed: bool,
    name: String,
    pages: Vec<(u32, u64)>, // (page number, start offset)
}

fn parse_section_map(map: &[u8]) -> Result<Vec<SectionDesc>, DwgError> {
    let count = u32_at(map, 0)? as usize;
    let mut at = 20;
    let mut out = Vec::new();
    for _ in 0..count {
        let size = u64_at(map, at)?;
        let page_count = u32_at(map, at + 8)? as usize;
        let compressed = u32_at(map, at + 20)? == 2;
        let name_bytes = map
            .get(at + 32..at + 96)
            .map_or_else(|| corrupt("section map cut short"), Ok)?;
        let end = name_bytes
            .iter()
            .position(|b| *b == 0)
            .unwrap_or(name_bytes.len());
        let name = String::from_utf8_lossy(name_bytes.get(..end).unwrap_or(&[])).into_owned();
        at += 96;
        if page_count > map.len() / 16 {
            return corrupt("section map lists too many pages");
        }
        let mut pages = Vec::with_capacity(page_count);
        for _ in 0..page_count {
            pages.push((u32_at(map, at)?, u64_at(map, at + 8)?));
            at += 16;
        }
        out.push(SectionDesc {
            size,
            compressed,
            name,
            pages,
        });
    }
    Ok(out)
}

/// Splits `bytes` into sections.
///
/// # Errors
/// [`DwgError::NotDwg`], [`DwgError::UnsupportedVersion`] or [`DwgError::Corrupt`].
pub fn parse(bytes: &[u8]) -> Result<Container, DwgError> {
    let version = match bytes
        .get(..6)
        .map(|b| String::from_utf8_lossy(b).into_owned())
    {
        Some(v) if crate::KNOWN_DWG_VERSIONS.contains(&v.as_str()) => v,
        _ => return Err(DwgError::NotDwg),
    };
    if !["AC1018", "AC1024", "AC1027", "AC1032"].contains(&version.as_str()) {
        return Err(DwgError::UnsupportedVersion(version));
    }
    let codepage = bytes.get(0x13..0x15).map_or(0, |b| {
        u16::from_le_bytes([*b.first().unwrap_or(&0), *b.get(1).unwrap_or(&0)])
    });
    let masked = bytes
        .get(0x80..0x80 + 0x6C)
        .map_or_else(|| corrupt("file header cut short"), Ok)?;
    let h = unmask_header(masked);
    if h.get(..11) != Some(b"AcFssFcAJMB".as_slice()) {
        return corrupt("file header block does not decode");
    }
    // Offsets inside the unmasked block, per the spec: page map address (plus 0x100) at 0x54, section map id at 0x5C.
    let page_map_addr = usize::try_from(u64_at(&h, 0x54)? + 0x100)
        .map_or_else(|_| corrupt("page map address out of range"), Ok)?;
    let section_map_id = u32_at(&h, 0x5C)?;

    let page_map = system_page(bytes, page_map_addr, 0x4163_0E3B)?;
    let mut addrs: BTreeMap<u32, usize> = BTreeMap::new();
    let (mut at, mut addr) = (0usize, 0x100usize);
    while at + 8 <= page_map.len() {
        let number = u32_at(&page_map, at)? as i32;
        let size = u32_at(&page_map, at + 4)? as usize;
        at += 8;
        if number < 0 {
            at += 16; // parent, left, right, 0
        } else {
            addrs.insert(number as u32, addr);
        }
        addr = addr.saturating_add(size);
    }
    let map_addr = *addrs
        .get(&section_map_id)
        .map_or_else(|| corrupt("section map page is missing"), Ok)?;
    let section_map = system_page(bytes, map_addr, 0x4163_003B)?;

    let mut sections = BTreeMap::new();
    for desc in parse_section_map(&section_map)? {
        if desc.size > MAX_SECTION {
            return corrupt("section is implausibly large");
        }
        let size = desc.size as usize;
        let mut data = vec![0u8; size];
        for (number, start) in &desc.pages {
            let Some(&page_addr) = addrs.get(number) else {
                return corrupt("section refers to a missing page");
            };
            let mask = 0x4164_536Bu32 ^ (page_addr as u32);
            let hdr = |i: usize| -> Result<u32, DwgError> {
                Ok(u32_at(bytes, page_addr + 4 * i)? ^ mask)
            };
            if hdr(0)? != 0x4163_043B {
                return corrupt("data page has the wrong type");
            }
            let compressed_size = hdr(2)? as usize;
            let body = bytes
                .get(page_addr + 32..page_addr + 32 + compressed_size)
                .map_or_else(|| corrupt("data page runs past the file"), Ok)?;
            let start =
                usize::try_from(*start).map_or_else(|_| corrupt("page offset out of range"), Ok)?;
            let page = if desc.compressed {
                lz77::decompress(body, MAX_PAGE)?
            } else {
                body.to_vec()
            };
            let n = page.len().min(size.saturating_sub(start));
            if let (Some(dst), Some(src)) = (data.get_mut(start..start + n), page.get(..n)) {
                dst.copy_from_slice(src);
            }
        }
        sections.insert(desc.name, data);
    }
    Ok(Container {
        version,
        codepage,
        sections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_dwg_and_old_versions() {
        assert_eq!(parse(b"hello").err(), Some(DwgError::NotDwg));
        assert!(matches!(
            parse(b"AC1015\0\0\0\0").err(),
            Some(DwgError::UnsupportedVersion(_))
        ));
    }

    #[test]
    fn truncated_files_fail_cleanly() {
        let Ok(full) = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/dwg/drawing-sample-ac1032.dwg"
        )) else {
            return;
        };
        for cut in [6usize, 0x80, 0x100, 0x200, 5000, 20000] {
            assert!(parse(full.get(..cut).unwrap_or(&[])).is_err());
        }
    }
}
