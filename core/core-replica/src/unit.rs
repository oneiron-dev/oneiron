//! What travels between two copies of a vault: one unit at a time, as one enum with a versioned
//! encoding (DESIGN.md 3.13, "the form of what travels").
//!
//! Each unit carries its own proof: a signed act its signature (the frame's, checked by Vault);
//! every other unit a digest of exactly what it carries. A digest proves the bytes are the bytes
//! that were sent, and nothing about who wrote them: standing is the fold's, from the act a row's
//! stamp names as its basis (RP-5). A row of a kind this machine does not know is carried with its
//! kind's name and its body as untouched bytes (DESIGN.md 4.1).

use crate::merge::MergeRule;
use crate::{PURPOSE_UNIT_DIGEST, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::store::{BlobHash, Row, RowKey, Stamp};
use core_vault::SignedAct;
use serde::{Deserialize, Serialize};

/// The version of the encoding below. A new form is added beside the old one, never in its place.
pub const UNIT_FORMAT_VERSION: u8 = 1;
/// The format of a unit whose act names an actor (card T23). Format 1 holds an act in the layout a signed
/// act had before it could name one, so an act that names an actor travels beside it, under this number.
pub const UNIT_FORMAT_NAMES_ACTOR: u8 = 2;
/// The format of a row that uses large bytes: the row unit as format 1 holds it, then its uses. A row that
/// uses none travels in format 1, byte for byte what a build from before sent and reads.
pub const UNIT_FORMAT_USES_BYTES: u8 = 3;
/// The format of a unit at least one of whose rows names readers (the served floor): every row of it is written with
/// its readers ALWAYS (absent as one byte), then, for a row unit, its uses (none or more). A unit whose rows name no
/// readers travels in formats 1 and 3, byte for byte what a build from before sent and reads; a build from before
/// refuses this number by its word, so a held row never lands there as an open one.
pub const UNIT_FORMAT_NAMES_READERS: u8 = 4;
/// The format of a `BothStand` row unit or delete mark carrying `replica.versions_seen` /
/// `replica.version_beside` (and any large-byte uses of those versions beside): every row is
/// written with its readers (`RowWithReaders`). Older builds refuse this format number, so a
/// `BothStand` row never lands there under `LaterStamp` and never loses its concurrent versions.
pub const UNIT_FORMAT_VERSIONS_BESIDE: u8 = 5;

/// One unit sent from one copy to another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    /// A row with its key and its stamp, as it stands on the sender.
    Row(CarriedRow),
    /// A signed act of the authority log.
    Act(SignedAct),
    /// A delete mark: Memory's, for a row of Memory's tables, or Replica's, for any other.
    DeleteMark(MarkUnit),
    /// An erase mark (Memory's): every row an erase reached carries one.
    EraseMark(MarkUnit),
    /// A row of the catalogue: a pack's declaration, pinned by its content hash.
    Catalogue(CatalogueUnit),
}

/// Large bytes a carried row uses on the sender: their hash and their length there (need G3). Named with the
/// row and never apart from it; the length is the sender's word until the bytes are here and checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CarriedUse {
    pub hash: BlobHash,
    pub len: u64,
}

