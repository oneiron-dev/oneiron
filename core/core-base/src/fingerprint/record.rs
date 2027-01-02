// COPIED FROM crates/oneiron-fingerprint/src/record.rs @ fc850abbb26
//! The one canonical byte form of a structured value (DESIGN section 1.5).
//!
//! The canonical bytes of a record are its named MessagePack encoding, written one way:
//! 1. encode with `rmp_serde::to_vec_named` (a struct is a map keyed by field name, a
//!    unit variant is its name, any other variant is a one-entry map);
//! 2. in every map, sort the entries by the bytes of the encoded key, ascending, byte by
//!    byte, and refuse two equal keys (the map rule of deterministic CBOR, RFC 8949
//!    section 4.2.1, applied to MessagePack);
//! 3. write every integer in its shortest form, and a non-negative integer as unsigned;
//! 4. write every float as 64 bits, every NaN as the one bit pattern
//!    `0x7ff8000000000000`; `-0.0` stays `-0.0`, and each infinity has one spelling;
//! 5. strings, binaries, arrays, maps and extensions take the shortest length header.
//!
//! MessagePack and not JSON: the form writes NaN, every `u64` and `i64`, and raw bytes,
//! so it has nothing to refuse or alias. What it cannot see is a set serialized in an
//! arbitrary order (a `HashSet`, or a `Vec` built from a `HashMap`): a hashed type uses
//! `BTreeSet` or sorts first, as with every serde format.

use rmp::Marker;
use rmpv::{Value, ValueRef};
use std::fmt;

/// The bits every NaN is written with.
const CANONICAL_NAN_BITS: u64 = 0x7ff8_0000_0000_0000;
/// The MessagePack marker of a 64-bit float.
const FLOAT64_MARKER: u8 = 0xcb;

/// Why a value has no canonical bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CanonicalBytesError {
    /// The value's `Serialize` failed, it nests deeper than the encoder's limit
    /// (1,024 levels), or a length does not fit a MessagePack header.
    Encode(String),
    /// A map holds two entries whose keys have equal canonical bytes.
    DuplicateKey,
}

impl fmt::Display for CanonicalBytesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encode(reason) => write!(formatter, "canonical bytes: encode failed: {reason}"),
            Self::DuplicateKey => {
                formatter.write_str("canonical bytes: a map holds two equal keys")
            }
        }
    }
}

impl std::error::Error for CanonicalBytesError {}

/// The canonical bytes of a value. Public for the few sites that store or compare the
/// bytes; a digest of a value is [`crate::fingerprint::Id::of_record`].
///
/// The bytes are those of the value's serde form. A MessagePack value already held as
/// an [`rmpv::Value`] goes through [`canonical_value_bytes`] instead: `rmpv`'s
/// `Serialize` writes a string that is not valid UTF-8 as a binary, so here the two
/// would give one byte string.
///
/// # Errors
/// [`CanonicalBytesError::Encode`] when the value's `Serialize` fails or nests too deep;
/// [`CanonicalBytesError::DuplicateKey`] when a map holds two equal keys.
pub fn canonical_bytes<T: serde::Serialize + ?Sized>(
    record: &T,
) -> Result<Vec<u8>, CanonicalBytesError> {
    let named = rmp_serde::to_vec_named(record)
        .map_err(|error| CanonicalBytesError::Encode(error.to_string()))?;
    let mut canonical = Vec::with_capacity(named.len());
    let mut reader = named.as_slice();
    rewrite_canonical(&mut reader, NESTING, &mut canonical)?;
    Ok(canonical)
}

/// The canonical bytes of a MessagePack value, written from the value itself with no
/// serde step, so a string that is not valid UTF-8 keeps the string marker and never
/// equals a binary. Equals [`canonical_bytes`] for every value without such a string
/// whose container nesting fits within [`canonical_bytes`]'s [`NESTING`] depth budget.
///
/// # Errors
/// [`CanonicalBytesError::Encode`] when a length does not fit a MessagePack header;
/// [`CanonicalBytesError::DuplicateKey`] when a map holds two equal keys.
pub fn canonical_value_bytes(value: &Value) -> Result<Vec<u8>, CanonicalBytesError> {
    let mut canonical = Vec::new();
    write_canonical(&value.as_ref(), &mut canonical)?;
    Ok(canonical)
}

