//! The saved image: a checkpoint, a backup, or the seal of a hand-over. Sealed in Secret's one
//! envelope format; for a rooted vault it carries Vault's checkpoint header for what it covers.
//! Restored over a live vault by each kind's `OverLive` class, or landed into an empty place.
//!
//! Keys are never in an image: every key is kept by Secret in the keystore, outside the Store, so
//! no row of a view holds one; a custody row holds only sealed bytes and the handle of its key
//! (ARCH-0038 `#key-store`: "A checkpoint carries only sealed bytes and identifiers, never a
//! usable key"). A restore that would take a sealed value whose key the key store neither holds
//! nor records as retired fails closed.

use super::archive::{
    PURPOSE_BROUGHT_BACK, PURPOSE_PENDING_STAMP, index_markers, take_mark_of_copy,
    with_first_stamps,
};
use super::home::{OpenSealedHere, SealForMachine};
use super::pending::Pending;
use super::rows::{
    BroughtBack, CopyStateRow, RetainedState, brought_back_draft, copy_state_draft,
    copy_state_expectation,
};
use super::{
    COPY_BACK_LIFE, CopyBackMove, CopyBackState, KindOfCopy, WholeView, declaration,
    is_empty_place, is_made_again, words,
};
use crate::reach::{
    DELETED_SINCE_THE_COPY, DeletedSinceTheCopy, MarkChain, is_mark_table, kept_out_by,
    kept_out_of_restore, lift_delete_marks,
};
use crate::unit::{RowBefore, RowForm, RowWithReaders};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_memory::WayIn;
use core_rows::scope::Moment;
use core_rows::store::{
    Batch, BlobHash, Change, Draft, Expected, KindDecl, Op, OverLive, Row, RowKey, Stamp,
};
use core_schedule::KnownZones;
use core_secret::custody::{CustodyRecord, TABLE_CUSTODY};
use core_secret::{FileKey, WrapKeyHandle};
use core_vault::checkpoint::{
    Attestation, CheckpointHeader, PURPOSE_CHECKPOINT_IMAGE, QuorumPolicy,
};
use core_vault::log::TABLE_ACT;
use core_vault::{ActId, SignedAct};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What a saved image is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageForm {
    Checkpoint,
    Backup,
    /// What the old home machine seals for the new one.
    HandOver,
}

/// The piece number every image is sealed under. The key must be one kept for images, not the
/// key of a store's files, whose pieces are numbered from zero too.
// TRIAL[replica-copies-7]: Secret's one public seal is FileKey's, bound to a piece number under the purpose of a store file; an image has no purpose of its own.
const IMAGE_PIECE: u64 = 0;

/// A saved image. Sealed: nothing outside Secret opens its rows, and only with the key it was
/// sealed under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedImage {
    pub form: ImageForm,
    /// The storage id of the copy imaged.
    pub storage: Id,
    /// The commit it was read at.
    pub seq: u64,
    pub at: Moment,
    /// For a rooted vault: Vault's header for the acts the image covers, with the attestations
    /// the roots add (`core_vault::checkpoint::attest`).
    pub covers: Option<CheckpointHeader>,
    pub covered: Vec<ActId>,
    pub attestations: Vec<Attestation>,
    /// The fingerprint of the sealed bytes, as a checkpoint header names its image.
    pub content: Id,
    pub(super) sealed: Vec<u8>,
}

impl SavedImage {
    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("an image encodes")
    }
    pub fn from_bytes(bytes: &[u8]) -> Option<SavedImage> {
        postcard::from_bytes(bytes).ok()
    }
    pub fn sealed_len(&self) -> usize {
        self.sealed.len()
    }
}

/// An opened image. Older formats carry neither blobs nor bindings.
pub(crate) struct ImageRows {
    storage: Id,
    seq: u64,
    rows: Vec<(RowKey, Row)>,
    blobs: Vec<(BlobHash, Vec<u8>)>,
    attached_to: Vec<(RowKey, BlobHash)>,
}

/// Format 3 always writes readers. Borrow the large bytes when sealing, own them on open.
#[derive(Serialize, Deserialize)]
struct ImageWithBlobs<B = Vec<u8>> {
    storage: Id,
    seq: u64,
    rows: Vec<(RowKey, RowWithReaders)>,
    blobs: Vec<(BlobHash, B)>,
    attached_to: Vec<(RowKey, BlobHash)>,
}

/// The rows of an image as they are sealed, each row in the form `R` (`crate::unit::RowForm`).
#[derive(Serialize, Deserialize)]
struct ImageRowsIn<R> {
    storage: Id,
    seq: u64,
    rows: Vec<(RowKey, R)>,
}

/// The first byte of the sealed rows of a blob-free image at least one of whose rows names readers (the served floor):
/// every row is written with its readers ALWAYS. With neither blobs nor readers the layout is that of a build from
/// before, byte for byte, which begins with the length of the storage id (33) and never with this byte; a build from
/// before reads this byte as that length and refuses the image as unreadable, so no held row comes back open there.
pub const IMAGE_FORMAT_NAMES_READERS: u8 = 2;
/// The first byte of the plaintext when the image carries large bytes.
pub const IMAGE_FORMAT_WITH_BLOBS: u8 = 3;

fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

/// Seals a full image of a view: every row of every kind, kinds this machine does not know
/// included, except the kinds that declare `not_imaged` (made again on each machine). With a
/// quorum policy and a rooted vault it also carries Vault's checkpoint header for what it covers.
pub fn seal_image(
    view: &dyn WholeView,
    form: ImageForm,
    kinds: &[KindDecl],
    key: &FileKey,
    quorum: Option<QuorumPolicy>,
    at: Moment,
) -> Result<SavedImage, Refusal> {
    seal_image_with_blobs(view, form, kinds, &[], &[], key, quorum, at)
}

/// Seals rows and their large bytes in the same envelope. A blob without a binding has a
/// use of its own. Callers should supply only the blobs of imaged rows and such unbound uses.
#[allow(clippy::too_many_arguments)]
pub fn seal_image_with_blobs(
    view: &dyn WholeView,
    form: ImageForm,
    kinds: &[KindDecl],
    blobs: &[(BlobHash, Vec<u8>)],
    attached_to: &[(RowKey, BlobHash)],
    key: &FileKey,
    quorum: Option<QuorumPolicy>,
    at: Moment,
) -> Result<SavedImage, Refusal> {
    let (storage, plain) = image_plain_with_blobs(view, kinds, blobs, attached_to)?;
    Ok(saved_image(
        view,
        form,
        storage,
        key.seal(IMAGE_PIECE, &plain),
        quorum,
        at,
    ))
}

/// Seals a full image of a view for one machine with Secret's seal for that machine's key (card
/// T26: a fresh key wrapped for its encryption key; no file key leaves this machine). `binding`
/// ties the sealed bytes to the one hand-over they are for.
pub(crate) fn seal_image_for(
    view: &dyn WholeView,
    kinds: &[KindDecl],
    to: MachineId,
    seal: &dyn SealForMachine,
    binding: &[u8],
    at: Moment,
) -> Result<SavedImage, Refusal> {
    let (storage, plain) = image_plain_with_blobs(view, kinds, &[], &[])?;
    Ok(saved_image(
        view,
        ImageForm::HandOver,
        storage,
        seal.seal_for(to, binding, &plain)?,
        None,
        at,
    ))
}

