//! Gate-written optional word band on Memory's lineage for approved plain-row text.
//!
//! Stored as a separate tagged trailing extension after the 4-field positional lineage bytes
//! `(written_from, sources, sealed, kept_levels)`. Old 3-field `(written_from, sources, sealed)`
//! and 4-field `(written_from, sources, sealed, kept_levels)` positional bodies decode cleanly;
//! any truncated, unknown-tag, or trailing malformed extension bytes fail decode cleanly
//! (`Held::Unreadable`), never looking absent.

use crate::keys::{
    document_key_parts, entity_of_document_key, entity_of_document_row, row_of_lineage_key,
};
use crate::lineage::{Held, Lineage, SealCause, SourceMark, lineage_held, lineage_key};
use crate::marks::{Mark, mark_key};
use crate::shapes::{
    DocumentEdit, KIND_DELETE_MARK, KIND_LINEAGE, KIND_REDACTION_MARK, MEMORY, TABLE_CLAIM,
    TABLE_DOCUMENT, TABLE_EDGE, TABLE_LINEAGE, TABLE_RECORD, content_body_level, entity_key,
    is_content_table, is_taken_by_key,
};
use crate::stored::Body;
use crate::{EntityId, TABLE_ENTITY, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::conversation::{
    ConversationBody, MessageBody, SessionBody, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION,
    TABLE_TURN, TurnBody,
};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Draft, Row, RowKey, Stamp, View, Want};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// The fingerprint purpose binding a Gate-written word band to its owning plain row.
pub const PURPOSE_WORD_BAND: Purpose = Purpose::new("memory.word_band");

/// Explicit versioned tag separating the 4-field positional lineage from the word-band extension.
const WORD_BAND_TAG: &[u8] = b"MWB1";

/// Gate-written band bound to one exact plain row key, revision, and stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WordBand {
    pub band: u8,
    pub key_hash: Id,
    pub version: Id,
    pub stamp: Stamp,
    pub binding: Id,
    pub ext_check: Id,
}

/// Explicit decode result for a `KIND_LINEAGE` row body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DecodedLineage {
    Plain(Lineage),
    WithWordBand(Lineage, WordBand),
    MalformedExtension,
    MalformedBase,
}

/// How a plain row's Gate-written word band stands against the owning row and its effective inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlainBand {
    /// A verified Gate word band (or stricter live/redacted band on the row).
    Stamped(u8),
    /// No valid Gate word band applies to this row revision; falls back to `level::UNSTAMPED`.
    Unstamped,
    /// Proof failed (malformed lineage/extension/mark, tampered binding, erased/dropped/unknown source).
    Unproved,
}

/// Normalized mark state for a row key, failing closed on malformed mark rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkState {
    None,
    ManualDelete,
    Redacted,
    Unproved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceFloor {
    Absent,
    Floor(u8),
    Redacted,
    Unproved,
}

/// True when `band` is in the stored sensitivity-band domain.
pub fn is_valid_band(band: u8) -> bool {
    matches!(
        band,
        level::PUBLIC | level::PRIVATE | level::SENSITIVE | level::RESTRICTED | level::SEALED
    )
}

fn row_key_hash(key: &RowKey) -> Id {
    Id::of(
        PURPOSE_WORD_BAND,
        &[b"key", key.table.as_str().as_bytes(), &key.key],
    )
}

fn compute_ext_check(
    prefix_bytes: &[u8],
    band: u8,
    key_hash: Id,
    version: Id,
    stamp: Stamp,
    binding: Id,
) -> Id {
    let payload = postcard::to_allocvec(&(band, key_hash, version, stamp, binding))
        .expect("word band payload encodes");
    Id::of(
        PURPOSE_WORD_BAND,
        &[b"ext", WORD_BAND_TAG, prefix_bytes, &payload],
    )
}

/// Encodes `lineage` with the tagged `WordBand` extension after all 4 positional fields.
pub(crate) fn encode_lineage_with_word_band(lineage: &Lineage, wb: &WordBand) -> Vec<u8> {
    let mut out = postcard::to_allocvec(&(
        &lineage.written_from,
        &lineage.sources,
        &lineage.sealed,
        &lineage.kept_levels,
    ))
    .expect("lineage encodes");
    let checked = WordBand {
        ext_check: compute_ext_check(&out, wb.band, wb.key_hash, wb.version, wb.stamp, wb.binding),
        ..*wb
    };
    out.extend_from_slice(WORD_BAND_TAG);
    out.extend_from_slice(&postcard::to_allocvec(&checked).expect("word band encodes"));
    out
}

struct MatchSlice<'a> {
    expected: &'a [u8],
    pos: usize,
}

impl postcard::ser_flavors::Flavor for MatchSlice<'_> {
    type Output = bool;

    #[inline]
    fn try_extend(&mut self, data: &[u8]) -> postcard::Result<()> {
        let end = self
            .pos
            .checked_add(data.len())
            .ok_or(postcard::Error::SerializeBufferFull)?;
        if self.expected.get(self.pos..end) != Some(data) {
            return Err(postcard::Error::SerializeBufferFull);
        }
        self.pos = end;
        Ok(())
    }

    #[inline]
    fn try_push(&mut self, data: u8) -> postcard::Result<()> {
        if self.expected.get(self.pos) != Some(&data) {
            return Err(postcard::Error::SerializeBufferFull);
        }
        self.pos += 1;
        Ok(())
    }

    #[inline]
    fn finalize(self) -> postcard::Result<bool> {
        Ok(self.pos == self.expected.len())
    }
}

fn matches_canonical<T: Serialize>(value: &T, expected: &[u8]) -> bool {
    postcard::serialize_with_flavor(value, MatchSlice { expected, pos: 0 }) == Ok(true)
}

struct RawBytes<'a>(&'a [u8]);

impl Serialize for RawBytes<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(self.0)
    }
}

struct RawRowKeySer<'a>(&'a RowKey);

impl Serialize for RawRowKeySer<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("RowKey", 2)?;
        s.serialize_field("table", self.0.table.as_str())?;
        s.serialize_field("key", &RawBytes(&self.0.key))?;
        s.end()
    }
}

struct RawKeySetSer<'a>(&'a BTreeSet<RowKey>);

impl Serialize for RawKeySetSer<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(RawRowKeySer))
    }
}

struct RawMapSer<'a, V>(&'a BTreeMap<RowKey, V>);

impl<V: Serialize> Serialize for RawMapSer<'_, V> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(k, v)| (RawRowKeySer(k), v)))
    }
}

fn parse_table_name(s: &str) -> Result<Name, core_base::register::NotAName> {
    Ok(match s {
        "memory.record" => TABLE_RECORD,
        "memory.entity" => TABLE_ENTITY,
        "memory.claim" => TABLE_CLAIM,
        "memory.edge" => TABLE_EDGE,
        "memory.document" => TABLE_DOCUMENT,
        "memory.conversation" => TABLE_CONVERSATION,
        "memory.session" => TABLE_SESSION,
        "memory.turn" => TABLE_TURN,
        "memory.message" => TABLE_MESSAGE,
        _ => Name::parse(s)?,
    })
}

struct RawRowKeyDe(RowKey);

impl<'de> Deserialize<'de> for RawRowKeyDe {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Parts<'a> {
            #[serde(borrow)]
            table: &'a str,
            #[serde(with = "core_rows::form::bytes")]
            key: Vec<u8>,
        }
        let parts = Parts::deserialize(deserializer)?;
        let table = parse_table_name(parts.table).map_err(serde::de::Error::custom)?;
        Ok(RawRowKeyDe(RowKey {
            table,
            key: parts.key,
        }))
    }
}

struct KeySetDe(BTreeSet<RowKey>);

impl<'de> Deserialize<'de> for KeySetDe {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = KeySetDe;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a set of row keys")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut set = BTreeSet::new();
                while let Some(RawRowKeyDe(k)) = seq.next_element()? {
                    set.insert(k);
                }
                Ok(KeySetDe(set))
            }
        }
        deserializer.deserialize_seq(V)
    }
}

struct RowMapDe<Val>(BTreeMap<RowKey, Val>);

