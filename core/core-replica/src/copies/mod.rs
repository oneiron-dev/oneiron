//! Notion 15, Replica (the one decision it hides: what a copy of the vault holds, and what it takes
//! in from another copy), the part about copies taken out: every way a copy is taken out and comes
//! back (step 2, seam 2; step 3, 1.13): the saved image, the vault archive, the sealed copy for a
//! legal order, the join of a restored copy, and the hand-over of the home machine. Written by its
//! own builder; what arrives from a live peer is the rest of the crate.
//!
//! Step 2, 3.2 item 1: the kinds of copy stay apart, as types here:
//! - a live peer: a working copy, often partial; its way back in is sync (the other part of Replica);
//! - a saved image ([`SavedImage`]: a checkpoint, a backup, the seal of a hand-over): sealed; restored
//!   over a live vault ([`restore_over_live`]) or landed into an empty place ([`land_into_empty`]);
//! - the vault archive ([`VaultArchive`]): open, one file per kind; taken out ([`take_out`]) and
//!   brought in ([`bring_in`]);
//! - the sealed copy for a legal order ([`SealedCopyForLegalOrder`]): sealed, for a separate store, with
//!   no way back in (no function here reads one).
//!
//! Every function is pure over a view (rule 1 and 2 of ARCHITECTURE): it answers with values and
//! batches, and the caller writes files from the bytes it is given. Nothing here reads a clock or
//! draws randomness; sealing and signing use the key handed in.
//!
//! Fixed: [`crate::CopyState`] (in `lib.rs`); everything here is this builder's and not yet fixed.

mod archive;
mod home;
mod image;
mod join;
mod legal;
pub mod life;
mod open_form;
pub(crate) mod pending;
pub mod rows;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod compare_tests;
#[cfg(test)]
mod legal_tests;
#[cfg(test)]
mod legal_readers_tests;
#[cfg(test)]
pub(crate) mod handover_arrival_tests;

pub use archive::{
    Approved, Attached, BringIn, BringInReport, BringInStep, BroughtIn, CarriedSecret, Fullness, MembersRowsCarried, PersonalRows, TakeOut, TakenOut,
    VaultArchive, approve_retained, attached_files, bring_in, bring_in_with_zones, drop_retained, export_fullness, take_out, take_out_judged,
    verify_archive,
};
pub use home::{
    CompareRecord, Compared, FullCopyMark, HandOverFacts, HandOverOnCompare, HandedOver, HomePoint, OpenSealedHere, SealForMachine,
    SignedFullCopyMark, TablePrint, adopt, cancel_handover, cancel_taken, compare_with_home, compare_with_home_leaving_out, countersign_compare, hand_over, hand_over_on_compare,
    home_work_allowed, judge_compare, judge_compare_as_held_now, judge_full_copy, keep_compare, last_compare, mark_full_copy, offer_leaves, pick_another, point_at_home, point_at_home_leaving_out,
    take_cancel, travelling_version, what_the_vault_holds,
};
pub(crate) use home::{arriving_handover_holds, handover_that_stands};
pub use image::{
    IMAGE_FORMAT_WITH_BLOBS, ImageForm, KeyCustody, RestoreFacts, RestoreReport, RestoreStep,
    Restored, SavedImage, land_into_empty, restore_over_live, seal_image, seal_image_with_blobs,
};
#[cfg(test)]
pub(crate) use image::restore_over_live_under;
pub use join::{
    CopiesPart, KIND_ACT_NO_OTHER_MACHINE_LEFT, NoOtherMachineLeft, WorkOnCopy, fold_act, join_on_owners_word, joined_on_owners_word,
    join_through_joined_machine, may_run, may_vouch, record_own_enrolment,
};
pub use legal::{LEGAL_COPY_FORMAT_NAMES_READERS, LegalOrder, SealForOwner, SealedCopyForLegalOrder, legal_copy_binding, make_sealed_copy, read_legal_copy};
pub use life::{
    ARCHIVE_OUT_LIFE, ArchiveOutMove, ArchiveOutState, COPY_BACK_LIFE, CopyBackMove, CopyBackState, HOME_LIFE, HomeMove,
    HomeState, INVARIANTS,
};
pub use open_form::{Missing, NOTE_BODY_NOT_READ, NoOpenForms, OpenForms};
pub use rows::{copy_state, copy_state_row};