/// A row with what travels with it.
// TRIAL[replica-10]: a row has no signature of its own; its proof is a digest, and the stamp's basis is not checked here (RP-5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedRow {
    pub key: RowKey,
    /// The row as it stands on the sender: kind, place, stamp and body. The stamp is the writer's
    /// and is kept on every machine.
    pub row: Row,
    /// The merge rule the sender's table of kinds gives this kind. A machine that knows the kind
    /// uses its own; one that does not uses this, so both end equal (RP-2).
    pub merge: MergeRule,
    /// Rows that land with it in the same commit: its lineage ("a row leaves a machine with its
    /// lineage, or does not leave", ARCH-0099 C4), holders lists, and for `BothStand` rows their
    /// `versions_seen` and `version_beside` companions.
    pub with: Vec<(RowKey, Row)>,
    /// The large bytes the row uses on the sender ([`CarriedRow::using`]). Through
    /// `crate::receive_with_bytes` the row lands here only with them, in one commit. Not in the layout of format 1: they travel in
    /// [`UNIT_FORMAT_USES_BYTES`], and the digest covers them.
    #[serde(skip)]
    pub uses: Vec<CarriedUse>,
    /// Large bytes used by any `replica.version_beside` rows riding in `with`, keyed by each
    /// version beside's key. Carried in [`UNIT_FORMAT_VERSIONS_BESIDE`] and covered by `digest`.
    #[serde(skip)]
    pub beside_uses: Vec<(RowKey, Vec<CarriedUse>)>,
    pub digest: Id,
}

/// A mark that keeps a row out: the mark row as it stands on the sender, keyed by the marked
/// row's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkUnit {
    /// The key of the mark row (its table is the mark's table; its key is the marked row's key).
    pub key: RowKey,
    pub mark: Row,
    /// Companions riding beside a `BothStand` delete mark: `versions_seen`, unseen
    /// `version_beside` rows, and their lineage/holders. Empty for non-`BothStand` deletes and all
    /// erase marks; carried in [`UNIT_FORMAT_VERSIONS_BESIDE`] and covered by `digest`.
    #[serde(skip)]
    pub with: Vec<(RowKey, Row)>,
    /// Large bytes used by any `replica.version_beside` rows riding in `with`.
    #[serde(skip)]
    pub beside_uses: Vec<(RowKey, Vec<CarriedUse>)>,
    pub digest: Id,
}

/// A row of the catalogue. Pack sits above Replica, so Replica does not read the declaration; it
/// checks that the body is the declaration its content hash pins ("A table is proved by its
/// digest, never by the machine that sent it", ARCH-0086 1.6).
// TRIAL[replica-11]: Replica cannot name Pack's catalogue type; it checks the plain hash of the row's body against the pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogueUnit {
    pub key: RowKey,
    pub row: Row,
    /// The plain content hash of the declaration (`core_base::fingerprint::file_hash` of the body).
    pub pinned: [u8; 32],
}

/// The digest of the rows a unit carries. A row's bytes here are its four parts and, when it names readers, its
/// readers after them (the derive skips an absent field): a row that names none keeps the digest of a build from
/// before, and two rows that differ only in their readers have two digests. Hashed, never read back.
pub(crate) fn digest_of(rows: &[(&RowKey, &Row)]) -> Id {
    let encoded: Vec<Vec<u8>> = rows
        .iter()
        .flat_map(|(k, r)| {
            [
                postcard::to_allocvec(k).expect("a row key encodes"),
                postcard::to_allocvec(r).expect("a row encodes"),
            ]
        })
        .collect();
    let parts: Vec<&[u8]> = encoded.iter().map(Vec::as_slice).collect();
    Id::of(PURPOSE_UNIT_DIGEST, &parts)
}

fn canonical_beside_uses(mut beside_uses: Vec<(RowKey, Vec<CarriedUse>)>) -> Vec<(RowKey, Vec<CarriedUse>)> {
    for (_, uses) in &mut beside_uses {
        uses.sort();
        uses.dedup();
    }
    beside_uses.retain(|(_, uses)| !uses.is_empty());
    beside_uses.sort_by(|(a, _), (b, _)| a.cmp(b));
    beside_uses
}

fn beside_uses_valid(beside_uses: &[(RowKey, Vec<CarriedUse>)]) -> bool {
    beside_uses.windows(2).all(|w| w[0].0 < w[1].0)
        && beside_uses
            .iter()
            .all(|(_, uses)| !uses.is_empty() && uses.windows(2).all(|w| w[0].hash < w[1].hash))
}

