//! The core verbs "a body cannot be" (`core_body::part_b`'s head): their lower move needs a handle
//! only the Gate holds (the keystore, a key, a file key, a whole unnarrowed view), or a signed act
//! before its rows, or gives a ticket (Secret's) that must be spent after the commit against its
//! proof (SE-7). `call` routes each by its verb name to the Gate's own step here.
//!
//! Each route names the function `part_b` gives for it, what the Gate hands it, and what the Gate
//! does after the commit. [`run`] is the step in place of the body; [`after_commit`] spends a
//! ticket against `Writer::last_proof()` once the act's commit landed.
//!
//! What a host gets: a lend's bytes go to the sandbox port and a reveal's to the recipient port the
//! host filled (`Ports::sandbox`, `Ports::reveal_recipient`), through Secret's `hand_over_to` and
//! `hand_reveal_to`, and the act's output holds no byte of the value; with no such port the lend or
//! the reveal is refused with Secret's word before a row is written. A link's secret comes back
//! beside the invite's answer as a [`HandedValue`], never in the kept answer; an archive or an image
//! comes back as its bytes and is not kept at all (C74: a repeat gives an empty output).

use super::sign::sign_drafts;
use super::{BodyOut, Flight};
use super::{HeldAct, read_held};
use crate::Gate;
use crate::core_body::part_a::pack as pack_verbs;
use crate::core_body::part_b::{self, checkin, people, replica, secret};
use crate::effect::{LoginUse, OutsideRequest, RequestFrame};
use crate::judge::{Judged, ProvedActor};
use crate::types::{CoreFacts, CoreVerbFn, ReadState, Times};
use core_base::register::{Name, Refusal};
use core_checkin::port::TypedAnswer;
use core_people::{ProofKind, Strength};
use core_rows::store::{Batch, KindDecl, RowKey, View};
use core_secret::custody::{
    PendingLend, PendingReveal, TABLE_CUSTODY, TABLE_LEND, hand_over_to, hand_reveal_to,
};
use core_secret::{CustodyRecord, LendRecord, PublicKey, SecretId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod handover;
mod open_asks;
pub(super) mod opening;
mod seat;
mod settle_handover;

use open_asks::open_ask;

/// What the Gate must hand the verb's step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hands {
    /// `&mut Keystore`: a key is saved or retired before a row names it (verbs-b-18).
    Keystore,
    /// Secret's ticket (`AdmittedUse`, `PendingLend`, `PendingReveal`), kept across the commit and
    /// spent after it against `Writer::last_proof()` (verbs-b-19, SE-7).
    Ticket,
    /// A whole view (every row, unnarrowed), the keystore and a key or a file key (verbs-b-25).
    WholeView,
    /// A signed act made but not appended, for the rows of the same commit (verbs-b-7).
    SignedNotAppended,
    /// An act signed by someone else, appended as it is (verbs-b-8).
    SignedByAnother,
    /// The rows that need the act the Gate signed in the same commit (verbs-b-26).
    AfterSigning,
    /// The table of verbs and the bodies this machine has (verbs-a-18).
    VerbTable,
    /// The key of the person whose install act named the agent a body admits (the pack tap).
    InstallersKey,
    /// The Gate's held acts, for the rows each held call names (need BOUND-KEYS).
    HeldActs,
    /// The host's optional typed decision model.
    SureModel,
    /// The direct caller's proved credential, not a signing key of the Gate's.
    CallerProof,
    /// The carrier person's own signing key, specific to `setting.seat_slot`.
    CarrierKey,
    /// The rules for civil time supplied on this machine.
    KnownZones,
}

/// The Gate's step for one route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Invite,
    Accept,
    AcceptInvite,
    Put,
    Rotate,
    Erase,
    Use { paid: bool },
    Lend,
    Reveal,
    Export,
    ExportWithSecrets,
    Import,
    SealImage,
    HandOverHome,
    NoOtherMachineLeft,
    WayBack,
    ListVerbs,
    ListCatalogue,
    AdmitAgent,
    AdmitAgentOfAct,
    Handover,
    Answer,
    OpenAsks,
    OwnHeldActs,
    SettledAsk,
    Decide,
    SeatSlot,
    Arm,
}

/// One verb's route.
#[derive(Clone, Debug)]
pub(crate) struct HandRoute {
    pub verb: Name,
    pub hands: Hands,
    pub step: Step,
    /// Routed only in a rooted vault: with no root its `CoreVerbFn` runs as it is (`B-r`).
    pub rooted_only: bool,
    /// The function `part_b` gives for it.
    pub function: &'static str,
    /// What the Gate does after the commit.
    pub after: &'static str,
}

const fn route(
    verb: &'static str,
    hands: Hands,
    step: Step,
    rooted_only: bool,
    function: &'static str,
    after: &'static str,
) -> HandRoute {
    HandRoute {
        verb: Name::new(verb),
        hands,
        step,
        rooted_only,
        function,
        after,
    }
}

/// The 15 verbs of part B's table whose body is `O`, `B-t`, `B-r`, or needs a step after signing;
/// People's way back in (its due row names the act the Gate signs, with the recovery root); and
/// the two listings of part A that must be told what runs on this machine.
pub(crate) const ROUTES: &[HandRoute] = &[
    route(
        "people.invite",
        Hands::SignedNotAppended,
        Step::Invite,
        false,
        "people::invite_draft; core_people::invitee::invite_by_link",
        "the invitation's row with no numbered act (a link's terms co-signed inside it); the admission is signed at the accept; a link's secret handed to the host once, never kept",
    ),
    route(
        "people.accept",
        Hands::SignedByAnother,
        Step::Accept,
        true,
        "core_people::invitation::accept",
        "the admission signed now (the inviter's key when kept here, else the accepter's) appended and folded in the accept's commit; one a row carries from before is appended as it is",
    ),
    route(
        "people.accept_invite",
        Hands::SignedByAnother,
        Step::AcceptInvite,
        false,
        "core_people::invitee::accept_by_invitee",
        "the accept the invitee's own device signed (call::invitee's prepare step) appended as it is and folded in the accept's commit",
    ),
    route(
        "secret.put",
        Hands::Keystore,
        Step::Put,
        false,
        "custody::deposit at the door, then secret::put_deposited",
        "nothing: the deposit was saved before the act was judged and the tick's sweep settles it by the row that names it",
    ),
    route(
        "secret.rotate",
        Hands::Keystore,
        Step::Rotate,
        false,
        "custody::deposit at the door, then secret::rotate_deposited",
        "the keys the value no longer needs retired against the witness of the commit (custody::retire_after); the marker secret.retire_keys finishes it after a stop",
    ),
    route(
        "secret.erase",
        Hands::Keystore,
        Step::Erase,
        false,
        "secret::erase_rows (custody::prepare_erase)",
        "every version's key retired on the Gate's keystore against the witness of the commit that says erased (secret::finish_erase_witnessed); the marker secret.retire_keys finishes it at tick after a stop",
    ),
    route(
        "secret.use",
        Hands::Ticket,
        Step::Use { paid: false },
        false,
        "secret::use_outside_body",
        "admitted now; journalled as an intent; placed, sent and stripped by effect::work",
    ),
    route(
        "secret.use_paid",
        Hands::Ticket,
        Step::Use { paid: true },
        false,
        "secret::use_outside_body (paid)",
        "as secret.use, under this act's hold",
    ),
    route(
        "secret.lend",
        Hands::Ticket,
        Step::Lend,
        false,
        "secret::lend_outside_body",
        "custody::hand_over_to against Writer::last_proof(); the bytes to the host's sandbox port only",
    ),
    route(
        "secret.reveal",
        Hands::Ticket,
        Step::Reveal,
        false,
        "secret::reveal_outside_body",
        "custody::hand_reveal_to against Writer::last_proof(); the bytes to the host's recipient port only",
    ),
    route(
        "replica.export",
        Hands::WholeView,
        Step::Export,
        false,
        "replica::export_outside_body",
        "the archive to the host, not kept",
    ),
    route(
        "replica.export_with_secrets",
        Hands::WholeView,
        Step::ExportWithSecrets,
        false,
        "replica::export_outside_body; secret::export_values_outside_body",
        "custody::export_values against Writer::last_proof(); the archive, the sealed values and their key to the host, not kept",
    ),
    route(
        "replica.import",
        Hands::WholeView,
        Step::Import,
        false,
        "replica::import_with_zones",
        "the archive's rows in the act's one commit; its secrets and files not built",
    ),
    route(
        "replica.seal_image",
        Hands::WholeView,
        Step::SealImage,
        false,
        "replica::seal_image_outside_body",
        "the sealed image to the host, not kept",
    ),
    route(
        "replica.hand_over_home",
        Hands::WholeView,
        Step::HandOverHome,
        true,
        "replica::hand_over_on_compare_outside_body",
        "copies::offer_leaves in a commit of its own, then the sealed image to the host",
    ),
    route(
        "replica.no_other_machine_left",
        Hands::AfterSigning,
        Step::NoOtherMachineLeft,
        true,
        "replica::joined_after_signing",
        "the 'joined' row made from the owner's word the Gate signed, in the same commit",
    ),
    route(
        "people.start_way_back",
        Hands::AfterSigning,
        Step::WayBack,
        true,
        "people::start_way_back",
        "the draft signed by the recovery root (core_people::signer_for, in sign::DraftToSign); the landing's due row armed about the signed act's id, in the same commit",
    ),
    route(
        "pack.list_verbs",
        Hands::VerbTable,
        Step::ListVerbs,
        false,
        "pack::verbs_here",
        "nothing: a read",
    ),
    route(
        "pack.list_catalogue",
        Hands::VerbTable,
        Step::ListCatalogue,
        false,
        "pack::listing_here",
        "nothing: a read",
    ),
    route(
        "checkin.open_asks",
        Hands::HeldActs,
        Step::OpenAsks,
        false,
        "checkin::open_asks_seen",
        "nothing: a read",
    ),
    route(
        "checkin.own_held_acts",
        Hands::HeldActs,
        Step::OwnHeldActs,
        false,
        "held::own_waiting (its body refuses: it is not handed the held acts)",
        "nothing: a read",
    ),
    route(
        "checkin.decide",
        Hands::SureModel,
        Step::Decide,
        false,
        "checkin::DecideArgs::decided",
        "nothing: a read",
    ),
    route(
        "pack.admit_agent",
        Hands::InstallersKey,
        Step::AdmitAgent,
        false,
        "pack_tap::tapped_admission",
        "nothing: the admission and the give signed by the installer's key, appended and folded in the act's commit",
    ),
    route(
        "pack.admit_agent_of_act",
        Hands::InstallersKey,
        Step::AdmitAgentOfAct,
        false,
        "pack_tap::act_admission",
        "nothing: the admission and the give signed by the key of the person whose act it is, appended and folded in the act's commit",
    ),
];

// Like the settlement step, the join to a still-held act needs Gate-only data.
static SETTLED_ASK: HandRoute = route(
    "checkin.settled_ask",
    Hands::HeldActs,
    Step::SettledAsk,
    false,
    "checkin::settled_ask_seen",
    "nothing: a read",
);

static ARM: HandRoute = route(
    "schedule.arm",
    Hands::KnownZones,
    Step::Arm,
    false,
    "schedule::arm_with_zones",
    "nothing: the due row is in the act's commit",
);

/// The route of `verb`, when its step needs the Gate's hands in a vault rooted as `rooted` says.
pub(crate) fn route_of(verb: &Name, rooted: bool) -> Option<&'static HandRoute> {
    // Alongside the resource routes, filing and hand-over settlement need direct caller proof.
    ROUTES
        .iter()
        .chain([
            &handover::ROUTE,
            &settle_handover::ROUTE,
            &SETTLED_ASK,
            &seat::ROUTE,
            &ARM,
        ])
        .find(|r| &r.verb == verb && (rooted || !r.rooted_only))
}

/// True when `f` is the core's own bring-in (`replica.import`, [`Step::Import`]): its batch is Replica's copy of an
/// archive the Owner's key signed, whose rows keep the readers they were written with (the served floor, run 1). It is
/// judged by the verb's row, a core body and its route, so no pack's body and no core body of another verb can claim it.
fn brings_in_an_archive(f: &Flight) -> bool {
    matches!(f.row.body, crate::verbs::VerbBody::Core(_))
        && ROUTES
            .iter()
            .any(|r| r.verb == f.row.entry.decl.name && r.step == Step::Import)
}

/// The body check of drafts that name readers (`commit::refuse_drafts_naming_readers`) over what the act's body wrote,
/// less the two copies the core itself makes of a row it holds: the bring-in of `replica.import`
/// ([`brings_in_an_archive`]), and a core body's holders list written again over the list standing at its key with
/// that list's own readers (the erase of a person, `core_memory::holders_without`). Both judged by the verb's row and
/// the store as `seen` holds it, never by a flag a body sets; a pack's body has no such copy, and a list that names
/// readers where none stands, or other readers than the standing list's, is refused as before.
pub(crate) fn refuse_body_drafts_naming_readers(
    f: &Flight,
    seen: &dyn View,
    batch: &Batch,
) -> Result<(), Refusal> {
    if brings_in_an_archive(f) {
        return Ok(());
    }
    let core = matches!(f.row.body, crate::verbs::VerbBody::Core(_));
    let keeps_the_standing_list = |d: &core_rows::store::Draft| {
        core && d.kind == core_rows::memory::KIND_HOLDERS
            && seen.get(&d.key).is_some_and(|r| {
                r.kind == core_rows::memory::KIND_HOLDERS && r.readers == d.readers
            })
    };
    match batch.wants.iter().find_map(|w| match w {
        core_rows::store::Want::Put(d) if d.readers.is_some() && !keeps_the_standing_list(d) => {
            Some(d)
        }
        _ => None,
    }) {
        None => Ok(()),
        Some(d) => crate::commit::refuse_drafts_naming_readers(&Batch::new().put(d.clone())),
    }
}

/// True for a route whose pre-deposit input carries raw secret bytes and must never be frozen in
/// `gate.held` outside custody (verbs-b-14). Pre-deposit hold helpers (`held/power.rs`,
/// `opening.rs`, `nested/opening.rs`) call this because [`deposit_at_the_door`] has not rewritten
/// `PutArgs`/`RotateArgs` on those paths.
pub(crate) fn carries_a_value(route: &HandRoute) -> bool {
    matches!(route.step, Step::Put | Step::Rotate | Step::AcceptInvite)
}

