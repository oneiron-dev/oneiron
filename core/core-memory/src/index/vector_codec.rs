//! The on-disk vector format. The leading zero is impossible as the length of a
//! legacy table name. Neither unknown versions nor truncated bodies fall back to v1.

use super::{IndexedRow, TABLE_VECTOR, VectorEntry, vector_key, vector_partition_key};
use crate::stored;
use core_base::fingerprint::Id;
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Row, Want};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const TAG: u8 = 0;
const VERSION: u8 = 2;
// Only the primary key can carry a directory. Its length-delimited bytes follow
// the ordinary payload, so owner checks need not walk the attached spaces.
const MULTI_VERSION: u8 = 3;

/// The payload tag in version 2. Append new encodings; never reorder existing tags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VectorEncoding {
    #[default]
    F16,
    F32,
    /// Signed components with one symmetric scale for the whole vector.
    I8,
}

impl VectorEncoding {
    fn valid_data(&self, data: &[u8]) -> bool {
        match self {
            Self::F16 => data.len().is_multiple_of(2),
            Self::F32 => data.len().is_multiple_of(4),
            Self::I8 => {
                data.is_empty()
                    || data.first_chunk::<4>().is_some_and(|&bytes| {
                        let scale = f32::from_le_bytes(bytes);
                        scale.is_finite() && scale >= 0.0
                    })
            }
        }
    }

    fn dimensions_of(&self, data_len: usize) -> usize {
        match self {
            Self::F16 => data_len / 2,
            Self::F32 => data_len / 4,
            Self::I8 => data_len.saturating_sub(4),
        }
    }

    /// Bytes needed to score a non-empty prefix, including any scale.
    fn bytes_for(self, dims: usize) -> usize {
        match self {
            Self::F16 => dims.saturating_mul(2),
            Self::F32 => dims.saturating_mul(4),
            Self::I8 => dims.saturating_add(4),
        }
    }
}

/// Packed components. Keep the payload opaque until the search knows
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
            VectorEncoding::I8 => quantize_i8(vector),
        };
        Self { encoding, data }
    }

    pub fn encoding(&self) -> VectorEncoding {
        self.encoding
    }

    pub(super) fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn dimensions(&self) -> usize {
        self.encoding.dimensions_of(self.data.len())
    }

    pub fn prefix(&self, dims: usize) -> Vec<f32> {
        let dims = dims.min(self.dimensions());
        match self.encoding {
            VectorEncoding::F16 => self.data.as_chunks::<2>().0[..dims]
                .iter()
                .map(|&b| from_half(u16::from_le_bytes(b)))
                .collect(),
            VectorEncoding::F32 => self.data.as_chunks::<4>().0[..dims]
                .iter()
                .map(|&b| f32::from_le_bytes(b))
                .collect(),
            VectorEncoding::I8 => {
                let Some((&bytes, values)) = self.data.split_first_chunk::<4>() else {
                    return Vec::new();
                };
                let scale = f32::from_le_bytes(bytes);
                values[..dims]
                    .iter()
                    .map(|&b| f32::from(b as i8) * scale)
                    .collect()
            }
        }
    }

    pub fn decode(&self) -> Vec<f32> {
        self.prefix(self.dimensions())
    }
}

fn quantize_i8(vector: &[f32]) -> Vec<u8> {
    if vector.is_empty() {
        return Vec::new();
    }
    let max_abs = vector.iter().fold(
        0.0f32,
        |m, &v| {
            if v.is_finite() { m.max(v.abs()) } else { m }
        },
    );
    let scale = max_abs / 127.0;
    let mut data = Vec::with_capacity(4 + vector.len());
    data.extend_from_slice(&scale.to_le_bytes());
    data.extend(vector.iter().map(|&v| {
        if scale == 0.0 || !v.is_finite() {
            0
        } else {
            (v / scale).round().clamp(-127.0, 127.0) as i8 as u8
        }
    }));
    data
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

/// Precomputed query vector and L2 norm for zero-allocation cosine scoring directly over packed vector bytes.
#[derive(Clone, Copy)]
pub(super) struct PreparedQuery<'a> {
    query: &'a [f32],
    norm: f64,
}

impl<'a> PreparedQuery<'a> {
    pub(super) fn new(query: &'a [f32]) -> Self {
        let mut norm_sq = 0.0f64;
        for &q in query {
            let q = f64::from(q);
            norm_sq += q * q;
        }
        Self {
            query,
            norm: norm_sq.sqrt(),
        }
    }

