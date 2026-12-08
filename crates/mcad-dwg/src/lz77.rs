//! The LZ77 variant used for compressed pages in AC1018 and later files.
//!
//! The stream is a run of literal bytes followed by opcodes that copy earlier output or add more
//! literals; opcode 0x11 ends it. Offsets and lengths are validated, and the output is capped, so
//! a damaged or hostile page cannot read out of range or grow without bound.

use crate::error::{DwgError, corrupt};

struct Src<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Src<'_> {
    fn byte(&mut self) -> Result<u8, DwgError> {
        let b = self.data.get(self.pos).copied();
        self.pos += 1;
        b.map_or_else(|| corrupt("compressed page ends early"), Ok)
    }

    /// A run length stored as zero or more 0x00 bytes (each adding 255) and a final byte.
    fn long_count(&mut self) -> Result<usize, DwgError> {
        let mut total = 0usize;
        let mut b = self.byte()?;
        while b == 0 {
            total += 0xFF;
            b = self.byte()?;
        }
        Ok(total + usize::from(b))
    }

    /// Number of literal bytes announced by `opcode` (a byte whose high nibble is zero).
    fn literal_count(&mut self, opcode: u8) -> Result<usize, DwgError> {
        if opcode == 0 {
            Ok(0x0F + self.long_count()? + 3)
        } else {
            Ok(usize::from(opcode) + 3)
        }
    }

    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn two_byte_offset(&mut self) -> Result<(usize, usize), DwgError> {
        let b1 = self.byte()?;
        let b2 = self.byte()?;
        Ok((
            (usize::from(b1) >> 2) | (usize::from(b2) << 6),
            usize::from(b1 & 3),
        ))
    }
}

/// Encodes `data` as one literal run, which every decoder accepts. It does not shrink the data.
/// Runs shorter than four bytes cannot be encoded, so such input is zero-padded to four bytes.
#[must_use]
pub fn compress_literals(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 8);
    let n = data.len().max(4);
    if n <= 18 {
        out.push((n - 3) as u8);
    } else {
        out.push(0);
        let v = n - 18;
        let zeros = (v - 1) / 255;
        out.extend(std::iter::repeat_n(0u8, zeros));
        out.push((v - zeros * 255) as u8);
    }
    out.extend_from_slice(data);
    out.extend(std::iter::repeat_n(0u8, n - data.len()));
    out.push(0x11);
    out
}

/// Decompresses `src`, failing if the output would pass `max_out` bytes.
///
/// # Errors
/// [`DwgError::Corrupt`] on a truncated stream, a bad back reference or an oversized result.
pub fn decompress(src: &[u8], max_out: usize) -> Result<Vec<u8>, DwgError> {
    let mut s = Src { data: src, pos: 0 };
    let mut out: Vec<u8> = Vec::new();
    let copy_literals = |s: &mut Src<'_>, out: &mut Vec<u8>, n: usize| -> Result<(), DwgError> {
        let end = s.pos + n;
        let chunk = s
            .data
            .get(s.pos..end)
            .map_or_else(|| corrupt("literal run past end of page"), Ok)?;
        if out.len() + n > max_out {
            return corrupt("decompressed page is too large");
        }
        out.extend_from_slice(chunk);
        s.pos = end;
        Ok(())
    };
    if let Some(first) = s.peek() {
        if first & 0xF0 == 0 {
            s.pos += 1;
            let n = s.literal_count(first)?;
            copy_literals(&mut s, &mut out, n)?;
        }
    }
    while s.pos < src.len() {
        let op = s.byte()?;
        let (copy_len, offset, mut lits) = match op {
            0x11 => break,
            0x10 => {
                let len = s.long_count()? + 9;
                let (off, lits) = s.two_byte_offset()?;
                (len, off + 0x3FFF, lits)
            }
            0x12..=0x1F => {
                let (off, lits) = s.two_byte_offset()?;
                (usize::from(op & 0x0F) + 2, off + 0x3FFF, lits)
            }
            0x20 => {
                let len = s.long_count()? + 0x21;
                let (off, lits) = s.two_byte_offset()?;
                (len, off, lits)
            }
            0x21..=0x3F => {
                let (off, lits) = s.two_byte_offset()?;
                (usize::from(op) - 0x1E, off, lits)
            }
            0x40..=0xFF => {
                let b2 = s.byte()?;
                (
                    usize::from(op >> 4) - 1,
                    usize::from((op >> 2) & 3) | (usize::from(b2) << 2),
                    usize::from(op & 3),
                )
            }
            _ => return corrupt("bad compression opcode"),
        };
        let offset = offset + 1;
        if offset > out.len() {
            return corrupt("compressed page copies from before its start");
        }
        if out.len() + copy_len > max_out {
            return corrupt("decompressed page is too large");
        }
        for _ in 0..copy_len {
            let at = out.len() - offset;
            let b = out.get(at).copied().unwrap_or(0);
            out.push(b);
        }
        if lits == 0 {
            if let Some(next) = s.peek() {
                if next & 0xF0 == 0 {
                    s.pos += 1;
                    lits = s.literal_count(next)?;
                }
            }
        }
        copy_literals(&mut s, &mut out, lits)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_only_stream() {
        // Opcode 0x02 announces 5 literals, 0x11 ends the stream.
        assert_eq!(
            decompress(&[0x02, b'h', b'e', b'l', b'l', b'o', 0x11], 100).unwrap_or_default(),
            b"hello"
        );
    }

    #[test]
    fn literal_runs_round_trip_at_every_length() {
        for n in [0usize, 1, 3, 4, 17, 18, 19, 272, 273, 274, 29696, 70000] {
            let data: Vec<u8> = (0..n).map(|i| (i * 7) as u8).collect();
            let back = decompress(&compress_literals(&data), 1 << 20).unwrap_or_default();
            assert_eq!(back.get(..n), Some(data.as_slice()), "n = {n}");
        }
    }

    #[test]
    fn rejects_bad_back_reference_and_truncation() {
        assert!(decompress(&[0x40, 0x00], 100).is_err());
        assert!(decompress(&[0x05, 1, 2], 100).is_err());
    }

    #[test]
    fn caps_output() {
        assert!(decompress(&[0x02, 1, 2, 3, 4, 5, 0x11], 3).is_err());
    }

    #[test]
    fn never_panics_on_noise() {
        for seed in 0u32..200 {
            let bytes: Vec<u8> = (0..64)
                .map(|i| ((seed.wrapping_mul(2654435761).wrapping_add(i * 40503)) >> 8) as u8)
                .collect();
            let _ = decompress(&bytes, 4096);
        }
    }
}