/// The pending deposit handle named by a deposited `secret.put` or `secret.rotate` input frame,
/// or `None` for any other verb, any input that does not decode cleanly as deposited args, or any
/// input frame or args buffer with trailing bytes.
pub(crate) fn deposit_named_by(
    verb: &Name,
    input: &[u8],
) -> Option<core_secret::custody::PendingHandle> {
    let (frame, rest) = postcard::take_from_bytes::<core_pack_api::ActInput>(input).ok()?;
    if !rest.is_empty() {
        return None;
    }
    if *verb == secret::PUT {
        let (a, args_rest) =
            postcard::take_from_bytes::<secret::PutDepositedArgs>(&frame.args).ok()?;
        args_rest.is_empty().then_some(a.pending)
    } else if *verb == secret::ROTATE {
        let (a, args_rest) =
            postcard::take_from_bytes::<secret::RotateDepositedArgs>(&frame.args).ok()?;
        args_rest.is_empty().then_some(a.pending)
    } else {
        None
    }
}

/// True for a route whose input still carries raw secret bytes after [`deposit_at_the_door`] has
/// run. `Step::AcceptInvite` still carries the link's secret in its input and is never held;
/// `Step::Put` and `Step::Rotate` may hold only when all three hold:
/// 1. [`deposit_named_by`] decodes a [`core_secret::custody::PendingHandle`] with no trailing
///    bytes,
/// 2. `deposited == Some(handle)` (proving [`deposit_at_the_door`] sealed that exact handle for
///    this flight, so `hold_before` and `hooks::before` rewrites fail closed), and
/// 3. `handle` is genuinely live in `keystore.pending_deposits()`.
pub(crate) fn carries_value_after_door(
    route: &HandRoute,
    input: &[u8],
    deposited: Option<core_secret::custody::PendingHandle>,
    keystore: &core_secret::Keystore,
) -> bool {
    match route.step {
        Step::AcceptInvite => true,
        Step::Put | Step::Rotate => {
            let Some(handle) = deposit_named_by(&route.verb, input) else {
                return true;
            };
            deposited != Some(handle)
                || !keystore
                    .pending_deposits()
                    .iter()
                    .any(|d| d.handle == handle)
        }
        _ => false,
    }
}

/// The door of a put and of a rotation (card T27, "a value never rides in an act"): the bytes the
/// caller sent are handed to Secret, which seals them as a pending deposit and saves the keystore,
/// and from here on the act's input carries the deposit's handle and nothing of the value. The
/// judgement, a hook, the journal and the body read the handle. A call that ends with no row
/// naming the deposit leaves it to the sweep, which drops it.
pub(super) fn deposit_at_the_door(
    gate: &mut Gate,
    verb: &Name,
    input: &mut Vec<u8>,
) -> Result<Option<core_secret::custody::PendingHandle>, Refusal> {
    let put = *verb == secret::PUT;
    if !put && *verb != secret::ROTATE {
        return Ok(None);
    }
    // An input that is no frame is refused by the judgement's own reading, with its word.
    let Ok(mut frame) = postcard::from_bytes::<core_pack_api::ActInput>(input) else {
        return Ok(None);
    };
    let pending;
    frame.args = if put {
        let a: secret::PutArgs = part_b::args(verb, input)?;
        pending = core_secret::custody::deposit(
            &mut gate.keystore,
            core_secret::SecretValue::new(a.value),
            None,
        )?;
        part_b::output(&secret::PutDepositedArgs {
            bindings: a.bindings,
            placement: a.placement,
            paid: a.paid,
            pending,
        })
    } else {
        let a: secret::RotateArgs = part_b::args(verb, input)?;
        pending = core_secret::custody::deposit(
            &mut gate.keystore,
            core_secret::SecretValue::new(a.value),
            Some(a.secret),
        )?;
        part_b::output(&secret::RotateDepositedArgs {
            secret: a.secret,
            pending,
        })
    };
    *input = frame.encode();
    Ok(Some(pending))
}

/// The strength of the proof the Gate took from the caller: People's, for a person; a machine, a
/// pack and a body's call of another verb bring no proof of a person's key.
pub(super) fn strength_of(actor: &ProvedActor) -> Strength {
    match actor {
        ProvedActor::Person(p) | ProvedActor::Invitee { proved: p, .. } => p.strength,
        ProvedActor::Machine(_) | ProvedActor::Pack(_) | ProvedActor::Carried { .. } => {
            Strength::HostWord
        }
    }
}

/// What an invite by link hands the host after the commit: the verb's own answer and the link's secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedValue {
    pub answer: Vec<u8>,
    pub value: Vec<u8>,
}

impl std::fmt::Debug for HandedValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HandedValue")
            .field("answer", &self.answer.len())
            .field("value", &"[hidden]")
            .finish()
    }
}

/// What the Gate does once the act's commit landed.
pub(crate) enum After {
    Nothing,
    /// Secret's lend ticket, spent with `hand_over_to` against the proof of the commit (SE-7).
    Lend {
        secret: SecretId,
        pending: PendingLend,
    },
    /// Secret's reveal ticket, spent with `hand_reveal_to` against the proof (SE-1).
    Reveal {
        secret: SecretId,
        pending: PendingReveal,
    },
    /// Bytes for the host (an archive, an image), never kept as the act's answer.
    ForHost(Vec<u8>),
    /// The Owner's archive with his kept values: the archive's files, and Secret's export ticket, spent with
    /// `custody::export_values` against the proof of the commit that counted each value's reveal. The host is handed
    /// the files, the sealed values and their key; none of it is kept as the act's answer.
    ArchiveWithValues {
        files: std::collections::BTreeMap<String, Vec<u8>>,
        pending: core_secret::custody::PendingExport,
    },
    /// A hand-over's sealed image for the host, given only after the old home's signed word that the offer left
    /// has landed in a commit of its own (Replica's `offer_leaves`: the next home adopts only an offer with it).
    OfferLeaves(Box<core_replica::copies::HandedOver>),
    /// An erase's keys, retired on the Gate's keystore once its commit landed.
    RetireKeys(secret::EraseAfterCommit),
    /// A rotation's old keys, retired once the commit that names the next version landed.
    RetireRotated(SecretId),
    /// A link's secret, handed to the host beside the invite's answer and never kept
    /// (`HandedValue`; People: "give `secret` back to the inviter in the link, never store it").
    Link([u8; 32]),
}

/// The attached files of the snapshot's moment for an archive: every large bytes some row uses there, read from the
/// Store by hash. Bytes this machine does not hold are handed as none, and the manifest names them missing.
fn attached_at(
    gate: &Gate,
    read: &ReadState,
) -> Result<Vec<core_replica::copies::Attached>, Refusal> {
    // The rows that use each file by a use that names the row: the archive names them, and the file comes back bound.
    let mut users: std::collections::BTreeMap<core_rows::store::BlobHash, Vec<RowKey>> =
        std::collections::BTreeMap::new();
    for (key, _) in core_rows::store::WholeView::raw_rows(&read.snapshot) {
        for hash in read.snapshot.blobs_of_row(&key) {
            users.entry(hash).or_default().push(key.clone());
        }
    }
    read.snapshot
        .blobs_in_use()
        .into_iter()
        .map(|(hash, _)| {
            Ok(core_replica::copies::Attached {
                hash,
                bytes: gate.store.blob_at(&read.snapshot, &hash)?,
                rows: users.remove(&hash).unwrap_or_default(),
            })
        })
        .collect()
}

/// Personal rows name their person in their place, not in the stamp of whoever last
/// wrote them. A person put out is still known; that does not make their rows shared.
fn person_of_place(
    read: &ReadState,
    place: &core_rows::scope::Place,
) -> Option<core_base::fingerprint::Id> {
    use core_rows::scope::Axis;
    let people = &read.folded.people;
    [
        place.facet,
        place.relationship,
        place.project,
        Axis::One(place.world),
    ]
    .into_iter()
    .find_map(|axis| {
        let Axis::One(id) = axis else { return None };
        people.kind(&core_people::PersonId(id)).map(|_| id)
    })
}

/// Only an Owner's export may use the vault's opt-ins. A missing key or a value
/// other than an explicit true leaves the member's rows out.
fn export_settings(read: &ReadState, actor: &ProvedActor, kinds: &[KindDecl]) -> BTreeSet<Name> {
    let mut keys = BTreeSet::new();
    if matches!(actor, ProvedActor::Person(p) if p.owner_grade && read.folded.owners().contains(&p.person))
    {
        keys.extend(
            kinds
                .iter()
                .filter_map(|kind| kind.personal_export_setting.clone()),
        );
        keys.retain(|key| {
            core_setting::value_in_force(
                &read.snapshot,
                &read.tables.keys,
                key,
                &core_setting::ReadAt::vault(),
            )
            .is_ok_and(|v| v.value == core_decls::setting::Value::Bool(true))
        });
    }
    keys
}

/// The Gate binds one count-only notice per member to the same commit as the
/// archive record. Its readers are that member and the Owners, never other members.
fn export_notices(
    taken: &core_replica::copies::TakenOut,
    out: &core_replica::copies::TakeOut<'_>,
) -> Batch {
    let mut batch = Batch::new();
    if taken.members_to_tell.is_empty() {
        return batch;
    }
    let manifest = taken
        .archive
        .id()
        .expect("an archive taken out holds its manifest");
    let mut by_member = std::collections::BTreeMap::new();
    for entry in &taken.carried_by_setting {
        by_member
            .entry(entry.person)
            .or_insert_with(Vec::new)
            .push(entry.clone());
    }
    for (person, carried_by_setting) in by_member {
        let notice = core_replica::copies::rows::ExportNotice {
            manifest,
            by: out.by,
            at: out.at,
            carried_by_setting,
        };
        batch = batch.put(notice.draft(person));
    }
    batch
}

/// The Owner's archive of the whole vault (`replica.export`): every row, and every file a row uses. With
/// `with_values` (`replica.export_with_secrets`) his kept values go with it in Secret's sealed form: the reveal of
/// each is counted on its record in this act's commit (`custody::prepare_export`), and the ticket is spent after the
/// commit ([`After::ArchiveWithValues`]). No value is opened before that commit, and none is ever in the open here.
fn export_step(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    cx: &core_pack_api::ActContext,
    view: &crate::view::NarrowedView,
    times: Times,
    with_values: bool,
) -> Result<BodyOut, Refusal> {
    if with_values {
        let at = crate::judge::parent_chain_of(read, &cx.place)
            .ok()
            .map(|chain| core_setting::ReadAt {
                chain,
                person: cx.for_whom.person_id(),
                machine: Some(read.machine),
                item: None,
                row: None,
            });
        let guards = core_secret::settings::LeavingGuards::in_force(&|key| {
            Some(
                core_setting::value_in_force(&read.snapshot, &read.tables.keys, key, at.as_ref()?)
                    .ok()?
                    .value,
            )
        });
        if !guards.archive_carries_values {
            return Err(Refusal::new(
                core_secret::words::ARCHIVE_VALUES_OFF,
                format!(
                    "the archive carries handles only; the Setting {} would let it through",
                    core_secret::settings::KEY_ARCHIVE_CARRIES_VALUES
                ),
            ));
        }
    }
    let key = gate.signing_key.ok_or_else(|| {
        Refusal::new(
            crate::words::NO_KEY_HERE,
            "no key here signs the archive's manifest",
        )
    })?;
    let kinds = kinds_of(read);
    let records: Vec<CustodyRecord> = read
        .snapshot
        .scan(&TABLE_CUSTODY, b"")
        .into_iter()
        .filter_map(|(_, r)| secret::custody_record_of(&r))
        .collect();
    // The manifest names every value the archive leaves behind: each one for an export without the values, and with
    // them only a value custody no longer keeps (taken back or erased: nothing is revealed from it).
    let left: Vec<core_base::fingerprint::Id> = records
        .iter()
        .filter(|r| !with_values || r.state != core_secret::ValueState::Kept)
        .map(|r| r.id.0)
        .collect();
    let fullness = crate::core_body::part_b::replica::fullness_here(read);
    // Every file a row of this moment uses, read from the Store by its hash (replica-28): carried once each.
    let attached = attached_at(gate, read)?;
    let out = core_replica::copies::TakeOut {
        kinds: &kinds,
        open_forms: &core_replica::copies::NoOpenForms,
        secrets: &[],
        secrets_not_opened: &left,
        attached: &attached,
        fullness,
        at: times.authority,
        by: judged.actor.holder().id,
    };
    let settings_on = export_settings(read, &judged.actor, &kinds);
    let personal = core_replica::copies::PersonalRows {
        person_of: &|place| person_of_place(read, place),
        settings_on: &settings_on,
        large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
    };
    let taken =
        replica::export_outside_body(&read.snapshot, &out, &personal, &gate.keystore, &key)?;
    let notices = export_notices(&taken, &out);
    let archive = taken.archive;
    let mut body = plain(Vec::new(), taken.record, view);
    body.bound = notices;
    if !with_values {
        body.after = After::ForHost(
            postcard::to_allocvec(&archive.into_files()).expect("an archive's files encode"),
        );
        return Ok(body);
    }
    // The sealed values are bound to this archive's id, so no other archive opens them.
    let id = archive
        .id()
        .expect("an archive taken out holds its manifest");
    let (counted, pending) =
        secret::export_values_outside_body(&read.snapshot, judged.actor.holder().id, cx.act, id)?;
    body.batch = body.batch.and(counted);
    body.after = After::ArchiveWithValues {
        files: archive.into_files(),
        pending,
    };
    Ok(body)
}

/// The word of a route whose step is not built, with why.
fn not_built(route: &HandRoute, why: &str) -> Refusal {
    Refusal::new(
        super::words::HANDS_NOT_BUILT,
        format!(
            "{} ({:?}, part B's {}): {why}; the step after the commit would be: {}",
            route.verb, route.hands, route.function, route.after
        ),
    )
}

/// The row that keeps the image the hand-over of the call `call` sealed (card T26).
pub(crate) fn sealed_image_key(call: crate::CallId) -> RowKey {
    RowKey::by_id(crate::kinds::TABLE_SEALED_IMAGE, call.0)
}

/// The image the hand-over of the call `call` sealed, as kept here; `None` for any other call.
pub(crate) fn sealed_image(view: &dyn View, call: crate::CallId) -> Option<Vec<u8>> {
    view.get(&sealed_image_key(call))?.read::<Vec<u8>>()
}