/// How deep [`rmpv::decode::read_value`] reads, by its own count: one for a value, one more for an array, a map or a
/// binary, two more for a string or an extension.
const NESTING: u16 = 1024;

/// Writes the one value at the front of `named` as [`write_canonical`] writes the [`Value`] read from it, without
/// that value: a run of bytes that a type writes as numbers would hold one [`Value`] for each byte.
fn rewrite_canonical(
    named: &mut &[u8],
    nesting: u16,
    out: &mut Vec<u8>,
) -> Result<(), CanonicalBytesError> {
    let inside = |levels: u16| {
        nesting
            .checked_sub(levels)
            .ok_or_else(|| CanonicalBytesError::Encode("depth limit exceeded".to_owned()))
    };
    inside(1)?;
    let marker = rmp::decode::read_marker(named).map_err(write_failed)?;
    match marker {
        Marker::Null => out.push(Marker::Null.to_u8()),
        Marker::True | Marker::False => out.push(marker.to_u8()),
        Marker::FixPos(number) => out.push(number),
        Marker::FixNeg(number) => write_signed(i64::from(number), out)?,
        Marker::U8 => write_unsigned(u64::from_be_bytes(wide(named, 1)?), out)?,
        Marker::U16 => write_unsigned(u64::from_be_bytes(wide(named, 2)?), out)?,
        Marker::U32 => write_unsigned(u64::from_be_bytes(wide(named, 4)?), out)?,
        Marker::U64 => write_unsigned(u64::from_be_bytes(wide(named, 8)?), out)?,
        Marker::I8 => write_signed(signed(named, 1)?, out)?,
        Marker::I16 => write_signed(signed(named, 2)?, out)?,
        Marker::I32 => write_signed(signed(named, 4)?, out)?,
        Marker::I64 => write_signed(signed(named, 8)?, out)?,
        Marker::F32 => {
            let bits = u32::from_be_bytes(array(named)?);
            write_float(f64::from(f32::from_bits(bits)), out);
        }
        Marker::F64 => write_float(f64::from_bits(u64::from_be_bytes(array(named)?)), out),
        Marker::FixStr(_) | Marker::Str8 | Marker::Str16 | Marker::Str32 => {
            inside(3)?;
            let len = length(marker, named)?;
            let bytes = take(named, len)?;
            rmp::encode::write_str_len(out, header_len(len)?).map_err(write_failed)?;
            out.extend_from_slice(bytes);
        }
        Marker::Bin8 | Marker::Bin16 | Marker::Bin32 => {
            inside(2)?;
            let len = length(marker, named)?;
            let bytes = take(named, len)?;
            rmp::encode::write_bin_len(out, header_len(len)?).map_err(write_failed)?;
            out.extend_from_slice(bytes);
        }
        Marker::FixArray(_) | Marker::Array16 | Marker::Array32 => {
            let nesting = inside(2)?;
            let len = length(marker, named)?;
            rmp::encode::write_array_len(out, header_len(len)?).map_err(write_failed)?;
            for _ in 0..len {
                rewrite_canonical(named, nesting, out)?;
            }
        }
        Marker::FixMap(_) | Marker::Map16 | Marker::Map32 => {
            let nesting = inside(2)?;
            let len = length(marker, named)?;
            rmp::encode::write_map_len(out, header_len(len)?).map_err(write_failed)?;
            rewrite_map(named, len, nesting, out)?;
        }
        Marker::FixExt1
        | Marker::FixExt2
        | Marker::FixExt4
        | Marker::FixExt8
        | Marker::FixExt16
        | Marker::Ext8
        | Marker::Ext16
        | Marker::Ext32 => {
            inside(3)?;
            let len = length(marker, named)?;
            let [kind] = array(named)?;
            let data = take(named, len)?;
            rmp::encode::write_ext_meta(out, header_len(len)?, i8::from_be_bytes([kind]))
                .map_err(write_failed)?;
            out.extend_from_slice(data);
        }
        // `rmpv` reads the one marker that MessagePack leaves unused as nil.
        Marker::Reserved => out.push(Marker::Null.to_u8()),
    }
    Ok(())
}

