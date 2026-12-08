//! Writes the AC1032 file container: the inverse of [`crate::container::parse`].
//!
//! Layout follows the public ODA specification and the sample file: a preamble, a masked
//! 0x6C-byte block, data pages (32-byte masked header, then data), a section map page and a page
//! map page. Compressed sections use literal-only LZ77 streams, which any reader accepts but
//! which do not shrink the data. Only AC1032 is written; other versions need samples to confirm
//! their preamble bytes. Verified so far by reading the result back with this crate's reader.

use crate::error::{DwgError, corrupt};
use crate::lz77;
use std::collections::BTreeMap;

const PAGE_DATA: usize = 0x7400;

/// Adler-32 style checksum used by page headers, with a caller-chosen seed.
#[must_use]
pub fn page_checksum(seed: u32, data: &[u8]) -> u32 {
    let (mut s1, mut s2) = (seed & 0xFFFF, seed >> 16);
    for chunk in data.chunks(0x15B0) {
        for &b in chunk {
            s1 += u32::from(b);
            s2 += s1;
        }
        s1 %= 0xFFF1;
        s2 %= 0xFFF1;
    }
    (s2 << 16) | s1
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn pad32(v: &mut Vec<u8>) {
    while v.len() % 32 != 0 {
        v.push(0);
    }
}

fn patch32(v: &mut [u8], at: usize, x: u32) {
    if let Some(dst) = v.get_mut(at..at + 4) {
        dst.copy_from_slice(&x.to_le_bytes());
    }
}

/// Name, size, compressed flag, and `(page number, size on disk, start offset)` per page.
type Desc = (String, usize, bool, Vec<(u32, u32, u64)>);

struct Page {
    number: u32,
    bytes: Vec<u8>, // on disk, including header, padded to 32
}

/// A system page: 20-byte header (type, sizes, method, checksum) and compressed data.
fn system_page(page_type: u32, body: &[u8]) -> Vec<u8> {
    let comp = lz77::compress_literals(body);
    let mut hdr = Vec::new();
    put32(&mut hdr, page_type);
    put32(&mut hdr, body.len() as u32);
    put32(&mut hdr, comp.len() as u32);
    put32(&mut hdr, 2);
    put32(&mut hdr, 0);
    let mut all = hdr.clone();
    all.extend_from_slice(&comp);
    let ck = page_checksum(0, &all);
    patch32(&mut hdr, 16, ck);
    let mut out = hdr;
    out.extend_from_slice(&comp);
    pad32(&mut out);
    out
}

/// Builds a file from `sections`, `(name, data, compressed)` in the order given.
///
/// # Errors
/// [`DwgError`] for versions other than AC1032 or when a size does not fit the format.
pub fn write(
    version: &str,
    codepage: u16,
    sections: &[(String, Vec<u8>, bool)],
) -> Result<Vec<u8>, DwgError> {
    if version != "AC1032" {
        return Err(DwgError::UnsupportedVersion(version.to_string()));
    }
    // Data pages, numbered from 1, laid out from 0x100.
    let mut pages: Vec<Page> = Vec::new();
    let mut descs: Vec<Desc> = Vec::new();
    for (name, data, compressed) in sections {
        let mut entries = Vec::new();
        let chunks: Vec<&[u8]> = if data.is_empty() {
            vec![&[][..]]
        } else {
            data.chunks(PAGE_DATA).collect()
        };
        for (i, chunk) in chunks.iter().enumerate() {
            let number = pages.len() as u32 + 1;
            let start = (i * PAGE_DATA) as u64;
            let body = if *compressed {
                let mut padded = chunk.to_vec();
                padded.resize(PAGE_DATA, 0);
                lz77::compress_literals(&padded)
            } else {
                chunk.to_vec()
            };
            let mut page = vec![0u8; 0];
            let data_ck = page_checksum(0, &body);
            let mut words = [
                0x4163_043Bu32,
                (descs.len() + 1) as u32,
                body.len() as u32,
                0,
                start as u32,
                0,
                0,
                data_ck,
            ];
            let page_size = (32 + body.len()).div_ceil(32) * 32;
            words[3] = page_size as u32;
            let mut raw = Vec::new();
            for w in &words {
                put32(&mut raw, *w);
            }
            let hdr_ck = page_checksum(data_ck, &raw);
            words[6] = hdr_ck;
            raw.clear();
            for w in &words {
                put32(&mut raw, *w);
            }
            page.extend_from_slice(&raw);
            page.extend_from_slice(&body);
            pad32(&mut page);
            entries.push((number, body.len() as u32, start));
            pages.push(Page {
                number,
                bytes: page,
            });
        }
        descs.push((name.clone(), data.len(), *compressed, entries));
    }
    // Addresses.
    let mut addr_of: BTreeMap<u32, usize> = BTreeMap::new();
    let mut at = 0x100usize;
    for p in &pages {
        addr_of.insert(p.number, at);
        at += p.bytes.len();
    }
    // Section map page.
    let mut map = Vec::new();
    put32(&mut map, descs.len() as u32);
    put32(&mut map, 2);
    put32(&mut map, PAGE_DATA as u32);
    put32(&mut map, 0);
    put32(&mut map, descs.len() as u32);
    for (i, (name, size, compressed, entries)) in descs.iter().enumerate() {
        put64(&mut map, *size as u64);
        put32(&mut map, entries.len() as u32);
        put32(
            &mut map,
            if *compressed {
                PAGE_DATA as u32
            } else {
                (*size).max(1) as u32
            },
        );
        put32(&mut map, 1);
        put32(&mut map, if *compressed { 2 } else { 1 });
        put32(&mut map, (i + 1) as u32);
        put32(&mut map, 0);
        let mut nm = [0u8; 64];
        for (d, s) in nm.iter_mut().zip(name.bytes().take(63)) {
            *d = s;
        }
        map.extend_from_slice(&nm);
        for (number, csize, start) in entries {
            put32(&mut map, *number);
            put32(&mut map, *csize);
            put64(&mut map, *start);
        }
    }
    let map_number = pages.len() as u32 + 1;
    let map_page = system_page(0x4163_003B, &map);
    at += map_page.len();
    // Page map page. Its own size is in the map it holds, so settle it by iteration.
    let page_map_number = map_number + 1;
    let build_page_map = |own_size: usize| {
        let mut pm = Vec::new();
        for p in &pages {
            put32(&mut pm, p.number);
            put32(&mut pm, p.bytes.len() as u32);
        }
        put32(&mut pm, map_number);
        put32(&mut pm, map_page.len() as u32);
        put32(&mut pm, page_map_number);
        put32(&mut pm, own_size as u32);
        pm
    };
    let mut own = 0usize;
    let mut pm_page = Vec::new();
    for _ in 0..4 {
        pm_page = system_page(0x4163_0E3B, &build_page_map(own));
        if pm_page.len() == own {
            break;
        }
        own = pm_page.len();
    }
    if pm_page.len() != own {
        return corrupt("page map size did not settle");
    }
    let page_map_addr = at;
    let end = at + pm_page.len();

    // Preamble and masked block.
    let mut out = vec![0u8; 0x100];
    if let Some(d) = out.get_mut(..6) {
        d.copy_from_slice(version.as_bytes());
    }
    let mut set = |off: usize, bytes: &[u8]| {
        if let Some(d) = out.get_mut(off..off + bytes.len()) {
            d.copy_from_slice(bytes);
        }
    };
    set(0x0C, &[0x03]);
    set(0x11, &[0x21]);
    set(0x13, &codepage.to_le_bytes());
    set(0x28, &0x80u32.to_le_bytes());
    let mut block = Vec::new();
    block.extend_from_slice(b"AcFssFcAJMB\0");
    for w in [0u32, 0x6C, 4, 0, 0, 0, 1, page_map_number] {
        put32(&mut block, w);
    }
    put64(&mut block, end as u64);
    put64(&mut block, end as u64);
    for w in [
        0u32,
        pages.len() as u32 + 2,
        0x20,
        0x80,
        0x40,
        page_map_number,
    ] {
        put32(&mut block, w);
    }
    put64(&mut block, (page_map_addr - 0x100) as u64);
    for w in [map_number, pages.len() as u32 + 2, 0, 0] {
        put32(&mut block, w);
    }
    let crc = crc32(&block);
    patch32(&mut block, 0x68, crc);
    let mut seed: u32 = 1;
    for (i, b) in block.iter().enumerate() {
        seed = seed.wrapping_mul(0x0003_43FD).wrapping_add(0x0026_9EC3);
        if let Some(d) = out.get_mut(0x80 + i) {
            *d = b ^ ((seed >> 16) as u8);
        }
    }
    // Pages, masking each data page header with its own address.
    for p in &pages {
        let a = addr_of.get(&p.number).copied().unwrap_or(0);
        let mask = 0x4164_536Bu32 ^ (a as u32);
        let mut bytes = p.bytes.clone();
        for i in 0..8 {
            let w = u32::from_le_bytes([
                bytes.get(4 * i).copied().unwrap_or(0),
                bytes.get(4 * i + 1).copied().unwrap_or(0),
                bytes.get(4 * i + 2).copied().unwrap_or(0),
                bytes.get(4 * i + 3).copied().unwrap_or(0),
            ]);
            patch32(&mut bytes, 4 * i, w ^ mask);
        }
        out.extend_from_slice(&bytes);
    }
    out.extend_from_slice(&map_page);
    out.extend_from_slice(&pm_page);
    Ok(out)
}
