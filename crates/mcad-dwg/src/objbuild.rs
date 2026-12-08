//! Builds object records for `AcDb:AcDbObjects` (AC1032 layout, the inverse of
//! [`crate::objects::open_object`]).
//!
//! An object is its byte size (`MS`), the bit size of its handle stream (`MC`, which includes the
//! zero bits that pad the object to a byte), then the type, the main data, an optional string
//! stream with its size and a flag bit, and the handle stream. A 16-bit CRC follows.

use crate::bits::BitWriter;

/// CRC-16 used for objects, handle map pages and the header section.
#[must_use]
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xC0C1;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// The three streams of one object under construction.
#[derive(Debug, Default)]
pub struct ObjWriter {
    /// Main data stream, after the object type.
    pub main: BitWriter,
    /// String stream (UTF-16 text), if any string was written.
    pub strings: BitWriter,
    /// Handle stream.
    pub handles: BitWriter,
    has_strings: bool,
}

impl ObjWriter {
    /// An empty object.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes a string into the string stream.
    pub fn string(&mut self, text: &str) {
        self.has_strings = true;
        self.strings.write_tu(text);
    }

    /// Marks the string stream as present even if it is empty, for objects copied from a file.
    pub fn force_strings(&mut self) {
        self.has_strings = true;
    }

    /// Assembles the object record for type code `kind` (at most 0x1EF), CRC included.
    #[must_use]
    pub fn finish(self, kind: u32) -> Vec<u8> {
        let mut body = BitWriter::new();
        body.write_bb(0);
        body.write_rc(kind as u8);
        body.append(&self.main);
        if self.has_strings {
            let n = self.strings.bit_pos();
            body.append(&self.strings);
            if n < 0x8000 {
                body.write_rs(n as u16);
            } else {
                body.write_rs((n >> 15) as u16);
                body.write_rs(((n & 0x7FFF) as u16) | 0x8000);
            }
            body.write_b(true);
        } else {
            body.write_b(false);
        }
        let handle_bits = self.handles.bit_pos();
        let before = body.bit_pos();
        let pad = (8 - (before + handle_bits) % 8) % 8;
        body.append(&self.handles);
        for _ in 0..pad {
            body.write_b(false);
        }
        let hb = (handle_bits + pad) as u64;
        let data = body.into_bytes();
        let mut head = BitWriter::new();
        head.write_ms(data.len() as u64);
        let mut rest = hb;
        loop {
            let low = (rest & 0x7F) as u8;
            rest >>= 7;
            if rest == 0 {
                head.write_rc(low);
                break;
            }
            head.write_rc(low | 0x80);
        }
        let mut out = head.into_bytes();
        out.extend_from_slice(&data);
        let crc = crc16(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]
mod tests {
    use super::*;
    use crate::objects::{open_object, read_handle_ref, read_tu};

    #[test]
    fn objects_read_back_through_the_reader() {
        let mut w = ObjWriter::new();
        w.main.write_h(0, 0x300);
        w.main.write_bs(7);
        w.string("Ünï");
        w.handles.write_h(5, 0x10);
        let bytes = w.finish(19);
        // The record is a whole number of bytes and ends with its CRC.
        let (body, crc) = bytes.split_at(bytes.len() - 2);
        assert_eq!(u16::from_le_bytes([crc[0], crc[1]]), crc16(body));
        let mut obj = open_object(&bytes, 0).expect("opens");
        assert_eq!(obj.kind, 19);
        assert_eq!(obj.main.read_h().expect("handle"), (0, 0x300));
        assert_eq!(obj.main.read_bs().expect("bs"), 7);
        let strings = obj.strings.as_mut().expect("strings");
        assert_eq!(read_tu(strings).expect("tu"), "Ünï");
        assert_eq!(read_handle_ref(&mut obj.handles, 0).expect("h"), 0x10);
    }

    #[test]
    fn objects_without_strings() {
        let mut w = ObjWriter::new();
        w.main.write_rc(0xAB);
        w.handles.write_h(5, 1);
        let bytes = w.finish(19);
        let obj = open_object(&bytes, 0).expect("opens");
        assert!(obj.strings.is_none());
    }
}