impl<'de, Val: Deserialize<'de>> Deserialize<'de> for RowMapDe<Val> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V<Val>(std::marker::PhantomData<Val>);
        impl<'de, Val: Deserialize<'de>> serde::de::Visitor<'de> for V<Val> {
            type Value = RowMapDe<Val>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a map keyed by row keys")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut out = BTreeMap::new();
                while let Some((RawRowKeyDe(k), v)) = map.next_entry()? {
                    out.insert(k, v);
                }
                Ok(RowMapDe(out))
            }
        }
        deserializer.deserialize_map(V(std::marker::PhantomData))
    }
}

/// Explicitly decodes old 3-field, old 4-field, or new tagged-extension `KIND_LINEAGE` bytes.
pub(crate) fn decode_lineage_raw(bytes: &[u8]) -> DecodedLineage {
    let Ok((KeySetDe(written_from), rest)) = postcard::take_from_bytes::<KeySetDe>(bytes) else {
        return DecodedLineage::MalformedBase;
    };
    let Ok((RowMapDe(sources), rest)) = postcard::take_from_bytes::<RowMapDe<SourceMark>>(rest)
    else {
        return DecodedLineage::MalformedBase;
    };
    let Ok((sealed, rest)) = postcard::take_from_bytes::<Option<SealCause>>(rest) else {
        return DecodedLineage::MalformedBase;
    };
    if rest.is_empty() {
        return if matches_canonical(
            &(RawKeySetSer(&written_from), RawMapSer(&sources), &sealed),
            bytes,
        ) {
            DecodedLineage::Plain(Lineage {
                written_from,
                sources,
                sealed,
                kept_levels: BTreeMap::new(),
            })
        } else {
            DecodedLineage::MalformedBase
        };
    }
    decode_with_kept_or_extension(bytes, written_from, sources, sealed, rest)
}

fn decode_with_kept_or_extension(
    bytes: &[u8],
    written_from: BTreeSet<RowKey>,
    sources: BTreeMap<RowKey, SourceMark>,
    sealed: Option<SealCause>,
    rest: &[u8],
) -> DecodedLineage {
    let Ok((RowMapDe(kept_levels), after_kept)) = postcard::take_from_bytes::<RowMapDe<u8>>(rest)
    else {
        return DecodedLineage::MalformedExtension;
    };
    let prefix_len = bytes.len() - after_kept.len();
    if !matches_canonical(
        &(
            RawKeySetSer(&written_from),
            RawMapSer(&sources),
            &sealed,
            RawMapSer(&kept_levels),
        ),
        &bytes[..prefix_len],
    ) {
        return DecodedLineage::MalformedExtension;
    }
    let lineage = Lineage {
        written_from,
        sources,
        sealed,
        kept_levels,
    };
    if after_kept.is_empty() {
        return DecodedLineage::Plain(lineage);
    }
    let Some(ext_bytes) = after_kept.strip_prefix(WORD_BAND_TAG) else {
        return DecodedLineage::MalformedExtension;
    };
    let Ok((wb, tail)) = postcard::take_from_bytes::<WordBand>(ext_bytes) else {
        return DecodedLineage::MalformedExtension;
    };
    if !tail.is_empty()
        || !matches_canonical(&wb, ext_bytes)
        || !is_valid_band(wb.band)
        || wb.ext_check
            != compute_ext_check(
                &bytes[..prefix_len],
                wb.band,
                wb.key_hash,
                wb.version,
                wb.stamp,
                wb.binding,
            )
    {
        return DecodedLineage::MalformedExtension;
    }
    DecodedLineage::WithWordBand(lineage, wb)
}

const LINEAGE_CACHE_SETS: usize = 4096;
const LINEAGE_CACHE_MAX_ENTRY_BYTES: usize = 4096;
const LINEAGE_CACHE_MAX_TOTAL_BYTES: usize = 4 << 20;

struct CachedLineage {
    hash: u64,
    bytes: Vec<u8>,
    lineage: Rc<Lineage>,
    word_band: Option<WordBand>,
}

#[derive(Default)]
struct LineageCache {
    sets: Vec<[Option<CachedLineage>; 2]>,
    total_bytes: usize,
}

#[inline]
fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64 ^ (bytes.len() as u64);
    let mut chunks = bytes.chunks_exact(8);
    for chunk in chunks.by_ref() {
        let word = u64::from_ne_bytes(chunk.try_into().unwrap());
        h = (h ^ word).wrapping_mul(0x9e3779b97f4a7c15);
    }
    for &b in chunks.remainder() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    h ^ (h >> 33)
}

impl LineageCache {
    fn get(&mut self, hash: u64, bytes: &[u8]) -> Option<(Rc<Lineage>, Option<WordBand>)> {
        if self.sets.is_empty() {
            return None;
        }
        let set = &mut self.sets[(hash as usize) & (LINEAGE_CACHE_SETS - 1)];
        if let Some(entry) = &set[0]
            && entry.hash == hash
            && entry.bytes.as_slice() == bytes
        {
            return Some((Rc::clone(&entry.lineage), entry.word_band));
        }
        if let Some(entry) = &set[1]
            && entry.hash == hash
            && entry.bytes.as_slice() == bytes
        {
            let hit = (Rc::clone(&entry.lineage), entry.word_band);
            set.swap(0, 1);
            return Some(hit);
        }
        None
    }

    fn insert(
        &mut self,
        hash: u64,
        bytes: &[u8],
        lineage: Rc<Lineage>,
        word_band: Option<WordBand>,
    ) {
        if self.sets.is_empty() {
            self.sets = (0..LINEAGE_CACHE_SETS).map(|_| [None, None]).collect();
        } else if self.total_bytes + bytes.len() > LINEAGE_CACHE_MAX_TOTAL_BYTES {
            for set in &mut self.sets {
                set[0] = None;
                set[1] = None;
            }
            self.total_bytes = 0;
        }
        let set = &mut self.sets[(hash as usize) & (LINEAGE_CACHE_SETS - 1)];
        if let Some(evicted) = set[1].take() {
            self.total_bytes -= evicted.bytes.len();
        }
        set[1] = set[0].take();
        self.total_bytes += bytes.len();
        set[0] = Some(CachedLineage {
            hash,
            bytes: bytes.to_vec(),
            lineage,
            word_band,
        });
    }
}

// Checking derived rows re-decodes identical lineage bytes across readers,
// floor walks, and proof collection. Reuse only the pure decode of identical
// bytes, never resolved sources, live bands, or a reader's decision.
thread_local! {
    static RECENT: std::cell::RefCell<LineageCache> =
        const { std::cell::RefCell::new(LineageCache { sets: Vec::new(), total_bytes: 0 }) };
}

fn decode_lineage_rc(bytes: &[u8]) -> Option<(Rc<Lineage>, Option<WordBand>)> {
    let cacheable = bytes.len() <= LINEAGE_CACHE_MAX_ENTRY_BYTES;
    let hash = if cacheable { hash_bytes(bytes) } else { 0 };
    if cacheable && let Some(hit) = RECENT.with_borrow_mut(|cache| cache.get(hash, bytes)) {
        return Some(hit);
    }
    let (lineage, word_band) = match decode_lineage_raw(bytes) {
        DecodedLineage::Plain(lineage) => (Rc::new(lineage), None),
        DecodedLineage::WithWordBand(lineage, wb) => (Rc::new(lineage), Some(wb)),
        DecodedLineage::MalformedExtension | DecodedLineage::MalformedBase => return None,
    };
    if cacheable {
        RECENT.with_borrow_mut(|cache| {
            cache.insert(hash, bytes, Rc::clone(&lineage), word_band);
        });
    }
    Some((lineage, word_band))
}

/// Strict decode of a `KIND_LINEAGE` row body into its base `Lineage` and optional `WordBand`.
pub(crate) fn decode_lineage(bytes: &[u8]) -> Option<(Lineage, Option<WordBand>)> {
    decode_lineage_rc(bytes).map(|(lineage, wb)| ((*lineage).clone(), wb))
}

