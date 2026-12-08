//! Bit-level DWG data types (P2.1).
//!
//! DWG object data is a bit stream. Bits are read most significant first from
//! each byte. Multi-byte raw values (`RS`, `RL`, `RD`) are stored little-endian
//! as whole bytes, but they may start at any bit offset.
//!
//! The naming follows the ODA spec: `B`, `BB`, `BS`, `BL`, `BD` are
//! bit-coded values, `RC`/`RS`/`RL`/`RD` are raw values, `MC`/`MS` are
//! modular values, and `BT`/`BE` are the thickness and extrusion fields.
//!
//! Reads are bounds-checked and return [`BitError`]; nothing here panics.

#![allow(clippy::module_name_repetitions)]

use std::fmt;

/// Errors from the bit stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitError {
    /// A read needed more bits than the buffer holds.
    OutOfData {
        /// Bit position where the read started.
        at_bit: usize,
        /// Bits requested.
        wanted: u32,
    },
    /// A bit-coded field used a code the spec does not define.
    BadCode {
        /// Name of the field, such as `BL`.
        field: &'static str,
        /// The offending two-bit code.
        code: u8,
    },
    /// A modular value grew past what a 64-bit integer can hold.
    ModularOverflow,
    /// A text field was not valid in the expected encoding.
    BadText,
}

impl fmt::Display for BitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfData { at_bit, wanted } => {
                write!(
                    f,
                    "need {wanted} bits at bit {at_bit}, past the end of the data"
                )
            }
            Self::BadCode { field, code } => write!(f, "{field} has undefined code {code}"),
            Self::ModularOverflow => write!(f, "modular value is too long for 64 bits"),
            Self::BadText => write!(f, "text field is not valid"),
        }
    }
}

impl std::error::Error for BitError {}

/// Result alias for bit stream operations.
pub type BitResult<T> = Result<T, BitError>;