/// The word of a repeat of a hand-over whose offer has not left yet: the image is not handed before the word lands.
pub(crate) const OFFER_NOT_LEFT: Name = core_replica::copies::words::HANDOVER_STATE;

/// The hand-over record this machine sealed `image` under, when it is here.
fn record_of_image(
    view: &dyn View,
    image: &[u8],
) -> Option<core_replica::copies::rows::HandOverRecord> {
    let content = core_replica::copies::SavedImage::from_bytes(image)?.content;
    core_replica::copies::rows::handovers(view)
        .into_iter()
        .find(|record| record.image == Some(content))
}

/// Whether `image` may be handed again: `Some(true)` while its record is sealed and not yet adopted and carries this
/// machine's word that the offer left, `Some(false)` while it is sealed and waits for that word, `None` when no record
/// of it is here or the record stands in another state (adopted, or the hand-over ended): the image is not handed then.
pub(crate) fn offer_left_with(view: &dyn View, image: &[u8]) -> Option<bool> {
    let record = record_of_image(view, image)
        .filter(|record| record.state == core_replica::copies::HomeState::SealedNotYetAdopted)?;
    Some(record.left_by_from.is_some())
}

/// For a repeat of the hand-over of `req.call` whose offer's commit did not land (a stop, or a refused commit, after
/// the act's own commit): the same commit [`after_commit`] makes, the old home's signed word that the offer leaves;
/// then the first call's answer, the image with its receipt. It judges for itself, and does not take the refusal's
/// word for it, that the call comes from the host, that its actor proves to be the first call's actor, and that the
/// record is sealed, not yet adopted, and waits for that word; anything else is refused and nothing is committed.
pub(crate) fn offer_leaves_again(
    gate: &mut Gate,
    req: &crate::types::CallReq,
    origin: &crate::types::Origin,
    times: Times,
) -> Result<crate::CallAnswer, Refusal> {
    let not_here = |why: &str| {
        Refusal::new(
            OFFER_NOT_LEFT,
            format!("the image of a hand-over is not handed again: {why}"),
        )
    };
    if !matches!(origin, crate::types::Origin::Host) {
        return Err(Refusal::new(
            crate::words::NOT_AVAILABLE_HERE,
            "a hand-over's sealed image is handed again to the host alone",
        ));
    }
    let view = gate.store.snapshot();
    let image =
        sealed_image(&view, req.call).ok_or_else(|| not_here("this call sealed no image here"))?;
    let record = record_of_image(&view, &image)
        .ok_or_else(|| not_here("no hand-over record of this call's sealed image is here"))?;
    if record.state != core_replica::copies::HomeState::SealedNotYetAdopted
        || record.left_by_from.is_some()
    {
        return Err(not_here(&format!(
            "its record stands {:?}, with the offer's word {}",
            record.state,
            if record.left_by_from.is_some() {
                "given"
            } else {
                "not given"
            }
        )));
    }
    let receipt = crate::commit::find_call(&view, &req.call)
        .and_then(|kept| crate::commit::read_receipt(&view, &kept.receipt));
    let receipt = receipt.ok_or_else(|| {
        Refusal::new(
            super::words::KEPT_RECEIPT_MISSING,
            "the first answer's receipt is not on this machine",
        )
    })?;
    let actor = crate::judge::prove_actor(
        &gate.read_state(times),
        req,
        origin,
        &gate.challenge_for(req.call, times),
    )?;
    if actor.holder() != receipt.actor {
        return Err(Refusal::new(
            crate::words::NOT_AVAILABLE_HERE,
            "a hand-over's sealed image is handed again to the actor of the first call alone",
        ));
    }
    commit_offer_left(gate, &record, times)?;
    Ok(crate::CallAnswer::Done {
        output: image,
        receipt,
    })
}

/// The commit of the old home's signed word that the offer of `record` leaves (Replica's `offer_leaves`).
fn commit_offer_left(
    gate: &mut Gate,
    record: &core_replica::copies::rows::HandOverRecord,
    times: Times,
) -> Result<(), Refusal> {
    let me = core_machine::MachineId(gate.machine);
    let key = replica::machine_key_here(&gate.keystore, &gate.folded.machine, me)?;
    let (_, batch) =
        core_replica::copies::offer_leaves(&gate.store.snapshot(), record, &gate.keystore, &key)?;
    let call = crate::CallId::of(&[b"the offer of a hand-over leaves", &record.id.to_stored()]);
    let plan = crate::open::plan_of(
        call,
        replica::HAND_OVER_HOME,
        core_decls::grant::Holder::machine(me.0),
        crate::types::Origin::Host,
        crate::types::ReceiptEnd::Applied,
        batch,
    );
    crate::commit::commit_at(gate, plan, times).map(|_| ())
}

/// A routed step's answer with what its view served: the rows shown and, for the audience's bind, what the view PROVED
/// of their sources (SC26: a served row or a source that cannot be found is shown to nobody), as a body's answer has.
pub(super) fn plain(output: Vec<u8>, batch: Batch, view: &crate::view::NarrowedView) -> BodyOut {
    BodyOut {
        output,
        exact_grants: None,
        batch,
        acts: Vec::new(),
        outside: Vec::new(),
        bound: Batch::new(),
        gate_ops: Vec::new(),
        shown: view.shown(),
        sources: view.sources(),
        served: Vec::new(),
        weighed: Default::default(),
        read_inside: Vec::new(),
        asked: Vec::new(),
        after: After::Nothing,
        staged: Default::default(),
        read_bytes: false,
        arms: Vec::new(),
        work: Vec::new(),
        work_about: Vec::new(),
        logged_from: Vec::new(),
        next: Default::default(),
        made: Default::default(),
        ends_in: None,
        named: Default::default(),
        paid: Default::default(),
        floor: view.served_floor(),
        held_from_helper: false,
        run_facts: Vec::new(),
        searched: false,
        partial: false,
    }
}

/// Every kind this machine knows, as Replica's whole-vault moves take them.
fn kinds_of(read: &ReadState) -> Vec<KindDecl> {
    read.tables.kinds.iter().map(|d| d.what.clone()).collect()
}

/// True when an `OwnerYes(yes_id)` basis for `secret.lend` / `secret.reveal` is backed by
/// either a direct proved Owner call or a settled Owner-answered Check-in for this resumed act.
fn owner_yes_proved(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    yes_id: core_base::fingerprint::Id,
) -> bool {
    if crate::judge::proved_owner(read, &judged.actor) {
        return true;
    }
    let Some((held, _)) = f.resumed.as_ref() else {
        return false;
    };
    if held.ask.0 != yes_id {
        return false;
    }
    let Some(ask_row) = read
        .snapshot
        .get(&RowKey::by_id(core_checkin::TABLE_ASK, yes_id))
        .and_then(|row| row.read::<core_checkin::AskRow>())
    else {
        return false;
    };
    let settled_state = matches!(
        ask_row.state,
        core_checkin::AskState::Answered
            | core_checkin::AskState::Bound
            | core_checkin::AskState::Spent
    );
    settled_state
        && ask_row.settlement.as_ref().is_some_and(|s| {
            s.how == core_checkin::SettledBy::Answer
                && s.reply.is_go()
                && !s.by.is_empty()
                && s.by.iter().all(|p| read.folded.owners().contains(p))
        })
}

fn verify_lend_basis(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    basis: Option<core_secret::custody::LendBasis>,
) -> Result<(), Refusal> {
    use core_secret::custody::LendBasis;
    match basis {
        None | Some(LendBasis::GuardRelaxed) => Ok(()),
        Some(LendBasis::FurtherGrant(grant_id)) => {
            if judged.under().contains(&grant_id) {
                Ok(())
            } else {
                Err(Refusal::new(
                    core_secret::words::LEND_WITHOUT_BASIS,
                    "the named further Grant is not one this act runs under",
                ))
            }
        }
        Some(LendBasis::OwnerYes(yes_id)) => {
            if owner_yes_proved(read, judged, f, yes_id) {
                Ok(())
            } else {
                Err(Refusal::new(
                    core_secret::words::LEND_WITHOUT_BASIS,
                    "the named Owner yes is not backed by a direct proved Owner or settled Owner Check-in for this act",
                ))
            }
        }
    }
}

fn verify_reveal_basis(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    basis: Option<core_secret::custody::RevealBasis>,
) -> Result<(), Refusal> {
    use core_secret::custody::RevealBasis;
    match basis {
        None | Some(RevealBasis::GuardRelaxed) => Ok(()),
        Some(RevealBasis::CoveringGrant(grant_id)) => {
            if judged.under().contains(&grant_id) {
                Ok(())
            } else {
                Err(Refusal::new(
                    core_secret::words::REVEAL_WITHOUT_BASIS,
                    "the named covering Grant is not one this act runs under",
                ))
            }
        }
        Some(RevealBasis::OwnerYes(yes_id)) => {
            if owner_yes_proved(read, judged, f, yes_id) {
                Ok(())
            } else {
                Err(Refusal::new(
                    core_secret::words::REVEAL_WITHOUT_BASIS,
                    "the named Owner yes is not backed by a direct proved Owner or settled Owner Check-in for this act",
                ))
            }
        }
    }
}

/// The owner's key the actor proved now, when the fold says it is owner-grade (Replica's
/// `BringIn::owner_keys`: "the key the acting owner proved now").
fn proved_owner_key(actor: &ProvedActor) -> BTreeSet<PublicKey> {
    match actor {
        ProvedActor::Person(p) if p.owner_grade => match p.kind {
            ProofKind::Key { key, .. } => [key].into_iter().collect(),
            _ => BTreeSet::new(),
        },
        _ => BTreeSet::new(),
    }
}

/// Only keys, never the held frame. Even a key frozen at the ask must still
/// be readable by the current caller and the pack on the way.
fn draft_refs(
    view: &crate::view::NarrowedView,
    facts: &CoreFacts<'_>,
    judged: &Judged,
    ask: core_checkin::AskId,
    id: crate::HeldId,
) -> Vec<RowKey> {
    let Some((held, _)) = read_held(view, &id) else {
        return Vec::new();
    };
    if held.id != id || held.ask != ask {
        return Vec::new();
    }
    let origin = &held.origin;
    let mut keys = BTreeSet::new();
    origin.bound_rows(&mut keys);
    if let crate::types::Origin::Nested { read, .. } = origin.thaw() {
        keys.extend(read.into_iter().map(|(key, _)| key));
    }
    keys.extend(origin.named_rows().into_iter().map(|(key, _)| key));
    if let Some((_, rows)) = origin.callee_rows() {
        keys.extend(rows.iter().map(|(key, _)| key.clone()));
    }
    if let Some(rows) = origin.heard_rows() {
        keys.extend(rows.iter().map(|(key, _)| key.clone()));
    }
    keys.into_iter()
        .filter(|key| {
            if let Some(pack) = facts.called_by
                && !view.admits_key_as_pack_without_recording(pack, key)
            {
                return false;
            }
            view.get_for_display(key).is_some_and(|row| {
                core_gate_read::view::version_readable_by(
                    view,
                    facts.tables,
                    &judged.readers,
                    key,
                    key,
                    &row,
                    None,
                )
            })
        })
        .collect()
}

