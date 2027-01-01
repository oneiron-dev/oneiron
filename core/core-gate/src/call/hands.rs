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
        batch,
        shown: view.shown(),
        floor: view.served_floor(),
        ..BodyOut::new(output, view.sources())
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
    keys.extend(origin.named_rows().iter().map(|(key, _)| key.clone()));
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
        Step::Accept | Step::AcceptInvite => {
            accept_invitation(gate, read, judged, &view, &facts, route.step, input)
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

fn accept_invitation(
    gate: &mut Gate,
    read: &ReadState,
    judged: &Judged,
    view: &crate::view::NarrowedView,
    facts: &CoreFacts<'_>,
    step: Step,
    input: &[u8],
) -> Result<BodyOut, Refusal> {
    use core_people::{PersonKind, invitation, invitee};
    let actor = &judged.actor;
    let place = judged.input.place;
    let at = judged.times.recording;
    let times = facts.times;
    let kind = |id: &invitation::InvitationId| {
        invitation::read_invitation(view, id).map(|(inv, _)| inv.kind)
    };
    let (id, kind, accepted) = if step == Step::Accept {
        let args: people::InvitationArgs = part_b::args(&people::ACCEPT, input)?;
        let id = args.invitation;
        (
            id,
            kind(&id),
            invitation::accept(view, &id, facts.machine, at, place)?,
        )
    } else if matches!(actor, ProvedActor::Invitee { proved, .. } if proved.kind == ProofKind::SignIn)
    {
        // An account invitee has no key. The machine named by the invitation signs for them.
        let args: people::AcceptArgs = part_b::args(&people::ACCEPT_INVITE, input)?;
        let people::AcceptWith::Account { subject } = args.with else {
            return Err(accept_proof_differs());
        };
        let proved =
            crate::judge::account_invitee_of(actor, subject).expect("the invitee proved a sign-in");
        let draft = part_b::act(invitee::account_accept_draft(view, &proved, args.secret)?);
        let signed = sign_drafts(gate, read, actor, &[draft], times)?.pop();
        let id = args.invitation;
        (
            id,
            kind(&id),
            invitee::accept_by_account(view, &proved, signed, facts.machine, at, place)?,
        )
    } else {
        let proved = crate::judge::invitee_of(actor).ok_or_else(|| {
            Refusal::new(
                core_people::words::KEY_NOT_BOUND,
                "only the invitee, proved by the invitation, accepts it on their own proof",
            )
        })?;
        let args: people::AcceptArgs = part_b::args(&people::ACCEPT_INVITE, input)?;
        let people::AcceptWith::Key { signed, .. } = args.with else {
            return Err(accept_proof_differs());
        };
        let id = args.invitation;
        (
            id,
            kind(&id),
            invitee::accept_by_invitee(view, &proved, signed, facts.machine, at, place)?,
        )
    };
    let ends = people::disarm_invitation_end(view, facts, &id)?;
    let acts = match accepted.admission {
        // Includes legacy invitations signed at issue and the device-signed invitee proof.
        Some(signed) => vec![signed],
        None if step == Step::Accept && read.folded.rooted => {
            // Take a sequence number only on acceptance, preferring the inviter's own key.
            let (inv, _) = invitation::read_invitation(view, &id).ok_or_else(|| {
                Refusal::new(
                    core_people::words::INVITATION_UNKNOWN,
                    "no such invitation on this machine",
                )
            })?;
            let draft = part_b::act(invitation::admission_draft(&inv));
            match super::sign::key_of_person(gate, &read.folded, inv.inviter) {
                Some(key) => {
                    super::sign::sign_drafts_with(gate, read, actor, key, &[draft], times)?
                }
                None => sign_drafts(gate, read, actor, &[draft], times)?,
            }
        }
        None => Vec::new(),
    };
    let mut batch = accepted.batch.and(ends);
    if !read.folded.rooted && kind == Some(PersonKind::Agent) {
        let mut people = read.folded.people.clone();
        people.admit(accepted.person, PersonKind::Agent);
        batch = batch.and(core_gate_read::fold::house_agents_rows_for(
            view,
            &read.folded.scope,
            &people,
        ));
    }
    Ok(BodyOut {
        acts,
        ..plain(part_b::output(&accepted.person), batch, view)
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
    use crate::call::{
        hold_before,
        tests::{
            done, held_of,
            rooted::{Vault, open_args},
        },
    };
    use crate::open::vault_place;
    use crate::tick::TickBudget;
    use crate::types::{CallId, Origin, ReceiptEnd};
    use core_base::fingerprint::{Id, Purpose};
    use core_checkin::{Mode, ProofKind, Reply, Whom, classes};
    use core_decls::grant::Holder;
    use core_pack_api::ActInput;
    use core_people::PersonKind;
    use core_secret::broker::{Binding, Destination, Placement};
    use core_secret::custody::{PendingHandle, deposit};
    use core_secret::{Keystore, SecretValue, WrapKeyHandle};
    use proofs_host::openings::plain;

    pub(super) fn binding() -> Binding {
        Binding {
            account: Id::of(Purpose::new("test.gate.hands"), &[b"account"]),
            destination: Destination {
                host: "api.example.com".into(),
                subdomains: false,
            },
            purpose: secret::USE,
        }
    }

    pub(super) fn put(value: &[u8]) -> secret::PutArgs {
        secret::PutArgs {
            bindings: vec![binding()],
            placement: Placement::BearerHeader,
            paid: false,
            value: value.to_vec(),
        }
    }

    #[derive(Clone, Copy)]
    enum Operation {
        Put,
        Rotate(SecretId),
    }

    impl Operation {
        fn verb(self) -> Name {
            match self {
                Self::Put => secret::PUT,
                Self::Rotate(_) => secret::ROTATE,
            }
        }

        fn raw(self, value: &[u8]) -> ActInput {
            match self {
                Self::Put => plain(&put(value)),
                Self::Rotate(secret) => plain(&secret::RotateArgs {
                    secret,
                    value: value.to_vec(),
                }),
            }
        }

        fn deposited(self, pending: PendingHandle) -> ActInput {
            match self {
                Self::Put => plain(&secret::PutDepositedArgs {
                    bindings: vec![binding()],
                    placement: Placement::BearerHeader,
                    paid: false,
                    pending,
                }),
                Self::Rotate(secret) => plain(&secret::RotateDepositedArgs { secret, pending }),
            }
        }
    }

    // The untagged postcard form of a 33-byte value with a leading rule byte can also decode as an Id.
    fn alias(byte: u8) -> Vec<u8> {
        let mut value = vec![byte; 33];
        value[0] = 1;
        value
    }

    #[test]
    fn carries_value_after_door_rejects_raw_args_and_accept_invite_and_allows_deposited() {
        let mut keys = Keystore::in_memory();
        let secret = SecretId::of(&[b"secret"]);
        let put = deposit(
            &mut keys,
            SecretValue::new(b"live-put-secret-value".to_vec()),
            None,
        )
        .unwrap();
        let rotate = deposit(
            &mut keys,
            SecretValue::new(b"live-rotate-secret-value".to_vec()),
            Some(secret),
        )
        .unwrap();
        let forged = PendingHandle(WrapKeyHandle(Id::of(
            Purpose::new("test.gate.hands"),
            &[b"forged-wrap"],
        )));
        for (op, pending, other, byte, alias_byte) in [
            (Operation::Put, put, rotate, b'p', b'A'),
            (Operation::Rotate(secret), rotate, put, b'r', b'B'),
        ] {
            let verb = op.verb();
            let route = route_of(&verb, true).unwrap();
            assert!(carries_a_value(route));
            let carries =
                |input: &[u8], handle| carries_value_after_door(route, input, handle, &keys);
            for len in [20, 31, 32, 41] {
                for byte in [byte, alias_byte] {
                    let input = op.raw(&vec![byte; len]).encode();
                    assert_eq!(deposit_named_by(&verb, &input), None);
                    for handle in [None, Some(pending)] {
                        assert!(carries(&input, handle), "{verb} length {len}");
                    }
                }
            }
            let aliased = op.raw(&alias(alias_byte)).encode();
            let decoded = deposit_named_by(&verb, &aliased).expect("alias must decode as handle");
            for handle in [None, Some(pending), Some(decoded)] {
                assert!(carries(&aliased, handle));
            }
            let deposited = op.deposited(pending);
            let clean = deposited.encode();
            assert_eq!(deposit_named_by(&verb, &clean), Some(pending));
            assert!(carries(&clean, None));
            assert!(carries(&clean, Some(other)));
            assert!(!carries(&clean, Some(pending)));
            let fake = op.deposited(forged).encode();
            for handle in [None, Some(forged)] {
                assert!(carries(&fake, handle));
            }
            let mut outside = clean;
            outside.extend_from_slice(&[0xff, 0xee]);
            let mut inside = deposited;
            inside.args.push(1);
            for malformed in [outside, inside.encode()] {
                assert_eq!(deposit_named_by(&verb, &malformed), None);
                assert!(carries(&malformed, Some(pending)));
            }
        }
        let accept = route_of(&people::ACCEPT_INVITE, true).unwrap();
        let erase = route_of(&secret::ERASE, true).unwrap();
        let deposited = Operation::Put.deposited(put).encode();
        assert!(carries_a_value(accept));
        assert!(carries_value_after_door(
            accept,
            &deposited,
            Some(put),
            &keys
        ));
        assert!(!carries_a_value(erase));
        assert_eq!(deposit_named_by(&secret::ERASE, &deposited), None);
        assert!(!carries_value_after_door(
            erase,
            &Operation::Put.raw(&[b'x'; 20]).encode(),
            None,
            &keys
        ));
    }

    fn assert_no_raw_bytes(gate: &Gate, needle: &[u8]) {
        for (_, row) in gate.store.snapshot().raw_rows() {
            assert!(
                !row.body.windows(needle.len()).any(|w| w == needle),
                "raw value in {}",
                row.kind
            );
        }
    }

    #[test]
    fn carries_value_after_door_rejects_31_32_41_byte_raw_secret_aliasing_and_hold_before() {
        let mut vault = Vault::open(open_args(vec![], vec![]));
        let agent = vault.device(PersonKind::Agent, "keeper");
        vault.name_agent(agent.person);
        vault.grant(Holder::person(agent.person), &[secret::PUT, secret::ROTATE]);
        vault.set_mode(
            classes::REVERSIBLE_WORK,
            Whom::Person(agent.person),
            Mode::AlwaysAsk,
        );
        let out = done(vault.call(secret::PUT, &put(b"initial-owner-secret-0001"))).0;
        let existing = postcard::from_bytes::<secret::PutDone>(&out)
            .unwrap()
            .secret;
        vault.tick();
        assert!(vault.gate.keystore.pending_deposits().is_empty());

        let reject = |vault: &mut Vault, op: Operation, input: ActInput| {
            let t = vault.next_time();
            let call = CallId::of(&[b"hold-before", &vault.seq.to_le_bytes()]);
            let req = agent.request(vault, call, op.verb(), input, vault_place(), t);
            let refusal =
                hold_before(&mut vault.gate, req, Origin::Host, t).expect_err("no door deposit");
            assert_eq!(refusal.word, crate::call::words::VALUE_NEVER_HELD);
        };
        for (op, byte, alias_byte) in [
            (Operation::Put, b'P', b'A'),
            (Operation::Rotate(existing), b'R', b'B'),
        ] {
            for raw in [
                vec![byte; 31],
                vec![byte; 32],
                alias(alias_byte),
                vec![byte; 41],
            ] {
                reject(&mut vault, op, op.raw(&raw));
                assert_no_raw_bytes(&vault.gate, &raw);
                assert!(vault.gate.keystore.pending_deposits().is_empty());
            }
        }
        for (op, byte) in [(Operation::Put, b'G'), (Operation::Rotate(existing), b'H')] {
            let raw = [byte; 32];
            let t = vault.next_time();
            let req = agent.request(
                &vault,
                CallId::of(&[b"genuine", &[byte]]),
                op.verb(),
                op.raw(&raw),
                vault_place(),
                t,
            );
            let (held, receipt) = held_of(vault.gate.call(req, t));
            assert_no_raw_bytes(&vault.gate, &raw);
            let live = vault.gate.keystore.pending_deposits();
            assert_eq!(live.len(), 1);
            // A live handle alone carries no authority to claim this call passed through the door.
            reject(&mut vault, op, op.deposited(live[0].handle));
            let (row, _) = read_held(&vault.gate.store.snapshot(), &held).unwrap();
            done(vault.call(
                checkin::ANSWER,
                &checkin::AnswerArgs {
                    ask: row.ask,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                    effect: row.effect,
                },
            ));
            let t = vault.next_time();
            let report = vault.gate.tick(t, TickBudget::default());
            assert!(report.refused.is_empty(), "{:?}", report.refused);
            assert!(
                report
                    .receipts
                    .iter()
                    .any(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
            );
            vault.tick();
            assert!(vault.gate.keystore.pending_deposits().is_empty());
            assert_no_raw_bytes(&vault.gate, &raw);
        }
    }
}

#[cfg(test)]
mod basis_verification_tests {
    use super::*;
    use crate::call::{
        judge_flight,
        nested::tests::admitted,
        tests::{
            done, held_of, refused,
            rooted::{Vault, open_args},
        },
    };
    use crate::open::vault_place;
    use crate::types::{CallId, Ports, ReceiptEnd};
    use core_base::fingerprint::{Id, Purpose};
    use core_checkin::{
        AskState, Mode, ProofKind as AnswerProof, Reply, SettledBy, Settlement, TABLE_ASK, Whom,
        classes,
    };
    use core_decls::grant::Holder;
    use core_pack_api::ActInput;
    use core_people::PersonKind;
    use core_rows::scope::Moment;
    use core_rows::store::{Change, Draft, Stamp};
    use core_secret::custody::{LendBasis, LendTarget, RevealBasis};
    use core_secret::words::{LEND_WITHOUT_BASIS, REVEAL_WITHOUT_BASIS};
    use proofs_harness::recording::Taken;
    use proofs_host::openings::plain;

    const TEST_SECRET: &[u8] = b"sk-basis-test-0123456789abcdefgh";

    fn test_id(tag: &str) -> Id {
        Id::of(Purpose::new("test.gate.hands.basis"), &[tag.as_bytes()])
    }

    #[test]
    fn lend_and_reveal_reject_fabricated_grant_and_owner_yes_basis() {
        let sandbox = Taken::default();
        let recipient = Taken::default();
        let mut args = open_args(vec![], vec![]);
        args.ports = Ports {
            sandbox: Some(Box::new(sandbox.clone())),
            reveal_recipient: Some(Box::new(recipient.clone())),
            ..Ports::default()
        };
        let mut vault = Vault::open(args);
        let owner = vault.owner;
        let place = vault_place();
        let out = done(vault.call(secret::PUT, &tests::put(TEST_SECRET))).0;
        let secret = postcard::from_bytes::<secret::PutDone>(&out)
            .unwrap()
            .secret;
        let bob = vault.device(PersonKind::Human, "Bob");
        let holder = Holder::person(bob.person);
        let permitted = vault.grant(holder, &[secret::LEND, secret::REVEAL]).0;
        let unrelated = vault.grant(holder, &[secret::LIST]).0;
        let lend = |basis| secret::LendArgs {
            secret,
            holder: test_id("sandbox-holder"),
            target: LendTarget::Sandbox(test_id("sandbox")),
            until: Moment(999_000),
            basis: Some(basis),
        };
        let reveal = |basis| secret::RevealArgs {
            secret,
            why: "audit test".into(),
            basis: Some(basis),
        };
        let by_bob = |vault: &mut Vault, verb, input: ActInput| {
            let t = vault.next_time();
            let call = CallId::of(&[b"bob", &vault.seq.to_le_bytes()]);
            let req = bob.request(vault, call, verb, input, place, t);
            vault.gate.call(req, t)
        };

        vault.set_mode(
            classes::OUTBOUND_SEND,
            Whom::Person(bob.person),
            Mode::AlwaysAsk,
        );
        let fake = lend(LendBasis::OwnerYes(test_id("fabricated-yes")));
        let (held, _) = held_of(by_bob(&mut vault, secret::LEND, plain(&fake)));
        let (row, version) = read_held(&vault.gate.store.snapshot(), &held).unwrap();
        let ask = row.ask;
        let read = vault.read_state();
        let req = bob.request(
            &vault,
            CallId::of(&[b"bob-probe-basis"]),
            secret::LEND,
            plain(&lend(LendBasis::OwnerYes(ask.0))),
            place,
            read.times,
        );
        let mut flight = admitted(&vault.gate, req, read.times);
        flight.resumed = Some((row.clone(), version));
        let judged = judge_flight(&vault.gate, &read, &flight, false).expect("judged");
        let check = |read: &ReadState, id, allowed: bool| {
            let can_lend = verify_lend_basis(read, &judged, &flight, Some(LendBasis::OwnerYes(id)));
            let can_reveal =
                verify_reveal_basis(read, &judged, &flight, Some(RevealBasis::OwnerYes(id)));
            if allowed {
                can_lend.expect("owner approved this lend");
                can_reveal.expect("owner approved this reveal");
            } else {
                assert_eq!(can_lend.unwrap_err().word, LEND_WITHOUT_BASIS);
                assert_eq!(can_reveal.unwrap_err().word, REVEAL_WITHOUT_BASIS);
            }
        };
        check(&read, ask.0, false);
        done(vault.call(
            checkin::ANSWER,
            &checkin::AnswerArgs {
                ask,
                reply: Reply::ApproveOnce,
                proof: AnswerProof::ConfirmByHand,
                effect: row.effect,
            },
        ));
        let answered = vault.read_state();
        check(&answered, ask.0, true);
        check(&answered, test_id("other-ask-id"), false);
        let t = vault.next_time();
        let report = vault.gate.tick(t, crate::tick::TickBudget::default());
        assert!(report.receipts.iter().any(|r| r.verb == secret::LEND
            && r.end == ReceiptEnd::Refused
            && r.word == Some(LEND_WITHOUT_BASIS)));
        assert!(sandbox.bytes().is_empty());

        let (mut stored, _) = core_checkin::read_ask(&vault.gate.store.snapshot(), ask).unwrap();
        let hand = Some(AnswerProof::ConfirmByHand);
        for (case, by, proof, how, reply) in [
            (
                "non-owner",
                vec![bob.person],
                hand,
                SettledBy::Answer,
                Reply::ApproveOnce,
            ),
            (
                "no holder",
                vec![],
                None,
                SettledBy::Answer,
                Reply::ApproveOnce,
            ),
            (
                "window",
                vec![owner],
                None,
                SettledBy::Window,
                Reply::ApproveOnce,
            ),
            (
                "silence",
                vec![owner],
                None,
                SettledBy::Silence,
                Reply::ApproveOnce,
            ),
            ("denied", vec![owner], hand, SettledBy::Answer, Reply::Deny),
        ] {
            stored.state = AskState::Answered;
            stored.settlement = Some(Settlement {
                reply,
                by,
                proof,
                how,
                effect: row.effect,
                at: t.recording,
            });
            let draft = Draft::of(
                RowKey::by_id(TABLE_ASK, ask.0),
                core_checkin::KIND_ASK,
                place,
                &stored,
            );
            let stamp = Stamp {
                who: owner.0,
                when: vault.next_time().recording,
                basis: test_id(case),
                machine: vault.gate.machine,
            };
            let committed = vault
                .gate
                .writer
                .handle
                .apply(Change::from_batch(Batch::new().put(draft), &stamp))
                .unwrap();
            std::sync::Arc::make_mut(&mut vault.gate.folded).store_seq = committed.seq;
            check(&vault.read_state(), ask.0, false);
        }

        vault.set_mode(
            classes::OUTBOUND_SEND,
            Whom::Person(bob.person),
            Mode::NeverAsk,
        );
        let bogus = test_id("bogus-grant");
        let yes = test_id("bogus-yes");
        for (lend_basis, reveal_basis) in [
            (
                LendBasis::FurtherGrant(bogus),
                RevealBasis::CoveringGrant(bogus),
            ),
            (
                LendBasis::FurtherGrant(unrelated),
                RevealBasis::CoveringGrant(unrelated),
            ),
            (LendBasis::OwnerYes(yes), RevealBasis::OwnerYes(yes)),
        ] {
            let denied = by_bob(&mut vault, secret::LEND, plain(&lend(lend_basis)));
            assert_eq!(refused(denied).0.word, LEND_WITHOUT_BASIS);
            let denied = by_bob(&mut vault, secret::REVEAL, plain(&reveal(reveal_basis)));
            assert_eq!(refused(denied).0.word, REVEAL_WITHOUT_BASIS);
            assert!(sandbox.bytes().is_empty() && recipient.bytes().is_empty());
        }

        done(by_bob(
            &mut vault,
            secret::LEND,
            plain(&lend(LendBasis::FurtherGrant(permitted))),
        ));
        done(by_bob(
            &mut vault,
            secret::REVEAL,
            plain(&reveal(RevealBasis::CoveringGrant(permitted))),
        ));
        assert_eq!(sandbox.bytes(), [TEST_SECRET.to_vec()]);
        assert_eq!(recipient.bytes(), [TEST_SECRET.to_vec()]);

        for (verb, input) in [
            (
                secret::LEND,
                plain(&lend(LendBasis::OwnerYes(test_id("owner-direct-lend-yes")))),
            ),
            (
                secret::REVEAL,
                plain(&reveal(RevealBasis::OwnerYes(test_id(
                    "owner-direct-reveal-yes",
                )))),
            ),
        ] {
            let answer = vault.call_at(verb, input, place);
            if let crate::types::CallAnswer::Held { held, .. } = answer {
                let (row, _) = read_held(&vault.gate.store.snapshot(), &held).unwrap();
                done(vault.call(
                    checkin::ANSWER,
                    &checkin::AnswerArgs {
                        ask: row.ask,
                        reply: Reply::ApproveOnce,
                        proof: AnswerProof::ConfirmByHand,
                        effect: row.effect,
                    },
                ));
                vault.tick();
            } else {
                done(answer);
            }
        }
        let expected = [TEST_SECRET.to_vec(), TEST_SECRET.to_vec()];
        assert_eq!(sandbox.bytes(), expected);
        assert_eq!(recipient.bytes(), expected);
    }
}