/// True when a caller-supplied lineage draft carries a word-band extension or malformed tail.
pub(crate) fn has_caller_word_band(bytes: &[u8]) -> bool {
    matches!(
        decode_lineage_raw(bytes),
        DecodedLineage::WithWordBand(_, _) | DecodedLineage::MalformedExtension
    )
}

fn compute_binding(key: &RowKey, row: &Row, lineage: &Lineage, band: u8) -> Id {
    let version = row.version().to_stored();
    let place = postcard::to_allocvec(&row.place).expect("place encodes");
    let stamp = postcard::to_allocvec(&row.stamp).expect("stamp encodes");
    let readers = postcard::to_allocvec(&row.readers).expect("readers encode");
    let lineage_bytes = postcard::to_allocvec(&(
        &lineage.written_from,
        &lineage.sources,
        &lineage.sealed,
        &lineage.kept_levels,
    ))
    .expect("lineage encodes");
    Id::of(
        PURPOSE_WORD_BAND,
        &[
            key.table.as_str().as_bytes(),
            &key.key,
            row.kind.as_str().as_bytes(),
            &place,
            &stamp,
            &row.body,
            &readers,
            &version,
            &lineage_bytes,
            &[band],
        ],
    )
}

fn claims_same_row(wb: &WordBand, key: &RowKey, row: &Row, lineage_row: &Row) -> bool {
    lineage_row.kind == KIND_LINEAGE
        && lineage_row.place == row.place
        && lineage_row.stamp == row.stamp
        && wb.key_hash == row_key_hash(key)
        && wb.stamp == row.stamp
        && wb.version == row.version()
}

fn matches_row(
    wb: &WordBand,
    key: &RowKey,
    row: &Row,
    lineage: &Lineage,
    lineage_row: &Row,
) -> bool {
    claims_same_row(wb, key, row, lineage_row)
        && is_valid_band(wb.band)
        && wb.binding == compute_binding(key, row, lineage, wb.band)
}

fn draft_match_state(
    wb: &WordBand,
    key: &RowKey,
    row_draft: &Draft,
    lineage: &Lineage,
    lineage_draft: &Draft,
    cx_at: Moment,
) -> Option<bool> {
    if lineage_draft.kind != KIND_LINEAGE
        || lineage_draft.place != row_draft.place
        || wb.stamp.when != cx_at
        || wb.key_hash != row_key_hash(key)
    {
        return Some(false);
    }
    let (_, stamped) = row_draft.clone().stamped(&wb.stamp);
    if wb.version != stamped.version() {
        return Some(false);
    }
    if !is_valid_band(wb.band) || wb.binding != compute_binding(key, &stamped, lineage, wb.band) {
        return None;
    }
    Some(true)
}

/// Strict mark state for `key` on `view` (malformed mark rows fail closed as `Unproved`).
pub fn mark_state(view: &dyn View, key: &RowKey) -> MarkState {
    let Some(mark_row) = view.get(&mark_key(key)) else {
        return MarkState::None;
    };
    match mark_row.body::<Mark>() {
        Some(Mark::Erased { .. }) => MarkState::Unproved,
        Some(Mark::Deleted {
            by_retention: true, ..
        }) => MarkState::Unproved,
        Some(Mark::Deleted {
            by_retention: false,
            ..
        }) if mark_row.kind == KIND_DELETE_MARK => MarkState::ManualDelete,
        Some(Mark::Redacted { .. }) if mark_row.kind == KIND_REDACTION_MARK => MarkState::Redacted,
        _ => MarkState::Unproved,
    }
}

/// Strict document-owner resolution verifying `DocumentEdit.entity` matches the key.
pub fn checked_document_entity(key: &RowKey, row: &Row) -> Option<EntityId> {
    let entity = entity_of_document_row(key, row)?;
    if document_key_parts(key).is_some() {
        let edit = row.body::<DocumentEdit>()?;
        if edit.entity != entity {
            return None;
        }
    }
    Some(entity)
}

/// Strict band decode of a Memory content row or conversation kept row; `None` if malformed.
pub fn strict_content_level(view: &dyn View, key: &RowKey, row: &Row) -> Option<u8> {
    let level = match key.table.as_str() {
        "memory.entity" | "memory.record" | "memory.claim" | "memory.edge" => {
            content_body_level(&key.table, &row.body)
        }
        "memory.document" => {
            let entity = view.get(&entity_key(checked_document_entity(key, row)?))?;
            content_body_level(&TABLE_ENTITY, &entity.body)
        }
        _ => decode_kept_level(&key.table, &row.body),
    };
    level.filter(|&b| is_valid_band(b))
}

/// Strict decode of a conversation kept-table row body; `None` for other tables or malformed bytes.
pub fn decode_kept_level(table: &Name, body: &[u8]) -> Option<u8> {
    use core_rows::form::decode;
    let level = if *table == TABLE_CONVERSATION {
        decode::<ConversationBody>(body).ok().map(|b| b.level)
    } else if *table == TABLE_SESSION {
        decode::<SessionBody>(body).ok().map(|b| b.level)
    } else if *table == TABLE_TURN {
        decode::<TurnBody>(body).ok().map(|b| b.level)
    } else if *table == TABLE_MESSAGE {
        decode::<MessageBody>(body).ok().map(|b| b.level)
    } else {
        None
    };
    level.filter(|&b| is_valid_band(b))
}

/// Effective plain-row band when a reader restriction must never drop below `UNSTAMPED`.
/// Returns `None` when the row is unproved.
pub(crate) fn plain_own_band(view: &dyn View, key: &RowKey, row: &Row) -> Option<u8> {
    match plain_band_of(view, key, row) {
        PlainBand::Stamped(band) => Some(level::UNSTAMPED.max(band)),
        PlainBand::Unstamped => Some(level::UNSTAMPED),
        PlainBand::Unproved => None,
    }
}

/// Converts a [`PlainBand`] into the source capture band (`None` for unproved).
pub(crate) fn plain_band_level(band: PlainBand) -> Option<u8> {
    match band {
        PlainBand::Stamped(b) => Some(b),
        PlainBand::Unstamped => Some(level::UNSTAMPED),
        PlainBand::Unproved => None,
    }
}

enum SourceMemo {
    Small {
        entries: [Option<(RowKey, SourceFloor)>; 4],
        len: usize,
    },
    Large(HashMap<RowKey, SourceFloor>),
}

impl Default for SourceMemo {
    fn default() -> Self {
        Self::Small {
            entries: [None, None, None, None],
            len: 0,
        }
    }
}

impl SourceMemo {
    fn get(&self, key: &RowKey) -> Option<SourceFloor> {
        match self {
            Self::Small { entries, len } => entries[..*len]
                .iter()
                .flatten()
                .find(|(k, _)| k == key)
                .map(|(_, v)| *v),
            Self::Large(map) => map.get(key).copied(),
        }
    }

    fn insert(&mut self, key: RowKey, value: SourceFloor) {
        match self {
            Self::Small { entries, len } => {
                for entry in entries[..*len].iter_mut().flatten() {
                    if entry.0 == key {
                        entry.1 = value;
                        return;
                    }
                }
                if *len < entries.len() {
                    entries[*len] = Some((key, value));
                    *len += 1;
                    return;
                }
                let mut map = HashMap::with_capacity(8);
                for slot in entries.iter_mut() {
                    if let Some((k, v)) = slot.take() {
                        map.insert(k, v);
                    }
                }
                map.insert(key, value);
                *self = Self::Large(map);
            }
            Self::Large(map) => {
                map.insert(key, value);
            }
        }
    }
}

#[derive(Default)]
struct KeyStack {
    inline: [Option<RowKey>; 4],
    inline_len: usize,
    overflow: Vec<RowKey>,
}

impl KeyStack {
    fn contains(&self, key: &RowKey) -> bool {
        self.inline[..self.inline_len]
            .iter()
            .flatten()
            .any(|k| k == key)
            || self.overflow.contains(key)
    }