/// The entries of a map are written as they come, and put in order after that when they did not come in order.
fn rewrite_map(
    named: &mut &[u8],
    len: usize,
    nesting: u16,
    out: &mut Vec<u8>,
) -> Result<(), CanonicalBytesError> {
    let from = out.len();
    // Where each entry begins, where its key ends, and where it ends.
    let mut entries: Vec<[usize; 3]> = Vec::new();
    for _ in 0..len {
        let begins = out.len();
        rewrite_canonical(named, nesting, out)?;
        let key_ends = out.len();
        rewrite_canonical(named, nesting, out)?;
        entries.push([begins, key_ends, out.len()]);
    }
    let key = |entry: &[usize; 3]| entry[0]..entry[1];
    if entries.is_sorted_by(|left, right| out[key(left)] < out[key(right)]) {
        return Ok(());
    }
    entries.sort_unstable_by(|left, right| out[key(left)].cmp(&out[key(right)]));
    if entries
        .windows(2)
        .any(|pair| out[key(&pair[0])] == out[key(&pair[1])])
    {
        return Err(CanonicalBytesError::DuplicateKey);
    }
    let came = out.split_off(from);
    for [begins, _, ends] in entries {
        out.extend_from_slice(&came[begins - from..ends - from]);
    }
    Ok(())
}

/// The length a string, a binary, an array, a map or an extension says it has.
fn length(marker: Marker, named: &mut &[u8]) -> Result<usize, CanonicalBytesError> {
    let wide = match marker {
        Marker::FixStr(len) | Marker::FixArray(len) | Marker::FixMap(len) => {
            return Ok(usize::from(len));
        }
        Marker::FixExt1 => return Ok(1),
        Marker::FixExt2 => return Ok(2),
        Marker::FixExt4 => return Ok(4),
        Marker::FixExt8 => return Ok(8),
        Marker::FixExt16 => return Ok(16),
        Marker::Str8 | Marker::Bin8 | Marker::Ext8 => wide(named, 1)?,
        Marker::Str16 | Marker::Bin16 | Marker::Array16 | Marker::Map16 | Marker::Ext16 => {
            wide(named, 2)?
        }
        _ => wide(named, 4)?,
    };
    usize::try_from(u64::from_be_bytes(wide)).map_err(write_failed)
}

fn take<'a>(named: &mut &'a [u8], len: usize) -> Result<&'a [u8], CanonicalBytesError> {
    let (taken, rest) = named
        .split_at_checked(len)
        .ok_or_else(|| CanonicalBytesError::Encode("the value ends too early".to_owned()))?;
    *named = rest;
    Ok(taken)
}

fn array<const N: usize>(named: &mut &[u8]) -> Result<[u8; N], CanonicalBytesError> {
    take(named, N)?.try_into().map_err(write_failed)
}

/// A big-endian number of `bytes` bytes, as the eight of a `u64`.
fn wide(named: &mut &[u8], bytes: usize) -> Result<[u8; 8], CanonicalBytesError> {
    let mut number = [0; 8];
    number[8 - bytes..].copy_from_slice(take(named, bytes)?);
    Ok(number)
}

fn signed(named: &mut &[u8], bytes: usize) -> Result<i64, CanonicalBytesError> {
    // The sign is the first bit of the narrow number: up to the top, and back with the sign after it.
    let above = 64 - 8 * bytes as u32;
    Ok((i64::from_be_bytes(wide(named, bytes)?) << above) >> above)
}

fn write_unsigned(number: u64, out: &mut Vec<u8>) -> Result<(), CanonicalBytesError> {
    rmp::encode::write_uint(out, number).map_err(write_failed)?;
    Ok(())
}

/// A number that is not negative is written as unsigned.
fn write_signed(number: i64, out: &mut Vec<u8>) -> Result<(), CanonicalBytesError> {
    match u64::try_from(number) {
        Ok(number) => write_unsigned(number, out),
        Err(_) => {
            rmp::encode::write_sint(out, number).map_err(write_failed)?;
            Ok(())
        }
    }
}

