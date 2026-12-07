//! P2.1 round-trip and known-value tests for the DWG bit stream.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use mcad_dwg::bits::{BitError, BitReader, BitWriter};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Item {
    Pad(u8),
    B(bool),
    Bs(u16),
    Bl(u32),
    Bd(f64),
    Rd(f64),
    Mc(i64),
    Ms(u64),
    Bt(f64),
    Be([f64; 3]),
    Tv(String),
    H(u8, u64),
}

fn item() -> impl Strategy<Value = Item> {
    prop_oneof![
        (0u8..8).prop_map(Item::Pad),
        any::<bool>().prop_map(Item::B),
        prop_oneof![Just(0u16), Just(1), Just(255), Just(256), any::<u16>()].prop_map(Item::Bs),
        prop_oneof![Just(0u32), Just(200), any::<u32>()].prop_map(Item::Bl),
        prop_oneof![Just(0.0f64), Just(1.0), -1e9f64..1e9].prop_map(Item::Bd),
        any::<f64>()
            .prop_filter("finite", |v| v.is_finite())
            .prop_map(Item::Rd),
        prop_oneof![
            Just(0i64),
            Just(-1),
            Just(63),
            Just(64),
            Just(-64),
            any::<i64>().prop_filter("no i64::MIN", |v| *v != i64::MIN)
        ]
        .prop_map(Item::Mc),
        any::<u64>().prop_map(Item::Ms),
        prop_oneof![Just(0.0f64), Just(2.5), -100f64..100.0].prop_map(Item::Bt),
        prop_oneof![Just([0.0, 0.0, 1.0]), Just([1.0, -2.0, 3.5])].prop_map(Item::Be),
        "[ -~]{0,20}".prop_map(Item::Tv),
        (0u8..16, any::<u64>()).prop_map(|(c, v)| Item::H(c, v)),
    ]
}

fn write(items: &[Item]) -> Vec<u8> {
    let mut w = BitWriter::new();
    for it in items {
        match it {
            Item::Pad(n) => w.write_bits(0, u32::from(*n)),
            Item::B(v) => w.write_b(*v),
            Item::Bs(v) => w.write_bs(*v),
            Item::Bl(v) => w.write_bl(*v),
            Item::Bd(v) => w.write_bd(*v),
            Item::Rd(v) => w.write_rd(*v),
            Item::Mc(v) => w.write_mc(*v),
            Item::Ms(v) => w.write_ms(*v),
            Item::Bt(v) => w.write_bt(*v),
            Item::Be(v) => w.write_be(*v),
            Item::Tv(v) => w.write_tv(v),
            Item::H(c, v) => w.write_h(*c, *v),
        }
    }
    w.into_bytes()
}

fn check(items: &[Item]) -> Result<(), TestCaseError> {
    let bytes = write(items);
    let mut r = BitReader::new(&bytes);
    for it in items {
        match it {
            Item::Pad(n) => {
                r.read_bits(u32::from(*n)).expect("pad");
            }
            Item::B(v) => prop_assert_eq!(r.read_b().expect("B"), *v),
            Item::Bs(v) => prop_assert_eq!(r.read_bs().expect("BS"), *v),
            Item::Bl(v) => prop_assert_eq!(r.read_bl().expect("BL"), *v),
            Item::Bd(v) => prop_assert_eq!(r.read_bd().expect("BD").to_bits(), v.to_bits()),
            Item::Rd(v) => prop_assert_eq!(r.read_rd().expect("RD").to_bits(), v.to_bits()),
            Item::Mc(v) => prop_assert_eq!(r.read_mc().expect("MC"), *v),
            Item::Ms(v) => prop_assert_eq!(r.read_ms().expect("MS"), *v),
            Item::Bt(v) => prop_assert_eq!(r.read_bt().expect("BT").to_bits(), v.to_bits()),
            Item::Be(v) => prop_assert_eq!(r.read_be().expect("BE"), *v),
            Item::Tv(v) => prop_assert_eq!(&r.read_tv().expect("TV"), v),
            Item::H(c, v) => {
                let (rc, rv) = r.read_h().expect("H");
                prop_assert_eq!(rc, *c);
                prop_assert_eq!(rv, *v);
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Every type reads back exactly, at whatever bit offset the stream reaches.
    #[test]
    fn mixed_stream_round_trips(items in proptest::collection::vec(item(), 0..40)) {
        check(&items)?;
    }

    /// Reading arbitrary bytes never panics; it returns values or an error.
    #[test]
    fn arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
        let mut r = BitReader::new(&bytes);
        for _ in 0..50 {
            let _ = r.read_bs();
            let _ = r.read_bl();
            let _ = r.read_bd();
            let _ = r.read_mc();
            let _ = r.read_ms();
            let _ = r.read_bt();
            let _ = r.read_be();
            let _ = r.read_tv();
            let _ = r.read_h();
        }
    }
}

#[test]
fn known_encodings() {
    // MC: -1 is one byte, sign bit 0x40 plus magnitude 1.
    let mut w = BitWriter::new();
    w.write_mc(-1);
    assert_eq!(w.into_bytes(), vec![0x41]);

    // MC: 64 needs a continuation: 0x40 | 0x80, then a zero final byte.
    let mut w = BitWriter::new();
    w.write_mc(64);
    assert_eq!(w.into_bytes(), vec![0xC0, 0x00]);

    // BS code 11 means 256 with no further bits.
    let mut w = BitWriter::new();
    w.write_bs(256);
    assert_eq!(w.into_bytes(), vec![0b1100_0000]);

    // RS is little-endian: 0x1234 is stored as 0x34 then 0x12.
    let mut w = BitWriter::new();
    w.write_rs(0x1234);
    assert_eq!(w.into_bytes(), vec![0x34, 0x12]);

    // Raw values start off a byte boundary: one pad bit, then RC 0xFF.
    let mut r = BitReader::new(&[0b0111_1111, 0b1000_0000]);
    assert!(!r.read_b().expect("pad bit"));
    assert_eq!(r.read_rc().expect("RC"), 0xFF);
}

#[test]
fn reading_past_the_end_is_an_error() {
    let mut r = BitReader::new(&[0xAB]);
    assert!(r.read_rs().is_err());
    let err = BitReader::new(&[]).read_rc().expect_err("empty");
    assert!(matches!(err, BitError::OutOfData { .. }));
}

#[test]
fn undefined_codes_are_errors() {
    // BL code 3 is undefined.
    let mut r = BitReader::new(&[0b1100_0000]);
    assert!(matches!(
        r.read_bl(),
        Err(BitError::BadCode {
            field: "BL",
            code: 3
        })
    ));
    // BD code 3 is undefined.
    let mut r = BitReader::new(&[0b1100_0000]);
    assert!(matches!(
        r.read_bd(),
        Err(BitError::BadCode {
            field: "BD",
            code: 3
        })
    ));
}

#[test]
fn overlong_modular_values_are_errors() {
    let bytes = [0xFF; 12];
    let mut r = BitReader::new(&bytes);
    assert_eq!(r.read_mc(), Err(BitError::ModularOverflow));
    let mut r = BitReader::new(&bytes);
    assert_eq!(r.read_ms(), Err(BitError::ModularOverflow));
}