impl CarriedRow {
    pub fn new(key: RowKey, row: Row, merge: MergeRule, with: Vec<(RowKey, Row)>) -> CarriedRow {
        let mut c = CarriedRow {
            key,
            row,
            merge,
            with,
            uses: Vec::new(),
            beside_uses: Vec::new(),
            digest: Id::of(PURPOSE_UNIT_DIGEST, &[]),
        };
        c.digest = c.expected_digest();
        c
    }
    /// This row naming the large bytes it uses on the sender, each once, in the order of their hashes.
    pub fn using(mut self, mut uses: Vec<CarriedUse>) -> CarriedRow {
        uses.sort();
        uses.dedup();
        self.uses = uses;
        self.digest = self.expected_digest();
        self
    }
    /// This row naming the large bytes used by any `replica.version_beside` rows riding in `with`.
    pub fn using_beside(mut self, beside_uses: Vec<(RowKey, Vec<CarriedUse>)>) -> CarriedRow {
        self.beside_uses = canonical_beside_uses(beside_uses);
        self.digest = self.expected_digest();
        self
    }
    fn expected_digest(&self) -> Id {
        let mut rows = vec![(&self.key, &self.row)];
        rows.extend(self.with.iter().map(|(k, r)| (k, r)));
        let mut d = digest_of(&rows);
        let rule = postcard::to_allocvec(&self.merge).expect("a merge rule encodes");
        d = Id::of(PURPOSE_UNIT_DIGEST, &[&d.to_stored(), &rule]);
        if !self.uses.is_empty() {
            let uses = postcard::to_allocvec(&self.uses).expect("a use encodes");
            d = Id::of(PURPOSE_UNIT_DIGEST, &[&d.to_stored(), &uses]);
        }
        if !self.beside_uses.is_empty() {
            let beside = postcard::to_allocvec(&self.beside_uses).expect("a beside use encodes");
            d = Id::of(PURPOSE_UNIT_DIGEST, &[&d.to_stored(), &beside]);
        }
        d
    }
    /// The form's check: the digest is the digest of what the unit carries.
    pub fn digest_holds(&self) -> bool {
        self.digest == self.expected_digest()
    }
}

impl MarkUnit {
    pub fn new(key: RowKey, mark: Row) -> MarkUnit {
        let digest = digest_of(&[(&key, &mark)]);
        MarkUnit { key, mark, with: Vec::new(), beside_uses: Vec::new(), digest }
    }
    pub fn with_beside(key: RowKey, mark: Row, with: Vec<(RowKey, Row)>) -> MarkUnit {
        let mut m = MarkUnit {
            key,
            mark,
            with,
            beside_uses: Vec::new(),
            digest: Id::of(PURPOSE_UNIT_DIGEST, &[]),
        };
        m.digest = m.expected_digest();
        m
    }
    pub fn using_beside(mut self, beside_uses: Vec<(RowKey, Vec<CarriedUse>)>) -> MarkUnit {
        self.beside_uses = canonical_beside_uses(beside_uses);
        self.digest = self.expected_digest();
        self
    }
    fn expected_digest(&self) -> Id {
        let mut rows = vec![(&self.key, &self.mark)];
        rows.extend(self.with.iter().map(|(k, r)| (k, r)));
        let mut d = digest_of(&rows);
        if !self.beside_uses.is_empty() {
            let beside = postcard::to_allocvec(&self.beside_uses).expect("a beside use encodes");
            d = Id::of(PURPOSE_UNIT_DIGEST, &[&d.to_stored(), &beside]);
        }
        d
    }
    pub fn digest_holds(&self) -> bool {
        self.digest == self.expected_digest()
    }
    /// The key of the row the mark is about, read from the mark row's key.
    pub fn marked(&self) -> Option<RowKey> {
        marked_by(&self.key)
    }
}