    fn push(&mut self, key: RowKey) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = Some(key);
            self.inline_len += 1;
        } else {
            self.overflow.push(key);
        }
    }

    fn pop(&mut self) -> Option<RowKey> {
        if let Some(key) = self.overflow.pop() {
            return Some(key);
        }
        if self.inline_len > 0 {
            self.inline_len -= 1;
            return self.inline[self.inline_len].take();
        }
        None
    }

    fn extend_into(&self, out: &mut Vec<RowKey>) {
        for key in self.inline[..self.inline_len]
            .iter()
            .flatten()
            .chain(&self.overflow)
        {
            if !out.contains(key) {
                out.push(key.clone());
            }
        }
    }
}

#[derive(Default)]
struct FloorWalk {
    lineage_stack: KeyStack,
    doc_roots: Vec<RowKey>,
    doc_entities: Vec<EntityId>,
    memo: SourceMemo,
}

impl FloorWalk {
    fn push_stack(&mut self, key: &RowKey) -> bool {
        if self.lineage_stack.contains(key) {
            return false;
        }
        self.lineage_stack.push(key.clone());
        true
    }

    fn pop_stack(&mut self, inserted: bool) {
        if inserted {
            self.lineage_stack.pop();
        }
    }
}

enum HeldRc {
    Ground,
    Unreadable,
    Lineage(Rc<Lineage>),
}

fn lineage_held_rc(view: &dyn View, row: &RowKey) -> HeldRc {
    let Some(stored) = view.get(&lineage_key(row)) else {
        return HeldRc::Ground;
    };
    let Some((lineage, _)) = decode_lineage_rc(&stored.body) else {
        return HeldRc::Unreadable;
    };
    if lineage.sealed.is_none() && lineage.sources.values().any(|m| *m == SourceMark::Unknown) {
        return match lineage_held(view, row) {
            Held::Ground => HeldRc::Ground,
            Held::Unreadable => HeldRc::Unreadable,
            Held::Lineage(resolved) => HeldRc::Lineage(Rc::new(resolved)),
        };
    }
    HeldRc::Lineage(lineage)
}

/// Evaluates the effective word band of a plain row on a committed view.
pub fn plain_band_of(view: &dyn View, key: &RowKey, row: &Row) -> PlainBand {
    let mut walk = FloorWalk::default();
    plain_band_and_floor_checked(view, key, row, &mut walk).0
}

fn plain_band_and_floor_checked(
    view: &dyn View,
    key: &RowKey,
    row: &Row,
    walk: &mut FloorWalk,
) -> (PlainBand, u8) {
    if is_content_table(&key.table) || !is_taken_by_key(&key.table) {
        return (PlainBand::Unstamped, 0);
    }
    let mut redacted = match mark_state(view, key) {
        MarkState::Unproved => return (PlainBand::Unproved, level::SEALED),
        MarkState::Redacted => true,
        MarkState::None | MarkState::ManualDelete => false,
    };
    let Some(lrow) = view.get(&lineage_key(key)) else {
        return if redacted {
            (PlainBand::Stamped(level::SEALED), level::SEALED)
        } else {
            (PlainBand::Unstamped, 0)
        };
    };
    let Some((lineage, maybe_wb)) = decode_lineage_rc(&lrow.body) else {
        return (PlainBand::Unproved, level::SEALED);
    };
    let inserted = walk.push_stack(key);
    let floors = check_lineage_floors(view, key, &lineage, walk);
    walk.pop_stack(inserted);
    let Some((stored_max, live_max, lin_redacted)) = floors else {
        return (PlainBand::Unproved, level::SEALED);
    };
    redacted |= lin_redacted;
    let source_floor = stored_max.max(live_max);
    if redacted {
        return (PlainBand::Stamped(level::SEALED), level::SEALED);
    }
    let band = match maybe_wb {
        None => PlainBand::Unstamped,
        Some(wb) if matches_row(&wb, key, row, &lineage, &lrow) => {
            if wb.band < stored_max {
                PlainBand::Unproved
            } else {
                PlainBand::Stamped(wb.band.max(live_max))
            }
        }
        Some(wb) if claims_same_row(&wb, key, row, &lrow) => PlainBand::Unproved,
        Some(_) => PlainBand::Unstamped,
    };
    (band, source_floor)
}

/// Evaluates the effective band of an in-batch plain row before commit.
pub(crate) fn in_batch_plain_band(
    view: &dyn View,
    batch: &Batch,
    key: &RowKey,
    cx_at: Moment,
) -> PlainBand {
    if is_content_table(&key.table) || !is_taken_by_key(&key.table) {
        return PlainBand::Unstamped;
    }
    let Some(row_draft) = last_put_draft(batch, key) else {
        return PlainBand::Unproved;
    };
    if let Some(ldraft) = last_put_draft(batch, &lineage_key(key)) {
        let Some((lineage, maybe_wb)) = decode_lineage(&ldraft.body) else {
            return PlainBand::Unproved;
        };
        if let Some(wb) = maybe_wb {
            match draft_match_state(&wb, key, row_draft, &lineage, ldraft, cx_at) {
                None => return PlainBand::Unproved,
                Some(true) => {
                    let batch_view = BatchView {
                        view,
                        batch,
                        stamp: &wb.stamp,
                        use_draft_wb_stamp: true,
                    };
                    let (_, stamped) = row_draft.clone().stamped(&wb.stamp);
                    return plain_band_of(&batch_view, key, &stamped);
                }
                Some(false) => {}
            }
        }
    }
    let dummy = Stamp {
        who: *crate::lineage::UNNAMED,
        when: cx_at,
        basis: *crate::lineage::UNNAMED,
        machine: *crate::lineage::UNNAMED,
    };
    let batch_view = BatchView {
        view,
        batch,
        stamp: &dummy,
        use_draft_wb_stamp: true,
    };
    let (_, stamped) = row_draft.clone().stamped(&dummy);
    match plain_band_of(&batch_view, key, &stamped) {
        PlainBand::Unproved => PlainBand::Unproved,
        PlainBand::Stamped(level::SEALED) => PlainBand::Stamped(level::SEALED),
        _ => PlainBand::Unstamped,
    }
}

fn check_lineage_floors(
    view: &dyn View,
    owner: &RowKey,
    lineage: &Lineage,
    walk: &mut FloorWalk,
) -> Option<(u8, u8, bool)> {
    let mut redacted = match lineage.sealed {
        Some(SealCause::SourceErased | SealCause::SourceDropped) => return None,
        Some(SealCause::SourceRedacted) => true,
        None => false,
    };
    if !lineage
        .written_from
        .iter()
        .all(|k| lineage.sources.contains_key(k))
    {
        return None;
    }
    if !lineage
        .kept_levels
        .keys()
        .all(|k| lineage.sources.contains_key(k))
    {
        return None;
    }
    let mut stored_max = 0u8;
    let mut live_max = 0u8;
    for &kept in lineage.kept_levels.values() {
        if !is_valid_band(kept) {
            return None;
        }
        stored_max = stored_max.max(kept);
    }
    for (src, mark) in &lineage.sources {
        if src == owner {
            return None;
        }
        let SourceMark::Seen { level: lvl, .. } = mark else {
            return None;
        };
        if !is_valid_band(*lvl) {
            return None;
        }
        stored_max = stored_max.max(*lvl);
        match live_source_floor(view, src, walk) {
            SourceFloor::Unproved => return None,
            SourceFloor::Redacted => redacted = true,
            SourceFloor::Floor(live) => live_max = live_max.max(live),
            SourceFloor::Absent => {}
        }
    }
    Some((stored_max, live_max, redacted))
}

fn live_source_floor(view: &dyn View, src: &RowKey, walk: &mut FloorWalk) -> SourceFloor {
    if walk.lineage_stack.contains(src) {
        return SourceFloor::Unproved;
    }
    if walk.doc_roots.contains(src) {
        return SourceFloor::Absent;
    }
    if let Some(cached) = walk.memo.get(src) {
        return cached;
    }
    walk.lineage_stack.push(src.clone());
    let result = compute_live_source_floor(view, src, walk);
    let popped = walk.lineage_stack.pop();
    if walk.doc_roots.is_empty()
        && walk.doc_entities.is_empty()
        && let Some(key) = popped
    {
        walk.memo.insert(key, result);
    }
    result
}