use core_base::fingerprint::Purpose;
use core_base::register::Name;
use core_rows::store::{KindDecl, OverLive, Shape};
use serde::{Deserialize, Serialize};

/// The four kinds of copy of step 2, 3.2 item 1.
// CHOICE[C44]: Replica holds the archive out and back in and the sealed copy for a legal order; the kinds of copy stay apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KindOfCopy {
    /// A working copy on a machine of the vault, often partial. Not this part's.
    LivePeer,
    /// A checkpoint or a backup: sealed.
    SavedImage,
    /// The whole vault in an open form, one file per kind.
    VaultArchive,
    /// Exactly what a legal order covers, sealed, in a separate store.
    SealedCopyForLegalOrder,
}

// A view that can also list every row it holds (the image, the archive, the full-copy mark and the legal copy need
// every row): the Store's values name it, the Store's raw snapshot implements it.
pub use core_rows::store::WholeView;

/// The words a refusal of this part can end in.
pub mod words {
    use core_base::register::Name;
    /// A file of the archive is missing, extra, or does not read; nothing lands.
    pub const ARCHIVE_UNREADABLE: Name = Name::new("replica.archive_unreadable");
    /// A file of the archive does not match the fingerprint its manifest gives; nothing lands.
    pub const ARCHIVE_CHANGED: Name = Name::new("replica.archive_changed");
    /// The manifest's signature is not its maker's, or an act of its log does not verify.
    pub const ARCHIVE_NOT_SIGNED: Name = Name::new("replica.archive_not_signed");
    /// The archive's log does not root the vault its manifest names.
    pub const ARCHIVE_WRONG_VAULT: Name = Name::new("replica.archive_wrong_vault");
    /// The store a copy is to come back into holds more than its own first row.
    pub const NOT_AN_EMPTY_PLACE: Name = Name::new("replica.not_an_empty_place");
    /// The store has had no first commit: it has no storage id.
    pub const NO_STORAGE_ID: Name = Name::new("replica.no_storage_id");
    /// The keystore does not hold the key that is to sign.
    pub const SIGNER_KEY_NOT_HERE: Name = Name::new("replica.signer_key_not_here");
    /// The saved image does not open under the key given, or does not match its own header.
    pub const IMAGE_UNREADABLE: Name = Name::new("replica.image_unreadable");
    /// The plain rows of a legal copy read in neither layout this build knows.
    pub const LEGAL_COPY_UNREADABLE: Name = Name::new("replica.legal_copy_unreadable");
    /// A row of a kind that declares `refuse` differs between the image and the live vault.
    pub const RESTORE_REFUSED: Name = Name::new("replica.restore_refused");
    /// A sealed value of the image needs a key the key store neither holds nor records as retired.
    pub const CUSTODY_MISSING: Name = Name::new("replica.custody_missing");
    /// This copy has not joined: the work waits (RP-12).
    pub const WAITS_FOR_JOIN: Name = Name::new("replica.waits_for_join");
    /// This copy did not come back from an image or an archive, or has joined already.
    pub const NOT_RESTORED_UNJOINED: Name = Name::new("replica.not_restored_unjoined");
    /// This copy has no enrolment of its own yet.
    pub const NO_OWN_ENROLMENT: Name = Name::new("replica.no_own_enrolment");
    /// The act does not have this install's own enrolment among its ancestors.
    pub const ENROLMENT_NOT_AN_ANCESTOR: Name = Name::new("replica.enrolment_not_an_ancestor");
    /// The act was signed by a key this copy holds: a copy, or a copy of its image, cannot join itself.
    pub const SIGNER_IS_THIS_COPY: Name = Name::new("replica.signer_is_this_copy");
    /// The act was not signed by a machine that is itself joined (RP-15).
    pub const SIGNER_NOT_JOINED: Name = Name::new("replica.signer_not_joined");
    /// The act is not the owner's word that no other machine is left, for this copy.
    pub const NOT_OWNERS_WORD: Name = Name::new("replica.not_owners_word");
    /// The retained rows of this record are not waiting for the owner.
    pub const NOTHING_RETAINED: Name = Name::new("replica.nothing_retained");
    /// The machine is not in the vault (Machine's part).
    pub const MACHINE_NOT_IN: Name = Name::new("replica.machine_not_in");
    /// The full-copy mark is not signed by the machine it names.
    pub const MARK_NOT_SIGNED: Name = Name::new("replica.mark_not_signed");
    /// The copy does not hold what the home machine holds (RP-8).
    pub const NOT_A_FULL_COPY: Name = Name::new("replica.not_a_full_copy");
    /// The record of the compare is not of the machines or the point it is used for, or not signed
    /// by both (card T26).
    pub const COMPARE_NOT_SIGNED: Name = Name::new("replica.compare_not_signed");
    /// The machine that judges a hand-over is not the home machine.
    pub const NOT_THE_HOME: Name = Name::new("replica.not_the_home");
    /// A hand-over is already open, or the record is not in the state the move needs.
    pub const HANDOVER_STATE: Name = Name::new("replica.handover_state");
    /// A legal order that covers no row.
    pub const ORDER_COVERS_NOTHING: Name = Name::new("replica.order_covers_nothing");
}