/// The marked row's key, from the key of a mark row: Memory's own inverse for a mark of Memory's
/// table (`row_of_mark_key`, third pass; replica-4 closed); for Replica's delete mark, Replica's
/// layout read back and kept only when it gives the same mark key again. Both fail closed.
pub(crate) fn marked_by(mark_key: &RowKey) -> Option<RowKey> {
    if mark_key.table == core_memory::shapes::TABLE_MARK {
        return core_memory::row_of_mark_key(mark_key);
    }
    let row: RowKey = postcard::from_bytes(&mark_key.key).ok()?;
    (mark_key_in(mark_key.table.clone(), &row) == *mark_key).then_some(row)
}

/// The key of a mark of `row` in `table`: Memory's own key for a mark of Memory's table; for
/// Replica's delete mark (`replica.delete_mark`), Replica's layout, the encoded key of the row.
pub(crate) fn mark_key_in(table: core_base::register::Name, row: &RowKey) -> RowKey {
    if table == core_memory::shapes::TABLE_MARK {
        return core_memory::mark_key_of(row);
    }
    RowKey::new(table, postcard::to_allocvec(row).expect("a row key encodes"))
}

impl CatalogueUnit {
    pub fn new(key: RowKey, row: Row) -> CatalogueUnit {
        let pinned = core_base::fingerprint::file_hash(&row.body);
        CatalogueUnit { key, row, pinned }
    }
    pub fn digest_holds(&self) -> bool {
        core_base::fingerprint::file_hash(&self.row.body) == self.pinned
    }
}

/// The number postcard writes for [`Unit::Act`]: its position among the variants.
const ACT_VARIANT: u8 = 1;

/// A row as a unit holds it: `RowBefore` in formats 1 and 3, `RowWithReaders` in [`UNIT_FORMAT_NAMES_READERS`]. The
/// positional bytes of a unit never come from `Row`'s own derive, whose stored form skips an absent field.
pub(crate) trait RowForm: Sized {
    fn of(row: &Row) -> Self;
    fn into_row(self) -> Row;
}

/// A row in the layout of a build before the readers: kind, place, stamp, body.
#[derive(Serialize, Deserialize)]
pub(crate) struct RowBefore {
    kind: Name,
    place: Place,
    stamp: Stamp,
    #[serde(with = "core_rows::form::bytes")]
    body: Vec<u8>,
}

impl RowForm for RowBefore {
    fn of(row: &Row) -> RowBefore {
        RowBefore { kind: row.kind.clone(), place: row.place, stamp: row.stamp, body: row.body.clone() }
    }
    fn into_row(self) -> Row {
        Row::new(self.kind, self.place, self.stamp, self.body)
    }
}