fn compute_live_source_floor(view: &dyn View, src: &RowKey, walk: &mut FloorWalk) -> SourceFloor {
    let redacted = match mark_state(view, src) {
        MarkState::Unproved => return SourceFloor::Unproved,
        MarkState::Redacted => true,
        MarkState::None | MarkState::ManualDelete => false,
    };
    let Some(row) = view.get(src) else {
        return absent_source_floor(view, src, redacted, walk);
    };
    if is_content_table(&src.table) {
        return content_source_floor(view, src, &row, redacted, walk);
    }
    if !is_taken_by_key(&src.table) {
        return SourceFloor::Unproved;
    }
    match plain_band_and_floor_checked(view, src, &row, walk) {
        (PlainBand::Unproved, _) => SourceFloor::Unproved,
        (PlainBand::Stamped(b), src_floor) => {
            if redacted || b == level::SEALED || src_floor == level::SEALED {
                SourceFloor::Redacted
            } else {
                SourceFloor::Floor(b.max(src_floor))
            }
        }
        (PlainBand::Unstamped, src_floor) => {
            if redacted || src_floor == level::SEALED {
                SourceFloor::Redacted
            } else {
                SourceFloor::Floor(level::UNSTAMPED.max(src_floor))
            }
        }
    }
}

fn absent_source_floor(
    view: &dyn View,
    src: &RowKey,
    mut redacted: bool,
    walk: &mut FloorWalk,
) -> SourceFloor {
    let mut floor = 0u8;
    let mut has_floor = false;
    if src.table == TABLE_DOCUMENT {
        if let Some(entity) = entity_of_document_key(src) {
            match live_source_floor(view, &entity_key(entity), walk) {
                SourceFloor::Unproved => return SourceFloor::Unproved,
                SourceFloor::Redacted => redacted = true,
                SourceFloor::Floor(f) => {
                    floor = floor.max(f);
                    has_floor = true;
                }
                SourceFloor::Absent => {}
            }
        }
    }
    match lineage_held_rc(view, src) {
        HeldRc::Unreadable => return SourceFloor::Unproved,
        HeldRc::Ground => {}
        HeldRc::Lineage(lin) => {
            let Some((smax, lmax, lin_redacted)) = check_lineage_floors(view, src, &lin, walk)
            else {
                return SourceFloor::Unproved;
            };
            redacted |= lin_redacted;
            if smax > 0 || lmax > 0 {
                floor = floor.max(smax).max(lmax);
                has_floor = true;
            }
        }
    }
    if redacted {
        SourceFloor::Redacted
    } else if has_floor {
        SourceFloor::Floor(floor)
    } else {
        SourceFloor::Absent
    }
}

fn content_source_floor(
    view: &dyn View,
    src: &RowKey,
    row: &Row,
    mut redacted: bool,
    walk: &mut FloorWalk,
) -> SourceFloor {
    let Some(mut floor) = strict_content_level(view, src, row) else {
        return SourceFloor::Unproved;
    };
    match lineage_held_rc(view, src) {
        HeldRc::Unreadable => return SourceFloor::Unproved,
        HeldRc::Ground => {}
        HeldRc::Lineage(lin) => {
            let Some((smax, lmax, lin_redacted)) = check_lineage_floors(view, src, &lin, walk)
            else {
                return SourceFloor::Unproved;
            };
            floor = floor.max(smax).max(lmax);
            redacted |= lin_redacted;
        }
    }
    if src.table == TABLE_ENTITY {
        let Some(id) = Id::from_stored(&src.key).map(EntityId) else {
            return SourceFloor::Unproved;
        };
        if !walk.doc_entities.contains(&id) {
            let mut doc_roots = walk.doc_roots.clone();
            walk.lineage_stack.extend_into(&mut doc_roots);
            let mut doc_entities = walk.doc_entities.clone();
            doc_entities.push(id);
            let mut child = FloorWalk {
                lineage_stack: KeyStack::default(),
                doc_roots,
                doc_entities,
                memo: SourceMemo::default(),
            };
            let Some((dmax, doc_redacted)) = entity_document_floor(view, id, &mut child) else {
                return SourceFloor::Unproved;
            };
            floor = floor.max(dmax);
            redacted |= doc_redacted;
        }
    } else if src.table == TABLE_DOCUMENT {
        let Some(entity) = checked_document_entity(src, row) else {
            return SourceFloor::Unproved;
        };
        if !walk.doc_entities.contains(&entity) {
            match live_source_floor(view, &entity_key(entity), walk) {
                SourceFloor::Unproved | SourceFloor::Absent => return SourceFloor::Unproved,
                SourceFloor::Redacted => redacted = true,
                SourceFloor::Floor(owner_floor) => floor = floor.max(owner_floor),
            }
        }
    }
    if redacted {
        SourceFloor::Redacted
    } else {
        SourceFloor::Floor(floor)
    }
}

fn entity_document_floor(
    view: &dyn View,
    entity: EntityId,
    walk: &mut FloorWalk,
) -> Option<(u8, bool)> {
    let mut floor = 0u8;
    let mut redacted = false;
    for (k, edit_row) in view.scan(&TABLE_DOCUMENT, &entity.0.to_stored()) {
        let edit_key = RowKey::new(TABLE_DOCUMENT, k);
        if checked_document_entity(&edit_key, &edit_row) != Some(entity) {
            return None;
        }
        match mark_state(view, &edit_key) {
            MarkState::Unproved => return None,
            MarkState::Redacted => redacted = true,
            MarkState::None | MarkState::ManualDelete => {}
        }
        match lineage_held(view, &edit_key) {
            Held::Unreadable => return None,
            Held::Ground => {}
            Held::Lineage(mut lin) => {
                let owner = entity_key(entity);
                match lin.sources.remove(&owner) {
                    Some(SourceMark::Seen { level, .. }) => {
                        if !is_valid_band(level) {
                            return None;
                        }
                        let kept = match lin.kept_levels.remove(&owner) {
                            Some(k) if is_valid_band(k) => k,
                            Some(_) => return None,
                            None => 0,
                        };
                        floor = floor.max(level).max(kept);
                    }
                    Some(SourceMark::Unknown) => return None,
                    None => {
                        if lin.kept_levels.contains_key(&owner) {
                            return None;
                        }
                    }
                }
                lin.written_from.remove(&owner);
                let inserted = walk.push_stack(&edit_key);
                let res = check_lineage_floors(view, &edit_key, &lin, walk);
                walk.pop_stack(inserted);
                let (smax, lmax, lin_redacted) = res?;
                floor = floor.max(smax).max(lmax);
                redacted |= lin_redacted;
            }
        }
    }
    Some((floor, redacted))
}

/// Overlay view representing `batch` applied under `stamp` on top of `view`.
pub(crate) struct BatchView<'a> {
    pub(crate) view: &'a dyn View,
    pub(crate) batch: &'a Batch,
    pub(crate) stamp: &'a Stamp,
    pub(crate) use_draft_wb_stamp: bool,
}

impl BatchView<'_> {
    fn stamp_draft(&self, draft: &Draft) -> Row {
        if self.use_draft_wb_stamp {
            if let Some(wb_stamp) = self.matching_wb_stamp(&draft.key) {
                return draft.clone().stamped(&wb_stamp).1;
            }
        }
        draft.clone().stamped(self.stamp).1
    }

    fn matching_wb_stamp(&self, key: &RowKey) -> Option<Stamp> {
        let row_key = if key.table == TABLE_LINEAGE {
            row_of_lineage_key(key)?
        } else {
            key.clone()
        };
        if is_content_table(&row_key.table) || !is_taken_by_key(&row_key.table) {
            return None;
        }
        let row_draft = last_put_draft(self.batch, &row_key)?;
        let ldraft = last_put_draft(self.batch, &lineage_key(&row_key))?;
        let (lineage, maybe_wb) = decode_lineage(&ldraft.body)?;
        let wb = maybe_wb?;
        (draft_match_state(&wb, &row_key, row_draft, &lineage, ldraft, self.stamp.when)
            == Some(true))
        .then_some(wb.stamp)
    }
}