/// Every word of [`words`].
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        ARCHIVE_UNREADABLE,
        ARCHIVE_CHANGED,
        ARCHIVE_NOT_SIGNED,
        ARCHIVE_WRONG_VAULT,
        NOT_AN_EMPTY_PLACE,
        NO_STORAGE_ID,
        SIGNER_KEY_NOT_HERE,
        IMAGE_UNREADABLE,
        LEGAL_COPY_UNREADABLE,
        RESTORE_REFUSED,
        CUSTODY_MISSING,
        WAITS_FOR_JOIN,
        NOT_RESTORED_UNJOINED,
        NO_OWN_ENROLMENT,
        ENROLMENT_NOT_AN_ANCESTOR,
        SIGNER_IS_THIS_COPY,
        SIGNER_NOT_JOINED,
        NOT_OWNERS_WORD,
        NOTHING_RETAINED,
        MACHINE_NOT_IN,
        MARK_NOT_SIGNED,
        NOT_A_FULL_COPY,
        COMPARE_NOT_SIGNED,
        NOT_THE_HOME,
        HANDOVER_STATE,
        ORDER_COVERS_NOTHING,
    ]
}

/// Work owed by a copy brought back: the index entries of a row that came back (key: the row's
/// key as `core_memory::index::encode_row_key` gives it). Memory's interface has a marker for the
/// vector only; this one names every index of the row's kind.
// TRIAL[replica-copies-4]: Memory's fixed index interface owes only the vector by marker; a row that came back needs all its entries made again.
pub const WORK_INDEX_OWED: Name = Name::new("replica.index_owed");
/// Work owed when a restored copy joins: every row is made current once and queued work becomes
/// claimable (step 3, 1.13). Key: the copy's storage id.
pub const WORK_MADE_CURRENT: Name = Name::new("replica.made_current");

/// The work this part owes by marker.
pub fn work() -> Vec<Name> {
    vec![WORK_INDEX_OWED, WORK_MADE_CURRENT]
}

/// The kinds of signed act whose rule this part keeps.
pub const ACT_KINDS: &[Name] = &[KIND_ACT_NO_OTHER_MACHINE_LEFT];

/// The purposes this part declares, for `core_base::fingerprint::check_purposes_distinct` at `open`.
pub fn purposes() -> Vec<Purpose> {
    vec![
        rows::PURPOSE_NO_STORAGE_ID,
        archive::PURPOSE_ARCHIVE_MANIFEST,
        archive::PURPOSE_ARCHIVE_ID,
        archive::PURPOSE_BROUGHT_BACK,
        archive::PURPOSE_PENDING_STAMP,
        home::PURPOSE_FULL_COPY_MARK,
        home::PURPOSE_TABLE_PRINT,
        home::PURPOSE_HANDOVER,
        home::PURPOSE_HANDOVER_SEALED,
        home::PURPOSE_ADOPTED,
        home::PURPOSE_HOME_POINT,
        home::PURPOSE_COMPARE,
        home::PURPOSE_HANDOVER_IMAGE,
        home::PURPOSE_WHAT_TRAVELS,
        home::PURPOSE_OFFER_LEFT,
        home::PURPOSE_CANCEL_TAKEN,
        legal::PURPOSE_LEGAL_COPY,
        legal::PURPOSE_LEGAL_COPY_BINDING,
    ]
}

