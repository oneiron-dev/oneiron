//! The rows this part of Replica keeps: the state of this copy, the record that an archive was
//! taken, the record of a copy brought back with the rows it retained, the hand-over of the home
//! machine, and the record of a sealed copy for a legal order.

use crate::CopyState;
use crate::copies::KindOfCopy;
use crate::copies::life::HomeState;
use core_base::fingerprint::{Id, Purpose};
use core_machine::MachineId;
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_secret::Signature;
use core_rows::store::{Draft, Expected, Row, RowKey, Stamp, View};
use core_vault::{ActId, VaultId};
use serde::{Deserialize, Serialize};

/// The state of this copy: one row, kept on this machine.
pub const TABLE_COPY_STATE: Name = Name::new("replica.copy_state");
pub const KIND_COPY_STATE: Name = Name::new("replica.copy_state");
/// One row per archive taken out of this vault (step 3, 1.13: "Replica's record that an archive
/// was taken").
pub const TABLE_ARCHIVE_TAKEN: Name = Name::new("replica.archive_taken");
pub const KIND_ARCHIVE_TAKEN: Name = Name::new("replica.archive_taken");
/// One notice per member and archive, also the co-Owners' log of what a Setting carried.
pub const TABLE_EXPORT_NOTICE: Name = Name::new("replica.export_notice");
pub const KIND_EXPORT_NOTICE: Name = Name::new("replica.export_notice");
/// One row per copy brought back (a restore of an image, an archive brought in).
pub const TABLE_BROUGHT_BACK: Name = Name::new("replica.brought_back");
pub const KIND_BROUGHT_BACK: Name = Name::new("replica.brought_back");
/// The rows a copy brought back holds retained, not live: keyed by the record's id, then the
/// row's own key (`core_memory::index::encode_row_key`).
pub const TABLE_RETAINED: Name = Name::new("replica.retained");
pub const KIND_RETAINED_ROW: Name = Name::new("replica.retained_row");
/// One row per hand-over of the home machine.
pub const TABLE_HOME_HANDOVER: Name = Name::new("replica.home_handover");
pub const KIND_HOME_HANDOVER: Name = Name::new("replica.home_handover");
/// The record of a compare with the home machine (card T26), kept by each of the two machines:
/// keyed by the copy compared, then the home. Each machine keeps its own proof.
pub const TABLE_COMPARE_WITH_HOME: Name = Name::new("replica.compare_with_home");
pub const KIND_COMPARE_WITH_HOME: Name = Name::new("replica.compare_with_home");
/// One row per sealed copy made for a legal order: what it covers, never its content.
pub const TABLE_LEGAL_COPY: Name = Name::new("replica.legal_copy");
pub const KIND_LEGAL_COPY: Name = Name::new("replica.legal_copy");

const COPY_STATE_KEY: &[u8] = b"copy";

/// The id of a CopyState when the store has no storage id yet (no first commit).
pub const PURPOSE_NO_STORAGE_ID: Purpose = Purpose::new("replica.no_storage_id");

/// The place of this part's rows. They are about the whole vault or this copy, and Scope has no
/// place for that; the log's place stands in, so that the lead's fix is made in one place.
// TRIAL[replica-copies-2]: no place for "the whole vault" in Scope (as vault-7); the log's place is used.
pub fn copies_place() -> Place {
    core_vault::log::log_place()
}

/// How a restored copy came to join.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JoinedBy {
    /// Its fold came to hold this act, signed by a joined machine, with its own enrolment among
    /// the act's ancestors.
    ThroughJoinedMachine(ActId),
    /// The owner's act that no other machine is left.
    OwnersWord(ActId),
}

/// The row that keeps the state of a copy that came back from an image or an archive. A copy
/// without this row did not come back that way: it is the one machine of a vault made here, or
/// a machine that joined by pairing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyStateRow {
    /// This copy's own storage id (its first commit), never the image's.
    pub storage: Id,
    pub joined: bool,
    /// The storage id of the copy the image or archive was taken from.
    pub image_of: Id,
    /// The record of the copy brought back ([`TABLE_BROUGHT_BACK`]).
    pub brought_back: Id,
    /// This install's own enrolment, once the copy is enrolled as a machine of the vault.
    pub enrolment: Option<ActId>,
    pub joined_by: Option<JoinedBy>,
}

fn copy_state_key() -> RowKey {
    RowKey::new(TABLE_COPY_STATE, COPY_STATE_KEY)
}