impl View for BatchView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match last_want(self.batch, key) {
            Some(Want::Put(d)) => Some(self.stamp_draft(d)),
            Some(Want::Delete(_)) => None,
            Some(Want::Owe { .. }) | None => self.view.get(key),
        }
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut rows: BTreeMap<Vec<u8>, Row> = self.view.scan(table, prefix).into_iter().collect();
        for want in &self.batch.wants {
            match want {
                Want::Put(d) if d.key.table == *table && d.key.key.starts_with(prefix) => {
                    rows.insert(d.key.key.clone(), self.stamp_draft(d));
                }
                Want::Delete(k) if k.table == *table && k.key.starts_with(prefix) => {
                    rows.remove(&k.key);
                }
                _ => {}
            }
        }
        rows.into_iter().collect()
    }

    fn seq(&self) -> u64 {
        self.view.seq()
    }

    fn indexed(
        &self,
        index: &core_rows::store::RowIndex,
        under: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        let mut rows: BTreeMap<Vec<u8>, Row> =
            self.view.indexed(index, under)?.into_iter().collect();
        let mut touched: BTreeSet<Vec<u8>> = BTreeSet::new();
        for want in &self.batch.wants {
            match want {
                Want::Put(d) if d.key.table == index.table => {
                    touched.insert(d.key.key.clone());
                }
                Want::Delete(k) if k.table == index.table => {
                    touched.insert(k.key.clone());
                }
                _ => {}
            }
        }
        for key in touched {
            rows.remove(&key);
            if let Some(row) = self.get(&RowKey::new(index.table.clone(), key.as_slice()))
                && (index.keys)(&row).contains(under)
            {
                rows.insert(key, row);
            }
        }
        Some(rows.into_iter().collect())
    }
}

fn want_key(want: &Want) -> Option<&RowKey> {
    match want {
        Want::Put(d) => Some(&d.key),
        Want::Delete(k) => Some(k),
        Want::Owe { .. } => None,
    }
}

fn last_want<'a>(batch: &'a Batch, key: &RowKey) -> Option<&'a Want> {
    batch.wants.iter().rev().find(|w| want_key(w) == Some(key))
}

pub(crate) fn last_put_draft<'a>(batch: &'a Batch, key: &RowKey) -> Option<&'a Draft> {
    match last_want(batch, key) {
        Some(Want::Put(d)) => Some(d),
        _ => None,
    }
}

pub(crate) fn is_deleted_in_batch(batch: &Batch, key: &RowKey) -> bool {
    matches!(last_want(batch, key), Some(Want::Delete(_)))
}

/// Gate-only commit helper sealing an approved word band onto the lineage of plain row `row` put
/// by `batch`, bound to `row`, its exact draft, and the final `stamp` applied to `batch`.
///
/// Validates that `row` is a plain row put by `batch`, that `band` is a valid band, that neither
/// `row` nor its effective inputs (stored or live, in-batch or standing) are unproved, sealed above
/// `band`, or stricter, and propagates the sealed band to any in-batch dependent lineages that read
/// `row` at this batch.
pub fn seal_word_band(
    view: &dyn View,
    batch: &mut Batch,
    row: &RowKey,
    stamp: &Stamp,
    band: u8,
) -> Result<(), Refusal> {
    if !is_valid_band(band) {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            "a Gate word band must be in the stored band domain",
        ));
    }
    if is_content_table(&row.table) || !is_taken_by_key(&row.table) {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            "a Gate word band may only be sealed on a plain table row",
        ));
    }
    let draft = last_put_draft(batch, row)
        .ok_or_else(|| {
            Refusal::new(
                words::NO_SUCH_ROW,
                "the row to seal is not put by this batch",
            )
        })?
        .clone();
    if draft.kind.is_under(&MEMORY) || core_rows::store::core_only_table(&draft.kind).is_some() {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            "a Gate word band may not be sealed on a core or Memory kind",
        ));
    }
    let batch_view = BatchView {
        view,
        batch,
        stamp,
        use_draft_wb_stamp: false,
    };
    check_row_marks(&batch_view, row, band)?;
    let lineage = effective_lineage_for_seal(view, batch, row, draft.place)?;
    check_seal_inputs(view, &batch_view, batch, row, &lineage, stamp, band)?;
    check_sealed_dependents_in_batch(batch, row, draft.place, stamp.when, band)?;

    let (_, stamped_row) = draft.clone().stamped(stamp);
    let wb = WordBand {
        band,
        key_hash: row_key_hash(row),
        version: stamped_row.version(),
        stamp: *stamp,
        binding: compute_binding(row, &stamped_row, &lineage, band),
        ext_check: *crate::lineage::UNNAMED,
    };
    let lkey = lineage_key(row);
    let existing_readers = last_put_draft(batch, &lkey).and_then(|d| d.readers.clone());
    let ldraft = Draft::new(
        lkey,
        KIND_LINEAGE,
        draft.place,
        encode_lineage_with_word_band(&lineage, &wb),
    )
    .with_readers(existing_readers);
    replace_or_push_put(batch, ldraft);
    propagate_in_batch_dependents(view, batch, row, draft.place, stamp, band);
    Ok(())
}

fn check_row_marks(batch_view: &dyn View, row: &RowKey, band: u8) -> Result<(), Refusal> {
    let Some(mark_row) = batch_view.get(&mark_key(row)) else {
        return Ok(());
    };
    match mark_row.body::<Mark>() {
        Some(Mark::Erased { .. }) => Err(Refusal::new(
            words::ROW_ERASED,
            "an erased row cannot be sealed",
        )),
        Some(Mark::Deleted { .. }) => Err(Refusal::new(
            words::ROW_DELETED,
            "a deleted row cannot be sealed",
        )),
        Some(Mark::Redacted { .. }) if mark_row.kind != KIND_REDACTION_MARK => Err(Refusal::new(
            words::NOT_SHOWN,
            "a row with a malformed mark cannot be sealed",
        )),
        Some(Mark::Redacted { .. }) if band < level::SEALED => Err(Refusal::new(
            words::NOT_SHOWN,
            "a redacted row cannot be sealed below SEALED",
        )),
        Some(Mark::Redacted { .. }) => Ok(()),
        None => Err(Refusal::new(
            words::NOT_SHOWN,
            "a row with a malformed mark cannot be sealed",
        )),
    }
}

fn effective_lineage_for_seal(
    view: &dyn View,
    batch: &Batch,
    row: &RowKey,
    place: Place,
) -> Result<Lineage, Refusal> {
    let lkey = lineage_key(row);
    let existing_in_view = match view.get(&lkey) {
        None => None,
        Some(lrow) => {
            let (old, _) = decode_lineage(&lrow.body).ok_or_else(|| {
                Refusal::new(words::NOT_SHOWN, "existing lineage row is unreadable")
            })?;
            if old.sealed.is_some() {
                return Err(Refusal::new(
                    words::NOT_SHOWN,
                    "a sealed lineage cannot be overwritten",
                ));
            }
            Some(old)
        }
    };
    match last_want(batch, &lkey) {
        Some(Want::Put(ldraft)) => {
            if ldraft.kind != KIND_LINEAGE || ldraft.place != place {
                return Err(Refusal::new(
                    words::WRONG_SHAPE,
                    "lineage draft kind or place does not match the row",
                ));
            }
            let (lineage, _) = decode_lineage(&ldraft.body).ok_or_else(|| {
                Refusal::new(words::WRONG_SHAPE, "lineage draft in batch is malformed")
            })?;
            if let Some(old) = &existing_in_view {
                check_no_lowered_shared_sources(&lineage, old)?;
            }
            Ok(lineage)
        }
        Some(Want::Delete(_)) => Ok(Lineage::default()),
        Some(Want::Owe { .. }) | None => Ok(existing_in_view.unwrap_or_default()),
    }
}

fn check_no_lowered_shared_sources(new: &Lineage, old: &Lineage) -> Result<(), Refusal> {
    for (src, mark) in &new.sources {
        let Some(old_level) = old.level_read(src) else {
            continue;
        };
        let new_level = match mark {
            SourceMark::Seen { level, .. } => *level,
            SourceMark::Unknown => {
                return Err(Refusal::new(words::SOURCE_NOT_SHOWN, "unknown source"));
            }
        };
        if new_level < old_level {
            return Err(Refusal::new(
                words::SOURCE_NOT_SHOWN,
                "lineage lowers an older stored source reading",
            ));
        }
    }
    Ok(())
}