fn write_canonical(value: &ValueRef<'_>, out: &mut Vec<u8>) -> Result<(), CanonicalBytesError> {
    match value {
        ValueRef::Nil => rmp::encode::write_nil(out).map_err(write_failed)?,
        ValueRef::Boolean(flag) => rmp::encode::write_bool(out, *flag).map_err(write_failed)?,
        ValueRef::Integer(integer) => match integer.as_u64() {
            Some(unsigned) => {
                rmp::encode::write_uint(out, unsigned).map_err(write_failed)?;
            }
            None => {
                let signed = integer.as_i64().ok_or_else(|| {
                    CanonicalBytesError::Encode("an integer outside u64 and i64".to_owned())
                })?;
                rmp::encode::write_sint(out, signed).map_err(write_failed)?;
            }
        },
        ValueRef::F32(float) => write_float(f64::from(*float), out),
        ValueRef::F64(float) => write_float(*float, out),
        ValueRef::String(text) => {
            // The raw bytes under the string marker, valid UTF-8 or not: a string
            // never becomes a binary, as `rmpv::encode::write_value` would make it.
            let bytes = text.as_bytes();
            rmp::encode::write_str_len(out, header_len(bytes.len())?).map_err(write_failed)?;
            out.extend_from_slice(bytes);
        }
        ValueRef::Binary(bytes) => {
            rmp::encode::write_bin_len(out, header_len(bytes.len())?).map_err(write_failed)?;
            out.extend_from_slice(bytes);
        }
        ValueRef::Array(items) => {
            rmp::encode::write_array_len(out, header_len(items.len())?).map_err(write_failed)?;
            for item in items {
                write_canonical(item, out)?;
            }
        }
        ValueRef::Map(entries) => write_map(entries, out)?,
        ValueRef::Ext(kind, data) => {
            rmp::encode::write_ext_meta(out, header_len(data.len())?, *kind)
                .map_err(write_failed)?;
            out.extend_from_slice(data);
        }
    }
    Ok(())
}

/// The entries sorted by their keys' canonical bytes, each key's bytes then its value.
///
/// Only the keys are encoded apart; each value is written straight into `out`, so a
/// value nested in many maps is written once, not copied at every level.
fn write_map(
    entries: &[(ValueRef<'_>, ValueRef<'_>)],
    out: &mut Vec<u8>,
) -> Result<(), CanonicalBytesError> {
    let mut keys = Vec::new();
    let mut keyed = Vec::with_capacity(entries.len());
    for (key, value) in entries {
        let from = keys.len();
        write_canonical(key, &mut keys)?;
        keyed.push((from..keys.len(), value));
    }
    let key = |at: &std::ops::Range<usize>| &keys[at.clone()];
    keyed.sort_unstable_by(|(left, _), (right, _)| key(left).cmp(key(right)));
    if keyed
        .windows(2)
        .any(|pair| key(&pair[0].0) == key(&pair[1].0))
    {
        return Err(CanonicalBytesError::DuplicateKey);
    }
    rmp::encode::write_map_len(out, header_len(keyed.len())?).map_err(write_failed)?;
    for (at, value) in &keyed {
        out.extend_from_slice(key(at));
        write_canonical(value, out)?;
    }
    Ok(())
}

fn write_float(value: f64, out: &mut Vec<u8>) {
    let bits = if value.is_nan() {
        CANONICAL_NAN_BITS
    } else {
        value.to_bits()
    };
    out.push(FLOAT64_MARKER);
    out.extend_from_slice(&bits.to_be_bytes());
}

fn header_len(len: usize) -> Result<u32, CanonicalBytesError> {
    u32::try_from(len).map_err(|_| {
        CanonicalBytesError::Encode("a length above the MessagePack header limit".to_owned())
    })
}