pub fn copy_state_row(view: &dyn View) -> Option<(Row, CopyStateRow)> {
    let row = view.get(&copy_state_key())?;
    // TRIAL[join-copy-state-form]: positional still: a test of the Gate's tick writes this row by hand with `Draft::of`.
    let body = row.read()?;
    Some((row, body))
}

pub(crate) fn copy_state_draft(body: &CopyStateRow) -> Draft {
    Draft::of(copy_state_key(), KIND_COPY_STATE, copies_place(), body)
}

pub(crate) fn copy_state_expectation(view: &dyn View) -> (RowKey, Expected) {
    let key = copy_state_key();
    let is = view.get(&key).map(|r| Expected::Version(r.version())).unwrap_or(Expected::Absent);
    (key, is)
}

/// What Run and the Gate must know of this copy (seam 11). Without a row of
/// [`TABLE_COPY_STATE`] the copy did not come back from an image or an archive and counts as
/// joined; a store with no storage id has had no first commit and counts as not joined.
pub fn copy_state(view: &dyn View) -> CopyState {
    match (copy_state_row(view), core_rows::store::read_storage_id(view)) {
        (Some((_, row)), _) => CopyState { storage: row.storage, joined: row.joined },
        (None, Some(storage)) => CopyState { storage, joined: true },
        (None, None) => CopyState { storage: Id::of(PURPOSE_NO_STORAGE_ID, &[]), joined: false },
    }
}

/// The record that an archive was taken out (step 3, 1.13, the export's "Inside").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveTaken {
    /// The fingerprint of the archive's manifest file.
    pub manifest: Id,
    pub at: Moment,
    pub by: Id,
    pub files: u64,
    pub rows: u64,
    /// How many things the manifest lists as missing.
    pub missing: u64,
}

pub(crate) fn archive_taken_draft(body: &ArchiveTaken) -> Draft {
    crate::draft_in_form(RowKey::by_id(TABLE_ARCHIVE_TAKEN, body.manifest), KIND_ARCHIVE_TAKEN, copies_place(), body)
}

/// The counts for one member, without any row content. The manifest names the archive
/// in `ArchiveTaken`; the prefix of the key lets the member find their notices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportNotice {
    pub manifest: Id,
    pub by: Id,
    pub at: Moment,
    pub carried_by_setting: Vec<super::MembersRowsCarried>,
}

impl ExportNotice {
    pub fn draft(&self, person: Id) -> Draft {
        let mut key = person.to_stored().to_vec();
        key.extend_from_slice(&self.manifest.to_stored());
        crate::draft_in_form(
            RowKey::new(TABLE_EXPORT_NOTICE, key),
            KIND_EXPORT_NOTICE,
            copies_place(),
            self,
        )
        .with_readers(Some(core_rows::readers::Readers::named([person])))
    }
}

/// What became of the rows a copy brought back holds retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetainedState {
    /// Nothing was retained.
    Nothing,
    /// Retained, waiting for the owner.
    Open,
    /// The owner approved: the rows are in force.
    InForce,
    /// The owner dropped them.
    Gone,
}

/// The record of a copy brought back: the receipt's content ("The restore report names what
/// came back").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BroughtBack {
    pub id: Id,
    pub from: KindOfCopy,
    /// True for the owner's own verified archive and for a saved image.
    pub own: bool,
    /// The storage id of the copy it was taken from.
    pub source_storage: Id,
    /// The fingerprint of what was brought back: the archive's manifest, or the image's content.
    pub content: Id,
    pub at: Moment,
    pub by: Id,
    pub came_back: u64,
    pub retained: u64,
    pub retained_state: RetainedState,
}

pub(crate) fn brought_back_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_BROUGHT_BACK, id)
}

pub(crate) fn brought_back_draft(body: &BroughtBack) -> Draft {
    crate::draft_in_form(brought_back_key(body.id), KIND_BROUGHT_BACK, copies_place(), body)
}

pub fn brought_back(view: &dyn View, id: Id) -> Option<(Row, BroughtBack)> {
    let row = view.get(&brought_back_key(id))?;
    let body = row.read_in_form().ok()?;
    Some((row, body))
}

/// Why a row came back retained and not live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyRetained {
    /// The archive was not the owner's own (OF-142).
    ArchiveFromSomeoneElse,
    /// Its kind declares `RetainedNotLive` (ARCHIVE-RESTORE-LIVE = B).
    KindRetainedNotLive,
    /// A link whose two ends were not both present (#9131).
    LinkWithoutBothEnds,
}