fn check_seal_inputs(
    view: &dyn View,
    batch_view: &BatchView<'_>,
    batch: &Batch,
    row: &RowKey,
    lineage: &Lineage,
    stamp: &Stamp,
    band: u8,
) -> Result<(), Refusal> {
    let mut walk = FloorWalk::default();
    walk.lineage_stack.push(row.clone());
    let (stored_max, live_max, redacted) =
        check_lineage_floors(batch_view, row, lineage, &mut walk).ok_or_else(|| {
            Refusal::new(
                words::SOURCE_NOT_SHOWN,
                "row sources are unproved or sealed",
            )
        })?;
    let effective_min = if redacted {
        level::SEALED
    } else {
        stored_max.max(live_max)
    };
    if band < effective_min {
        return Err(Refusal::new(
            words::SOURCE_NOT_SHOWN,
            "requested word band is below the row's effective inputs",
        ));
    }
    for (src, mark) in &lineage.sources {
        if matches!(last_want(batch, src), Some(Want::Delete(_))) {
            return Err(Refusal::new(
                words::SOURCE_NOT_SHOWN,
                "a source named by the row is deleted by this batch",
            ));
        }
        if let Some(src_draft) = last_put_draft(batch, src) {
            let SourceMark::Seen { place, written, .. } = mark else {
                return Err(Refusal::new(words::SOURCE_NOT_SHOWN, "unknown source"));
            };
            let matches_batch = src_draft.place == *place && stamp.when == *written;
            let matches_view = view
                .get(src)
                .is_some_and(|r| r.place == *place && r.stamp.when == *written);
            if !matches_batch && !matches_view {
                return Err(Refusal::new(
                    words::SOURCE_NOT_SHOWN,
                    "lineage source reading does not match the batch or standing row",
                ));
            }
        }
    }
    Ok(())
}

fn check_sealed_dependents_in_batch(
    batch: &Batch,
    row: &RowKey,
    row_place: Place,
    written: Moment,
    band: u8,
) -> Result<(), Refusal> {
    let lkey = lineage_key(row);
    for key in final_lineage_keys(batch) {
        if key == lkey {
            continue;
        }
        let Some(ldraft) = last_put_draft(batch, &key) else {
            continue;
        };
        if let DecodedLineage::WithWordBand(dep_lin, dep_wb) = decode_lineage_raw(&ldraft.body) {
            let reads_this = matches!(
                dep_lin.sources.get(row),
                Some(SourceMark::Seen { place, written: w, .. })
                    if *place == row_place && *w == written
            );
            if reads_this && dep_wb.band < band {
                return Err(Refusal::new(
                    words::SOURCE_NOT_SHOWN,
                    "an already-sealed row in this batch depends on this row at a lower band",
                ));
            }
        }
    }
    Ok(())
}