/// Every row of every kind, kinds this machine does not know included, except the kinds that
/// declare `not_imaged` (made again on each machine).
// TRIAL[seam-with-the-home]: card T26 has the hand-over image hold only what the next home lacks (the kinds declared "with the home" and the home's custody); `KindDecl` has no such class yet, so every image carries every row and the restore's `OverLive` classes decide what is taken.
fn image_plain_with_blobs(
    view: &dyn WholeView,
    kinds: &[KindDecl],
    blobs: &[(BlobHash, Vec<u8>)],
    attached_to: &[(RowKey, BlobHash)],
) -> Result<(Id, Vec<u8>), Refusal> {
    let storage = core_rows::store::read_storage_id(view)
        .ok_or_else(|| refuse(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let rows: Vec<(RowKey, Row)> = view
        .every_row()
        .into_iter()
        .filter(|(_, r)| {
            !declaration(kinds, &[], &r.kind).is_some_and(|d| d.over_live == OverLive::NotImaged)
        })
        .collect();
    let seq = view.seq();
    let plain = if !blobs.is_empty() || !attached_to.is_empty() {
        let mut files = BTreeMap::new();
        for (hash, bytes) in blobs {
            if BlobHash::of(bytes) != *hash
                || files.insert(*hash, bytes).is_some_and(|old| old != bytes)
            {
                return Err(bad_image("the bytes disagree with the blob hash"));
            }
        }
        let keys: BTreeSet<_> = rows.iter().map(|(key, _)| key).collect();
        let mut bindings = BTreeSet::new();
        for (key, hash) in attached_to {
            if !files.contains_key(hash) {
                return Err(bad_image("a row names a blob absent from the image"));
            }
            if keys.contains(key) {
                bindings.insert((key.clone(), *hash));
            }
        }
        let image = ImageWithBlobs {
            storage,
            seq,
            rows: rows
                .into_iter()
                .map(|(k, r)| (k, RowWithReaders::of(&r)))
                .collect(),
            blobs: files.into_iter().collect(),
            attached_to: bindings.into_iter().collect(),
        };
        postcard::to_extend(&image, vec![IMAGE_FORMAT_WITH_BLOBS]).expect("an image encodes")
    } else if rows.iter().any(|(_, r)| r.readers.is_some()) {
        let rows = rows
            .iter()
            .map(|(k, r)| (k.clone(), RowWithReaders::of(r)))
            .collect();
        [
            vec![IMAGE_FORMAT_NAMES_READERS],
            postcard::to_allocvec(&ImageRowsIn { storage, seq, rows }).expect("an image encodes"),
        ]
        .concat()
    } else {
        let rows = rows
            .iter()
            .map(|(k, r)| (k.clone(), RowBefore::of(r)))
            .collect();
        postcard::to_allocvec(&ImageRowsIn { storage, seq, rows }).expect("an image encodes")
    };
    Ok((storage, plain))
}

fn saved_image(
    view: &dyn WholeView,
    form: ImageForm,
    storage: Id,
    sealed: Vec<u8>,
    quorum: Option<QuorumPolicy>,
    at: Moment,
) -> SavedImage {
    let content = Id::of(PURPOSE_CHECKPOINT_IMAGE, &[&sealed]);
    let vault = core_vault::log::identity(view).map(|i| i.vault);
    let (covers, covered) = match (vault, quorum) {
        (Some(vault), Some(quorum)) => {
            let ids: BTreeSet<ActId> = core_vault::log::acts(view)
                .iter()
                .map(SignedAct::id)
                .collect();
            let c = core_vault::checkpoint::seal(
                vault,
                core_vault::log::heads(view),
                ids,
                quorum,
                sealed.clone(),
            );
            (Some(c.header), c.covered)
        }
        _ => (None, Vec::new()),
    };
    SavedImage {
        form,
        storage,
        seq: view.seq(),
        at,
        covers,
        covered,
        attestations: Vec::new(),
        content,
        sealed,
    }
}

fn bad_image(why: &str) -> Refusal {
    refuse(words::IMAGE_UNREADABLE, why.to_string())
}

fn check_content(image: &SavedImage) -> Result<(), Refusal> {
    if Id::of(PURPOSE_CHECKPOINT_IMAGE, &[&image.sealed]) != image.content {
        return Err(bad_image(
            "the sealed bytes do not match the image's fingerprint",
        ));
    }
    if image
        .covers
        .as_ref()
        .is_some_and(|h| h.content != image.content)
    {
        return Err(bad_image("the checkpoint header names another image"));
    }
    Ok(())
}

fn rows_of(image: &SavedImage, plain: &[u8]) -> Result<ImageRows, Refusal> {
    fn read<R: RowForm + serde::de::DeserializeOwned>(plain: &[u8]) -> Option<ImageRows> {
        let rows = postcard::from_bytes::<ImageRowsIn<R>>(plain).ok()?;
        Some(ImageRows {
            storage: rows.storage,
            seq: rows.seq,
            rows: rows
                .rows
                .into_iter()
                .map(|(k, r)| (k, r.into_row()))
                .collect(),
            blobs: Vec::new(),
            attached_to: Vec::new(),
        })
    }
    let rows = match plain.split_first() {
        Some((&IMAGE_FORMAT_WITH_BLOBS, rest)) => {
            let (img, trailing) = postcard::take_from_bytes::<ImageWithBlobs>(rest)
                .map_err(|_| bad_image("the image with blobs does not read"))?;
            if !trailing.is_empty() || img.blobs.is_empty() {
                return Err(bad_image("expected one image carrying blobs"));
            }
            let mut hashes = BTreeSet::new();
            for (hash, bytes) in &img.blobs {
                if !hashes.insert(*hash) || BlobHash::of(bytes) != *hash {
                    return Err(bad_image(
                        "a blob hash is repeated or disagrees with its bytes",
                    ));
                }
            }
            if img.attached_to.iter().any(|(_, h)| !hashes.contains(h)) {
                return Err(bad_image("a row names a blob absent from the image"));
            }
            Some(ImageRows {
                storage: img.storage,
                seq: img.seq,
                rows: img
                    .rows
                    .into_iter()
                    .map(|(k, r)| (k, r.into_row()))
                    .collect(),
                blobs: img.blobs,
                attached_to: img.attached_to,
            })
        }
        // Format 2 is only for an image at least one row of which names readers.
        Some((&IMAGE_FORMAT_NAMES_READERS, rest)) => {
            read::<RowWithReaders>(rest).filter(|i| i.rows.iter().any(|(_, r)| r.readers.is_some()))
        }
        _ => read::<RowBefore>(plain),
    }
    .ok_or_else(|| bad_image("the image's rows do not read"))?;
    if rows.storage != image.storage || rows.seq != image.seq {
        return Err(bad_image(
            "the image's rows are of another copy or moment than its header",
        ));
    }
    Ok(rows)
}

fn open_image(image: &SavedImage, key: &FileKey) -> Result<ImageRows, Refusal> {
    check_content(image)?;
    rows_of(
        image,
        &key.open(IMAGE_PIECE, &image.sealed)
            .ok_or_else(|| bad_image("the image does not open under this key"))?,
    )
}

/// Opens an image sealed for this machine ([`seal_image_for`]) with this machine's keystore.
pub(crate) fn open_image_here(
    image: &SavedImage,
    opener: &dyn OpenSealedHere,
    binding: &[u8],
) -> Result<ImageRows, Refusal> {
    check_content(image)?;
    rows_of(
        image,
        &opener
            .open_sealed(binding, &image.sealed)
            .ok_or_else(|| bad_image("the image was not sealed for this machine"))?,
    )
}

/// What the key store holds, as a value the Gate takes from Secret: the wrapping keys it holds,
/// and those it records as retired (an erase reported complete).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyCustody {
    pub held: BTreeSet<WrapKeyHandle>,
    pub retired: BTreeSet<WrapKeyHandle>,
}

/// What the Gate hands to a restore besides the view and the image.
pub struct RestoreFacts<'a> {
    pub kinds: &'a [KindDecl],
    pub custody: &'a KeyCustody,
    pub now: Moment,
    /// The owner, or disaster recovery, who restores.
    pub by: Id,
    /// The zone rules this machine knows, for Schedule's rebase: a stored wall time whose zone is
    /// not among them refuses the whole restore with Schedule's word (`schedule.zone_not_known`).
    pub zones: &'a KnownZones,
}