/// A row with its readers written always, after the four parts (`core_rows::store::row_positional`).
#[derive(Serialize, Deserialize)]
pub(crate) struct RowWithReaders(#[serde(with = "core_rows::store::row_positional")] Row);

impl RowForm for RowWithReaders {
    fn of(row: &Row) -> RowWithReaders {
        RowWithReaders(row.clone())
    }
    fn into_row(self) -> Row {
        self.0
    }
}

/// [`Unit`] with its rows in the form `R`: the same variants in the same order, the same fields.
#[derive(Serialize, Deserialize)]
enum UnitIn<R> {
    Row(CarriedIn<R>),
    Act(SignedAct),
    DeleteMark(MarkIn<R>),
    EraseMark(MarkIn<R>),
    Catalogue(CatalogueIn<R>),
}

#[derive(Serialize, Deserialize)]
struct CarriedIn<R> {
    key: RowKey,
    row: R,
    merge: MergeRule,
    with: Vec<(RowKey, R)>,
    digest: Id,
}

#[derive(Serialize, Deserialize)]
struct MarkIn<R> {
    key: RowKey,
    mark: R,
    digest: Id,
}

#[derive(Serialize, Deserialize)]
struct CatalogueIn<R> {
    key: RowKey,
    row: R,
    pinned: [u8; 32],
}

impl<R: RowForm> UnitIn<R> {
    fn of(unit: &Unit) -> UnitIn<R> {
        let mark = |m: &MarkUnit| MarkIn { key: m.key.clone(), mark: R::of(&m.mark), digest: m.digest };
        match unit {
            Unit::Row(c) => UnitIn::Row(CarriedIn {
                key: c.key.clone(),
                row: R::of(&c.row),
                merge: c.merge,
                with: c.with.iter().map(|(k, r)| (k.clone(), R::of(r))).collect(),
                digest: c.digest,
            }),
            Unit::Act(a) => UnitIn::Act(a.clone()),
            Unit::DeleteMark(m) => UnitIn::DeleteMark(mark(m)),
            Unit::EraseMark(m) => UnitIn::EraseMark(mark(m)),
            Unit::Catalogue(c) => UnitIn::Catalogue(CatalogueIn { key: c.key.clone(), row: R::of(&c.row), pinned: c.pinned }),
        }
    }
    fn into_unit(self) -> Unit {
        let mark = |m: MarkIn<R>| MarkUnit {
            key: m.key,
            mark: m.mark.into_row(),
            with: Vec::new(),
            beside_uses: Vec::new(),
            digest: m.digest,
        };
        match self {
            UnitIn::Row(c) => Unit::Row(CarriedRow {
                key: c.key,
                row: c.row.into_row(),
                merge: c.merge,
                with: c.with.into_iter().map(|(k, r)| (k, r.into_row())).collect(),
                uses: Vec::new(),
                beside_uses: Vec::new(),
                digest: c.digest,
            }),
            UnitIn::Act(a) => Unit::Act(a),
            UnitIn::DeleteMark(m) => Unit::DeleteMark(mark(m)),
            UnitIn::EraseMark(m) => Unit::EraseMark(mark(m)),
            UnitIn::Catalogue(c) => Unit::Catalogue(CatalogueUnit { key: c.key, row: c.row.into_row(), pinned: c.pinned }),
        }
    }
}

/// Wire form of [`UNIT_FORMAT_VERSIONS_BESIDE`]: every row carries readers, row units carry
/// `uses` + `beside_uses`, and `BothStand` delete marks carry `with` + `beside_uses`.
#[derive(Serialize, Deserialize)]
enum UnitV5 {
    Row {
        carried: CarriedIn<RowWithReaders>,
        uses: Vec<CarriedUse>,
        beside_uses: Vec<(RowKey, Vec<CarriedUse>)>,
    },
    DeleteMark {
        key: RowKey,
        mark: RowWithReaders,
        with: Vec<(RowKey, RowWithReaders)>,
        beside_uses: Vec<(RowKey, Vec<CarriedUse>)>,
        digest: Id,
    },
}

fn uses_versions_beside(unit: &Unit) -> bool {
    match unit {
        Unit::Row(c) => {
            c.merge == MergeRule::BothStand
                || c.with.iter().any(|(k, _)| crate::versions_beside::is_versions_beside_table(&k.table))
                || !c.beside_uses.is_empty()
        }
        Unit::DeleteMark(m) => !m.with.is_empty() || !m.beside_uses.is_empty(),
        _ => false,
    }
}

/// True when a row the unit carries (its own, a row beside it, a mark, a catalogue row) names readers.
fn names_readers(unit: &Unit) -> bool {
    match unit {
        Unit::Row(c) => c.row.readers.is_some() || c.with.iter().any(|(_, r)| r.readers.is_some()),
        Unit::Act(_) => false,
        Unit::DeleteMark(m) | Unit::EraseMark(m) => m.mark.readers.is_some() || m.with.iter().any(|(_, r)| r.readers.is_some()),
        Unit::Catalogue(c) => c.row.readers.is_some(),
    }
}

/// The encoding of one unit: the format version, then the unit. An act that names no actor travels in
/// format 1 in the layout a signed act had before it could name one (card T23), byte for byte what a build
/// from before sent and reads; an act that names an actor travels in [`UNIT_FORMAT_NAMES_ACTOR`].
pub fn encode(unit: &Unit) -> Vec<u8> {
    if uses_versions_beside(unit) {
        let v5 = match unit {
            Unit::Row(c) => UnitV5::Row {
                carried: CarriedIn {
                    key: c.key.clone(),
                    row: RowWithReaders::of(&c.row),
                    merge: c.merge,
                    with: c.with.iter().map(|(k, r)| (k.clone(), RowWithReaders::of(r))).collect(),
                    digest: c.digest,
                },
                uses: c.uses.clone(),
                beside_uses: c.beside_uses.clone(),
            },
            Unit::DeleteMark(m) => UnitV5::DeleteMark {
                key: m.key.clone(),
                mark: RowWithReaders::of(&m.mark),
                with: m.with.iter().map(|(k, r)| (k.clone(), RowWithReaders::of(r))).collect(),
                beside_uses: m.beside_uses.clone(),
                digest: m.digest,
            },
            _ => unreachable!("uses_versions_beside holds only for Row and DeleteMark"),
        };
        return [
            vec![UNIT_FORMAT_VERSIONS_BESIDE],
            postcard::to_allocvec(&v5).expect("a v5 unit encodes"),
        ]
        .concat();
    }
    let derived = || postcard::to_allocvec(&UnitIn::<RowBefore>::of(unit)).expect("a unit encodes");
    if names_readers(unit) {
        let uses = match unit {
            Unit::Row(c) => postcard::to_allocvec(&c.uses).expect("a use encodes"),
            _ => Vec::new(),
        };
        return [vec![UNIT_FORMAT_NAMES_READERS], postcard::to_allocvec(&UnitIn::<RowWithReaders>::of(unit)).expect("a unit encodes"), uses].concat();
    }
    match unit {
        Unit::Act(act) => match act.to_layout_before_actor() {
            Some(before) => [vec![UNIT_FORMAT_VERSION, ACT_VARIANT], before].concat(),
            None => [vec![UNIT_FORMAT_NAMES_ACTOR], derived()].concat(),
        },
        Unit::Row(c) if !c.uses.is_empty() => {
            [vec![UNIT_FORMAT_USES_BYTES], derived(), postcard::to_allocvec(&c.uses).expect("a use encodes")].concat()
        }
        _ => [vec![UNIT_FORMAT_VERSION], derived()].concat(),
    }
}

/// Reads one unit. Refused when its format is not this build's or its bytes do not decode.
/// [`UNIT_FORMAT_NAMES_ACTOR`] holds an act that names an actor and nothing else;
/// [`UNIT_FORMAT_USES_BYTES`] a row that names at least one use and nothing else.
pub fn decode(bytes: &[u8]) -> Result<Unit, Refusal> {
    let unreadable = || Refusal::new(words::UNIT_UNREADABLE, "the unit's bytes do not decode");
    let not_read = |v: u8| Refusal::new(words::UNIT_FORMAT, format!("a unit of format {v} is not read by this build"));
    match bytes.split_first() {
        Some((&UNIT_FORMAT_VERSION, rest)) => match rest.split_first() {
            Some((&ACT_VARIANT, act)) => SignedAct::from_layout_before_actor(act).map(Unit::Act).ok_or_else(unreadable),
            _ => match postcard::from_bytes::<UnitIn<RowBefore>>(rest).map(UnitIn::into_unit) {
                Ok(unit) if !uses_versions_beside(&unit) => Ok(unit),
                Ok(_) => Err(not_read(UNIT_FORMAT_VERSION)),
                Err(_) => Err(unreadable()),
            },
        },
        Some((&UNIT_FORMAT_NAMES_ACTOR, rest)) => match postcard::from_bytes(rest) {
            Ok(Unit::Act(act)) if act.body.actor.is_some() => Ok(Unit::Act(act)),
            _ => Err(not_read(UNIT_FORMAT_NAMES_ACTOR)),
        },
        Some((&UNIT_FORMAT_USES_BYTES, rest)) => match postcard::take_from_bytes::<UnitIn<RowBefore>>(rest).map(|(u, uses)| (u.into_unit(), uses)) {
            Ok((Unit::Row(c), uses)) => match postcard::from_bytes::<Vec<CarriedUse>>(uses) {
                // Each hash once, in order, as `CarriedRow::using` writes them: no use is gathered twice.
                Ok(uses) if !uses.is_empty() && uses.windows(2).all(|w| w[0].hash < w[1].hash) => {
                    let unit = Unit::Row(CarriedRow { uses, ..c });
                    if uses_versions_beside(&unit) { Err(not_read(UNIT_FORMAT_USES_BYTES)) } else { Ok(unit) }
                }
                _ => Err(not_read(UNIT_FORMAT_USES_BYTES)),
            },
            _ => Err(not_read(UNIT_FORMAT_USES_BYTES)),
        },
        // Only a unit a row of which names readers, and for a row unit its uses each once in order: the one way
        // this build writes it.
        Some((&UNIT_FORMAT_NAMES_READERS, rest)) => match postcard::take_from_bytes::<UnitIn<RowWithReaders>>(rest).map(|(u, after)| (u.into_unit(), after)) {
            Ok((Unit::Row(c), after)) => match postcard::take_from_bytes::<Vec<CarriedUse>>(after) {
                Ok((uses, [])) if uses.windows(2).all(|w| w[0].hash < w[1].hash) => {
                    let unit = Unit::Row(CarriedRow { uses, ..c });
                    if names_readers(&unit) && !uses_versions_beside(&unit) { Ok(unit) } else { Err(not_read(UNIT_FORMAT_NAMES_READERS)) }
                }
                _ => Err(not_read(UNIT_FORMAT_NAMES_READERS)),
            },
            Ok((unit, [])) if names_readers(&unit) && !uses_versions_beside(&unit) => Ok(unit),
            _ => Err(not_read(UNIT_FORMAT_NAMES_READERS)),
        },
        Some((&UNIT_FORMAT_VERSIONS_BESIDE, rest)) => match postcard::take_from_bytes::<UnitV5>(rest) {
            Ok((UnitV5::Row { carried, uses, beside_uses }, []))
                if uses.windows(2).all(|w| w[0].hash < w[1].hash) && beside_uses_valid(&beside_uses) =>
            {
                let unit = Unit::Row(CarriedRow {
                    key: carried.key,
                    row: carried.row.into_row(),
                    merge: carried.merge,
                    with: carried.with.into_iter().map(|(k, r)| (k, r.into_row())).collect(),
                    uses,
                    beside_uses,
                    digest: carried.digest,
                });
                if uses_versions_beside(&unit) { Ok(unit) } else { Err(not_read(UNIT_FORMAT_VERSIONS_BESIDE)) }
            }
            Ok((UnitV5::DeleteMark { key, mark, with, beside_uses, digest }, []))
                if beside_uses_valid(&beside_uses) =>
            {
                let unit = Unit::DeleteMark(MarkUnit {
                    key,
                    mark: mark.into_row(),
                    with: with.into_iter().map(|(k, r)| (k, r.into_row())).collect(),
                    beside_uses,
                    digest,
                });
                if uses_versions_beside(&unit) { Ok(unit) } else { Err(not_read(UNIT_FORMAT_VERSIONS_BESIDE)) }
            }
            _ => Err(not_read(UNIT_FORMAT_VERSIONS_BESIDE)),
        },
        Some((v, _)) => Err(not_read(*v)),
        None => Err(Refusal::new(words::UNIT_UNREADABLE, "an empty unit")),
    }
}
