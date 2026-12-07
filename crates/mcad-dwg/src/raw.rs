//! Bit-exact raw object storage for P4.1 (partial).
//!
//! An object we cannot decode is kept as the exact bits it occupied. Writing
//! it back reproduces those bits at any bit offset, so unchanged objects keep
//! their original encoding. This does not need the object decoders, which are
//! part of Phase 2 and blocked on the spec. The full encoders (mirroring each
//! decoder) are not implemented.

use crate::bits::{BitError, BitReader, BitWriter};

/// Exact bits of one object: `len_bits` bits, most significant first, packed into `bytes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawBits {
    bytes: Vec<u8>,
    len_bits: usize,
}

impl RawBits {
    /// Reads `len_bits` bits from `reader`, starting at its current position.
    ///
    /// # Errors
    /// Returns [`BitError::OutOfData`] if fewer bits remain.
    pub fn read(reader: &mut BitReader<'_>, len_bits: usize) -> Result<Self, BitError> {
        let mut w = BitWriter::new();
        let mut left = len_bits;
        while left > 0 {
            let n = left.min(64) as u32;
            let v = reader.read_bits(n)?;
            w.write_bits(v, n);
            left -= n as usize;
        }
        Ok(Self {
            bytes: w.into_bytes(),
            len_bits,
        })
    }

    /// Writes the stored bits into `writer` at its current position, bit for bit.
    pub fn write(&self, writer: &mut BitWriter) {
        let mut r = BitReader::new(&self.bytes);
        let mut left = self.len_bits;
        while left > 0 {
            let n = left.min(64) as u32;
            // Reading back from our own buffer cannot run out: it holds len_bits bits.
            if let Ok(v) = r.read_bits(n) {
                writer.write_bits(v, n);
            }
            left -= n as usize;
        }
    }

    /// Number of bits stored.
    #[must_use]
    pub fn len_bits(&self) -> usize {
        self.len_bits
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Bits read at any starting offset and written at any other offset come back identical.
        #[test]
        fn raw_bits_round_trip_at_any_offset(
            data in proptest::collection::vec(any::<u8>(), 1..32),
            lead in 0u32..8,
            len in 1usize..200,
            out_lead in 0u32..8,
        ) {
            let total = data.len() * 8;
            let lead = lead as usize;
            prop_assume!(lead + len <= total);
            let mut r = BitReader::new(&data);
            r.read_bits(lead as u32).expect("lead");
            let raw = RawBits::read(&mut r, len).expect("enough bits");
            let mut w = BitWriter::new();
            w.write_bits(0, out_lead);
            raw.write(&mut w);
            let bytes = w.into_bytes();
            let mut check = BitReader::new(&bytes);
            check.read_bits(out_lead).expect("lead back");
            let mut original = BitReader::new(&data);
            original.read_bits(lead as u32).expect("lead");
            for _ in 0..len {
                prop_assert_eq!(check.read_bit().expect("bit"), original.read_bit().expect("bit"));
            }
        }
    }

    #[test]
    fn reading_past_the_end_fails() {
        let mut r = BitReader::new(&[0xFF]);
        assert!(RawBits::read(&mut r, 9).is_err());
    }
}