/// Reads DWG data types from a byte slice.
#[derive(Debug, Clone)]
pub struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BitReader<'a> {
    /// Starts reading at bit 0 of `data`.
    #[must_use]
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    /// Current position in bits.
    #[must_use]
    pub fn bit_pos(&self) -> usize {
        self.pos
    }

    /// Moves to an absolute bit position. Positions past the end make the next read fail.
    pub fn seek_bit(&mut self, pos: usize) {
        self.pos = pos;
    }

    /// Total length of the data in bits.
    #[must_use]
    pub fn len_bits(&self) -> usize {
        self.data.len() * 8
    }

    /// Bits not yet read.
    #[must_use]
    pub fn bits_left(&self) -> usize {
        (self.data.len() * 8).saturating_sub(self.pos)
    }

    /// Moves to the next byte boundary. DWG sections align this way between
    /// the data stream and the handle stream.
    pub fn align_to_byte(&mut self) {
        self.pos = self.pos.div_ceil(8) * 8;
    }

    /// Reads one bit.
    pub fn read_bit(&mut self) -> BitResult<bool> {
        Ok(self.read_bits(1)? == 1)
    }

    /// Reads `n` bits (at most 64) as an unsigned integer, most significant first.
    pub fn read_bits(&mut self, n: u32) -> BitResult<u64> {
        if n > 64 || (n as usize) > self.bits_left() {
            return Err(BitError::OutOfData {
                at_bit: self.pos,
                wanted: n,
            });
        }
        let mut value = 0u64;
        for _ in 0..n {
            let byte = self.data.get(self.pos / 8).copied().unwrap_or(0);
            let bit = (byte >> (7 - (self.pos % 8))) & 1;
            value = (value << 1) | u64::from(bit);
            self.pos += 1;
        }
        Ok(value)
    }

    /// `B`: a single bit as a boolean.
    pub fn read_b(&mut self) -> BitResult<bool> {
        self.read_bit()
    }

    /// `BB`: a two-bit code.
    pub fn read_bb(&mut self) -> BitResult<u8> {
        Ok(self.read_bits(2)? as u8)
    }

    /// `RC`: a raw unsigned byte at the current bit offset.
    pub fn read_rc(&mut self) -> BitResult<u8> {
        Ok(self.read_bits(8)? as u8)
    }

    /// `RS`: a raw little-endian 16-bit value.
    pub fn read_rs(&mut self) -> BitResult<u16> {
        Ok(self.read_le(2)? as u16)
    }

    /// `RL`: a raw little-endian 32-bit value.
    pub fn read_rl(&mut self) -> BitResult<u32> {
        Ok(self.read_le(4)? as u32)
    }

    /// `RD`: a raw little-endian IEEE 754 double.
    pub fn read_rd(&mut self) -> BitResult<f64> {
        Ok(f64::from_bits(self.read_le(8)?))
    }

    /// `BS`: a two-bit code selecting 16-bit, 8-bit, 0 or 256.
    pub fn read_bs(&mut self) -> BitResult<u16> {
        match self.read_bb()? {
            0 => self.read_rs(),
            1 => Ok(u16::from(self.read_rc()?)),
            2 => Ok(0),
            _ => Ok(256),
        }
    }

    /// `BL`: a two-bit code selecting 32-bit, 8-bit or 0. Code 3 is undefined.
    pub fn read_bl(&mut self) -> BitResult<u32> {
        match self.read_bb()? {
            0 => self.read_rl(),
            1 => Ok(u32::from(self.read_rc()?)),
            2 => Ok(0),
            code => Err(BitError::BadCode { field: "BL", code }),
        }
    }

    /// `BD`: a two-bit code selecting a double, 1.0 or 0.0. Code 3 is undefined.
    pub fn read_bd(&mut self) -> BitResult<f64> {
        match self.read_bb()? {
            0 => self.read_rd(),
            1 => Ok(1.0),
            2 => Ok(0.0),
            code => Err(BitError::BadCode { field: "BD", code }),
        }
    }

    /// `MC`: a signed modular char. Each byte carries seven value bits and a
    /// continuation bit (0x80). The final byte has six value bits and a sign in bit 0x40.
    pub fn read_mc(&mut self) -> BitResult<i64> {
        let mut magnitude = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = self.read_rc()?;
            let is_final = byte & 0x80 == 0;
            let bits = u64::from(if is_final { byte & 0x3F } else { byte & 0x7F });
            if shift >= 64 || (bits << shift) >> shift != bits {
                return Err(BitError::ModularOverflow);
            }
            magnitude |= bits << shift;
            if is_final {
                let value = i64::try_from(magnitude).map_err(|_| BitError::ModularOverflow)?;
                return Ok(if byte & 0x40 != 0 { -value } else { value });
            }
            shift += 7;
        }
    }

    /// `MS`: an unsigned modular short. Each 16-bit word carries fifteen value
    /// bits and a continuation bit (0x8000).
    pub fn read_ms(&mut self) -> BitResult<u64> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let word = u64::from(self.read_rs()?);
            let chunk = word & 0x7FFF;
            if shift >= 64 || (chunk << shift) >> shift != chunk {
                return Err(BitError::ModularOverflow);
            }
            value |= chunk << shift;
            if word & 0x8000 == 0 {
                return Ok(value);
            }
            shift += 15;
        }
    }

    /// `BT`: thickness. A set bit means the default, 0.0; otherwise a `BD` follows.
    pub fn read_bt(&mut self) -> BitResult<f64> {
        if self.read_bit()? {
            Ok(0.0)
        } else {
            self.read_bd()
        }
    }

    /// `BE`: extrusion direction. A set bit means the default, (0, 0, 1); otherwise three `BD`s follow.
    pub fn read_be(&mut self) -> BitResult<[f64; 3]> {
        if self.read_bit()? {
            Ok([0.0, 0.0, 1.0])
        } else {
            Ok([self.read_bd()?, self.read_bd()?, self.read_bd()?])
        }
    }

    /// `TV`: a `BS` length followed by that many bytes of text, read as Latin-1.
    /// Codepage handling belongs to the header reader in P2.5.
    pub fn read_tv(&mut self) -> BitResult<String> {
        let len = usize::from(self.read_bs()?);
        let mut text = String::with_capacity(len);
        for _ in 0..len {
            text.push(char::from(self.read_rc()?));
        }
        Ok(text)
    }

    /// Handle reference header: a four-bit code, a four-bit byte count, then
    /// that many bytes big-endian. Returns `(code, value)`; resolving the code
    /// into an absolute handle is done by the object decoder (P2.6).
    pub fn read_h(&mut self) -> BitResult<(u8, u64)> {
        let code = self.read_bits(4)? as u8;
        let count = self.read_bits(4)? as u32;
        let mut value = 0u64;
        for _ in 0..count {
            value = (value << 8) | self.read_bits(8)?;
        }
        Ok((code, value))
    }

    fn read_le(&mut self, bytes: u32) -> BitResult<u64> {
        let mut value = 0u64;
        for i in 0..bytes {
            value |= self.read_bits(8)? << (8 * i);
        }
        Ok(value)
    }
}

/// Writes DWG data types into a growing byte buffer.
#[derive(Debug, Clone, Default)]
pub struct BitWriter {
    out: Vec<u8>,
    pos: usize,
}

impl BitWriter {
    /// An empty writer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Current position in bits.
    #[must_use]
    pub fn bit_pos(&self) -> usize {
        self.pos
    }

    /// Appends all bits of `other`.
    pub fn append(&mut self, other: &BitWriter) {
        let mut reader = BitReader::new(&other.out);
        let mut left = other.pos;
        while left > 0 {
            let n = left.min(32) as u32;
            if let Ok(v) = reader.read_bits(n) {
                self.write_bits(v, n);
            }
            left -= n as usize;
        }
    }

    /// `TU`: `BS` length in UTF-16 code units, then the units as `RS` values.
    pub fn write_tu(&mut self, text: &str) {
        let units: Vec<u16> = text.encode_utf16().collect();
        self.write_bs(units.len().min(0xFFFF) as u16);
        for u in units.into_iter().take(0xFFFF) {
            self.write_rs(u);
        }
    }