/// The Gate's step in place of the body of a routed verb. No lock is held; the keystore is the
/// Gate's own, borrowed for the step.
pub(super) fn run(
    gate: &mut Gate,
    route: &HandRoute,
    body: CoreVerbFn,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    times: Times,
) -> Result<BodyOut, Refusal> {
    let active_cut = super::run_cut::cut_for(read, f)?;
    let view = super::run_cut::apply_sight(judged.view(read), active_cut.as_ref());
    let cx = judged.context();
    let signer = super::sign::acting_key(gate, read, &judged.actor);
    let parent_fields = crate::tables::parent_fields(gate, &read.tables);
    let facts = CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times,
        signer,
        large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
        live_held_of: &|row| core_pack::catalogue::live_held(&read.snapshot, row),
        called_by: f.from_outer.by_pack.as_ref(),
        parent_fields: &parent_fields,
        grant_basis: judged.power.grant_basis.clone(),
        heard_rows: None,
        person_labels_of: &|person| crate::types::person_labels_of(&read.snapshot, person),
    };
    let input = &f.input;
    // Every row the step read through the view is recorded with the act, as a body's are.
    let out = (|| match route.step {
        Step::Arm => {
            let answer = crate::core_body::part_a::schedule::arm_with_zones(
                &cx,
                &view,
                input,
                &facts,
                &gate.known_zones,
            )?;
            Ok(plain(answer.output, answer.batch, &view))
        }
        Step::Invite => {
            let a: people::InviteArgs = part_b::args(&people::INVITE, input)?;
            if a.by_link || a.asks_account {
                // The link's secret is handed beside the answer to the inviter alone, never to a body that called.
                if matches!(f.origin, crate::types::Origin::Nested { .. }) {
                    return Err(Refusal::new(
                        crate::words::NOT_AVAILABLE_HERE,
                        "an invitation by a link is not made by a call from a body: the link's secret is handed to the inviter alone, and a body's inner call would be handed it",
                    ));
                }
                return invite_by_link(gate, read, judged, &cx, &view, &facts, a);
            }
            if !read.folded.rooted {
                let answer = body(&cx, &view, input, &facts)?;
                return Ok(plain(answer.output, answer.batch, &view));
            }
            let d = people::invite_draft(&cx, input, &facts)?;
            let invited = people::Invited {
                invitation: d.invitation.id,
                person: d.invitation.person,
            };
            // gate-j1-4 mended (q57), as `invite_by_link` has it: nothing is signed at the invite, so no number of
            // the inviter's sequence is taken and the inviter may sign anything before the accept; the admission
            // is drafted, signed and appended at the accept (`Step::Accept`), taking its number then.
            let ends = people::arm_invitation_end(&view, &facts, &d.invitation)?;
            let batch = d.batch_unsigned(cx.place)?.and(ends);
            Ok(plain(part_b::output(&invited), batch, &view))
        }
        Step::Accept => {
            // TRIAL[gate-j1-15]: step 3, 1.6 row "accept" names "the invited person" as the one who accepts, and People's `prove` proves only a person who is in (`Presented` has no form for an invitee, the invitation names no key and holds no secret); built: the accept is the act of whoever holds `people.accept` (an Owner), for the person the invitation names.
            let a: people::InvitationArgs = part_b::args(&people::ACCEPT, input)?;
            let inv_kind = core_people::invitation::read_invitation(&view, &a.invitation)
                .map(|(inv, _)| inv.kind);
            let accepted = core_people::invitation::accept(
                &view,
                &a.invitation,
                facts.machine,
                cx.at,
                cx.place,
            )?;
            let ends = people::disarm_invitation_end(&view, &facts, &a.invitation)?;
            let admission = match accepted.admission {
                // A row written before the mend of gate-j1-4: the inviter signed it at the invite (people-7); appended as it is.
                Some(signed) => vec![signed],
                // Signed now, so it takes its signer's next number at the accept, whatever the inviter signed since the
                // invite: the inviter's own key when this machine keeps it (the admission stays the inviter's act,
                // judged by the inviter's power to add people), else the key of the one who accepts.
                None if read.folded.rooted => {
                    let (inv, _) = core_people::invitation::read_invitation(&view, &a.invitation)
                        .ok_or_else(|| {
                        Refusal::new(
                            core_people::words::INVITATION_UNKNOWN,
                            "no such invitation on this machine",
                        )
                    })?;
                    let draft = part_b::act(core_people::invitation::admission_draft(&inv));
                    match super::sign::key_of_person(gate, &read.folded, inv.inviter) {
                        Some(key) => super::sign::sign_drafts_with(
                            gate,
                            read,
                            &judged.actor,
                            key,
                            &[draft],
                            times,
                        )?,
                        None => sign_drafts(gate, read, &judged.actor, &[draft], times)?,
                    }
                }
                None => Vec::new(),
            };
            let house = if !read.folded.rooted && inv_kind == Some(core_people::PersonKind::Agent) {
                let mut people = read.folded.people.clone();
                people.admit(accepted.person, core_people::PersonKind::Agent);
                core_gate_read::fold::house_agents_rows_for(&view, &read.folded.scope, &people)
            } else {
                Batch::new()
            };
            let mut out = plain(
                part_b::output(&accepted.person),
                accepted.batch.and(ends).and(house),
                &view,
            );
            out.acts = admission;
            Ok(out)
        }
        // Card T23: an invitee proved by their account holds no key. This machine's key signs the accept
        // and names the invitee as its actor; People's fold counts it only from the machine the
        // invitation names, while Grant says that machine signs people in.
        Step::AcceptInvite if matches!(&judged.actor, ProvedActor::Invitee { proved, .. } if proved.kind == ProofKind::SignIn) =>
        {
            let a: people::AcceptArgs = part_b::args(&people::ACCEPT_INVITE, input)?;
            let people::AcceptWith::Account { subject } = a.with else {
                return Err(accept_proof_differs());
            };
            let proved = crate::judge::account_invitee_of(&judged.actor, subject)
                .expect("the guard of this arm");
            let draft = part_b::act(core_people::invitee::account_accept_draft(
                &view, &proved, a.secret,
            )?);
            let signed = sign_drafts(gate, read, &judged.actor, &[draft], times)?.pop();
            let inv_kind = core_people::invitation::read_invitation(&view, &a.invitation)
                .map(|(inv, _)| inv.kind);
            let accepted = core_people::invitee::accept_by_account(
                &view,
                &proved,
                signed,
                facts.machine,
                cx.at,
                cx.place,
            )?;
            let ends = people::disarm_invitation_end(&view, &facts, &a.invitation)?;
            let house = if !read.folded.rooted && inv_kind == Some(core_people::PersonKind::Agent) {
                let mut people = read.folded.people.clone();
                people.admit(accepted.person, core_people::PersonKind::Agent);
                core_gate_read::fold::house_agents_rows_for(&view, &read.folded.scope, &people)
            } else {
                Batch::new()
            };
            let mut out = plain(
                part_b::output(&accepted.person),
                accepted.batch.and(ends).and(house),
                &view,
            );
            out.acts = accepted.admission.into_iter().collect();
            Ok(out)
        }
        Step::AcceptInvite => {
            let proved = crate::judge::invitee_of(&judged.actor).ok_or_else(|| {
                Refusal::new(
                    core_people::words::KEY_NOT_BOUND,
                    "only the invitee, proved by the invitation, accepts it on their own proof",
                )
            })?;
            let a: people::AcceptArgs = part_b::args(&people::ACCEPT_INVITE, input)?;
            let people::AcceptWith::Key { signed, .. } = a.with else {
                return Err(accept_proof_differs());
            };
            let inv_kind = core_people::invitation::read_invitation(&view, &a.invitation)
                .map(|(inv, _)| inv.kind);
            let accepted = core_people::invitee::accept_by_invitee(
                &view,
                &proved,
                signed,
                facts.machine,
                cx.at,
                cx.place,
            )?;
            let ends = people::disarm_invitation_end(&view, &facts, &a.invitation)?;
            let house = if !read.folded.rooted && inv_kind == Some(core_people::PersonKind::Agent) {
                let mut people = read.folded.people.clone();
                people.admit(accepted.person, core_people::PersonKind::Agent);
                core_gate_read::fold::house_agents_rows_for(&view, &read.folded.scope, &people)
            } else {
                Batch::new()
            };
            let mut out = plain(
                part_b::output(&accepted.person),
                accepted.batch.and(ends).and(house),
                &view,
            );
            // Appended as it is: the invitee's own device signed it.
            out.acts = accepted.admission.into_iter().collect();
            Ok(out)
        }
        // The input carries the handle of the deposit made at the door; the keystore is read.
        Step::Put => {
            let answer = secret::put_deposited(&gate.keystore, &cx, &view, input, &facts)?;
            Ok(plain(answer.output, answer.batch, &view))
        }
        Step::Rotate => {
            let answer = secret::rotate_deposited(&gate.keystore, &cx, &view, input, &facts)?;
            let a: secret::RotateDepositedArgs = part_b::args(&route.verb, input)?;
            let mut out = plain(answer.output, answer.batch, &view);
            out.after = After::RetireRotated(a.secret);
            Ok(out)
        }
        // Nothing irreversible before the commit: the rows now, the keys retired after it lands.
        Step::Erase => {
            let (answer, pending) = secret::erase_rows(&view, input)?;
            let mut out = plain(
                answer.output,
                answer.batch.and(secret::erase_entry(&cx, input)?),
                &view,
            );
            out.after = After::RetireKeys(pending);
            Ok(out)
        }
        Step::Use { paid } => {
            let verb = &route.verb;
            // Admitted now, so a use the binding does not allow is refused before anything is
            // journalled; the ticket cannot cross into a later tick, and the broker admits the use
            // again at the send (SE-3: judged at each use).
            let (answer, admitted) = secret::use_outside_body(&cx, &view, input, &facts, paid)?;
            drop(admitted);
            let a: secret::UseArgs = part_b::args(verb, input)?;
            // TRIAL[gate-j1-6]: the core's `secret.use` names no port through which its request leaves (`UseArgs` carries host, method, path only); built: the outside port filled under the name of the effect the verb declares, `secret.outside_use`.
            let port = part_b::effects::OUTSIDE_USE;
            if !gate.ports.outside.contains_key(&port) {
                return Err(Refusal::new(
                    crate::words::NOT_AVAILABLE_HERE,
                    format!(
                        "no port {port} through which a secret's use leaves is filled on this machine"
                    ),
                ));
            }
            let frame = RequestFrame {
                host: a.request.host,
                method: a.request.method,
                path: a.request.path,
                login: Some(LoginUse {
                    login: a.secret.0,
                    account: a.binding.account,
                    destination: a.binding.destination,
                }),
                ..RequestFrame::default()
            };
            // The core audit's H6 for a pack's act that calls this verb nested: its request leaves only under a row
            // of the calling pack's own requests (a row at the bound login's destination among them).
            if let Some(pack) = f
                .from_outer
                .by_pack
                .as_ref()
                .filter(|pack| **pack != core_pack::CORE)
            {
                crate::effect::declared_by(
                    &gate.tables,
                    &gate.store.snapshot(),
                    Some(pack),
                    verb,
                    &frame,
                )?;
            }
            let mut out = plain(answer.output, answer.batch, &view);
            out.outside = vec![OutsideRequest::new(port, frame.encode())];
            Ok(out)
        }
        Step::Lend => {
            // No sandbox on this machine, no lend: refused before a row says that one is open.
            if gate.ports.sandbox.is_none() {
                return Err(core_secret::custody::no_sandbox());
            }
            let a: secret::LendArgs = part_b::args(&route.verb, input)?;
            verify_lend_basis(read, judged, f, a.basis)?;
            let (answer, pending) = secret::lend_outside_body(&cx, &view, input, &facts)?;
            let mut out = plain(answer.output, answer.batch, &view);
            out.after = After::Lend {
                secret: a.secret,
                pending,
            };
            Ok(out)
        }
        Step::Reveal => {
            // No recipient on this machine, no reveal: refused before the record counts one.
            if gate.ports.reveal_recipient.is_none() {
                return Err(core_secret::custody::no_recipient());
            }
            let a: secret::RevealArgs = part_b::args(&route.verb, input)?;
            verify_reveal_basis(read, judged, f, a.basis)?;
            let (answer, pending) = secret::reveal_outside_body(&cx, &view, input, &facts)?;
            let mut out = plain(answer.output, answer.batch, &view);
            out.after = After::Reveal {
                secret: a.secret,
                pending,
            };
            Ok(out)
        }
        // The archive or the image is the act's whole snapshot, handed to the host: never to a body that called.
        Step::Export | Step::ExportWithSecrets | Step::SealImage
            if matches!(f.origin, crate::types::Origin::Nested { .. }) =>
        {
            Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                "an archive or a sealed image is not made by a call from a body: it holds the whole vault and is handed to the host alone, and a body's inner call would be handed it",
            ))
        }
        Step::Export => export_step(gate, read, judged, &cx, &view, times, false),
        // The Owner's export with his kept values: Secret's two steps. Each kept value's reveal is counted in this act's
        // commit; after it, against its witness, the values are sealed in one bundle for the archive (`after_commit`).
        Step::ExportWithSecrets => export_step(gate, read, judged, &cx, &view, times, true),
        Step::Import => {
            let kinds = kinds_of(read);
            let owner_keys = proved_owner_key(&judged.actor);
            let cx_in = core_replica::copies::BringIn {
                kinds: &kinds,
                owner_keys: &owner_keys,
                now: times.authority,
                by: judged.actor.holder().id,
            };
            let (answer, brought) =
                replica::import_with_zones(&read.snapshot, input, &cx_in, &gate.known_zones)?;
            // TRIAL[gate-j1-9]: an archive's secrets come back through Secret's put, which needs the bindings and placement `CarriedSecret` does not carry; its files need `Op::UseBlob` rows a batch cannot say (store-10). Both refused; the rows alone land.
            if !brought.secrets.is_empty() || !brought.attached.is_empty() {
                return Err(not_built(
                    route,
                    "an archive that carries secrets or files cannot be brought in: Secret's put needs bindings the archive does not keep, and a batch cannot name a blob",
                ));
            }
            Ok(plain(answer.output, answer.batch, &view))
        }
        Step::SealImage => {
            let kinds = kinds_of(read);
            // TRIAL[gate-j1-10]: no notion says which file key seals an image; built: Secret's file key of this copy's storage id ("one file key per store"), so only this machine's keystore opens it.
            let key = gate.keystore.file_key(read.copy.storage)?;
            let image = replica::seal_image_outside_body(&read.snapshot, &kinds, &key, None, &cx)?;
            let mut body = plain(Vec::new(), Batch::new(), &view);
            body.after = After::ForHost(image.to_bytes());
            Ok(body)
        }
        // The image is the whole vault, sealed for the next home: handed to the host alone, never to a body that called.
        Step::HandOverHome if matches!(f.origin, crate::types::Origin::Nested { .. }) => {
            Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                "a hand-over of the home is not made by a call from a body: its sealed image is handed to the host alone",
            ))
        }
        // Card T26: the hand-over on the record of the compare, its image sealed under the encryption policy read
        // for THIS act (a seal that waits parks the act, `call::waiting`), its registration in the act's batch and
        // the naming of its key records signed with the act's commit. After the commit: the offer's word, then the image.
        Step::HandOverHome => {
            let (answer, handed) = replica::hand_over_on_compare_step(gate, read, &cx, input)?;
            // The naming of the capsule's key records is THIS MACHINE's word for what it sealed (Machine's fold counts
            // a release from its namer): signed with this machine's own key, never the acting key, so an Owner whose
            // key is on a device is not asked to sign a frame that the next run's fresh seal changes.
            let me = core_machine::MachineId(read.machine);
            let key = replica::machine_key_here(&gate.keystore, &read.folded.machine, me)?;
            let public = gate.keystore.public(&key).ok_or_else(|| {
                Refusal::new(
                    crate::words::NO_KEY_HERE,
                    "this machine's own key is not in the keystore here",
                )
            })?;
            let acts = super::sign::sign_drafts_with(
                gate,
                read,
                &ProvedActor::Machine(me),
                (key, public),
                &answer.acts,
                times,
            )?;
            // The image is kept in a row of this call, in the act's own commit: if the offer's commit fails or the host
            // loses the answer, a repeat of the call hands it again (`call::repeat`).
            let kept = core_rows::store::Draft::of(
                sealed_image_key(f.call),
                crate::kinds::KIND_SEALED_IMAGE,
                f.place,
                &handed.image.to_bytes(),
            );
            let mut out = plain(answer.output, answer.batch, &view);
            out.bound = Batch::new().put(kept);
            out.acts = acts;
            out.after = After::OfferLeaves(Box::new(handed));
            Ok(out)
        }
        Step::NoOtherMachineLeft => {
            let answer = body(&cx, &view, input, &facts)?;
            let acts = sign_drafts(gate, read, &judged.actor, &answer.acts, times)?;
            let word = acts
                .first()
                .ok_or_else(|| not_built(route, "the owner's word made no signed act"))?;
            let owner_keys: BTreeSet<PublicKey> = read
                .folded
                .owners()
                .iter()
                .flat_map(|p| read.folded.people.owner_keys_of(p))
                .collect();
            let joined = replica::joined_after_signing(&read.snapshot, word, &owner_keys)?;
            // A copy that joins lets its parked seals through: the commit that joins owes each its next run.
            let mut out = plain(
                answer.output,
                super::wake_parked(&read.snapshot, answer.batch.and(joined)),
                &view,
            );
            out.acts = acts;
            Ok(out)
        }
        Step::WayBack => {
            let answer = body(&cx, &view, input, &facts)?;
            let acts = sign_drafts(gate, read, &judged.actor, &answer.acts, times)?;
            let held = acts
                .iter()
                .find(|act| act.body.kind == core_people::acts::KIND_WAY_BACK_HELD)
                .ok_or_else(|| not_built(route, "the way back made no signed act"))?;
            let started: people::WayBackStarted = postcard::from_bytes(&answer.output)
                .map_err(|_| not_built(route, "the way back's answer names no end of its wait"))?;
            let landing = people::arm_deadline(
                &view,
                &facts,
                &crate::tables::jobs::WAY_BACK_LANDING,
                held.id().0,
                started.due,
            )?;
            let mut out = plain(answer.output, answer.batch.and(landing), &view);
            out.acts = acts;
            Ok(out)
        }
        // Each verb says whether the caller's Grant gives its power here, by the judgement every call gets.
        Step::ListVerbs => {
            // What does not change from verb to verb (the chain, the role table in force, the pause) is read once.
            let judge = crate::judge::powers_at(read, &judged.actor, &f.place);
            let request_opening_granted = opening::can_request_opening(read, f, judged);
            let is_core_request_opening = |verb: &core_pack_api::VerbDecl| {
                verb.name == core_gate_read::opening::REQUEST_OPENING
                    && verb.power == core_gate_read::opening::REQUEST_OPENING
                    && read
                        .verbs
                        .get(&verb.name)
                        .is_some_and(|row| row.owner == core_pack::CORE && row.entry.decl == *verb)
                    && read
                        .tables
                        .verbs
                        .declared(&verb.name)
                        .is_some_and(|d| d.owner == core_pack::CORE && d.what.decl == *verb)
            };
            let granted = |verb: &core_pack_api::VerbDecl| {
                if is_core_request_opening(verb) {
                    request_opening_granted
                } else {
                    judge.gives(verb)
                }
            };
            let direct_owner =
                opening::direct(f, judged) && crate::judge::proved_owner(read, &judged.actor);
            let self_person = opening::self_person(f, judged);
            let openings = pack_verbs::Openings::at(
                &read.snapshot,
                &facts,
                &cx,
                &judged.power.chain,
                direct_owner,
                self_person,
            );
            // A verb whose body is not here is listed with why (row hole-verbs-listed-when-passed-on): a pack this program
            // links under another declaration than the one in force waits on pack.accept_upgrade, by any holder of its
            // Grant power pack.power.accept_upgrade (every Owner, or anyone an Owner gave it to).
            // Only a missing body needs the catalogue comparison.
            let changed = std::cell::LazyCell::new(|| gate.changed_packs());
            let not_here = |pack: &Name| match changed.iter().find(|c| &c.pack == pack) {
                Some(c) => pack_verbs::NotHereListed::waits_for_upgrade(c.in_force, c.linked),
                None => pack_verbs::NotHereListed::no_body(),
            };
            Ok(plain(
                part_b::output(&pack_verbs::verbs_here(
                    &read.verbs,
                    granted,
                    not_here,
                    &openings,
                )),
                Batch::new(),
                &view,
            ))
        }
        Step::ListCatalogue => {
            let bodies: Vec<core_pack::BodyHere> = gate
                .bodies
                .iter()
                .map(|b| b.pin())
                .map(|p| core_pack::BodyHere {
                    name: p.name,
                    version: p.version,
                    hash: p.hash,
                })
                .collect();
            Ok(plain(
                part_b::output(&pack_verbs::listing_here_with_compiled(
                    &view,
                    &gate.verbs,
                    &bodies,
                    &gate.compiled,
                    &read.folded,
                    |pack| crate::open::read_proved_catalogue_record(&read.snapshot, pack),
                )),
                Batch::new(),
                &view,
            ))
        }
        Step::Handover => {
            let (ask, batch) = gate.with_mldsa87(|| handover::file(read, judged, f, &view))?;
            Ok(plain(part_b::output(&ask), batch, &view))
        }
        Step::Answer => {
            let provider = gate.mldsa87_status.serving;
            core_secret::signing::with_mldsa87_provider(provider, || {
                settle_handover::answer(gate, read, judged, f, &cx, &view, &facts, times)
            })
        }
        Step::OpenAsks => {
            let me = part_b::person_of(&cx)?;
            let owner = read.folded.owners().contains(&me);
            let direct = opening::direct(f, judged);
            let seen: Vec<_> = core_checkin::open_asks_for(&view, me, owner)
                .into_iter()
                .filter_map(|open| open_ask(gate, read, judged, open, owner, direct))
                .collect();
            Ok(plain(part_b::output(&seen), Batch::new(), &view))
        }
        // The proved caller's own held acts whose asks still wait and no one else's, for an Owner
        // as for anyone; a machine or a pack is no person, refused as `checkin.open_asks` is.
        Step::OwnHeldActs => {
            let me = core_decls::grant::Holder::person(part_b::person_of(&cx)?);
            let seen = super::held::own_waiting(&read.snapshot, &me);
            Ok(plain(part_b::output(&seen), Batch::new(), &view))
        }
        Step::SettledAsk => {
            let seen = checkin::settled_ask_seen(&cx, &view, input, &facts, |ask, id| {
                draft_refs(&view, &facts, judged, ask, crate::HeldId(id))
            })?;
            Ok(plain(part_b::output(&seen), Batch::new(), &view))
        }
        Step::Decide => {
            let args: checkin::DecideArgs = part_b::args(&checkin::DECIDE, input)?;
            let answer = gate
                .ports
                .sure_model
                .as_deref()
                .map(|m| m.answer(&args.question))
                .unwrap_or(TypedAnswer::Abstain);
            Ok(plain(
                part_b::output(&args.decided(answer)),
                Batch::new(),
                &view,
            ))
        }
        // The pack tap: the admission the installer's act named, signed with the installer's key kept here; and (need
        // ADEF-NEW-6) the admission inside a person's own act, signed with that person's key kept here.
        Step::AdmitAgent | Step::AdmitAgentOfAct => {
            let tapped = match route.step {
                Step::AdmitAgent => {
                    crate::core_body::part_b::pack_tap::tapped_admission(&cx, &view, input, &facts)?
                }
                _ => crate::core_body::part_b::pack_tap::act_admission(&cx, &view, input, &facts)?,
            };
            let key = super::sign::key_of_person(gate, &read.folded, tapped.signer)
                .ok_or_else(|| Refusal::new(crate::words::NO_KEY_HERE, "the key of the person whose act admits the agent is not kept on this machine"))?;
            let mut out = plain(part_b::output(&tapped.person), tapped.batch, &view);
            out.acts =
                super::sign::sign_drafts_with(gate, read, &judged.actor, key, &tapped.acts, times)?;
            Ok(out)
        }
        Step::SeatSlot => seat::run(gate, read, judged, f, &cx, &view, &facts, times),
    })()?;
    let floor =
        core_rows::readers::Readers::meet_fields(out.floor.as_ref(), view.served_floor().as_ref());
    Ok(BodyOut {
        served: view.served(),
        weighed: view.weighed(),
        sources: view.sources(),
        floor,
        ..out
    })
}