/// A write into a `Vec` cannot fail; this maps the writer's error type anyway.
fn write_failed<E: fmt::Debug>(error: E) -> CanonicalBytesError {
    CanonicalBytesError::Encode(format!("{error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The bytes the form is written down with: the value `rmpv` reads, written by [`write_canonical`].
    fn through_the_value(named: &[u8]) -> Result<Vec<u8>, CanonicalBytesError> {
        let mut reader = named;
        let value = rmpv::decode::read_value(&mut reader)
            .map_err(|error| CanonicalBytesError::Encode(error.to_string()))?;
        canonical_value_bytes(&value)
    }

    /// [`alike`] on a stack for a deep value. At the deepest a build that is not optimized needs more than the 2 MiB of a
    /// test's thread, an optimized one less than 128 KiB.
    fn alike_deep(named: &[u8]) {
        std::thread::scope(|threads| {
            let deep = std::thread::Builder::new().stack_size(32 << 20);
            let run = deep.spawn_scoped(threads, || alike(named)).unwrap();
            run.join().unwrap();
        });
    }

    fn rewritten(named: &[u8]) -> Result<Vec<u8>, CanonicalBytesError> {
        let (mut reader, mut out) = (named, Vec::new());
        rewrite_canonical(&mut reader, NESTING, &mut out).map(|()| out)
    }

    fn alike(named: &[u8]) {
        match (rewritten(named), through_the_value(named)) {
            // Bytes that end too early after a key given twice: the value is never read, the key is seen first.
            (Err(_), Err(CanonicalBytesError::Encode(_))) => {}
            (ours, theirs) => assert_eq!(ours, theirs, "{named:02x?}"),
        }
    }

    fn any_value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Nil),
            any::<bool>().prop_map(Value::from),
            any::<u64>().prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
            (-40_000i64..70_000).prop_map(Value::from),
            (-130i64..260).prop_map(Value::from),
            any::<f32>().prop_map(Value::F32),
            any::<f64>().prop_map(Value::F64),
            ".{0,40}".prop_map(Value::from),
            prop::collection::vec(any::<u8>(), 0..300).prop_map(Value::Binary),
            prop::collection::vec(any::<u8>(), 0..300)
                .prop_map(|bytes| Value::Array(bytes.into_iter().map(Value::from).collect())),
            (any::<i8>(), prop::collection::vec(any::<u8>(), 0..20))
                .prop_map(|(kind, data)| Value::Ext(kind, data)),
        ];
        leaf.prop_recursive(4, 64, 20, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..20).prop_map(Value::Array),
                prop::collection::vec((inner.clone(), inner.clone()), 0..20).prop_map(Value::Map),
                prop::collection::vec(("[a-c]{1,2}".prop_map(Value::from), inner), 0..6)
                    .prop_map(Value::Map),
            ]
        })
    }

    proptest! {
        #[test]
        fn the_short_way_writes_what_the_value_read_gives(value in any_value()) {
            let mut named = Vec::new();
            rmpv::encode::write_value(&mut named, &value).unwrap();
            alike(&named);
        }

        #[test]
        fn any_bytes_give_the_same_either_way(named in prop::collection::vec(any::<u8>(), 0..64)) {
            alike(&named);
        }
    }

    #[test]
    fn the_edges_of_every_header_and_number_are_written_alike() {
        for number in [
            0,
            127,
            128,
            255,
            256,
            65_535,
            65_536,
            u64::from(u32::MAX),
            1 << 32,
            u64::MAX,
        ] {
            for shape in [
                &[0xcc][..],
                &[0xcd],
                &[0xce],
                &[0xcf],
                &[0xd0],
                &[0xd1],
                &[0xd2],
                &[0xd3],
            ] {
                let wide = number.to_be_bytes();
                let width = 1 << ((shape[0] - 0xcc) % 4);
                alike(&[shape, &wide[8 - width..]].concat());
                let low = (!number).to_be_bytes();
                alike(&[shape, &low[8 - width..]].concat());
            }
        }
        for len in [0, 15, 16, 31, 32, 255, 256, 65_535, 65_536] {
            let mut items = Vec::new();
            rmpv::encode::write_value(&mut items, &Value::Array(vec![Value::from(200); len]))
                .unwrap();
            alike(&items);
            let mut text = Vec::new();
            rmpv::encode::write_value(&mut text, &Value::from("a".repeat(len))).unwrap();
            alike(&text);
            let entries = (0..len)
                .rev()
                .map(|n| (Value::from(n), Value::Nil))
                .collect();
            let mut map = Vec::new();
            rmpv::encode::write_value(&mut map, &Value::Map(entries)).unwrap();
            alike(&map);
        }
        for depth in [509, 510, 511, 512, 513] {
            for last in [
                &[0xc0][..],
                &[0xa1, 0x61],
                &[0xc4, 0x01, 0x00],
                &[0xd4, 0x01, 0x00],
                &[0x90],
            ] {
                alike_deep(&[&vec![0x91; depth], last].concat());
            }
        }
    }
}