    /// Pads with zero bits to the next byte boundary.
    pub fn align_to_byte(&mut self) {
        let aligned = self.pos.div_ceil(8) * 8;
        self.out.resize(aligned / 8, 0);
        self.pos = aligned;
    }

    /// Finishes the stream, padding the last byte with zeros.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.out
    }

    /// Writes the low `n` bits of `value`, most significant first.
    pub fn write_bits(&mut self, value: u64, n: u32) {
        for i in (0..n).rev() {
            if self.pos % 8 == 0 {
                self.out.push(0);
            }
            let bit = ((value >> i) & 1) as u8;
            if bit == 1 {
                if let Some(last) = self.out.last_mut() {
                    *last |= 0x80 >> (self.pos % 8);
                }
            }
            self.pos += 1;
        }
    }

    /// `B`.
    pub fn write_b(&mut self, value: bool) {
        self.write_bits(u64::from(value), 1);
    }

    /// `BB`: a two-bit code (the low two bits of `code`).
    pub fn write_bb(&mut self, code: u8) {
        self.write_bits(u64::from(code & 3), 2);
    }

    /// `RC`.
    pub fn write_rc(&mut self, value: u8) {
        self.write_bits(u64::from(value), 8);
    }

    /// `RS`.
    pub fn write_rs(&mut self, value: u16) {
        self.write_le(u64::from(value), 2);
    }

    /// `RL`.
    pub fn write_rl(&mut self, value: u32) {
        self.write_le(u64::from(value), 4);
    }

    /// `RD`.
    pub fn write_rd(&mut self, value: f64) {
        self.write_le(value.to_bits(), 8);
    }

    /// `BS`, choosing the shortest code.
    pub fn write_bs(&mut self, value: u16) {
        match value {
            0 => self.write_bb(2),
            256 => self.write_bb(3),
            v if v < 256 => {
                self.write_bb(1);
                self.write_rc(v as u8);
            }
            v => {
                self.write_bb(0);
                self.write_rs(v);
            }
        }
    }

    /// `BL`, choosing the shortest code.
    pub fn write_bl(&mut self, value: u32) {
        match value {
            0 => self.write_bb(2),
            v if v < 256 => {
                self.write_bb(1);
                self.write_rc(v as u8);
            }
            v => {
                self.write_bb(0);
                self.write_rl(v);
            }
        }
    }

    /// `BD`, choosing 1.0, 0.0 or a full double.
    pub fn write_bd(&mut self, value: f64) {
        if value == 1.0 {
            self.write_bb(1);
        } else if value == 0.0 && value.is_sign_positive() {
            self.write_bb(2);
        } else {
            self.write_bb(0);
            self.write_rd(value);
        }
    }

    /// `MC`: signed modular char, the inverse of [`BitReader::read_mc`].
    pub fn write_mc(&mut self, value: i64) {
        let sign = if value < 0 { 0x40 } else { 0 };
        let mut rest = value.unsigned_abs();
        // Non-final bytes carry seven value bits and a continuation bit; the
        // final byte carries six value bits and the sign.
        while rest >= 0x40 {
            self.write_rc(((rest & 0x7F) as u8) | 0x80);
            rest >>= 7;
        }
        self.write_rc((rest as u8) | sign);
    }

    /// `MS`: unsigned modular short.
    pub fn write_ms(&mut self, mut value: u64) {
        loop {
            let chunk = (value & 0x7FFF) as u16;
            value >>= 15;
            if value == 0 {
                self.write_rs(chunk);
                return;
            }
            self.write_rs(chunk | 0x8000);
        }
    }

    /// `BT`: default 0.0 is a set bit; anything else writes a `BD`.
    pub fn write_bt(&mut self, value: f64) {
        if value == 0.0 && value.is_sign_positive() {
            self.write_b(true);
        } else {
            self.write_b(false);
            self.write_bd(value);
        }
    }

    /// `BE`: default (0, 0, 1) is a set bit; anything else writes three `BD`s.
    pub fn write_be(&mut self, value: [f64; 3]) {
        if value == [0.0, 0.0, 1.0] {
            self.write_b(true);
        } else {
            self.write_b(false);
            for component in value {
                self.write_bd(component);
            }
        }
    }

    /// `TV`: `BS` length, then Latin-1 bytes. Characters above 0xFF are replaced by `?`.
    pub fn write_tv(&mut self, text: &str) {
        let bytes: Vec<u8> = text
            .chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
            .collect();
        self.write_bs(bytes.len() as u16);
        for b in bytes {
            self.write_rc(b);
        }
    }

    /// Handle reference header, as read by [`BitReader::read_h`].
    pub fn write_h(&mut self, code: u8, value: u64) {
        let bytes = value.to_be_bytes();
        let skip = bytes.iter().take_while(|b| **b == 0).count();
        let used = bytes.get(skip..).unwrap_or(&[]);
        self.write_bits(u64::from(code & 0xF), 4);
        self.write_bits(used.len() as u64, 4);
        for b in used {
            self.write_rc(*b);
        }
    }

    fn write_le(&mut self, value: u64, bytes: u32) {
        for i in 0..bytes {
            self.write_rc((value >> (8 * i)) as u8);
        }
    }
}