/// An invitation by a link (People's second pass, "the calls the Gate must make", 1): the link's
/// secret drawn here, only its commitment written; in a rooted vault the inviter's key co-signs
/// the terms (a signature, not an act: no number is taken, so the inviter may sign anything
/// before the accept, which mends gate-j1-4 for this form).
#[allow(clippy::too_many_arguments)]
fn invite_by_link(
    gate: &mut Gate,
    read: &ReadState,
    judged: &Judged,
    cx: &core_pack_api::ActContext,
    view: &crate::view::NarrowedView,
    facts: &CoreFacts<'_>,
    a: people::InviteArgs,
) -> Result<BodyOut, Refusal> {
    let inviter = part_b::person_of(cx)?;
    let asks_account = a.asks_account;
    let mut secret = [0u8; 32];
    secret.copy_from_slice(&core_secret::Keystore::random(32));
    let link = core_people::invitee::LinkInvite {
        inviter,
        kind: a.kind,
        label: a.label,
        machine: facts.machine,
        now: cx.at,
        lasts: a.lasts,
        nonce: part_b::bytes_of_act(cx),
        secret,
        invitee_key: None,
        vault: read.folded.vault.vault(),
    };
    let mut d = core_people::invitee::invite_by_link(&read.folded.people, link)?;
    if asks_account {
        d = d.asking_account()?;
    }
    // The inviter's yes is signed for the proof the invitation asks for: a key, or an account.
    let asks = d
        .invitation
        .proof
        .as_ref()
        .map_or(core_people::invitee::ProofAsked::Key, |p| p.asks);
    let cosign = match &d.terms {
        Some(terms) => {
            let (key, public) = super::sign::signer_for(gate, &read.folded, &judged.actor)
                .ok_or_else(|| Refusal::new(crate::words::NO_KEY_HERE, "the inviter's key, which co-signs the invitation's terms, is not kept on this machine"))?;
            let signature = gate
                .keystore
                .sign(&key, asks.purpose(), &terms.message())
                .ok_or_else(|| {
                    Refusal::new(
                        crate::words::NO_KEY_HERE,
                        "the keystore did not sign the invitation's terms",
                    )
                })?;
            Some((public, signature))
        }
        None => None,
    };
    let invited = people::Invited {
        invitation: d.invitation.id,
        person: d.invitation.person,
    };
    let ends = people::arm_invitation_end(view, facts, &d.invitation)?;
    let rooting = crate::judge::rooting_of(&read.folded.vault);
    let batch = d
        .batch(&read.folded.people, &rooting, cosign, cx.place)?
        .and(ends);
    let mut out = plain(part_b::output(&invited), batch, view);
    out.after = After::Link(secret);
    Ok(out)
}

/// After the act's commit landed: a ticket spent against the proof of that commit, or the bytes
/// handed to the host. The answer the host gets; the kept answer was the body's own.
pub(super) fn after_commit(
    gate: &mut Gate,
    after: After,
    output: Vec<u8>,
    times: Times,
) -> Result<Vec<u8>, Refusal> {
    let after = match after {
        After::RetireKeys(pending) => {
            // The commit that says erased is the last one this writer applied.
            let Some(proof) = gate.writer.last_proof() else {
                return Err(Refusal::new(
                    core_secret::words::NOT_COMMITTED,
                    "no commit has been applied; no key is retired before it",
                ));
            };
            // SE-6: against the Store's witness of that commit; a proof with no witness retires nothing.
            secret::finish_erase_witnessed(&mut gate.keystore, pending, proof)?;
            return Ok(output);
        }
        After::RetireRotated(secret) => {
            let Some(proof) = gate.writer.last_proof() else {
                return Err(Refusal::new(
                    core_secret::words::NOT_COMMITTED,
                    "no commit has been applied; no key is retired before it",
                ));
            };
            let committed: CustodyRecord = gate
                .store
                .snapshot()
                .get(&RowKey::by_id(TABLE_CUSTODY, secret.0))
                .and_then(|r| secret::custody_record_of(&r))
                .ok_or_else(|| {
                    Refusal::new(
                        part_b::words::ROW_MISSING,
                        "the custody record the rotation wrote is not here",
                    )
                })?;
            core_secret::custody::retire_after(&mut gate.keystore, &committed, proof)?;
            return Ok(output);
        }
        After::OfferLeaves(handed) => {
            commit_offer_left(gate, &handed.record, times)?;
            return Ok(handed.image.to_bytes());
        }
        other => other,
    };
    let record = |secret: SecretId| {
        gate.store
            .snapshot()
            .get(&RowKey::by_id(TABLE_CUSTODY, secret.0))
            .and_then(|r| secret::custody_record_of(&r))
            .ok_or_else(|| {
                Refusal::new(
                    part_b::words::ROW_MISSING,
                    "the custody record the commit wrote is not here",
                )
            })
    };
    let proof = || {
        gate.writer.last_proof().ok_or_else(|| {
            Refusal::new(
                core_secret::words::NOT_COMMITTED,
                "no commit has been applied; no bytes before it",
            )
        })
    };
    match after {
        After::Nothing => Ok(output),
        After::ForHost(bytes) => Ok(bytes),
        After::ArchiveWithValues { mut files, pending } => {
            // Every counted record as the commit wrote it: Secret checks each against the ticket and the commit's
            // witness before it opens a value, and seals them all under a key drawn here and handed over once.
            let records: Vec<CustodyRecord> = gate
                .store
                .snapshot()
                .scan(&TABLE_CUSTODY, b"")
                .into_iter()
                .filter_map(|(_, r)| secret::custody_record_of(&r))
                .collect();
            let key: [u8; 32] = core_secret::Keystore::random(32)
                .try_into()
                .expect("32 bytes were asked for");
            let sealed = core_secret::custody::export_values(
                &gate.keystore,
                &records,
                pending,
                proof()?,
                &core_secret::custody::ArchiveKey::from_bytes(key),
            )?;
            files.insert(replica::FILE_SEALED_VALUES.to_string(), sealed.to_bytes());
            files.insert(replica::FILE_VALUES_KEY.to_string(), key.to_vec());
            Ok(postcard::to_allocvec(&files).expect("an archive's files encode"))
        }
        After::RetireKeys(_) | After::RetireRotated(_) | After::OfferLeaves(_) => Ok(output),
        After::Link(secret) => Ok(postcard::to_allocvec(&HandedValue {
            answer: output,
            value: secret.to_vec(),
        })
        .expect("plain data encodes")),
        After::Lend { secret, pending } => {
            let lend = gate
                .store
                .snapshot()
                .get(&RowKey::by_id(TABLE_LEND, pending.lend().0))
                .and_then(|r| r.read::<LendRecord>())
                .ok_or_else(|| {
                    Refusal::new(
                        part_b::words::ROW_MISSING,
                        "the lend row the commit wrote is not here",
                    )
                })?;
            let (record, proof) = (record(secret)?, proof()?);
            gate.ports.with_sandbox(|sandbox| {
                hand_over_to(sandbox, &gate.keystore, &record, &lend, pending, proof)
            })?;
            Ok(output)
        }
        After::Reveal { secret, pending } => {
            let (record, proof) = (record(secret)?, proof()?);
            gate.ports.with_reveal_recipient(|recipient| {
                hand_reveal_to(recipient, &gate.keystore, &record, pending, proof)
            })?;
            Ok(output)
        }
    }
}