fn propagate_in_batch_dependents(
    view: &dyn View,
    batch: &mut Batch,
    row: &RowKey,
    row_place: Place,
    stamp: &Stamp,
    band: u8,
) {
    let lkey = lineage_key(row);
    let keys = final_lineage_keys(batch);
    let mut updates: Vec<(RowKey, Vec<u8>)> = Vec::new();
    {
        let batch_view = BatchView {
            view,
            batch,
            stamp,
            use_draft_wb_stamp: false,
        };
        for dep_lkey in keys {
            if dep_lkey == lkey {
                continue;
            }
            if let Some(body) = updated_dependent_body(
                view,
                &batch_view,
                batch,
                &dep_lkey,
                row,
                row_place,
                stamp.when,
                band,
            ) {
                updates.push((dep_lkey, body));
            }
        }
    }
    for (dep_lkey, body) in updates {
        if let Some(Want::Put(d)) = batch
            .wants
            .iter_mut()
            .rev()
            .find(|w| want_key(w) == Some(&dep_lkey))
        {
            d.body = body;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn updated_dependent_body(
    view: &dyn View,
    batch_view: &dyn View,
    batch: &Batch,
    dep_lkey: &RowKey,
    row: &RowKey,
    row_place: Place,
    when: Moment,
    band: u8,
) -> Option<Vec<u8>> {
    let dep_row_key = row_of_lineage_key(dep_lkey)?;
    let ldraft = last_put_draft(batch, dep_lkey)?;
    if ldraft.kind != KIND_LINEAGE {
        return None;
    }
    let (mut dep_lin, maybe_wb) = decode_lineage(&ldraft.body)?;
    let &SourceMark::Seen {
        place,
        written,
        level: cur,
    } = dep_lin.sources.get(row)?
    else {
        return None;
    };
    if place != row_place || written != when || (cur != level::UNSTAMPED && band <= cur) {
        return None;
    }
    let floor = dependent_source_floor(
        view,
        batch_view,
        &dep_row_key,
        &dep_lin,
        row,
        row_place,
        when,
    );
    let updated = band.max(floor);
    if updated == cur {
        return None;
    }
    let prev_lin = dep_lin.clone();
    dep_lin.sources.insert(
        row.clone(),
        SourceMark::Seen {
            place,
            written,
            level: updated,
        },
    );
    Some(match maybe_wb {
        Some(mut wb) => {
            let dep_draft = last_put_draft(batch, &dep_row_key)?;
            let (_, dep_stamped) = dep_draft.clone().stamped(&wb.stamp);
            let prev_valid = wb.key_hash == row_key_hash(&dep_row_key)
                && wb.version == dep_stamped.version()
                && wb.binding == compute_binding(&dep_row_key, &dep_stamped, &prev_lin, wb.band);
            if !prev_valid {
                return None;
            }
            wb.binding = compute_binding(&dep_row_key, &dep_stamped, &dep_lin, wb.band);
            encode_lineage_with_word_band(&dep_lin, &wb)
        }
        None => crate::stored::bytes(&dep_lin),
    })
}

fn dependent_source_floor(
    view: &dyn View,
    batch_view: &dyn View,
    dep_row: &RowKey,
    dep_lin: &Lineage,
    source: &RowKey,
    row_place: Place,
    when: Moment,
) -> u8 {
    let mut floor = dep_lin.kept_levels.get(source).copied().unwrap_or(0);
    if let Held::Lineage(old) = lineage_held(view, dep_row) {
        floor = floor.max(old.level_read(source).unwrap_or(0));
    }
    for other in &dep_lin.written_from {
        if other == source {
            continue;
        }
        floor = floor.max(other_source_floor(
            view, batch_view, other, source, row_place, when,
        ));
    }
    floor
}

fn other_source_floor(
    view: &dyn View,
    batch_view: &dyn View,
    other: &RowKey,
    source: &RowKey,
    row_place: Place,
    when: Moment,
) -> u8 {
    let mut floor = 0u8;
    if let Held::Lineage(old) = lineage_held(view, other) {
        floor = floor.max(old.level_read(source).unwrap_or(0));
    }
    let Held::Lineage(other_lin) = lineage_held(batch_view, other) else {
        return floor;
    };
    floor = floor.max(other_lin.kept_levels.get(source).copied().unwrap_or(0));
    match other_lin.sources.get(source) {
        Some(SourceMark::Seen {
            place,
            written,
            level,
        }) if *place != row_place || *written != when => floor.max(*level),
        _ => floor,
    }
}

fn final_lineage_keys(batch: &Batch) -> Vec<RowKey> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for want in batch.wants.iter().rev() {
        let Want::Put(d) = want else { continue };
        if d.key.table == TABLE_LINEAGE && seen.insert(d.key.clone()) {
            out.push(d.key.clone());
        }
    }
    out
}

fn replace_or_push_put(batch: &mut Batch, draft: Draft) {
    if let Some(last) = batch
        .wants
        .iter_mut()
        .rev()
        .find(|w| want_key(w) == Some(&draft.key))
    {
        if matches!(last, Want::Put(_) | Want::Delete(_)) {
            *last = Want::Put(draft);
            return;
        }
    }
    batch.wants.push(Want::Put(draft));
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn test_id(tag: &[u8]) -> Id {
        Id::of(Purpose::new("test.memory.word_band"), &[tag])
    }

    fn test_place(tag: &[u8]) -> Place {
        Place::whole_world(test_id(tag))
    }

    fn test_key(name: &[u8]) -> RowKey {
        RowKey::new(Name::new("notes.card"), name.to_vec())
    }

    fn test_stamp(when: u64) -> Stamp {
        Stamp {
            who: test_id(b"gate"),
            when: Moment(when),
            basis: test_id(b"act"),
            machine: test_id(b"box"),
        }
    }

    fn valid_band() -> impl Strategy<Value = u8> {
        prop_oneof![
            Just(level::PUBLIC),
            Just(level::PRIVATE),
            Just(level::SENSITIVE),
            Just(level::RESTRICTED),
            Just(level::SEALED),
        ]
    }

    proptest! {
        #[test]
        fn old_positional_and_tagged_extension_roundtrip_and_reject_truncation_or_trailing_bytes(
            band in valid_band(),
            when in any::<u64>(),
            has_source in any::<bool>(),
            has_kept in any::<bool>(),
            extra in proptest::collection::vec(any::<u8>(), 1..16),
        ) {
            let mut lin = Lineage::default();
            let src = test_key(b"src");
            if has_source {
                lin.written_from.insert(src.clone());
                lin.sources.insert(
                    src.clone(),
                    SourceMark::Seen {
                        place: test_place(b"w"),
                        written: Moment(1),
                        level: level::PUBLIC,
                    },
                );
            }
            if has_kept {
                lin.kept_levels.insert(src.clone(), level::PRIVATE);
            }
            let old3 = postcard::to_allocvec(&(
                &lin.written_from,
                &lin.sources,
                &lin.sealed,
            ))
            .unwrap();
            let mut expected3 = lin.clone();
            expected3.kept_levels.clear();
            prop_assert_eq!(decode_lineage(&old3), Some((expected3, None)));

            let old4 = postcard::to_allocvec(&(
                &lin.written_from,
                &lin.sources,
                &lin.sealed,
                &lin.kept_levels,
            )).unwrap();
            prop_assert_eq!(decode_lineage(&old4), Some((lin.clone(), None)));

            let key = test_key(b"row");
            let draft = Draft::of(
                key.clone(),
                Name::new("notes.card"),
                test_place(b"w"),
                &"text",
            );
            let stamp = test_stamp(when);
            let (_, row) = draft.stamped(&stamp);
            let wb = WordBand {
                band,
                key_hash: row_key_hash(&key),
                version: row.version(),
                stamp,
                binding: compute_binding(&key, &row, &lin, band),
                ext_check: *crate::lineage::UNNAMED,
            };
            let encoded = encode_lineage_with_word_band(&lin, &wb);
            let decoded = decode_lineage(&encoded);
            let Some((dec_lin, Some(dec_wb))) = decoded else {
                prop_assert!(false, "encoded word band must decode");
                unreachable!();
            };
            prop_assert_eq!(dec_lin, lin.clone());
            prop_assert_eq!(dec_wb.band, wb.band);
            prop_assert_eq!(dec_wb.key_hash, wb.key_hash);
            prop_assert_eq!(dec_wb.version, wb.version);
            prop_assert_eq!(dec_wb.stamp, wb.stamp);
            prop_assert_eq!(dec_wb.binding, wb.binding);
            prop_assert!(has_caller_word_band(&encoded));

            // Replica compatibility: postcard::from_bytes::<Lineage> decodes base 4 fields.
            let replica_read: Lineage = postcard::from_bytes(&encoded)
                .expect("replica reads base");
            prop_assert_eq!(replica_read, lin);

            // Truncating any byte from the extension must fail decode (never look absent).
            let cut = old4.len() + 1;
            for len in cut..encoded.len() {
                prop_assert_eq!(decode_lineage(&encoded[..len]), None);
            }

            // Flipping ANY single byte in the encoded payload must fail decode (never look absent).
            for i in 0..encoded.len() {
                let mut flipped = encoded.clone();
                flipped[i] ^= 0x01;
                prop_assert_eq!(decode_lineage(&flipped), None);
            }

            // Appending arbitrary trailing bytes to old4 or encoded must fail decode.
            let mut junk4 = old4.clone();
            junk4.extend_from_slice(&extra);
            prop_assert_eq!(decode_lineage(&junk4), None);

            let mut junk_ext = encoded.clone();
            junk_ext.extend_from_slice(&extra);
            prop_assert_eq!(decode_lineage(&junk_ext), None);
        }
    }

    #[test]
    fn fast_key_bytes_and_content_body_level_match_postcard_reference() {
        use crate::shapes::{ClaimBody, EdgeBody, RecordBody, content_body_level, key_bytes};
        use crate::{EntityBody, Source, Writer, WriterClass};
        use core_rows::memory::{ApprovalState, BeliefState};
        use core_rows::scope::Window;

        for len in [0usize, 1, 32, 127, 128, 300] {
            let key = RowKey::new(TABLE_CLAIM, vec![0xab; len]);
            assert_eq!(key_bytes(&key), postcard::to_allocvec(&key).unwrap());
        }

        let writer = Writer {
            id: test_id(b"writer"),
            class: WriterClass::Human,
        };
        let mut entity = EntityBody::new(Name::new("people.person"), "Ada");
        entity.level = level::SENSITIVE;
        entity = entity.with("city", "London");
        let entity_bytes = postcard::to_allocvec(&entity).unwrap();
        assert_eq!(
            content_body_level(&TABLE_ENTITY, &entity_bytes),
            Some(level::SENSITIVE)
        );
        assert_eq!(
            content_body_level(&TABLE_ENTITY, &entity_bytes[..entity_bytes.len() - 2]),
            None
        );

        let record = RecordBody {
            text: "tea at noon".into(),
            fields: BTreeMap::from([("k".into(), "v".into())]),
            writer,
            source: Source::UserStated,
            level: level::PRIVATE,
            occurred: Some(Moment(42)),
        };
        let record_bytes = postcard::to_allocvec(&record).unwrap();
        assert_eq!(
            content_body_level(&TABLE_RECORD, &record_bytes),
            Some(level::PRIVATE)
        );
        let mut trailing_record = record_bytes.clone();
        trailing_record.push(0);
        assert_eq!(
            content_body_level(&TABLE_RECORD, &trailing_record),
            postcard::from_bytes::<RecordBody>(&trailing_record)
                .ok()
                .map(|b| b.level)
        );
        assert_eq!(content_body_level(&TABLE_RECORD, &record_bytes[..5]), None);
        let bad_name_entity = postcard::to_allocvec(&(
            "Not A Name",
            "Ada",
            BTreeMap::<String, String>::new(),
            level::PRIVATE,
        ))
        .unwrap();
        assert_eq!(content_body_level(&TABLE_ENTITY, &bad_name_entity), None);

        let claim = ClaimBody {
            subject: EntityId(test_id(b"subj")),
            predicate: Name::new("fact.drinks"),
            value: "tea".into(),
            holds: Window::ALWAYS,
            believed: Window::ALWAYS,
            writer,
            source: Source::UserStated,
            level: level::RESTRICTED,
            belief: BeliefState::Believed,
            approval: ApprovalState::Approved,
            supersedes: None,
            replaced_by: None,
        };
        let claim_bytes = postcard::to_allocvec(&claim).unwrap();
        assert_eq!(
            content_body_level(&TABLE_CLAIM, &claim_bytes),
            Some(level::RESTRICTED)
        );
        assert_eq!(content_body_level(&TABLE_CLAIM, &claim_bytes[..5]), None);

        let edge = EdgeBody {
            from: EntityId(test_id(b"a")),
            to: EntityId(test_id(b"b")),
            relation: Name::new("knows"),
            weight: 1.0,
            level: level::PUBLIC,
            writer,
        };
        let edge_bytes = postcard::to_allocvec(&edge).unwrap();
        assert_eq!(
            content_body_level(&TABLE_EDGE, &edge_bytes),
            Some(level::PUBLIC)
        );
    }
}