/// The steps of a restore, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreStep {
    AuthorityLog,
    Rows,
    IndexMarkers,
    Schedules,
    Record,
}

/// What a restore did, by kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreReport {
    pub brought_back: Option<Id>,
    /// Rows the image's content was taken for.
    pub taken: BTreeMap<Name, u64>,
    /// Live rows that stood.
    pub stood: BTreeMap<Name, u64>,
    /// Rows of a kind whose live rows stand over an image (`OverLive::Live`: Secret's custody among them) that the
    /// image holds and the live vault does not: none comes back and none is a live row that stood (ARCH-0069,
    /// restore masking: custody the live copy lacks is no live custody).
    pub image_only_left_out: BTreeMap<Name, u64>,
    /// Rows made again on this machine, not taken from the image.
    pub made_again: BTreeMap<Name, u64>,
    /// Rows that do not come back: a choice of another install (RP-16).
    pub install_choices_left_out: BTreeMap<Name, u64>,
    /// Rows an erase destroyed here since the image (ME-9).
    pub erased_since: BTreeMap<Name, u64>,
    /// Custody rows whose key was retired since the image: they stay out.
    pub custody_retired: u64,
    /// Signed acts the image held and the live log lacked, taken in through the frame (VA-8).
    pub acts_taken_in: u64,
    /// Rows of kinds this machine does not know, landed untouched.
    pub unknown_kinds_kept: BTreeMap<Name, u64>,
    /// Rows a delete mark keeps out, here or in the image itself (RP-3 by this way in too).
    pub deleted_since: BTreeMap<Name, u64>,
    /// Marks of the image that were stronger than the mark here, or that this vault lacked, joined
    /// in (a mark never weakens; RP-3).
    pub marks_joined: u64,
    /// The highest revision of the policy of encryption that an act of the image's log states, with the moment of
    /// that act (the switch's design, part 15, R7): what the Owner is shown before he states the policy again on a
    /// copy that joins on his word. `None`: no act of the image states one (revision 1, the build's default, stood).
    pub backup_policy: Option<(u64, Moment)>,
}

/// A restore: its report and its batches in order. The Gate joins them, in order, into one commit: the change of
/// [`Restored::into_change`], never [`Restored::batch`] under one stamp. A row taken from the image keeps the stamp
/// it had there, the stamp it was judged by (need ART-N5): stamped by the restoring act, a row of an image that
/// predates a delete would outlive the delete's mark (ordered by stamps) on a machine the mark has not reached yet,
/// and be served again on every machine.
#[derive(Debug)]
pub struct Restored {
    pub report: RestoreReport,
    pub steps: Vec<(RestoreStep, Batch)>,
    /// The stamp each row taken from the image had there (second pass).
    pub first_stamps: BTreeMap<RowKey, Stamp>,
    /// Large bytes to stage before applying `into_change_with_blobs`.
    pub blobs: Vec<(BlobHash, Vec<u8>)>,
    /// Only bindings to rows taken from this image.
    pub attached_to: Vec<(RowKey, BlobHash)>,
}

impl Restored {
    fn from_landed(
        report: RestoreReport,
        steps: Vec<(RestoreStep, Batch)>,
        first_stamps: BTreeMap<RowKey, Stamp>,
        landed: &[(RowKey, Name)],
        mut img: ImageRows,
    ) -> Self {
        if !img.attached_to.is_empty() {
            // Remember attribution BEFORE filtering: dropping a row must never turn its
            // bytes into an unbound use, even when all the rows sharing them stay out.
            let landed_keys: BTreeSet<_> = landed.iter().map(|(k, _)| k).collect();
            let attributed_hashes: BTreeSet<_> = img.attached_to.iter().map(|(_, h)| *h).collect();
            img.attached_to.retain(|(k, _)| landed_keys.contains(k));
            let bound: BTreeSet<_> = img.attached_to.iter().map(|(_, h)| *h).collect();
            img.blobs
                .retain(|(h, _)| bound.contains(h) || !attributed_hashes.contains(h));
        }
        Self {
            report,
            steps,
            first_stamps,
            blobs: img.blobs,
            attached_to: img.attached_to,
        }
    }

    /// Every step's batch, joined in order, for a caller that reads it. Applied under one stamp, its rows would
    /// lose their first stamps: apply [`Restored::into_change`].
    pub fn batch(&self) -> Batch {
        self.steps
            .iter()
            .fold(Batch::new(), |b, (_, s)| b.and(s.clone()))
    }
    /// The one change of the restore, each row taken from the image under the stamp it had there
    /// (see `BroughtIn::into_change`).
    pub fn into_change(&self, stamp: &Stamp) -> Change {
        with_first_stamps(self.batch(), stamp, &self.first_stamps)
    }

    /// Bind the staged bytes after their rows. An unbound file needs just one use, even
    /// when restoring the same image over this store again.
    pub fn into_change_with_blobs(
        &self,
        stamp: &Stamp,
        existing_blobs: &BTreeSet<BlobHash>,
    ) -> Change {
        let mut change = self.into_change(stamp);
        let mut rows = BTreeMap::<BlobHash, Vec<&RowKey>>::new();
        for (key, hash) in &self.attached_to {
            rows.entry(*hash).or_default().push(key);
        }
        for &(hash, _) in &self.blobs {
            if let Some(keys) = rows.remove(&hash) {
                for key in keys {
                    change.ops.push(Op::UseBlobFor {
                        key: key.clone(),
                        hash,
                    });
                }
            } else if !existing_blobs.contains(&hash) {
                change.ops.push(Op::UseBlob { hash });
            }
        }
        change
    }
}

fn count(map: &mut BTreeMap<Name, u64>, kind: &Name) {
    *map.entry(kind.clone()).or_default() += 1;
}