    /// Cosine similarity between `self.query` and the first `self.query.len()` components encoded in `data`.
    pub(super) fn cosine_bytes(&self, encoding: VectorEncoding, data: &[u8]) -> f32 {
        let dims = self.query.len();
        if dims == 0 || !self.norm.is_finite() || self.norm == 0.0 {
            return 0.0;
        }
        let Some(bytes) = data.get(..encoding.bytes_for(dims)) else {
            return 0.0;
        };
        let (dot, norm_b_sq) = match encoding {
            VectorEncoding::F16 => dot_norm(self.query, bytes.as_chunks::<2>().0, |b| {
                f64::from(from_half(u16::from_le_bytes(b)))
            }),
            VectorEncoding::F32 => dot_norm(self.query, bytes.as_chunks::<4>().0, |b| {
                f64::from(f32::from_le_bytes(b))
            }),
            VectorEncoding::I8 => {
                let Some((&scale, values)) = bytes.split_first_chunk::<4>() else {
                    return 0.0;
                };
                let scale = f32::from_le_bytes(scale);
                if !scale.is_finite() || scale <= 0.0 {
                    return 0.0;
                }
                // A positive scale cancels between the dot product and the norm.
                dot_norm_i8(self.query, values)
            }
        };
        finish_cosine(dot, self.norm, norm_b_sq)
    }

    /// Exact-length cosine similarity directly over packed bytes (`0.0` on dimension mismatch).
    pub(super) fn cosine_exact(&self, encoding: VectorEncoding, data: &[u8]) -> f32 {
        if data.len() != encoding.bytes_for(self.query.len()) {
            return 0.0;
        }
        self.cosine_bytes(encoding, data)
    }

    /// Exact-length cosine similarity over a decoded `f32` slice using the identical reduction order.
    pub(super) fn cosine_f32(&self, other: &[f32]) -> f32 {
        if self.query.is_empty()
            || self.query.len() != other.len()
            || !self.norm.is_finite()
            || self.norm == 0.0
        {
            return 0.0;
        }
        let (dot, norm_b_sq) = dot_norm(self.query, other, f64::from);
        finish_cosine(dot, self.norm, norm_b_sq)
    }
}

#[inline]
fn finish_cosine(dot: f64, norm_a: f64, norm_b_sq: f64) -> f32 {
    let denom = norm_a * norm_b_sq.sqrt();
    if !dot.is_finite() || !denom.is_finite() || denom == 0.0 {
        return 0.0;
    }
    ((dot / denom) as f32).clamp(-1.0, 1.0)
}

#[inline]
fn dot_norm_i8(query: &[f32], bytes: &[u8]) -> (f64, f64) {
    dot_norm(query, bytes, |b| f64::from(b as i8))
}

/// Use the same four independent accumulators for packed and decoded components.
#[inline]
fn dot_norm<T: Copy>(query: &[f32], other: &[T], value: impl Fn(T) -> f64) -> (f64, f64) {
    let (mut d0, mut d1, mut d2, mut d3) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut n0, mut n1, mut n2, mut n3) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let q_quads = query.chunks_exact(4);
    let o_quads = other.chunks_exact(4);
    let q_rem = q_quads.remainder();
    let o_rem = o_quads.remainder();
    for (q, o) in q_quads.zip(o_quads) {
        let v0 = value(o[0]);
        let v1 = value(o[1]);
        let v2 = value(o[2]);
        let v3 = value(o[3]);
        d0 += f64::from(q[0]) * v0;
        d1 += f64::from(q[1]) * v1;
        d2 += f64::from(q[2]) * v2;
        d3 += f64::from(q[3]) * v3;
        n0 += v0 * v0;
        n1 += v1 * v1;
        n2 += v2 * v2;
        n3 += v3 * v3;
    }
    for (&q, &o) in q_rem.iter().zip(o_rem.iter()) {
        let v = value(o);
        d0 += f64::from(q) * v;
        n0 += v * v;
    }
    ((d0 + d1) + (d2 + d3), (n0 + n1) + (n2 + n3))
}

/// Zero-copy borrowed view of a stored vector row body. Validates the variable-length
/// header fields canonically without copying or re-serializing the raw component payload bytes.
pub(super) struct VectorRowRef<'a> {
    pub of: IndexedRow,
    pub text: Id,
    pub space: Id,
    pub encoding: VectorEncoding,
    pub data: &'a [u8],
    directory: Option<&'a [u8]>,
    legacy: bool,
}

