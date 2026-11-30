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
use core_rows::store::{Row, RowKey};
use core_vault::SignedAct;
use serde::{Deserialize, Serialize};

/// The version of the encoding below. A new form is added beside the old one, never in its place.
pub const UNIT_FORMAT_VERSION: u8 = 1;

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
    // TRIAL[replica-2]: `KindDecl` has no field for the merge rule; the unit carries it for a machine that does not know the kind yet.
    pub merge: MergeRule,
    /// Rows that land with it in the same commit: its lineage ("a row leaves a machine with its
    /// lineage, or does not leave", ARCH-0099 C4).
    pub with: Vec<(RowKey, Row)>,
    pub digest: Id,
}

/// A mark that keeps a row out: the mark row as it stands on the sender, keyed by the marked
/// row's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkUnit {
    /// The key of the mark row (its table is the mark's table; its key is the marked row's key).
    pub key: RowKey,
    pub mark: Row,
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

/// The digest of the rows a unit carries.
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

impl CarriedRow {
    pub fn new(key: RowKey, row: Row, merge: MergeRule, with: Vec<(RowKey, Row)>) -> CarriedRow {
        let mut c = CarriedRow { key, row, merge, with, digest: Id::of(PURPOSE_UNIT_DIGEST, &[]) };
        c.digest = c.expected_digest();
        c
    }
    fn expected_digest(&self) -> Id {
        let mut rows = vec![(&self.key, &self.row)];
        rows.extend(self.with.iter().map(|(k, r)| (k, r)));
        let mut d = digest_of(&rows);
        let rule = postcard::to_allocvec(&self.merge).expect("a merge rule encodes");
        d = Id::of(PURPOSE_UNIT_DIGEST, &[&d.to_stored(), &rule]);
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
        MarkUnit { key, mark, digest }
    }
    pub fn digest_holds(&self) -> bool {
        self.digest == digest_of(&[(&self.key, &self.mark)])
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

/// The encoding of one unit: the format version, then the unit.
pub fn encode(unit: &Unit) -> Vec<u8> {
    let mut out = vec![UNIT_FORMAT_VERSION];
    out.extend(postcard::to_allocvec(unit).expect("a unit encodes"));
    out
}

/// Reads one unit. Refused when its format is not this build's or its bytes do not decode.
pub fn decode(bytes: &[u8]) -> Result<Unit, Refusal> {
    match bytes.split_first() {
        Some((&UNIT_FORMAT_VERSION, rest)) => {
            postcard::from_bytes(rest).map_err(|_| Refusal::new(words::UNIT_UNREADABLE, "the unit's bytes do not decode"))
        }
        Some((v, _)) => Err(Refusal::new(words::UNIT_FORMAT, format!("a unit of format {v} is not read by this build"))),
        None => Err(Refusal::new(words::UNIT_UNREADABLE, "an empty unit")),
    }
}
