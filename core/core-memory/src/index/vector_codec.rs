//! The on-disk vector format. The leading zero is impossible as the length of a
//! legacy table name. Neither unknown versions nor truncated bodies fall back to v1.

use super::{IndexedRow, TABLE_VECTOR, VectorEntry, encode_row_key, vector_key};
use crate::stored;
use core_base::fingerprint::Id;
use core_rows::store::{Draft, Row};
use serde::{Deserialize, Serialize};

const TAG: u8 = 0;
const VERSION: u8 = 2;

/// The payload tag in version 2. Append new encodings; never reorder existing tags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VectorEncoding {
    #[default]
    F16,
    F32,
}

/// Little-endian IEEE components. Keep the payload opaque until the search knows
/// how many components it needs. In particular, reading an owner expands none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredVector {
    encoding: VectorEncoding,
    #[serde(with = "core_rows::form::bytes")]
    data: Vec<u8>,
}

impl StoredVector {
    pub fn encode(vector: &[f32], encoding: VectorEncoding) -> Self {
        let data = match encoding {
            VectorEncoding::F16 => vector
                .iter()
                .flat_map(|&v| to_half(v).to_le_bytes())
                .collect(),
            VectorEncoding::F32 => vector.iter().flat_map(|v| v.to_le_bytes()).collect(),
        };
        Self { encoding, data }
    }

    pub fn encoding(&self) -> VectorEncoding {
        self.encoding
    }

    fn width(&self) -> usize {
        match self.encoding {
            VectorEncoding::F16 => 2,
            VectorEncoding::F32 => 4,
        }
    }

    pub fn dimensions(&self) -> usize {
        self.data.len() / self.width()
    }

    pub fn prefix(&self, dims: usize) -> Vec<f32> {
        let bytes = &self.data[..dims.min(self.dimensions()) * self.width()];
        match self.encoding {
            VectorEncoding::F16 => bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| from_half(u16::from_le_bytes(b)))
                .collect(),
            VectorEncoding::F32 => bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&b| f32::from_le_bytes(b))
                .collect(),
        }
    }

    pub fn decode(&self) -> Vec<f32> {
        self.prefix(self.dimensions())
    }
}

/// Round to nearest, ties to even. Finite overflow saturates, never turning a
/// usable embedding into an infinite one. Preserve the sign, including on zero.
fn to_half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = (bits >> 23) & 0xff;
    let fraction = bits & 0x7f_ffff;
    let magnitude = match exponent {
        255 if fraction == 0 => 0x7c00,
        255 => 0x7e00 | (fraction >> 13) as u16,
        143.. => 0x7bff,
        113.. => {
            let normal = ((exponent - 112) << 23) | fraction;
            round_shift(normal, 13).min(0x7bff)
        }
        // Subnormal: restore the implicit bit and count in units of 2^-24.
        102.. => round_shift(fraction | 0x80_0000, 126 - exponent),
        _ => 0,
    };
    sign | magnitude
}

fn round_shift(value: u32, shift: u32) -> u16 {
    let odd = (value >> shift) & 1;
    ((value + ((1 << (shift - 1)) - 1) + odd) >> shift) as u16
}

fn from_half(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exponent = u32::from(bits >> 10) & 31;
    let fraction = u32::from(bits & 1023);
    let magnitude = match exponent {
        0 => (fraction as f32 * (1.0 / 16_777_216.0)).to_bits(),
        31 => 0x7f80_0000 | (fraction << 13),
        _ => ((exponent + 112) << 23) | (fraction << 13),
    };
    f32::from_bits(sign | magnitude)
}

/// In-memory view of either layout, including how to write it back on a metadata edit.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct VectorRow {
    pub of: IndexedRow,
    pub text: Id,
    pub space: Id,
    pub vector: StoredVector,
    #[serde(skip)]
    legacy: bool,
}

impl VectorRow {
    pub fn new(of: IndexedRow, text: Id, space: Id, vector: StoredVector) -> Self {
        Self {
            of,
            text,
            space,
            vector,
            legacy: false,
        }
    }

    pub fn read(row: &Row) -> Option<Self> {
        Self::parse(&row.body)
    }

    fn valid(&self) -> bool {
        self.vector.data.len().is_multiple_of(self.vector.width())
    }

    fn parse(body: &[u8]) -> Option<Self> {
        if body.first() == Some(&TAG) {
            let (TAG, VERSION, row): (u8, u8, Self) = stored::read_whole(body)? else {
                return None;
            };
            return row.valid().then_some(row);
        }
        // v1: of, Vec<f32>, text, space. Check the two variable-length parts
        // canonically, leaving the fixed-width f32 bits between them untouched.
        let (head, rest) = postcard::take_from_bytes::<(IndexedRow, usize)>(body).ok()?;
        if body[..body.len() - rest.len()] != stored::bytes(&head) {
            return None;
        }
        let (of, dims) = head;
        let (data, tail) = rest.split_at_checked(dims.checked_mul(4)?)?;
        let (text, space) = stored::read_whole(tail)?;
        let vector = StoredVector {
            encoding: VectorEncoding::F32,
            data: data.to_vec(),
        };
        Some(Self {
            of,
            text,
            space,
            vector,
            legacy: true,
        })
    }