/// An accept whose arguments name another proof than the one its caller was proved by: the proof step takes the
/// two together, so only a held act whose arguments were changed could come here.
fn accept_proof_differs() -> Refusal {
    Refusal::new(
        core_people::words::KEY_NOT_BOUND,
        "the accept's arguments name another proof than the one its caller was proved by",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Id, Purpose};
    use core_pack_api::ActInput;
    use core_secret::broker::{Binding, Destination, Placement};
    use core_secret::custody::PendingHandle;
    use core_secret::{SecretId, WrapKeyHandle};

    fn frame<T: Serialize>(args: &T) -> Vec<u8> {
        ActInput {
            args: postcard::to_allocvec(args).expect("args encode"),
            ..ActInput::default()
        }
        .encode()
    }

    #[test]
    fn carries_value_after_door_rejects_raw_args_and_accept_invite_and_allows_deposited() {
        let put_route = route_of(&secret::PUT, true).expect("secret.put route");
        let rotate_route = route_of(&secret::ROTATE, true).expect("secret.rotate route");
        let accept_route = route_of(&people::ACCEPT_INVITE, true).expect("accept_invite route");
        let erase_route = route_of(&secret::ERASE, true).expect("secret.erase route");

        assert!(carries_a_value(put_route));
        assert!(carries_a_value(rotate_route));
        assert!(carries_a_value(accept_route));
        assert!(!carries_a_value(erase_route));

        let mut keystore = core_secret::Keystore::in_memory();
        let binding = Binding {
            account: Id::of(Purpose::new("test.gate.hands"), &[b"account"]),
            destination: Destination {
                host: "api.example.com".into(),
                subdomains: false,
            },
            purpose: secret::USE,
        };
        let secret_id = SecretId::of(&[b"secret"]);
        let put_pending = core_secret::custody::deposit(
            &mut keystore,
            core_secret::SecretValue::new(b"live-put-secret-value".to_vec()),
            None,
        )
        .expect("live put deposit");
        let rotate_pending = core_secret::custody::deposit(
            &mut keystore,
            core_secret::SecretValue::new(b"live-rotate-secret-value".to_vec()),
            Some(secret_id),
        )
        .expect("live rotate deposit");
        let forged_pending = PendingHandle(WrapKeyHandle(Id::of(
            Purpose::new("test.gate.hands"),
            &[b"forged-wrap"],
        )));

        for len in [20usize, 31, 32, 41] {
            let raw_put = frame(&secret::PutArgs {
                bindings: vec![binding.clone()],
                placement: Placement::BearerHeader,
                paid: false,
                value: vec![b'p'; len],
            });
            let raw_rotate = frame(&secret::RotateArgs {
                secret: secret_id,
                value: vec![b'r'; len],
            });
            assert_eq!(
                deposit_named_by(&secret::PUT, &raw_put),
                None,
                "raw put of len {len} must not decode as deposited args"
            );
            assert_eq!(
                deposit_named_by(&secret::ROTATE, &raw_rotate),
                None,
                "raw rotate of len {len} must not decode as deposited args"
            );
            assert!(carries_value_after_door(
                put_route, &raw_put, None, &keystore
            ));
            assert!(carries_value_after_door(
                put_route,
                &raw_put,
                Some(put_pending),
                &keystore
            ));
            assert!(carries_value_after_door(
                rotate_route,
                &raw_rotate,
                None,
                &keystore
            ));
            assert!(carries_value_after_door(
                rotate_route,
                &raw_rotate,
                Some(rotate_pending),
                &keystore
            ));
        }

        let deposited_put = frame(&secret::PutDepositedArgs {
            bindings: vec![binding.clone()],
            placement: Placement::BearerHeader,
            paid: false,
            pending: put_pending,
        });
        let deposited_rotate = frame(&secret::RotateDepositedArgs {
            secret: secret_id,
            pending: rotate_pending,
        });
        let forged_put = frame(&secret::PutDepositedArgs {
            bindings: vec![binding.clone()],
            placement: Placement::BearerHeader,
            paid: false,
            pending: forged_pending,
        });
        let forged_rotate = frame(&secret::RotateDepositedArgs {
            secret: secret_id,
            pending: forged_pending,
        });

        // Trailing bytes on either the outer frame or inner args are rejected.
        let mut trailing_frame = deposited_put.clone();
        trailing_frame.extend_from_slice(&[0xff, 0xee]);
        assert_eq!(deposit_named_by(&secret::PUT, &trailing_frame), None);
        assert!(carries_value_after_door(
            put_route,
            &trailing_frame,
            Some(put_pending),
            &keystore
        ));
        let mut trailing_args = postcard::to_allocvec(&secret::PutDepositedArgs {
            bindings: vec![binding.clone()],
            placement: Placement::BearerHeader,
            paid: false,
            pending: put_pending,
        })
        .expect("deposited args encode");
        trailing_args.push(0x01);
        let trailing_args_frame = ActInput {
            args: trailing_args,
            ..ActInput::default()
        }
        .encode();
        assert_eq!(deposit_named_by(&secret::PUT, &trailing_args_frame), None);
        assert!(carries_value_after_door(
            put_route,
            &trailing_args_frame,
            Some(put_pending),
            &keystore
        ));

        assert_eq!(
            deposit_named_by(&secret::PUT, &deposited_put),
            Some(put_pending)
        );
        assert_eq!(
            deposit_named_by(&secret::ROTATE, &deposited_rotate),
            Some(rotate_pending)
        );
        assert_eq!(deposit_named_by(&secret::ERASE, &deposited_put), None);

        // Forged/unknown handle is always rejected, even when `deposited` claims it.
        assert!(carries_value_after_door(
            put_route,
            &forged_put,
            None,
            &keystore
        ));
        assert!(carries_value_after_door(
            put_route,
            &forged_put,
            Some(forged_pending),
            &keystore
        ));
        assert!(carries_value_after_door(
            rotate_route,
            &forged_rotate,
            Some(forged_pending),
            &keystore
        ));

        // Genuine live handle requires matching `deposited`.
        assert!(carries_value_after_door(
            put_route,
            &deposited_put,
            None,
            &keystore
        ));
        assert!(carries_value_after_door(
            put_route,
            &deposited_put,
            Some(rotate_pending),
            &keystore
        ));
        assert!(!carries_value_after_door(
            put_route,
            &deposited_put,
            Some(put_pending),
            &keystore
        ));
        assert!(carries_value_after_door(
            rotate_route,
            &deposited_rotate,
            None,
            &keystore
        ));
        assert!(carries_value_after_door(
            rotate_route,
            &deposited_rotate,
            Some(put_pending),
            &keystore
        ));
        assert!(!carries_value_after_door(
            rotate_route,
            &deposited_rotate,
            Some(rotate_pending),
            &keystore
        ));

        // AcceptInvite is still never held; non-secret-carrying routes stay unaffected.
        assert!(carries_value_after_door(
            accept_route,
            &deposited_put,
            Some(put_pending),
            &keystore
        ));
        let raw_put_20 = frame(&secret::PutArgs {
            bindings: vec![binding],
            placement: Placement::BearerHeader,
            paid: false,
            value: vec![b'x'; 20],
        });
        assert!(!carries_value_after_door(
            erase_route,
            &raw_put_20,
            None,
            &keystore
        ));
    }

    #[test]
    fn carries_value_after_door_rejects_31_32_41_byte_raw_secret_aliasing_and_hold_before() {
        use crate::open::{OpenArgs, Start, StoreAt, vault_place};
        use crate::tick::TickBudget;
        use crate::types::{CallAnswer, CallId, CallReq, Origin, Ports, ReceiptEnd};
        use core_rows::scope::Moment;

        let at = |ms: u64| Times {
            recording: Moment(ms),
            authority: Moment(ms),
        };
        let put_route = route_of(&secret::PUT, true).expect("secret.put route");
        let rotate_route = route_of(&secret::ROTATE, true).expect("secret.rotate route");

        let binding = Binding {
            account: Id::of(Purpose::new("test.gate.hands.aliasing"), &[b"account"]),
            destination: Destination {
                host: "api.example.com".into(),
                subdomains: false,
            },
            purpose: secret::USE,
        };

        // 1. Direct unit proof: raw 31-, 32-, and 41-byte PutArgs/RotateArgs fail closed even when
        //    `deposited` is `None`, points to a different live deposit (simulating a `hooks::before`
        //    rewrite back to raw args), or even equals the aliased 31-byte handle (not live in
        //    Keystore).
        let mut ks = core_secret::Keystore::in_memory();
        let live_put = core_secret::custody::deposit(
            &mut ks,
            core_secret::SecretValue::new(b"genuine-door-put-value".to_vec()),
            None,
        )
        .expect("live put deposit");
        let dummy_secret = SecretId::of(&[b"existing-secret"]);
        let live_rotate = core_secret::custody::deposit(
            &mut ks,
            core_secret::SecretValue::new(b"genuine-door-rotate-value".to_vec()),
            Some(dummy_secret),
        )
        .expect("live rotate deposit");

        // Exact wire alias: `Id` encodes as `serialize_bytes(&[rule = 1, 32 bytes])` (33 bytes),
        // so a raw 33-byte secret whose first byte is `1` aliases `PendingHandle` bit-for-bit in
        // untagged `postcard` even with zero trailing bytes; `carries_value_after_door` must still
        // fail closed on it (and on 31-, 32-, and 41-byte raw values).
        let mut aliased_put_val = vec![b'A'; 33];
        aliased_put_val[0] = 1;
        let mut aliased_rotate_val = vec![b'B'; 33];
        aliased_rotate_val[0] = 1;
        let aliased_put_frame = frame(&secret::PutArgs {
            bindings: vec![binding.clone()],
            placement: Placement::BearerHeader,
            paid: false,
            value: aliased_put_val.clone(),
        });
        let aliased_rotate_frame = frame(&secret::RotateArgs {
            secret: dummy_secret,
            value: aliased_rotate_val.clone(),
        });
        let aliased_put = deposit_named_by(&secret::PUT, &aliased_put_frame);
        let aliased_rotate = deposit_named_by(&secret::ROTATE, &aliased_rotate_frame);
        assert!(aliased_put.is_some());
        assert!(aliased_rotate.is_some());
        for deposited in [None, Some(live_put), aliased_put] {
            assert!(carries_value_after_door(
                put_route,
                &aliased_put_frame,
                deposited,
                &ks
            ));
        }
        for deposited in [None, Some(live_rotate), aliased_rotate] {
            assert!(carries_value_after_door(
                rotate_route,
                &aliased_rotate_frame,
                deposited,
                &ks
            ));
        }

        for len in [31usize, 32, 41] {
            let raw_put = frame(&secret::PutArgs {
                bindings: vec![binding.clone()],
                placement: Placement::BearerHeader,
                paid: false,
                value: vec![b'A'; len],
            });
            let raw_rotate = frame(&secret::RotateArgs {
                secret: dummy_secret,
                value: vec![b'B'; len],
            });

            assert_eq!(deposit_named_by(&secret::PUT, &raw_put), None);
            assert_eq!(deposit_named_by(&secret::ROTATE, &raw_rotate), None);
            assert!(carries_value_after_door(put_route, &raw_put, None, &ks));
            assert!(carries_value_after_door(
                put_route,
                &raw_put,
                Some(live_put),
                &ks
            ));
            assert!(carries_value_after_door(
                rotate_route,
                &raw_rotate,
                None,
                &ks
            ));
            assert!(carries_value_after_door(
                rotate_route,
                &raw_rotate,
                Some(live_rotate),
                &ks
            ));
        }

        // 2. End-to-end Gate proof: `hold_before` on raw 31-, 32-, and 41-byte `secret.put` and
        //    `secret.rotate` under `AlwaysAsk` returns `VALUE_NEVER_HELD` (NOT
        //    `PAID_FIRING_WOULD_WAIT`) and never leaks raw bytes or creates deposits.
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "owner".into(),
            times: at(1_000),
        })
        .expect("rooted vault");
        let owner = gate.folded.people.first_person().expect("owner");
        let place = vault_place();

        let owner_call = |gate: &mut Gate, tag: &[u8], verb: Name, input: Vec<u8>, ms: u64| {
            let call = CallId::of(&[tag]);
            let presented = gate
                .present_signing_key(call, at(ms))
                .expect("owner signing key");
            gate.call(
                CallReq {
                    call,
                    verb,
                    input,
                    presented,
                    for_whom: None,
                    place,
                },
                at(ms),
            )
        };

        // Invite and join an agent under AlwaysAsk with [secret.put, secret.rotate].
        let CallAnswer::Done { output, .. } = owner_call(
            &mut gate,
            b"invite-keeper",
            people::INVITE,
            frame(&core_decls::people::InviteArgs {
                kind: core_people::PersonKind::Agent,
                label: "keeper".into(),
                lasts: 86_400_000,
                by_link: true,
                asks_account: false,
            }),
            2_000,
        ) else {
            panic!("owner invite must succeed");
        };
        let handed: HandedValue = postcard::from_bytes(&output).expect("handed invite value");
        let invited: core_decls::people::Invited =
            postcard::from_bytes(&handed.answer).expect("invited answer");
        let link_secret: [u8; 32] = handed.value.as_slice().try_into().expect("32-byte link");

        let mut agent_keys = core_secret::Keystore::in_memory();
        let agent_key = agent_keys.generate();
        let joined = crate::call::invitee::accept_on_own_proof(
            &mut gate,
            &agent_keys,
            &agent_key,
            invited.invitation,
            link_secret,
            "join-keeper",
            place,
            at(2_100),
        )
        .expect("agent accept_on_own_proof");
        assert!(matches!(joined, CallAnswer::Done { .. }));

        let machine = core_machine::MachineId(gate.machine);
        assert!(matches!(
            owner_call(
                &mut gate,
                b"name-keeper",
                part_b::machine::NAME_AGENT,
                frame(&core_machine::acts::AgentNamed {
                    agent: invited.person,
                    machine,
                    moved_from: None,
                }),
                2_200,
            ),
            CallAnswer::Done { .. }
        ));
        assert!(matches!(
            owner_call(
                &mut gate,
                b"grant-keeper",
                part_b::grant::GIVE,
                frame(&core_grant::fold::Give {
                    holder: core_decls::grant::Holder::person(invited.person),
                    role: None,
                    powers: [secret::PUT, secret::ROTATE].into_iter().collect(),
                    reach: core_grant::Reach::Vault,
                    kind: core_grant::GrantKind::Ordinary,
                    line_maxima: std::collections::BTreeMap::new(),
                    widens: None,
                }),
                2_300,
            ),
            CallAnswer::Done { .. }
        ));

        let about = core_checkin::Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
        let whom = core_checkin::Whom::Person(invited.person);
        let author = core_checkin::Author::PolicyHolder(owner);
        let mode_row = core_checkin::ModeRow {
            id: core_checkin::mode_row_id(&about, &core_grant::Reach::Vault, &whom, &author),
            about,
            at: core_grant::Reach::Vault,
            whom,
            mode: core_checkin::Mode::AlwaysAsk,
            author,
        };
        assert!(matches!(
            owner_call(
                &mut gate,
                b"mode-always-ask",
                part_b::checkin::WRITE_MODE_ROW,
                frame(&part_b::checkin::ModeChange::Put(mode_row)),
                2_400,
            ),
            CallAnswer::Done { .. }
        ));

        // Seed an existing secret as Owner and settle its deposit.
        let CallAnswer::Done { output, .. } = owner_call(
            &mut gate,
            b"seed-secret",
            secret::PUT,
            frame(&secret::PutArgs {
                bindings: vec![binding.clone()],
                placement: Placement::BearerHeader,
                paid: false,
                value: b"initial-owner-secret-0001".to_vec(),
            }),
            2_500,
        ) else {
            panic!("owner secret.put must succeed");
        };
        let existing_secret = postcard::from_bytes::<secret::PutDone>(&output)
            .expect("put done")
            .secret;
        let report = gate.tick(at(2_600), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(gate.keystore.pending_deposits().is_empty());

        let agent_req = |gate: &Gate, tag: &[u8], verb: Name, input: Vec<u8>, ms: u64| {
            let call = CallId::of(&[tag]);
            let message = gate.challenge_for(call, at(ms)).message();
            let presented = core_people::Presented::Key {
                key: agent_keys.public(&agent_key).expect("agent pubkey"),
                signature: agent_keys
                    .sign(
                        &agent_key,
                        core_people::proof::PURPOSE_CALLER_PROOF,
                        &message,
                    )
                    .expect("agent signs"),
            };
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            }
        };

        let assert_no_raw_bytes = |gate: &Gate, needle: &[u8]| {
            for (_, row) in gate.store.snapshot().raw_rows() {
                assert!(
                    !row.body.windows(needle.len()).any(|w| w == needle),
                    "raw secret bytes leaked into row of kind {}",
                    row.kind
                );
            }
        };

        let mut clock = 3_000u64;
        for (label, put_secret, rotate_secret) in [
            ("31", vec![b'P'; 31], vec![b'R'; 31]),
            ("32", vec![b'P'; 32], vec![b'R'; 32]),
            ("33-alias", aliased_put_val, aliased_rotate_val),
            ("41", vec![b'P'; 41], vec![b'R'; 41]),
        ] {
            let put_req = agent_req(
                &gate,
                format!("hold-before-put-{label}").as_bytes(),
                secret::PUT,
                frame(&secret::PutArgs {
                    bindings: vec![binding.clone()],
                    placement: Placement::BearerHeader,
                    paid: false,
                    value: put_secret.clone(),
                }),
                clock,
            );
            let put_err = crate::call::hold_before(&mut gate, put_req, Origin::Host, at(clock))
                .expect_err("hold_before on raw secret.put must refuse");
            assert_eq!(
                put_err.word,
                crate::call::words::VALUE_NEVER_HELD,
                "hold_before on {label} raw secret.put returned {} instead of VALUE_NEVER_HELD",
                put_err.word
            );
            assert_ne!(put_err.word, crate::call::words::PAID_FIRING_WOULD_WAIT);
            assert_no_raw_bytes(&gate, &put_secret);
            clock += 100;

            let rotate_req = agent_req(
                &gate,
                format!("hold-before-rotate-{label}").as_bytes(),
                secret::ROTATE,
                frame(&secret::RotateArgs {
                    secret: existing_secret,
                    value: rotate_secret.clone(),
                }),
                clock,
            );
            let rotate_err =
                crate::call::hold_before(&mut gate, rotate_req, Origin::Host, at(clock))
                    .expect_err("hold_before on raw secret.rotate must refuse");
            assert_eq!(
                rotate_err.word,
                crate::call::words::VALUE_NEVER_HELD,
                "hold_before on {label} raw secret.rotate returned {} instead of VALUE_NEVER_HELD",
                rotate_err.word
            );
            assert_ne!(rotate_err.word, crate::call::words::PAID_FIRING_WOULD_WAIT);
            assert_no_raw_bytes(&gate, &rotate_secret);
            clock += 100;
        }
        assert!(gate.keystore.pending_deposits().is_empty());

        // 3. Genuine `deposit_at_the_door` -> held 32-byte `secret.put` and `secret.rotate` ->
        //    approve -> resume still succeeds end-to-end with zero raw bytes in store.
        let genuine_put_val = vec![b'G'; 32];
        let put_req = agent_req(
            &gate,
            b"genuine-held-put-32",
            secret::PUT,
            frame(&secret::PutArgs {
                bindings: vec![binding.clone()],
                placement: Placement::BearerHeader,
                paid: false,
                value: genuine_put_val.clone(),
            }),
            clock,
        );
        let CallAnswer::Held {
            held: put_held,
            receipt: put_receipt,
        } = gate.call(put_req, at(clock))
        else {
            panic!("genuine 32-byte secret.put under AlwaysAsk must be held");
        };
        assert_no_raw_bytes(&gate, &genuine_put_val);
        assert_eq!(gate.keystore.pending_deposits().len(), 1);

        // Even while a real live deposit exists in gate.keystore, `hold_before` with a forged
        // PutDepositedArgs naming that live handle still refuses with VALUE_NEVER_HELD because
        // `hold_before` never ran `deposit_at_the_door` (`deposited == None`).
        let live_handle = gate.keystore.pending_deposits()[0].handle;
        clock += 100;
        let forged_hold_before = agent_req(
            &gate,
            b"hold-before-forged-live-handle",
            secret::PUT,
            frame(&secret::PutDepositedArgs {
                bindings: vec![binding],
                placement: Placement::BearerHeader,
                paid: false,
                pending: live_handle,
            }),
            clock,
        );
        let forged_err =
            crate::call::hold_before(&mut gate, forged_hold_before, Origin::Host, at(clock))
                .expect_err("hold_before with forged live PendingHandle must refuse");
        assert_eq!(forged_err.word, crate::call::words::VALUE_NEVER_HELD);

        clock += 100;
        let (held_row, _) = read_held(&gate.store.snapshot(), &put_held).expect("held put row");
        assert!(matches!(
            owner_call(
                &mut gate,
                b"approve-held-put-32",
                part_b::checkin::ANSWER,
                frame(&part_b::checkin::AnswerArgs {
                    ask: held_row.ask,
                    reply: core_checkin::Reply::ApproveOnce,
                    proof: core_checkin::ProofKind::HolderKey,
                    effect: held_row.effect,
                }),
                clock,
            ),
            CallAnswer::Done { .. }
        ));
        clock += 100;
        let report = gate.tick(at(clock), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(
            report
                .receipts
                .iter()
                .any(|r| r.call == put_receipt.call && r.end == ReceiptEnd::Applied),
            "held 32-byte secret.put must resume and apply"
        );
        clock += 100;
        let report = gate.tick(at(clock), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(gate.keystore.pending_deposits().is_empty());
        assert_no_raw_bytes(&gate, &genuine_put_val);

        let genuine_rotate_val = vec![b'H'; 32];
        clock += 100;
        let rot_req = agent_req(
            &gate,
            b"genuine-held-rotate-32",
            secret::ROTATE,
            frame(&secret::RotateArgs {
                secret: existing_secret,
                value: genuine_rotate_val.clone(),
            }),
            clock,
        );
        let CallAnswer::Held {
            held: rot_held,
            receipt: rot_receipt,
        } = gate.call(rot_req, at(clock))
        else {
            panic!("genuine 32-byte secret.rotate under AlwaysAsk must be held");
        };
        assert_no_raw_bytes(&gate, &genuine_rotate_val);
        assert_eq!(gate.keystore.pending_deposits().len(), 1);

        clock += 100;
        let (held_row, _) = read_held(&gate.store.snapshot(), &rot_held).expect("held rotate row");
        assert!(matches!(
            owner_call(
                &mut gate,
                b"approve-held-rotate-32",
                part_b::checkin::ANSWER,
                frame(&part_b::checkin::AnswerArgs {
                    ask: held_row.ask,
                    reply: core_checkin::Reply::ApproveOnce,
                    proof: core_checkin::ProofKind::HolderKey,
                    effect: held_row.effect,
                }),
                clock,
            ),
            CallAnswer::Done { .. }
        ));
        clock += 100;
        let report = gate.tick(at(clock), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(
            report
                .receipts
                .iter()
                .any(|r| r.call == rot_receipt.call && r.end == ReceiptEnd::Applied),
            "held 32-byte secret.rotate must resume and apply"
        );
        clock += 100;
        let report = gate.tick(at(clock), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(gate.keystore.pending_deposits().is_empty());
        assert_no_raw_bytes(&gate, &genuine_rotate_val);
    }
}

#[cfg(test)]
mod basis_verification_tests {
    use super::*;
    use crate::call::invitee::accept_on_own_proof;
    use crate::call::{FirstProof, admit, judge_flight};
    use crate::core_body::part_b::{
        checkin as checkin_verbs, grant as grant_verbs, people as people_verbs,
        secret as secret_verbs,
    };
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::types::{CallAnswer, CallId, CallReq, Origin, Ports, ReceiptEnd, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_checkin::{
        AskRow, AskState, Author, Mode, ModeRow, ProofKind as AnswerProof, Reply, SettledBy,
        Settlement, Subject, TABLE_ASK, Whom, classes, mode_row_id,
    };
    use core_decls::grant::{Give, GrantKind, Holder, Reach};
    use core_pack_api::ActInput;
    use core_people::{PersonId, PersonKind, Presented};
    use core_rows::scope::Moment;
    use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
    use core_secret::broker::{Binding, Destination, Placement};
    use core_secret::custody::{LendBasis, LendTarget, RevealBasis};
    use core_secret::{KeyHandle, Keystore};
    use proofs_harness::recording::Taken;
    use serde::Serialize;

    const TEST_SECRET: &[u8] = b"sk-basis-test-0123456789abcdefgh";

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn frame<T: Serialize>(args: &T) -> Vec<u8> {
        ActInput {
            args: postcard::to_allocvec(args).expect("args encode"),
            ..ActInput::default()
        }
        .encode()
    }

    fn owner_call<T: Serialize>(
        gate: &mut Gate,
        call_name: &str,
        verb: Name,
        args: &T,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[call_name.as_bytes()]);
        let presented = gate
            .present_signing_key(call, t)
            .expect("owner signing key present");
        gate.call(
            CallReq {
                call,
                verb,
                input: frame(args),
                presented,
                for_whom: None,
                place: vault_place(),
            },
            t,
        )
    }

    fn owner_done<T: Serialize>(
        gate: &mut Gate,
        call_name: &str,
        verb: Name,
        args: &T,
        ms: &mut u64,
    ) -> Vec<u8> {
        *ms += 10;
        match owner_call(gate, call_name, verb, args, at(*ms)) {
            CallAnswer::Done { output, .. } => output,
            CallAnswer::Held { held, .. } => {
                let (row, _) = read_held(&gate.store.snapshot(), &held).expect("held row");
                *ms += 10;
                let a = checkin_verbs::AnswerArgs {
                    ask: row.ask,
                    reply: Reply::ApproveOnce,
                    proof: AnswerProof::ConfirmByHand,
                    effect: row.effect,
                };
                match owner_call(
                    gate,
                    &format!("{call_name}:confirm"),
                    checkin_verbs::ANSWER,
                    &a,
                    at(*ms),
                ) {
                    CallAnswer::Done { .. } => {}
                    other => panic!("confirm failed: {other:?}"),
                }
                *ms += 10;
                let report = gate.tick(at(*ms), crate::tick::TickBudget::default());
                assert!(report.refused.is_empty(), "{:?}", report.refused);
                Vec::new()
            }
            other => panic!("owner call {call_name} failed: {other:?}"),
        }
    }

    fn dev_req<T: Serialize>(
        gate: &Gate,
        keys: &Keystore,
        handle: &KeyHandle,
        call_name: &str,
        verb: Name,
        args: &T,
        t: Times,
    ) -> CallReq {
        let call = CallId::of(&[call_name.as_bytes()]);
        let message = gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: keys.public(handle).expect("dev public key"),
            signature: keys
                .sign(handle, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                .expect("dev signs"),
        };
        CallReq {
            call,
            verb,
            input: frame(args),
            presented,
            for_whom: None,
            place: vault_place(),
        }
    }

    fn dev_call<T: Serialize>(
        gate: &mut Gate,
        keys: &Keystore,
        handle: &KeyHandle,
        call_name: &str,
        verb: Name,
        args: &T,
        t: Times,
    ) -> CallAnswer {
        let req = dev_req(gate, keys, handle, call_name, verb, args, t);
        gate.call(req, t)
    }

    fn give_grant(
        gate: &mut Gate,
        label: &str,
        person: PersonId,
        powers: &[Name],
        ms: &mut u64,
    ) -> core_base::fingerprint::Id {
        let before: Vec<Id> = gate.folded.grant.all().map(|(g, _)| g.id.0).collect();
        let give = Give::new(
            Holder::person(person),
            None,
            powers.iter().cloned().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        owner_done(gate, label, grant_verbs::GIVE, &give, ms);
        gate.folded
            .grant
            .all()
            .map(|(g, _)| g.id.0)
            .find(|id| !before.contains(id))
            .expect("new grant id present")
    }

    fn set_outbound_mode(
        gate: &mut Gate,
        owner: PersonId,
        person: PersonId,
        mode: Mode,
        label: &str,
        ms: &mut u64,
    ) {
        let about = Subject::Class(classes::OUTBOUND_SEND);
        let author = Author::PolicyHolder(owner);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Person(person), &author),
            about,
            at: Reach::Vault,
            whom: Whom::Person(person),
            mode,
            author,
        };
        owner_done(
            gate,
            label,
            checkin_verbs::WRITE_MODE_ROW,
            &checkin_verbs::ModeChange::Put(row),
            ms,
        );
    }

    fn test_id(tag: &str) -> Id {
        Id::of(Purpose::new("test.gate.hands.basis"), &[tag.as_bytes()])
    }

    #[test]
    fn lend_and_reveal_reject_fabricated_grant_and_owner_yes_basis() {
        let mut ms = 1_000u64;
        let sandbox = Taken::default();
        let recipient = Taken::default();
        let ports = Ports {
            sandbox: Some(Box::new(sandbox.clone())),
            reveal_recipient: Some(Box::new(recipient.clone())),
            ..Ports::default()
        };

        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports,
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(ms),
        })
        .expect("vault opens");
        let owner = gate.folded.people.first_person().expect("owner");

        // Owner puts a secret.
        let put_args = secret_verbs::PutArgs {
            bindings: vec![Binding {
                account: test_id("acct"),
                destination: Destination {
                    host: "api.example.com".into(),
                    subdomains: false,
                },
                purpose: secret_verbs::USE,
            }],
            placement: Placement::BearerHeader,
            paid: false,
            value: TEST_SECRET.to_vec(),
        };
        let put_out = owner_done(
            &mut gate,
            "put-secret",
            secret_verbs::PUT,
            &put_args,
            &mut ms,
        );
        let secret_id = postcard::from_bytes::<secret_verbs::PutDone>(&put_out)
            .expect("PutDone")
            .secret;

        // Invite and accept non-Owner Bob.
        let inv_out = owner_done(
            &mut gate,
            "invite-bob",
            people_verbs::INVITE,
            &people_verbs::InviteArgs {
                kind: PersonKind::Human,
                label: "Bob".into(),
                lasts: 86_400_000,
                by_link: true,
                asks_account: false,
            },
            &mut ms,
        );
        let handed: crate::call::HandedValue = postcard::from_bytes(&inv_out).expect("handed");
        let invited: people_verbs::Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let bob = invited.person;
        let mut bob_keys = Keystore::in_memory();
        let bob_key = bob_keys.generate();
        ms += 10;
        let accepted = accept_on_own_proof(
            &mut gate,
            &bob_keys,
            &bob_key,
            invited.invitation,
            handed.value.as_slice().try_into().expect("32 bytes"),
            "accept-bob",
            vault_place(),
            at(ms),
        )
        .expect("accept succeeds");
        assert!(matches!(accepted, CallAnswer::Done { .. }), "{accepted:?}");

        // Give Bob two grants: one covering secret.lend/secret.reveal, and one unrelated grant.
        let grant_lend_reveal = give_grant(
            &mut gate,
            "give-bob-lend-reveal",
            bob,
            &[secret_verbs::LEND, secret_verbs::REVEAL],
            &mut ms,
        );
        let grant_unrelated = give_grant(
            &mut gate,
            "give-bob-unrelated",
            bob,
            &[secret_verbs::LIST],
            &mut ms,
        );

        let mk_lend = |basis: LendBasis| secret_verbs::LendArgs {
            secret: secret_id,
            holder: test_id("sandbox-holder"),
            target: LendTarget::Sandbox(test_id("sandbox")),
            until: Moment(999_000),
            basis: Some(basis),
        };
        let mk_reveal = |basis: RevealBasis| secret_verbs::RevealArgs {
            secret: secret_id,
            why: "audit test".into(),
            basis: Some(basis),
        };

        // --- A. Resumed Check-in OwnerYes verification (end-to-end wrong-id + unit edge cases) ---
        set_outbound_mode(
            &mut gate,
            owner,
            bob,
            Mode::AlwaysAsk,
            "bob-outbound-always-ask",
            &mut ms,
        );
        ms += 10;
        let held_wrong_yes = match dev_call(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-held-wrong-owner-yes",
            secret_verbs::LEND,
            &mk_lend(LendBasis::OwnerYes(test_id("fabricated-yes"))),
            at(ms),
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held under AlwaysAsk, got {other:?}"),
        };
        let (held_row, held_ver) =
            read_held(&gate.store.snapshot(), &held_wrong_yes).expect("held row exists");
        let ask_id = held_row.ask;

        // Build a real Flight/Judged for Bob to verify every resumed AskRow condition directly.
        ms += 10;
        let probe_req = dev_req(
            &gate,
            &bob_keys,
            &bob_key,
            "bob-probe-basis",
            secret_verbs::LEND,
            &mk_lend(LendBasis::OwnerYes(ask_id.0)),
            at(ms),
        );
        let mut probe_flight = admit(
            &gate,
            probe_req,
            Origin::Host,
            FirstProof::default(),
            at(ms),
        )
        .unwrap_or_else(|a| panic!("admit failed: {a:?}"));
        probe_flight.resumed = Some((held_row.clone(), held_ver));
        let read_open = gate.read_state(at(ms));
        let probe_judged = judge_flight(&gate, &read_open, &probe_flight, false).expect("judged");

        // Open (unsettled) AskRow must be rejected for OwnerYes(ask_id).
        assert_eq!(
            verify_lend_basis(
                &read_open,
                &probe_judged,
                &probe_flight,
                Some(LendBasis::OwnerYes(ask_id.0)),
            )
            .unwrap_err()
            .word,
            core_secret::words::LEND_WITHOUT_BASIS
        );
        assert_eq!(
            verify_reveal_basis(
                &read_open,
                &probe_judged,
                &probe_flight,
                Some(RevealBasis::OwnerYes(ask_id.0)),
            )
            .unwrap_err()
            .word,
            core_secret::words::REVEAL_WITHOUT_BASIS
        );

        // Now Owner genuinely approves the held ask; check that:
        // 1) matching yes_id == held.ask.0 passes verify_lend_basis / verify_reveal_basis,
        // 2) mismatched yes_id != held.ask.0 still fails, and
        // 3) resuming the held act (which named fabricated-yes) via tick refuses with LEND_WITHOUT_BASIS.
        ms += 10;
        let ans_args = checkin_verbs::AnswerArgs {
            ask: ask_id,
            reply: Reply::ApproveOnce,
            proof: AnswerProof::ConfirmByHand,
            effect: held_row.effect,
        };
        owner_done(
            &mut gate,
            "owner-approve-bob-lend",
            checkin_verbs::ANSWER,
            &ans_args,
            &mut ms,
        );
        let read_answered = gate.read_state(at(ms));
        assert!(
            verify_lend_basis(
                &read_answered,
                &probe_judged,
                &probe_flight,
                Some(LendBasis::OwnerYes(ask_id.0)),
            )
            .is_ok(),
            "settled Owner Check-in for this resumed act must verify LendBasis::OwnerYes"
        );
        assert!(
            verify_reveal_basis(
                &read_answered,
                &probe_judged,
                &probe_flight,
                Some(RevealBasis::OwnerYes(ask_id.0)),
            )
            .is_ok(),
            "settled Owner Check-in for this resumed act must verify RevealBasis::OwnerYes"
        );
        assert_eq!(
            verify_lend_basis(
                &read_answered,
                &probe_judged,
                &probe_flight,
                Some(LendBasis::OwnerYes(test_id("other-ask-id"))),
            )
            .unwrap_err()
            .word,
            core_secret::words::LEND_WITHOUT_BASIS
        );

        // End-to-end resume of the held act carrying fabricated OwnerYes must refuse and hand over 0 bytes.
        ms += 10;
        let tick_report = gate.tick(at(ms), crate::tick::TickBudget::default());
        assert!(
            tick_report.receipts.iter().any(|r| {
                r.verb == secret_verbs::LEND
                    && r.end == ReceiptEnd::Refused
                    && r.word == Some(core_secret::words::LEND_WITHOUT_BASIS)
            }),
            "resumed lend with fabricated OwnerYes must be refused: {:?}",
            tick_report.receipts
        );
        assert!(
            sandbox.bytes().is_empty(),
            "no secret bytes handed to sandbox on fabricated OwnerYes"
        );

        // Also verify AskRow settlement rejections (Window, Silence, Deny, non-Owner, empty `by`).
        let base_ask: AskRow = gate
            .store
            .snapshot()
            .get(&RowKey::by_id(TABLE_ASK, ask_id.0))
            .and_then(|r| r.read())
            .expect("ask row present");
        let bad_settlements = [
            (
                AskState::Answered,
                Settlement {
                    reply: Reply::ApproveOnce,
                    by: vec![bob],
                    proof: Some(AnswerProof::ConfirmByHand),
                    how: SettledBy::Answer,
                    effect: held_row.effect,
                    at: Moment(ms),
                },
            ),
            (
                AskState::Answered,
                Settlement {
                    reply: Reply::ApproveOnce,
                    by: Vec::new(),
                    proof: None,
                    how: SettledBy::Answer,
                    effect: held_row.effect,
                    at: Moment(ms),
                },
            ),
            (
                AskState::Answered,
                Settlement {
                    reply: Reply::ApproveOnce,
                    by: vec![owner],
                    proof: None,
                    how: SettledBy::Window,
                    effect: held_row.effect,
                    at: Moment(ms),
                },
            ),
            (
                AskState::Answered,
                Settlement {
                    reply: Reply::ApproveOnce,
                    by: vec![owner],
                    proof: None,
                    how: SettledBy::Silence,
                    effect: held_row.effect,
                    at: Moment(ms),
                },
            ),
            (
                AskState::Answered,
                Settlement {
                    reply: Reply::Deny,
                    by: vec![owner],
                    proof: Some(AnswerProof::ConfirmByHand),
                    how: SettledBy::Answer,
                    effect: held_row.effect,
                    at: Moment(ms),
                },
            ),
        ];
        for (idx, (state, settlement)) in bad_settlements.into_iter().enumerate() {
            let mut tampered = base_ask.clone();
            tampered.state = state;
            tampered.settlement = Some(settlement);
            let ask_key = RowKey::by_id(TABLE_ASK, ask_id.0);
            let draft = Draft::of(ask_key, core_checkin::KIND_ASK, vault_place(), &tampered);
            ms += 1;
            let stamp = Stamp {
                who: owner.0,
                when: Moment(ms),
                basis: test_id(&format!("tamper-ask-{idx}")),
                machine: gate.machine,
            };
            let committed = gate
                .writer
                .handle
                .apply(Change::from_batch(Batch::new().put(draft), &stamp))
                .expect("tampered ask applied");
            std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
            let read_bad = gate.read_state(at(ms));
            assert_eq!(
                verify_lend_basis(
                    &read_bad,
                    &probe_judged,
                    &probe_flight,
                    Some(LendBasis::OwnerYes(ask_id.0)),
                )
                .unwrap_err()
                .word,
                core_secret::words::LEND_WITHOUT_BASIS,
                "bad settlement case {idx} must be rejected for lend"
            );
            assert_eq!(
                verify_reveal_basis(
                    &read_bad,
                    &probe_judged,
                    &probe_flight,
                    Some(RevealBasis::OwnerYes(ask_id.0)),
                )
                .unwrap_err()
                .word,
                core_secret::words::REVEAL_WITHOUT_BASIS,
                "bad settlement case {idx} must be rejected for reveal"
            );
        }

        // --- B. Direct non-Owner calls under NeverAsk: fabricated vs legitimate basis ---
        set_outbound_mode(
            &mut gate,
            owner,
            bob,
            Mode::NeverAsk,
            "bob-outbound-never-ask",
            &mut ms,
        );

        for (tag, basis) in [
            (
                "lend-bogus-grant",
                LendBasis::FurtherGrant(test_id("bogus-grant")),
            ),
            (
                "lend-unrelated-grant",
                LendBasis::FurtherGrant(grant_unrelated),
            ),
            (
                "lend-bogus-owner-yes",
                LendBasis::OwnerYes(test_id("bogus-yes")),
            ),
        ] {
            ms += 10;
            match dev_call(
                &mut gate,
                &bob_keys,
                &bob_key,
                tag,
                secret_verbs::LEND,
                &mk_lend(basis),
                at(ms),
            ) {
                CallAnswer::Refused { refusal, .. } => {
                    assert_eq!(
                        refusal.word,
                        core_secret::words::LEND_WITHOUT_BASIS,
                        "{tag}: {refusal:?}"
                    );
                }
                other => panic!("{tag} must be refused, got {other:?}"),
            }
        }
        assert!(
            sandbox.bytes().is_empty(),
            "fabricated lend bases must never hand over bytes"
        );

        for (tag, basis) in [
            (
                "reveal-bogus-grant",
                RevealBasis::CoveringGrant(test_id("bogus-grant")),
            ),
            (
                "reveal-unrelated-grant",
                RevealBasis::CoveringGrant(grant_unrelated),
            ),
            (
                "reveal-bogus-owner-yes",
                RevealBasis::OwnerYes(test_id("bogus-yes")),
            ),
        ] {
            ms += 10;
            match dev_call(
                &mut gate,
                &bob_keys,
                &bob_key,
                tag,
                secret_verbs::REVEAL,
                &mk_reveal(basis),
                at(ms),
            ) {
                CallAnswer::Refused { refusal, .. } => {
                    assert_eq!(
                        refusal.word,
                        core_secret::words::REVEAL_WITHOUT_BASIS,
                        "{tag}: {refusal:?}"
                    );
                }
                other => panic!("{tag} must be refused, got {other:?}"),
            }
        }
        assert!(
            recipient.bytes().is_empty(),
            "fabricated reveal bases must never hand over bytes"
        );

        // Legitimate non-Owner lend & reveal using the real Grant in `judged.under()`.
        ms += 10;
        match dev_call(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-legit-lend",
            secret_verbs::LEND,
            &mk_lend(LendBasis::FurtherGrant(grant_lend_reveal)),
            at(ms),
        ) {
            CallAnswer::Done { .. } => {}
            other => panic!("legitimate FurtherGrant lend must succeed: {other:?}"),
        }
        assert_eq!(sandbox.bytes(), [TEST_SECRET.to_vec()]);

        ms += 10;
        match dev_call(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-legit-reveal",
            secret_verbs::REVEAL,
            &mk_reveal(RevealBasis::CoveringGrant(grant_lend_reveal)),
            at(ms),
        ) {
            CallAnswer::Done { .. } => {}
            other => panic!("legitimate CoveringGrant reveal must succeed: {other:?}"),
        }
        assert_eq!(recipient.bytes(), [TEST_SECRET.to_vec()]);

        // Legitimate direct proved Owner lend & reveal with OwnerYes still succeed.
        owner_done(
            &mut gate,
            "owner-legit-lend",
            secret_verbs::LEND,
            &mk_lend(LendBasis::OwnerYes(test_id("owner-direct-lend-yes"))),
            &mut ms,
        );
        assert_eq!(sandbox.bytes().len(), 2);

        owner_done(
            &mut gate,
            "owner-legit-reveal",
            secret_verbs::REVEAL,
            &mk_reveal(RevealBasis::OwnerYes(test_id("owner-direct-reveal-yes"))),
            &mut ms,
        );
        assert_eq!(recipient.bytes().len(), 2);
    }
}