/// A row held retained: the row whole, with its first stamp, under the record that brought it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetainedRow {
    pub brought_back: Id,
    pub key: RowKey,
    pub kind: Name,
    pub place: Place,
    /// The stamp the row had in the copy it came from.
    pub stamp: Stamp,
    pub body: Vec<u8>,
    pub why: WhyRetained,
    /// The row's readers as the copy held them: they come into force with the row (absent: not held).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readers: Option<core_rows::readers::Readers>,
}

pub(crate) fn retained_key(brought_back: Id, key: &RowKey) -> RowKey {
    let mut k = brought_back.to_stored().to_vec();
    k.extend_from_slice(&core_memory::index::encode_row_key(key));
    RowKey::new(TABLE_RETAINED, k)
}

pub(crate) fn retained_draft(body: &RetainedRow) -> Draft {
    // The retained record holds the row's words: it carries the row's readers too.
    crate::draft_in_form(retained_key(body.brought_back, &body.key), KIND_RETAINED_ROW, copies_place(), body).with_readers(body.readers.clone())
}

/// The rows retained under one record, in key order.
pub fn retained_rows(view: &dyn View, brought_back: Id) -> Vec<(RowKey, RetainedRow)> {
    view.scan(&TABLE_RETAINED, &brought_back.to_stored())
        .into_iter()
        .filter_map(|(k, r)| Some((RowKey::new(TABLE_RETAINED, k), r.read_in_form().ok()?)))
        .collect()
}

/// The writer signs the transition, not just the name of the new Home. The cut is the
/// fingerprint of the compare. Term zero is the predecessor of the first versioned move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandOverTermEvidence {
    pub vault: VaultId,
    pub term: u64,
    pub previous_term: u64,
    pub successor: MachineId,
    pub writer: MachineId,
    pub cut: Id,
    pub valid_from: Moment,
    pub valid_until: Moment,
    pub signature: Signature,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandOverAdoption {
    Adopted {
        term: u64,
    },
    ReplayRejected,
    QuarantinedConflict {
        competing: MachineId,
        term: u64,
        unproved_cut: Id,
    },
}

/// A hand-over of the home machine, as stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandOverRecord {
    pub id: Id,
    pub from: MachineId,
    pub to: MachineId,
    pub state: HomeState,
    /// The fingerprint of the record of the compare it was judged on (card T26).
    pub compare: Id,
    /// The fingerprint of the sealed image A made for B; none when A could not be reached.
    pub image: Option<Id>,
    pub at: Moment,
    /// A's signature over the record's id and the image, made when it froze.
    pub sealed_by_from: Option<Signature>,
    /// B's signature that it took all of it in one write.
    pub adopted_by_to: Option<Signature>,
    /// A's signature that the sealed offer leaves it: only an offer that carries it is adopted, and
    /// while A's own record lacks it no machine was ever able to adopt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_by_from: Option<Signature>,
    /// B's signature that it took the cancel before it adopted: A serves again on this alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_taken_by_to: Option<Signature>,
    /// The picked machine's signature over the pick's id (its two machines and its moment) and the
    /// compare it stands on, made when the owner picked it while the old home was away: an
    /// arriving pick is taken only with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked_by_to: Option<Signature>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub term_evidence: Option<HandOverTermEvidence>,
}

pub(crate) fn handover_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_HOME_HANDOVER, id)
}

pub(crate) fn handover_draft(body: &HandOverRecord) -> Draft {
    crate::draft_in_form(handover_key(body.id), KIND_HOME_HANDOVER, copies_place(), body)
}

/// Every hand-over this copy holds, in key order.
pub fn handovers(view: &dyn View) -> Vec<HandOverRecord> {
    view.scan(&TABLE_HOME_HANDOVER, b"").into_iter().filter_map(|(_, r)| r.read_in_form().ok()).collect()
}

/// The record of a sealed copy for a legal order. It names the order and a fingerprint of what
/// was sealed; the content is only in the separate store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegalCopyRecord {
    pub order: Id,
    pub made: Moment,
    pub rows: u64,
    pub content: Id,
}

pub(crate) fn legal_copy_draft(body: &LegalCopyRecord) -> Draft {
    crate::draft_in_form(RowKey::by_id(TABLE_LEGAL_COPY, body.order), KIND_LEGAL_COPY, copies_place(), body)
}