/// Whether a custody row of the image may come back: `Ok(true)` it may, `Ok(false)` its key was
/// retired (an erase since), `Err` the key store has no word of its key: fail closed.
fn custody_allows(row: &Row, custody: &KeyCustody) -> Result<bool, Refusal> {
    let record: CustodyRecord = row.read().ok_or_else(|| {
        refuse(
            words::CUSTODY_MISSING,
            "a custody row of the image does not read",
        )
    })?;
    let mut allowed = true;
    for v in record.versions.iter().filter(|v| v.sealed.is_some()) {
        if custody.retired.contains(&v.wrap) {
            allowed = false;
        } else if !custody.held.contains(&v.wrap) {
            return Err(refuse(
                words::CUSTODY_MISSING,
                "a sealed value of the image needs a key the key store does not hold",
            ));
        }
    }
    Ok(allowed)
}

fn differs(a: Option<&Row>, b: Option<&Row>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(a), Some(b)) => a.kind != b.kind || a.place != b.place || a.body != b.body,
        _ => true,
    }
}

fn record(
    view: &dyn WholeView,
    image: &SavedImage,
    facts: &RestoreFacts<'_>,
    came_back: u64,
) -> Result<(Id, Stamp, BroughtBack), Refusal> {
    let storage = core_rows::store::read_storage_id(view)
        .ok_or_else(|| refuse(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let id = Id::of(
        PURPOSE_BROUGHT_BACK,
        &[
            &image.content.to_stored(),
            &storage.to_stored(),
            &facts.now.0.to_le_bytes(),
        ],
    );
    let stamp = Stamp {
        who: facts.by,
        when: facts.now,
        basis: Id::of(PURPOSE_PENDING_STAMP, &[&id.to_stored()]),
        machine: storage,
    };
    let rec = BroughtBack {
        id,
        from: KindOfCopy::SavedImage,
        own: true,
        source_storage: image.storage,
        content: image.content,
        at: facts.now,
        by: facts.by,
        came_back,
        retained: 0,
        retained_state: RetainedState::Nothing,
    };
    Ok((id, stamp, rec))
}

fn acts_of(rows: &[(RowKey, Row)]) -> Vec<SignedAct> {
    let acts: Vec<SignedAct> = rows
        .iter()
        .filter(|(k, _)| k.table == TABLE_ACT)
        .filter_map(|(_, r)| core_vault::log::read_act(r))
        .collect();
    let order = core_vault::fold_order(&acts, &BTreeSet::new());
    let by_id: BTreeMap<ActId, &SignedAct> = acts.iter().map(|a| (a.id(), a)).collect();
    order
        .acts
        .iter()
        .chain(&order.unresolved)
        .filter_map(|id| by_id.get(id).map(|a| (*a).clone()))
        .collect()
}

/// Restores a saved image over a live vault (step 3, 1.13, the first row). Per kind, what it
/// declared: `content` takes the image's rows; `live` keeps the live rows; `not_imaged` rows are
/// made again; `refuse`: a row that differs refuses the restore before anything is written. A kind
/// no declaration names counts as `refuse`. Signed acts made since the image stand; an act the
/// image holds and the live log lacks comes in through the frame (VA-8). A row an erase destroyed
/// never comes back (ME-9), and a choice of another install is not brought into force (RP-16).
pub fn restore_over_live(
    view: &dyn WholeView,
    image: &SavedImage,
    key: &FileKey,
    facts: &RestoreFacts<'_>,
) -> Result<Restored, Refusal> {
    restore_over_live_under(view, image, key, facts, DELETED_SINCE_THE_COPY)
}

/// [`restore_over_live`] under one reading of replica-19 (the tests run both; the crate runs the
/// one in force, [`DELETED_SINCE_THE_COPY`]).
pub(crate) fn restore_over_live_under(
    view: &dyn WholeView,
    image: &SavedImage,
    key: &FileKey,
    facts: &RestoreFacts<'_>,
    reading: DeletedSinceTheCopy,
) -> Result<Restored, Refusal> {
    restore_opened(view, image, open_image(image, key)?, facts, reading)
}

/// The image's holders list at `key` without every person whose erase stands here, under the image's stamp; `None`
/// for a row that is not a holders list or one that names no such person (it comes back as the image holds it).
fn list_without_the_erased(view: &dyn WholeView, key: &RowKey, imaged: &Row) -> Option<Row> {
    use core_memory::Body;
    let list = imaged
        .body::<core_rows::memory::Holders>()
        .filter(|_| key.table == core_rows::memory::TABLE_HOLDERS)?;
    let live = crate::receive::without_the_erased(view, &list);
    (live != list).then(|| {
        Row::new(
            imaged.kind.clone(),
            imaged.place,
            imaged.stamp,
            core_memory::stored::bytes(&live),
        )
        .with_readers(imaged.readers.clone())
    })
}

/// Resolves the `KindDecl` (and kind name, when unambiguous) for a `BothStand` target key.
/// Checks direct row / `version_beside` / `Mark::kept_kind` evidence first, then falls back to
/// `kinds` by `target.table` (so deleted plain-table `BothStand` rows with `TABLE_DELETE_MARK` +
/// `versions_seen`, or legacy `Mark::Deleted` with `kind == None`, resolve to their declared
/// `OverLive` class while unknown or conflicting kinds remain fail-closed `OverLive::Refuse`).
pub(super) fn resolve_both_stand_decl<'a>(
    kinds: &'a [KindDecl],
    target: &RowKey,
    live: &BTreeMap<RowKey, Row>,
    imaged: &BTreeMap<RowKey, Row>,
    all_vb_keys: &BTreeSet<RowKey>,
    mem_mk: &RowKey,
) -> (Option<Name>, Option<&'a KindDecl>) {
    let mut explicit_kinds: BTreeSet<Name> = BTreeSet::new();
    if let Some(r) = imaged.get(target) {
        explicit_kinds.insert(r.kind.clone());
    }
    if let Some(r) = live.get(target) {
        explicit_kinds.insert(r.kind.clone());
    }
    for vk in all_vb_keys {
        for map in [imaged, live] {
            if let Some(r) = map.get(vk)
                && let Ok(vb) = r.read_in_form::<crate::versions_beside::VersionBeside>()
                && vb.key == *target
            {
                explicit_kinds.insert(vb.row.kind);
            }
        }
    }
    let imaged_mark_kind = imaged
        .get(mem_mk)
        .and_then(|r| r.read::<core_memory::Mark>())
        .and_then(|m| m.kept_kind().cloned());
    let live_mark_kind = live
        .get(mem_mk)
        .and_then(|r| r.read::<core_memory::Mark>())
        .and_then(|m| m.kept_kind().cloned());
    if let Some(kind) = imaged_mark_kind {
        explicit_kinds.insert(kind);
    }
    if let Some(kind) = live_mark_kind {
        explicit_kinds.insert(kind);
    }
    if !explicit_kinds.is_empty() {
        if explicit_kinds.len() > 1 {
            return (None, None);
        }
        let kind = explicit_kinds.into_iter().next().expect("non-empty");
        let Some(decl) = declaration(kinds, &[], &kind) else {
            return (None, None);
        };
        if decl.written_apart != core_rows::store::WrittenApart::BothStand
            || decl.over_live == OverLive::Refuse
        {
            return (None, None);
        }
        return (Some(kind), Some(decl));
    }
    let bs_decls: Vec<&KindDecl> = kinds
        .iter()
        .filter(|d| {
            d.table == target.table && d.written_apart == core_rows::store::WrittenApart::BothStand
        })
        .collect();
    if bs_decls.len() == 1 {
        let decl = bs_decls[0];
        if decl.over_live == OverLive::Refuse {
            return (None, None);
        }
        return (Some(decl.name.clone()), Some(decl));
    }
    if bs_decls.len() > 1 {
        let first = bs_decls[0];
        if first.over_live != OverLive::Refuse
            && bs_decls
                .iter()
                .all(|d| d.over_live == first.over_live && d.travels() == first.travels())
        {
            return (None, Some(first));
        }
        return (None, None);
    }
    (None, None)
}

/// The restore over a live vault of an image already opened.
pub(crate) fn restore_opened(
    view: &dyn WholeView,
    image: &SavedImage,
    img: ImageRows,
    facts: &RestoreFacts<'_>,
    reading: DeletedSinceTheCopy,
) -> Result<Restored, Refusal> {
    COPY_BACK_LIFE.go(
        CopyBackState::SavedImageOverLiveVault,
        CopyBackMove::Restore,
        CopyBackState::LiveVaultWithImageContent,
    )?;
    let here = core_rows::store::read_storage_id(view)
        .ok_or_else(|| refuse(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let same_install = img.storage == here;
    let live: BTreeMap<RowKey, Row> = view.every_row().into_iter().collect();
    let imaged: BTreeMap<RowKey, Row> = img.rows.iter().cloned().collect();
    let keys: BTreeSet<&RowKey> = live.keys().chain(imaged.keys()).collect();
    // A delete mark of the image keeps its row out by this way in too (RP-3), and the image's
    // marks are joined with this vault's by strength, never taken over them. A delete of this
    // vault since the image was taken: the reading of replica-19.
    let kept_by_image = kept_out_by(imaged.iter());
    let kept = |key: &RowKey, stamp: &Stamp| {
        kept_out_of_restore(view, key, stamp, reading).is_err()
            || kept_by_image.keeps_out(key, stamp)
    };
    let mut report = RestoreReport::default();
    let mut puts = Vec::new();
    let mut marks = Vec::new();
    let mut acts = Vec::new();
    // Collect BothStand target keys that exist in BOTH live and imaged (or carry versions_seen /
    // version_beside in either, or an imaged delete mark against a live BothStand row) so they
    // respect OverLive and join cleanly by the BothStand rule.
    let mut both_stand_targets: BTreeSet<RowKey> = BTreeSet::new();
    for (k, r) in live.iter().chain(imaged.iter()) {
        if let Some(target) = crate::versions_beside::row_of_seen_key(k) {
            both_stand_targets.insert(target);
        } else if let Some((target, _)) = crate::versions_beside::parse_version_beside_key(k) {
            both_stand_targets.insert(target);
        } else if declaration(facts.kinds, &[], &r.kind)
            .is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
            && live.contains_key(k)
            && imaged.contains_key(k)
        {
            both_stand_targets.insert(k.clone());
        } else if is_mark_table(k)
            && let Some(target) = crate::unit::marked_by(k)
            && (k.table == crate::TABLE_DELETE_MARK
                || matches!(
                    r.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                ))
            && live
                .get(&target)
                .or_else(|| imaged.get(&target))
                .and_then(|tr| declaration(facts.kinds, &[], &tr.kind))
                .is_some_and(|d| d.written_apart == core_rows::store::WrittenApart::BothStand)
        {
            both_stand_targets.insert(target);
        }
    }

    let mut handled_both_stand: BTreeSet<RowKey> = BTreeSet::new();
    let mut removed_both_stand: Vec<RowKey> = Vec::new();
    let mut removed_companions: Vec<RowKey> = Vec::new();
    for target in &both_stand_targets {
        let sk = crate::versions_beside::seen_key(target);
        let prefix = crate::versions_beside::version_beside_prefix(target);
        let all_vb_keys: BTreeSet<RowKey> = live
            .keys()
            .chain(imaged.keys())
            .filter(|k| {
                k.table == crate::versions_beside::TABLE_VERSION_BESIDE
                    && k.key.starts_with(&prefix)
                    && crate::versions_beside::parse_version_beside_key(k)
                        .is_some_and(|(t, _)| t == *target)
            })
            .cloned()
            .collect();
        let mem_mk = core_memory::mark_key_of(target);
        let rep_mk = crate::unit::mark_key_in(crate::TABLE_DELETE_MARK, target);
        let imaged_delete_mark = imaged
            .get(&mem_mk)
            .filter(|r| {
                matches!(
                    r.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                )
            })
            .or_else(|| imaged.get(&rep_mk));
        let (target_kind, decl) =
            resolve_both_stand_decl(facts.kinds, target, &live, &imaged, &all_vb_keys, &mem_mk);
        let mark_all_handled = |handled: &mut BTreeSet<RowKey>, include_companions: bool| {
            handled.insert(target.clone());
            handled.insert(sk.clone());
            if include_companions {
                handled.insert(core_memory::lineage_key(target));
                handled.insert(core_memory::holders_key(target));
            }
            for vk in &all_vb_keys {
                handled.insert(vk.clone());
                if include_companions {
                    handled.insert(core_memory::lineage_key(vk));
                    handled.insert(core_memory::holders_key(vk));
                }
            }
        };

        // Respect OverLive before running the BothStand join.
        match decl.map(|d| d.over_live).unwrap_or(OverLive::Refuse) {
            OverLive::Refuse => {
                if core_memory::admit_way_in(view, target, WayIn::RestoreFromBackup).is_ok() {
                    let target_differs = differs(imaged.get(target), live.get(target))
                        && !imaged
                            .get(target)
                            .or_else(|| live.get(target))
                            .is_some_and(|r| kept(target, &r.stamp));
                    let meta_differs = differs(imaged.get(&sk), live.get(&sk))
                        || all_vb_keys
                            .iter()
                            .any(|vk| differs(imaged.get(vk), live.get(vk)));
                    if target_differs || meta_differs {
                        return Err(refuse(
                            words::RESTORE_REFUSED,
                            format!("a row of {} differs from the image", target.table),
                        ));
                    }
                }
                mark_all_handled(&mut handled_both_stand, true);
                continue;
            }
            OverLive::NotImaged => {
                if let Some(ref k) = target_kind {
                    count(&mut report.made_again, k);
                }
                mark_all_handled(&mut handled_both_stand, true);
                continue;
            }
            OverLive::Live => {
                if let Some(ref k) = target_kind {
                    if live.contains_key(target) {
                        count(&mut report.stood, k);
                    } else if imaged.contains_key(target) {
                        count(&mut report.image_only_left_out, k);
                    }
                }
                mark_all_handled(&mut handled_both_stand, true);
                continue;
            }
            OverLive::Content => {}
        }

        if decl.is_some_and(|d| !d.travels()) && !same_install {
            if let Some(ref k) = target_kind
                && imaged.contains_key(target)
            {
                count(&mut report.install_choices_left_out, k);
            }
            mark_all_handled(&mut handled_both_stand, true);
            continue;
        }
        let imaged_erased = imaged.get(&mem_mk).is_some_and(|r| {
            matches!(
                r.read::<core_memory::Mark>(),
                Some(core_memory::Mark::Erased { .. })
            )
        });
        if imaged_erased
            || core_memory::admit_way_in(view, target, WayIn::RestoreFromBackup).is_err()
        {
            if !imaged_erased
                && let Some(ir) = imaged.get(target)
                && differs(Some(ir), live.get(target))
            {
                count(&mut report.erased_since, &ir.kind);
            }
            mark_all_handled(&mut handled_both_stand, true);
            continue;
        }

        let live_state = crate::versions_beside::read_local_state(view, target);
        let local_live_id = live
            .get(target)
            .map(crate::versions_beside::VersionId::of_row);
        let local_beside_map: BTreeMap<crate::versions_beside::VersionId, RowKey> =
            crate::versions_beside::read_beside(view, target)
                .into_iter()
                .map(|(vk, vid, _)| (vid, vk))
                .collect();
        let mut img_state = crate::versions_beside::KeyState::default();
        let mut imaged_live_id: Option<crate::versions_beside::VersionId> = None;
        let mut any_kept_out = false;
        if let Some(ir) = imaged.get(target) {
            if !kept_by_image.keeps_out(target, &ir.stamp) {
                let vid = crate::versions_beside::VersionId::of_row(ir);
                imaged_live_id = Some(vid);
                img_state.record(vid.machine, vid.moment);
                img_state.versions.insert(vid, ir.clone());
            } else {
                any_kept_out = true;
            }
        }
        let mut imaged_beside_map: BTreeMap<crate::versions_beside::VersionId, RowKey> =
            BTreeMap::new();
        for ik in &all_vb_keys {
            if let Some(ir) = imaged.get(ik)
                && let Ok(vb) = ir.read_in_form::<crate::versions_beside::VersionBeside>()
                && vb.key == *target
            {
                if kept_by_image.keeps_out(target, &vb.row.stamp) {
                    any_kept_out = true;
                } else {
                    let vid = crate::versions_beside::VersionId::of_row(&vb.row);
                    imaged_beside_map.insert(vid, ik.clone());
                    img_state.record(vid.machine, vid.moment);
                    img_state.versions.insert(vid, vb.row);
                }
            }
        }
        if let Some(sr) = imaged.get(&sk)
            && let Ok(vs) = sr.read_in_form::<crate::versions_beside::VersionsSeen>()
        {
            if !any_kept_out {
                for (m, t) in vs.seen {
                    img_state.record(m, t);
                }
            }
            for d in vs.deletes {
                img_state.record(d.machine, d.moment);
                img_state.deletes.insert(d);
            }
        }
        if imaged_live_id.is_none()
            && img_state.deletes.is_empty()
            && let Some(mrow) = imaged_delete_mark
        {
            let did = crate::versions_beside::VersionId::of_stamp(&mrow.stamp);
            img_state.record(did.machine, did.moment);
            img_state.deletes.insert(did);
        }
        if img_state.versions.is_empty()
            && img_state.deletes.is_empty()
            && img_state.seen.is_empty()
        {
            if imaged.contains_key(target) {
                handled_both_stand.insert(core_memory::lineage_key(target));
                handled_both_stand.insert(core_memory::holders_key(target));
            }
            continue;
        }
        let joined = crate::versions_beside::join_states(&live_state, &img_state, |_| true);
        let (winner, beside) = crate::versions_beside::winner_and_beside(&joined);
        mark_all_handled(&mut handled_both_stand, true);

        let place_companions = |vid: crate::versions_beside::VersionId,
                                dest_key: &RowKey,
                                puts: &mut Vec<(RowKey, Row, Option<Id>)>,
                                removed_companions: &mut Vec<RowKey>,
                                report: &mut RestoreReport| {
            let local_src: Option<&RowKey> = if local_live_id == Some(vid) {
                Some(target)
            } else {
                local_beside_map.get(&vid)
            };
            let imaged_src: Option<&RowKey> = if imaged_live_id == Some(vid) {
                Some(target)
            } else {
                imaged_beside_map.get(&vid)
            };
            let local_lin = local_src.and_then(|src| live.get(&core_memory::lineage_key(src)));
            let imaged_lin = imaged_src.and_then(|src| imaged.get(&core_memory::lineage_key(src)));
            let dest_lk = core_memory::lineage_key(dest_key);
            match crate::versions_beside::resolve_version_lineage(view, local_lin, imaged_lin) {
                Some(resolved) => {
                    if live.get(&dest_lk) != Some(&resolved) {
                        count(&mut report.taken, &resolved.kind);
                        let prev = live.get(&dest_lk).map(Row::version);
                        puts.push((dest_lk, resolved, prev));
                    }
                }
                None => {
                    if live.contains_key(&dest_lk) {
                        removed_companions.push(dest_lk);
                    }
                }
            }
            let local_h = local_src.and_then(|src| live.get(&core_memory::holders_key(src)));
            let imaged_h = imaged_src.and_then(|src| imaged.get(&core_memory::holders_key(src)));
            let dest_hk = core_memory::holders_key(dest_key);
            match crate::versions_beside::resolve_version_holders(view, local_h, imaged_h) {
                Some(resolved) => {
                    if live.get(&dest_hk) != Some(&resolved) {
                        count(&mut report.taken, &resolved.kind);
                        let prev = live.get(&dest_hk).map(Row::version);
                        puts.push((dest_hk, resolved, prev));
                    }
                }
                None => {
                    if live.contains_key(&dest_hk) {
                        removed_companions.push(dest_hk);
                    }
                }
            }
        };

        let mut target_put = false;
        if let Some((win_id, win_row)) = winner {
            if Some(win_row) != live.get(target) {
                count(&mut report.taken, &win_row.kind);
                puts.push((
                    target.clone(),
                    win_row.clone(),
                    live.get(target).map(Row::version),
                ));
                target_put = true;
            }
            place_companions(
                win_id,
                target,
                &mut puts,
                &mut removed_companions,
                &mut report,
            );
        } else if live.contains_key(target)
            || live.contains_key(&core_memory::lineage_key(target))
            || live.contains_key(&core_memory::holders_key(target))
        {
            removed_both_stand.push(target.clone());
        }

        if joined.deletes.is_empty() {
            // Stale delete mark already observed & lifted by the BothStand join: skip in mark loop.
            // Genuine Erase and Redacted marks are never suppressed.
            handled_both_stand.insert(rep_mk.clone());
            let imaged_non_deleted_mark = imaged.get(&mem_mk).is_some_and(|r| {
                !matches!(
                    r.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                )
            });
            let live_deleted_mark = live.get(&mem_mk).is_some_and(|r| {
                matches!(
                    r.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                )
            });
            if !imaged_non_deleted_mark
                && (imaged.contains_key(&mem_mk) || (winner.is_some() && live_deleted_mark))
            {
                handled_both_stand.insert(mem_mk.clone());
            }
            if winner.is_some() && (reading == DeletedSinceTheCopy::StaysDeleted || !target_put) {
                if live_deleted_mark && !imaged_non_deleted_mark {
                    removed_companions.push(mem_mk.clone());
                }
                if live.contains_key(&rep_mk) {
                    removed_companions.push(rep_mk.clone());
                }
            }
        }

        let mut kept_vb_keys: BTreeSet<RowKey> = BTreeSet::new();
        for (vid, brow) in &beside {
            let (vb_key, vb_outer) = crate::versions_beside::version_beside_row(target, brow);
            kept_vb_keys.insert(vb_key.clone());
            handled_both_stand.insert(vb_key.clone());
            handled_both_stand.insert(core_memory::lineage_key(&vb_key));
            handled_both_stand.insert(core_memory::holders_key(&vb_key));
            if live.get(&vb_key) != Some(&vb_outer) {
                count(&mut report.taken, &vb_outer.kind);
                let prev_ver = live.get(&vb_key).map(Row::version);
                puts.push((vb_key.clone(), vb_outer, prev_ver));
            }
            place_companions(
                *vid,
                &vb_key,
                &mut puts,
                &mut removed_companions,
                &mut report,
            );
        }
        // Delete superseded live version_beside rows (and their companion lineage/holders), and
        // suppress restoring companions of superseded imaged version_beside rows.
        for vk in &all_vb_keys {
            if !kept_vb_keys.contains(vk) {
                let lk = core_memory::lineage_key(vk);
                let hk = core_memory::holders_key(vk);
                handled_both_stand.insert(lk.clone());
                handled_both_stand.insert(hk.clone());
                if live.contains_key(vk) || live.contains_key(&lk) || live.contains_key(&hk) {
                    removed_both_stand.push(vk.clone());
                }
            }
        }

        let vs = joined.to_versions_seen();
        if vs.is_implicit_for(winner.map(|(_, r)| r), !beside.is_empty()) {
            if live.contains_key(&sk) {
                removed_both_stand.push(sk.clone());
            }
        } else {
            let live_delete_mark = crate::versions_beside::delete_mark_row_here(view, target);
            let place = winner
                .map(|(_, r)| r.place)
                .or_else(|| live.get(&sk).map(|r| r.place))
                .or_else(|| imaged.get(&sk).map(|r| r.place))
                .or_else(|| beside.first().map(|(_, r)| r.place))
                .or_else(|| live.get(target).map(|r| r.place))
                .or_else(|| imaged.get(target).map(|r| r.place))
                .or_else(|| live_delete_mark.as_ref().map(|(_, r)| r.place))
                .or_else(|| imaged_delete_mark.map(|r| r.place));
            let stamp = winner
                .map(|(_, r)| r.stamp)
                .or_else(|| imaged.get(&sk).map(|r| r.stamp))
                .or_else(|| live.get(&sk).map(|r| r.stamp))
                .or_else(|| beside.first().map(|(_, r)| r.stamp))
                .or_else(|| live.get(target).map(|r| r.stamp))
                .or_else(|| imaged.get(target).map(|r| r.stamp))
                .or_else(|| live_delete_mark.as_ref().map(|(_, r)| r.stamp))
                .or_else(|| imaged_delete_mark.map(|r| r.stamp));
            if let (Some(place), Some(stamp)) = (place, stamp) {
                let d = crate::versions_beside::seen_draft(target, place, &vs);
                let srow = Row::new(d.kind, d.place, stamp, d.body);
                if live
                    .get(&sk)
                    .and_then(|r| {
                        r.read_in_form::<crate::versions_beside::VersionsSeen>()
                            .ok()
                    })
                    .as_ref()
                    != Some(&vs)
                {
                    count(&mut report.taken, &srow.kind);
                    puts.push((sk.clone(), srow, live.get(&sk).map(Row::version)));
                }
            }
        }
    }

    for key in keys {
        if handled_both_stand.contains(key) {
            continue;
        }
        let (i, l) = (imaged.get(key), live.get(key));
        let kind = i
            .or(l)
            .map(|r| r.kind.clone())
            .expect("a key of the union is in one of the two");
        if key.table == TABLE_ACT {
            if let (Some(i), None) = (i, l) {
                acts.push((key.clone(), i.clone()));
            }
            continue;
        }
        if is_mark_table(key) {
            match i {
                Some(i) => marks.push((key.clone(), i.clone())),
                None => count(&mut report.stood, &kind),
            }
            continue;
        }
        let decl = declaration(facts.kinds, &[], &kind);
        match decl.map(|d| d.over_live).unwrap_or(OverLive::Refuse) {
            OverLive::Refuse => {
                // A row a delete keeps out is no difference that refuses: the delete stands.
                if differs(i, l) && !i.or(l).is_some_and(|r| kept(key, &r.stamp)) {
                    return Err(refuse(
                        words::RESTORE_REFUSED,
                        format!("a row of {} differs from the image", key.table),
                    ));
                }
            }
            OverLive::NotImaged => count(&mut report.made_again, &kind),
            OverLive::Live if l.is_some() => count(&mut report.stood, &kind),
            OverLive::Live => count(&mut report.image_only_left_out, &kind),
            OverLive::Content => {
                // TRIAL[replica-copies-17]: "the image's rows are taken" is read as: where the image holds a row; a live row the image lacks stands.
                let Some(i) = i.filter(|i| differs(Some(i), l)) else {
                    continue;
                };
                // OPEN[B2-02]: a kind stays on one machine only where its declaration writes a reason; that reason keeps it out here.
                if decl.is_some_and(|d| !d.travels()) && !same_install {
                    count(&mut report.install_choices_left_out, &kind);
                } else if core_memory::admit_way_in(view, key, WayIn::RestoreFromBackup).is_err() {
                    count(&mut report.erased_since, &kind);
                } else if kept(key, &i.stamp) {
                    count(&mut report.deleted_since, &kind);
                } else if key.table == TABLE_CUSTODY && !custody_allows(i, facts.custody)? {
                    report.custody_retired += 1;
                } else if let Some(listed) = list_without_the_erased(view, key, i) {
                    use core_memory::Body;
                    // A holders list of the image names a person an erase removed here: it comes back without them,
                    // and not at all where the live list already reads so.
                    if l.and_then(|l| l.body::<core_rows::memory::Holders>())
                        .as_ref()
                        != listed.body::<core_rows::memory::Holders>().as_ref()
                    {
                        count(&mut report.taken, &kind);
                        puts.push((key.clone(), listed, l.map(Row::version)));
                    }
                } else {
                    count(&mut report.taken, &kind);
                    puts.push((key.clone(), i.clone(), l.map(Row::version)));
                }
            }
        }
    }
    let came_back = puts.len() as u64;
    let (id, stamp, rec) = record(view, image, facts, came_back)?;
    report.brought_back = Some(id);
    let mut p = Pending::new(view, stamp);
    let mut steps = Vec::new();

    let ordered = acts_of(&acts);
    report.acts_taken_in = ordered.len() as u64;
    let (log, _) = core_vault::log::append_many(&p, &ordered)?;
    steps.push((RestoreStep::AuthorityLog, p.take(log)));

    let mut b = Batch::new();
    let mut landed = Vec::new();
    let mut first_stamps = BTreeMap::new();
    for (key, row, was) in puts {
        let is = was.map(Expected::Version).unwrap_or(Expected::Absent);
        landed.push((key.clone(), row.kind.clone()));
        first_stamps.insert(key.clone(), row.stamp);
        // Under ME-9's reading, a row deleted here since the image comes back without its mark.
        b = b.and(lift_delete_marks(view, &key, reading));
        b = b
            .expect(key.clone(), is)
            .put(Draft::new(key, row.kind, row.place, row.body).with_readers(row.readers));
    }
    let mut chain = MarkChain::new(view);
    for (key, _) in &marks {
        chain.given(key);
    }
    for (key, _) in &landed {
        chain.lands(key);
    }
    for (key, row) in &marks {
        let (next, written) = take_mark_of_copy(view, b, &mut chain, key, row)?;
        b = next;
        if let Some(s) = written {
            report.marks_joined += 1;
            first_stamps.insert(key.clone(), s);
        }
    }
    steps.push((
        RestoreStep::Rows,
        p.take(b.and(chain.finish(|r| {
            for k in &removed_both_stand {
                r.remove_with_holders(k);
            }
            for k in &removed_companions {
                r.delete_row(k);
            }
        }))),
    ));
    steps.push((
        RestoreStep::IndexMarkers,
        p.take(index_markers(&landed, facts.kinds, &[])),
    ));
    steps.push((
        RestoreStep::Schedules,
        p.take(core_schedule::rebase_with_zones(
            &p,
            facts.now,
            facts.zones,
        )?),
    ));
    let draft = brought_back_draft(&rec);
    steps.push((
        RestoreStep::Record,
        p.take(
            Batch::new()
                .expect(draft.key.clone(), Expected::Absent)
                .put(draft),
        ),
    ));
    Ok(Restored::from_landed(
        report,
        steps,
        first_stamps,
        &landed,
        img,
    ))
}

/// The highest revision of the policy of encryption an act states ([`RestoreReport::backup_policy`]).
fn policy_revision_stated(act: &SignedAct) -> Option<u64> {
    let values = core_setting::SettingActPayload::values_written(
        &act.body.kind,
        &act.body.payload,
        &core_secret::policy::KEY_CRYPTO_POLICY,
    );
    values
        .iter()
        .filter_map(core_secret::policy::revision_of)
        .max()
}

/// Lands a saved image into an empty place (step 3, 1.13, the second row): the image's rows
/// without this machine's old id and without the choices of one install: a row whose kind stays
/// on one machine does not come back (RP-16), and the copy is "restored, not joined" (RP-12).
/// Rows of kinds this machine does not know land untouched; the Store shows them to nobody.
pub fn land_into_empty(
    view: &dyn WholeView,
    image: &SavedImage,
    key: &FileKey,
    facts: &RestoreFacts<'_>,
) -> Result<Restored, Refusal> {
    if !is_empty_place(view) {
        return Err(refuse(
            words::NOT_AN_EMPTY_PLACE,
            "an image lands into an empty store only",
        ));
    }
    let img = open_image(image, key)?;
    COPY_BACK_LIFE.go(
        CopyBackState::SavedImageIntoEmptyPlace,
        CopyBackMove::Land,
        CopyBackState::RestoredNotJoined,
    )?;
    let mut report = RestoreReport::default();
    let mut puts = Vec::new();
    let mut acts = Vec::new();
    // Into an empty place no mark of this machine stands; a mark of the image itself keeps its
    // row out (RP-3), so a row and its delete never land side by side.
    let kept_by_image = kept_out_by(img.rows.iter().map(|(k, r)| (k, r)));
    let sanitized_rows = super::sanitize_empty_copy_both_stand(&img.rows, &kept_by_image);
    let rows_in_force: &[(RowKey, Row)] = match &sanitized_rows {
        Some((rows, dropped)) => {
            for kind in dropped {
                count(&mut report.deleted_since, kind);
            }
            rows.as_slice()
        }
        None => img.rows.as_slice(),
    };
    for (key, row) in rows_in_force {
        if key.table == TABLE_ACT {
            acts.push((key.clone(), row.clone()));
            continue;
        }
        if kept_by_image.keeps_out(key, &row.stamp) {
            count(&mut report.deleted_since, &row.kind);
            continue;
        }
        match declaration(facts.kinds, &[], &row.kind) {
            None => {
                count(&mut report.unknown_kinds_kept, &row.kind);
                puts.push((key.clone(), row.clone()));
            }
            Some(d) if is_made_again(d) || d.over_live == OverLive::NotImaged => {
                count(&mut report.made_again, &row.kind)
            }
            Some(d) if !d.travels() => count(&mut report.install_choices_left_out, &row.kind),
            Some(_) => {
                count(&mut report.taken, &row.kind);
                puts.push((key.clone(), row.clone()));
            }
        }
    }
    let (id, stamp, rec) = record(view, image, facts, puts.len() as u64)?;
    report.brought_back = Some(id);
    let mut p = Pending::new(view, stamp);
    let mut steps = Vec::new();
    let ordered = acts_of(&acts);
    report.acts_taken_in = ordered.len() as u64;
    report.backup_policy = ordered
        .iter()
        .filter_map(|act| Some((policy_revision_stated(act)?, act.body.at)))
        .max();
    let (log, _) = core_vault::log::append_many(&p, &ordered)?;
    steps.push((RestoreStep::AuthorityLog, p.take(log)));
    let mut b = Batch::new();
    let mut landed = Vec::new();
    let mut first_stamps = BTreeMap::new();
    for (key, row) in puts {
        landed.push((key.clone(), row.kind.clone()));
        first_stamps.insert(key.clone(), row.stamp);
        b = b
            .expect(key.clone(), Expected::Absent)
            .put(Draft::new(key, row.kind, row.place, row.body).with_readers(row.readers));
    }
    steps.push((RestoreStep::Rows, p.take(b)));
    steps.push((
        RestoreStep::IndexMarkers,
        p.take(index_markers(&landed, facts.kinds, &[])),
    ));
    steps.push((
        RestoreStep::Schedules,
        p.take(core_schedule::rebase_with_zones(
            &p,
            facts.now,
            facts.zones,
        )?),
    ));
    let storage = core_rows::store::read_storage_id(view)
        .ok_or_else(|| refuse(words::NO_STORAGE_ID, "the store has had no first commit"))?;
    let state = CopyStateRow {
        storage,
        joined: false,
        image_of: image.storage,
        brought_back: id,
        enrolment: None,
        joined_by: None,
    };
    let (state_key, state_is) = copy_state_expectation(view);
    let draft = brought_back_draft(&rec);
    let b = Batch::new()
        .expect(draft.key.clone(), Expected::Absent)
        .put(draft)
        .expect(state_key, state_is)
        .put(copy_state_draft(&state));
    steps.push((RestoreStep::Record, p.take(b)));
    Ok(Restored::from_landed(
        report,
        steps,
        first_stamps,
        &landed,
        img,
    ))
}