impl<'a> VectorRowRef<'a> {
    pub(super) fn has_directory(body: &[u8]) -> bool {
        body.starts_with(&[TAG, MULTI_VERSION])
    }

    pub(super) fn parse(body: &'a [u8]) -> Option<Self> {
        if body.first() == Some(&TAG) {
            // v2 wire layout: (TAG, VERSION, of, text, space, encoding, varint(data.len()), data[..]).
            // Validate only the header canonically and verify the trailing payload byte length directly.
            let (head, rest) =
                postcard::take_from_bytes::<(u8, u8, IndexedRow, Id, Id, VectorEncoding, usize)>(
                    body,
                )
                .ok()?;
            let (data, tail) = rest.split_at_checked(head.6)?;
            let directory = match head.1 {
                VERSION if tail.is_empty() => None,
                MULTI_VERSION => {
                    let (len, bytes) = postcard::take_from_bytes::<usize>(tail).ok()?;
                    if len == 0
                        || len != bytes.len()
                        || tail[..tail.len() - len] != stored::bytes(&len)
                    {
                        return None;
                    }
                    Some(bytes)
                }
                _ => return None,
            };
            if !head.5.valid_data(data) {
                return None;
            }
            if body[..body.len() - rest.len()] != stored::bytes(&head) {
                return None;
            }
            let (_, _, of, text, space, encoding, _) = head;
            return Some(Self {
                of,
                text,
                space,
                encoding,
                data,
                directory,
                legacy: false,
            });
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
        Some(Self {
            of,
            text,
            space,
            encoding: VectorEncoding::F32,
            data,
            directory: None,
            legacy: true,
        })
    }

    pub(super) fn dimensions(&self) -> usize {
        self.encoding.dimensions_of(self.data.len())
    }

    pub(super) fn extras(&self) -> Option<BTreeMap<Id, Place>> {
        let Some(bytes) = self.directory else {
            return Some(BTreeMap::new());
        };
        let entries: BTreeMap<Id, Place> = stored::read_whole(bytes)?;
        (!entries.is_empty() && !entries.contains_key(&self.space)).then_some(entries)
    }

    pub(super) fn to_owned_row(self) -> Option<VectorRow> {
        Some(VectorRow {
            extras: self.extras()?,
            of: self.of,
            text: self.text,
            space: self.space,
            vector: StoredVector {
                encoding: self.encoding,
                data: self.data.to_vec(),
            },
            legacy: self.legacy,
        })
    }
}

/// In-memory view of either layout, including how to write it back on a metadata edit.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct VectorRow {
    pub of: IndexedRow,
    pub text: Id,
    pub space: Id,
    pub vector: StoredVector,
    #[serde(skip)]
    pub extras: BTreeMap<Id, Place>,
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
            extras: BTreeMap::new(),
            legacy: false,
        }
    }

    pub fn read(row: &Row) -> Option<Self> {
        Self::parse(&row.body)
    }

    fn valid(&self) -> bool {
        self.vector.encoding.valid_data(&self.vector.data)
    }

    fn parse(body: &[u8]) -> Option<Self> {
        VectorRowRef::parse(body)?.to_owned_row()
    }

    pub fn partitions(&self) -> impl Iterator<Item = (Id, Place)> + '_ {
        std::iter::once((self.space, self.of.place))
            .chain(self.extras.iter().map(|(&space, &place)| (space, place)))
    }

    /// Search copies never carry a directory, even when the primary does.
    pub fn partition(&self, encoded: &[u8]) -> Draft {
        let key = vector_partition_key(&self.space, &self.of.place, encoded);
        if !self.legacy {
            return stored::draft(key, TABLE_VECTOR, self.of.place, &(TAG, VERSION, self));
        }
        let mut bytes = stored::bytes(&(&self.of, self.vector.dimensions()));
        bytes.extend_from_slice(&self.vector.data);
        bytes.extend(stored::bytes(&(self.text, self.space)));
        Draft::new(key, TABLE_VECTOR, self.of.place, bytes)
    }

    pub fn primary(&self, encoded: &[u8]) -> Draft {
        let key = vector_key(encoded);
        if self.extras.is_empty() {
            return Draft {
                key,
                ..self.partition(encoded)
            };
        }
        let directory = stored::bytes(&self.extras);
        let body = (TAG, MULTI_VERSION, self, directory.as_slice());
        stored::draft(key, TABLE_VECTOR, self.of.place, &body)
    }

    pub fn write_primary(&self, encoded: &[u8], batch: &mut Batch) {
        let partition = self.partition(encoded);
        let primary = if self.extras.is_empty() {
            Draft {
                key: vector_key(encoded),
                ..partition.clone()
            }
        } else {
            self.primary(encoded)
        };
        batch.wants.push(Want::Put(primary));
        batch.wants.push(Want::Put(partition));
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

/// The owner of a complete vector draft in either format, without copying or decoding its floats.
pub fn vector_entry_owner(body: &[u8]) -> Option<IndexedRow> {
    Some(VectorRowRef::parse(body)?.of)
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
        decoder.deserialize_tuple(3, EntryReader)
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
            let (version, row) = seq.next_element::<(u8, VectorRow)>()?.ok_or_else(invalid)?;
            match version {
                VERSION => (),
                MULTI_VERSION => {
                    let bytes = seq.next_element::<&[u8]>()?.ok_or_else(invalid)?;
                    if bytes.is_empty() {
                        return Err(invalid());
                    }
                }
                _ => return Err(invalid()),
            }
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
    use super::{PreparedQuery, StoredVector, VectorEncoding, from_half, to_half};
    use leaf_analyzer::distance::cosine_similarity;
    use proptest::{prop_assert, prop_assert_eq, proptest};
    use proptest::prelude::prop;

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

    #[test]
    fn vector_i8_batch_codec_round_trip_size_and_prefix_cosines() {
        let encoding = VectorEncoding::I8;
        let vector: Vec<_> = (-10..9).map(|i| i as f32 / 7.0).collect();
        let scale = vector[0].abs() / 127.0;
        let stored = StoredVector::encode(&vector, encoding);
        let half = StoredVector::encode(&vector, VectorEncoding::F16);
        assert_eq!(&stored.data()[..4], &scale.to_le_bytes());
        assert_eq!((stored.data().len() - 4) * 2, half.data().len());
        assert_eq!(stored.dimensions(), vector.len());
        let decoded = stored.decode();
        for (original, value) in vector.iter().zip(&decoded) {
            assert!((original - value).abs() <= scale);
        }

        let query: Vec<_> = vector.iter().rev().copied().collect();
        for dims in 1..=query.len() {
            let prepared = PreparedQuery::new(&query[..dims]);
            let expected = cosine_similarity(&query[..dims], &decoded[..dims]);
            assert_eq!(stored.prefix(dims), decoded[..dims]);
            let prefix = prepared.cosine_bytes(encoding, stored.data());
            assert!((prefix - expected).abs() < 1e-5);
            let exact = prepared.cosine_exact(encoding, &stored.data()[..4 + dims]);
            assert!((exact - expected).abs() < 1e-5);
            if dims < query.len() {
                assert_eq!(prepared.cosine_exact(encoding, stored.data()), 0.0);
            }
        }
    }

    #[test]
    fn vector_i8_batch_codec_empty_zero_and_nonfinite_components() {
        let encoding = VectorEncoding::I8;
        for vector in [vec![], vec![0.0; 16]] {
            let stored = StoredVector::encode(&vector, encoding);
            assert_eq!(stored.dimensions(), vector.len());
            assert_eq!(stored.data().is_empty(), vector.is_empty());
            assert_eq!(stored.decode(), vector);
            let query = vec![1.0; vector.len()];
            let prepared = PreparedQuery::new(&query);
            assert_eq!(prepared.cosine_exact(encoding, stored.data()), 0.0);
        }
        let values = [127.0, -2.5, 2.5, f32::NAN, f32::INFINITY];
        let stored = StoredVector::encode(&values, encoding);
        assert_eq!(stored.decode(), [127.0, -3.0, 3.0, 0.0, 0.0]);
    }

    proptest! {
        #[test]
        fn packed_prefix_scores_use_only_the_requested_components(
            pairs in prop::collection::vec((-1.0f32..1.0, -1.0f32..1.0), 1..65),
        ) {
            let (query, mut values): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
            let prepared = PreparedQuery::new(&query);
            values.push(f32::NAN);
            for encoding in [VectorEncoding::F16, VectorEncoding::F32] {
                let stored = StoredVector::encode(&values, encoding);
                let prefix = stored.prefix(query.len());
                let score = prepared.cosine_bytes(encoding, stored.data());
                prop_assert_eq!(score, prepared.cosine_f32(&prefix));
                prop_assert!((score - cosine_similarity(&query, &prefix)).abs() < 1e-6);
                prop_assert_eq!(prepared.cosine_exact(encoding, stored.data()), 0.0);
            }
        }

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