/// The kinds of row this part keeps.
pub fn kinds() -> Vec<KindDecl> {
    let live = |mut k: KindDecl| {
        k.over_live = OverLive::Live;
        k
    };
    let mut copy_state = KindDecl::new(rows::KIND_COPY_STATE, rows::TABLE_COPY_STATE, Shape::Table)
        .stays_on_one_machine("the state of this copy, not of the vault; each way back in writes its own");
    copy_state.over_live = OverLive::NotImaged;
    vec![
        copy_state,
        // A record that a copy was given away stands whatever comes back (ME-6 needs every copy).
        live(KindDecl::new(rows::KIND_ARCHIVE_TAKEN, rows::TABLE_ARCHIVE_TAKEN, Shape::Record)),
        live(KindDecl::new(
            rows::KIND_EXPORT_NOTICE,
            rows::TABLE_EXPORT_NOTICE,
            Shape::Table,
        )),
        live(KindDecl::new(rows::KIND_BROUGHT_BACK, rows::TABLE_BROUGHT_BACK, Shape::Record)),
        // Inert copies: they travel so the owner may approve or drop them from any machine.
        live(KindDecl::new(rows::KIND_RETAINED_ROW, rows::TABLE_RETAINED, Shape::Table)),
        live(KindDecl::new(rows::KIND_HOME_HANDOVER, rows::TABLE_HOME_HANDOVER, Shape::Table)),
        live(
            KindDecl::new(rows::KIND_COMPARE_WITH_HOME, rows::TABLE_COMPARE_WITH_HOME, Shape::Table)
                .stays_on_one_machine("each of the two machines keeps its own proof of the compare"),
        ),
        live(KindDecl::new(rows::KIND_LEGAL_COPY, rows::TABLE_LEGAL_COPY, Shape::Record)),
    ]
}

/// The declaration of `kind`: this machine's own, else the one the copy carried (a removed pack's).
pub(crate) fn declaration<'a>(here: &'a [KindDecl], carried: &'a [KindDecl], kind: &Name) -> Option<&'a KindDecl> {
    here.iter().find(|k| &k.name == kind).or_else(|| carried.iter().find(|k| &k.name == kind))
}

/// Rows made again on each machine from the rows it holds: never landed from a copy, made again
/// (an index, the log's heads, the storage id, a copy's state).
// TRIAL[replica-copies-16]: the archive has no class for derived rows; "made again" is read from "stays on one machine" with `not_imaged`.
pub(crate) fn is_made_again(decl: &KindDecl) -> bool {
    !decl.travels() && decl.over_live == OverLive::NotImaged
}

/// True when the store holds nothing but its own first row: the place a copy lands into.
pub(crate) fn is_empty_place(view: &dyn WholeView) -> bool {
    view.every_row().iter().all(|(k, _)| k.table == core_rows::store::TABLE_COPY)
}