    pub fn draft(&self) -> Draft {
        let key = vector_key(&encode_row_key(&self.of.row));
        if !self.legacy {
            return stored::draft(key, TABLE_VECTOR, self.of.place, &(TAG, VERSION, self));
        }
        let mut bytes = stored::bytes(&(&self.of, self.vector.dimensions()));
        bytes.extend_from_slice(&self.vector.data);
        bytes.extend(stored::bytes(&(self.text, self.space)));
        Draft::new(key, TABLE_VECTOR, self.of.place, bytes)
    }

    pub fn decoded(self) -> VectorEntry {
        VectorEntry {
            of: self.of,
            vector: self.vector.decode(),
            text: self.text,
            space: self.space,
        }
    }
}

/// The owner of a complete vector draft in either format, without decoding its floats.
pub fn vector_entry_owner(body: &[u8]) -> Option<IndexedRow> {
    Some(VectorRow::parse(body)?.of)
}

/// Read a complete tagged or legacy vector body.
pub fn decode_vector_entry_bytes(body: &[u8]) -> Option<VectorEntry> {
    Some(VectorRow::parse(body)?.decoded())
}

/// Read the vector of a stored row, irrespective of its encoding.
pub fn read_vector_entry(row: &Row) -> Option<VectorEntry> {
    decode_vector_entry_bytes(&row.body)
}

// Replica reads the previous space through Row::body::<VectorEntry> before
// replacing a vector. Keep that direct postcard reader working too. Writing a
// VectorEntry still produces v1; a strict round-trip never mistakes v2 for v1.
impl<'de> Deserialize<'de> for VectorEntry {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        if decoder.is_human_readable() {
            #[derive(Deserialize)]
            struct Fields {
                of: IndexedRow,
                vector: Vec<f32>,
                text: Id,
                space: Id,
            }
            let Fields {
                of,
                vector,
                text,
                space,
            } = Fields::deserialize(decoder)?;
            return Ok(Self {
                of,
                vector,
                text,
                space,
            });
        }
        decoder.deserialize_tuple(2, EntryReader)
    }
}

/// Postcard has no tuple framing. Read the first string (table name or
/// empty marker), then the rest of the corresponding layout as one tuple.
struct EntryReader;

impl<'de> serde::de::Visitor<'de> for EntryReader {
    type Value = VectorEntry;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a legacy or versioned vector entry")
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<VectorEntry, A::Error> {
        use core_rows::store::RowKey;
        use serde::de::Error;

        let invalid = || A::Error::custom("invalid vector entry");
        let table = seq.next_element::<String>()?.ok_or_else(invalid)?;
        if table.is_empty() {
            let Some((VERSION, row)) = seq.next_element::<(u8, VectorRow)>()? else {
                return Err(invalid());
            };
            return row.valid().then(|| row.decoded()).ok_or_else(invalid);
        }
        let table = core_base::register::Name::parse(&table).map_err(A::Error::custom)?;
        let (key, place, written, level, sources, vector, text, space) =
            seq.next_element()?.ok_or_else(invalid)?;
        let row = RowKey { table, key };
        let of = IndexedRow {
            row,
            place,
            written,
            level,
            sources,
        };
        Ok(VectorEntry {
            of,
            vector,
            text,
            space,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use leaf_analyzer::distance::cosine_similarity;
    use proptest::prelude::*;

    #[test]
    fn binary16_rounds_ties_to_even_clamps_finite_overflow_and_preserves_specials() {
        // Every finite binary16 value is represented exactly in f32.
        for bits in 0..=u16::MAX {
            let decoded = from_half(bits);
            if bits & 0x7fff > 0x7c00 {
                assert!(decoded.is_nan() && from_half(to_half(decoded)).is_nan());
            } else {
                assert_eq!(to_half(decoded), bits);
            }
        }
        let unit = 2.0f32.powi(-24);
        let cases = [
            (0.0, 0x0000u16),
            (-0.0, 0x8000),
            (-1.5, 0xbe00),
            (unit / 2.0, 0),
            (-unit, 0x8001),
            (1.5 * unit, 2),
            (2.0f32.powi(-14), 0x0400),
            (1.0 + 2.0f32.powi(-11), 0x3c00),
            (f32::MAX, 0x7bff),
            (-70_000.0, 0xfbff),
            (f32::INFINITY, 0x7c00),
            (f32::NEG_INFINITY, 0xfc00),
        ];
        for (value, bits) in cases {
            let vector = StoredVector::encode(&[value], VectorEncoding::F16);
            assert_eq!(vector.data, bits.to_le_bytes());
        }
        assert_eq!(from_half(0x8000).to_bits(), (-0.0f32).to_bits());
        assert_eq!(from_half(0x0001), unit);
        assert_eq!(from_half(0x7bff), 65504.0);
        assert_eq!(from_half(0xfc00), f32::NEG_INFINITY);
    }

    proptest! {
        #[test]
        fn half_cosines_track_full_precision(
            a in prop::collection::vec(-1.0f32..1.0, 32),
            b in prop::collection::vec(-1.0f32..1.0, 32),
        ) {
            let half = StoredVector::encode(&a, VectorEncoding::F16).decode();
            let error = cosine_similarity(&a, &b) - cosine_similarity(&half, &b);
            prop_assert!(error.abs() < 0.001);
        }
    }
}