/// Filters kept-out `BothStand` rows, `version_beside` entries (with their lineage/holders
/// companions), and verbatim `versions_seen` rows from a copy landing into an empty store
/// (`land_into_empty` and owner `bring_in`), matching `restore_opened` and `approve_retained`.
/// Returns `None` without copying when no kept-out `BothStand` target is affected; otherwise
/// returns `(sanitized_rows, dropped_kinds)`.
pub(crate) fn sanitize_empty_copy_both_stand(
    rows: &[(core_rows::store::RowKey, core_rows::store::Row)],
    kept_out: &crate::reach::KeptOut,
) -> Option<(
    Vec<(core_rows::store::RowKey, core_rows::store::Row)>,
    Vec<Name>,
)> {
    use core_rows::store::{Row, RowKey};
    use std::collections::{BTreeMap, BTreeSet};

    if kept_out.is_empty() {
        return None;
    }
    let mut candidate_targets: BTreeSet<RowKey> = BTreeSet::new();
    for (k, r) in rows {
        if let Some(target) = crate::versions_beside::row_of_seen_key(k) {
            if kept_out.contains(&target) {
                candidate_targets.insert(target);
            }
        } else if let Some((target, _)) = crate::versions_beside::parse_version_beside_key(k) {
            if kept_out.contains(&target) {
                candidate_targets.insert(target);
            }
        } else if k.table == core_memory::shapes::TABLE_MARK
            && matches!(
                r.read::<core_memory::Mark>(),
                Some(core_memory::Mark::Erased { .. })
            )
            && let Some(target) = crate::unit::marked_by(k)
        {
            candidate_targets.insert(target);
        }
    }
    if candidate_targets.is_empty() {
        return None;
    }

    let mut by_key: BTreeMap<RowKey, Row> = rows.iter().cloned().collect();
    let mut dropped_kinds: Vec<Name> = Vec::new();
    let mut changed = false;

    for target in candidate_targets {
        let sk = crate::versions_beside::seen_key(&target);
        let mem_mk = core_memory::mark_key_of(&target);
        let rep_mk = crate::unit::mark_key_in(crate::TABLE_DELETE_MARK, &target);
        let prefix = crate::versions_beside::version_beside_prefix(&target);
        let copy_vb_keys: Vec<RowKey> = by_key
            .keys()
            .filter(|k| {
                k.table == crate::versions_beside::TABLE_VERSION_BESIDE
                    && k.key.starts_with(&prefix)
                    && crate::versions_beside::parse_version_beside_key(k)
                        .is_some_and(|(t, _)| t == target)
            })
            .cloned()
            .collect();

        let erased = by_key.get(&mem_mk).is_some_and(|r| {
            matches!(
                r.read::<core_memory::Mark>(),
                Some(core_memory::Mark::Erased { .. })
            )
        });
        if erased {
            let mut removed_any = false;
            if let Some(tr) = by_key.remove(&target) {
                dropped_kinds.push(tr.kind);
                removed_any = true;
            }
            removed_any |= by_key.remove(&core_memory::lineage_key(&target)).is_some();
            removed_any |= by_key.remove(&core_memory::holders_key(&target)).is_some();
            removed_any |= by_key.remove(&sk).is_some();
            removed_any |= by_key.remove(&rep_mk).is_some();
            for vk in &copy_vb_keys {
                if let Some(vr) = by_key.remove(vk) {
                    dropped_kinds.push(vr.kind);
                    removed_any = true;
                }
                removed_any |= by_key.remove(&core_memory::lineage_key(vk)).is_some();
                removed_any |= by_key.remove(&core_memory::holders_key(vk)).is_some();
            }
            if removed_any {
                changed = true;
            }
            continue;
        }

        let mut sanitized = crate::versions_beside::KeyState::default();
        let mut live_id: Option<crate::versions_beside::VersionId> = None;
        let mut any_kept_out = false;
        let mut target_dropped_kind: Option<Name> = None;
        if let Some(tr) = by_key.get(&target) {
            if kept_out.keeps_out(&target, &tr.stamp) {
                any_kept_out = true;
                target_dropped_kind = Some(tr.kind.clone());
            } else {
                let vid = crate::versions_beside::VersionId::of_row(tr);
                live_id = Some(vid);
                sanitized.record(vid.machine, vid.moment);
                sanitized.versions.insert(vid, tr.clone());
            }
        }
        let mut vb_lin: BTreeMap<crate::versions_beside::VersionId, Row> = BTreeMap::new();
        let mut vb_holders: BTreeMap<crate::versions_beside::VersionId, Row> = BTreeMap::new();
        let mut vb_dropped_kinds: Vec<Name> = Vec::new();
        for vk in &copy_vb_keys {
            if let Some(vr) = by_key.get(vk)
                && let Ok(vb) = vr.read_in_form::<crate::versions_beside::VersionBeside>()
                && vb.key == target
            {
                if kept_out.keeps_out(&target, &vb.row.stamp) {
                    any_kept_out = true;
                    vb_dropped_kinds.push(vr.kind.clone());
                } else {
                    let vid = crate::versions_beside::VersionId::of_row(&vb.row);
                    sanitized.record(vid.machine, vid.moment);
                    sanitized.versions.insert(vid, vb.row);
                    if let Some(lin) = by_key.get(&core_memory::lineage_key(vk)) {
                        vb_lin.insert(vid, lin.clone());
                    }
                    if let Some(h) = by_key.get(&core_memory::holders_key(vk)) {
                        vb_holders.insert(vid, h.clone());
                    }
                }
            }
        }
        if !any_kept_out {
            continue;
        }
        changed = true;
        if let Some(k) = target_dropped_kind {
            dropped_kinds.push(k);
        }
        dropped_kinds.extend(vb_dropped_kinds);

        let copy_sk = by_key.get(&sk).cloned();
        let copy_delete_mark = by_key
            .get(&mem_mk)
            .filter(|r| {
                matches!(
                    r.read::<core_memory::Mark>(),
                    Some(core_memory::Mark::Deleted { .. })
                )
            })
            .or_else(|| by_key.get(&rep_mk))
            .cloned();
        let target_lin = by_key.get(&core_memory::lineage_key(&target)).cloned();
        let target_holders = by_key.get(&core_memory::holders_key(&target)).cloned();

        if let Some(ref sr) = copy_sk
            && let Ok(vs) = sr.read_in_form::<crate::versions_beside::VersionsSeen>()
        {
            for d in vs.deletes {
                sanitized.record(d.machine, d.moment);
                sanitized.deletes.insert(d);
            }
        }
        if live_id.is_none()
            && sanitized.deletes.is_empty()
            && let Some(ref mrow) = copy_delete_mark
        {
            let did = crate::versions_beside::VersionId::of_stamp(&mrow.stamp);
            sanitized.record(did.machine, did.moment);
            sanitized.deletes.insert(did);
        }

        let sanitized = crate::versions_beside::join_states(
            &crate::versions_beside::KeyState::default(),
            &sanitized,
            |_| true,
        );
        let (winner, beside) = crate::versions_beside::winner_and_beside(&sanitized);

        by_key.remove(&target);
        by_key.remove(&core_memory::lineage_key(&target));
        by_key.remove(&core_memory::holders_key(&target));
        by_key.remove(&sk);
        for vk in &copy_vb_keys {
            by_key.remove(vk);
            by_key.remove(&core_memory::lineage_key(vk));
            by_key.remove(&core_memory::holders_key(vk));
        }

        let insert_companions = |vid: crate::versions_beside::VersionId,
                                 dest_key: &RowKey,
                                 map: &mut BTreeMap<RowKey, Row>| {
            let lin = if live_id == Some(vid) {
                target_lin.as_ref()
            } else {
                vb_lin.get(&vid)
            };
            if let Some(r) = lin {
                map.insert(core_memory::lineage_key(dest_key), r.clone());
            }
            let h = if live_id == Some(vid) {
                target_holders.as_ref()
            } else {
                vb_holders.get(&vid)
            };
            if let Some(r) = h {
                map.insert(core_memory::holders_key(dest_key), r.clone());
            }
        };

        if let Some((win_id, win_row)) = winner {
            by_key.insert(target.clone(), win_row.clone());
            insert_companions(win_id, &target, &mut by_key);
            if sanitized.deletes.is_empty() {
                by_key.remove(&rep_mk);
            }
        }
        for (vid, brow) in &beside {
            let (vb_key, vb_outer) = crate::versions_beside::version_beside_row(&target, brow);
            by_key.insert(vb_key.clone(), vb_outer);
            insert_companions(*vid, &vb_key, &mut by_key);
        }

        let vs = sanitized.to_versions_seen();
        if !(vs.seen.is_empty() && vs.deletes.is_empty())
            && !vs.is_implicit_for(winner.map(|(_, r)| r), !beside.is_empty())
        {
            let seen_place = winner
                .map(|(_, r)| r.place)
                .or_else(|| beside.first().map(|(_, r)| r.place))
                .or_else(|| copy_sk.as_ref().map(|r| r.place))
                .or_else(|| copy_delete_mark.as_ref().map(|r| r.place));
            let seen_stamp = [
                copy_sk.as_ref(),
                winner.map(|(_, r)| r),
                copy_delete_mark.as_ref(),
            ]
            .into_iter()
            .flatten()
            .max_by(|a, b| crate::merge::later(a, b))
            .map(|r| r.stamp);
            if let (Some(place), Some(stamp)) = (seen_place, seen_stamp) {
                let d = crate::versions_beside::seen_draft(&target, place, &vs);
                by_key.insert(sk, Row::new(d.kind, d.place, stamp, d.body));
            }
        }
    }

    changed.then(|| (by_key.into_iter().collect(), dropped_kinds))
}
