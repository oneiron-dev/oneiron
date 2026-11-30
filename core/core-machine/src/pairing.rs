// PORTED FROM crates/oneiron/src/authority/slip_pairing/ @ fc850abbb26
//! Pairing: how a computer joins (table 1.9, row "pair"; step 2, 4.5 "A machine that joins later").
//!
//! 1. On the owner's yes, a machine that is in shows a link: [`show_link`] writes the waiting row on
//!    that machine only. The link holds a challenge (handed in: no randomness below the Gate) and
//!    the pin from Vault ("a challenge-bound pin to the exact checkpoint, vault genesis, eligible
//!    authority roots and quorum policy", identity hub `#checkpoints`).
//! 2. The joining machine reads [`ChallengeBoundPin`] from the link (its QR payload) and answers
//!    with its own key and a signature over the challenge and the pin ([`answer_pin`]).
//! 3. On the machine that showed it, [`redeem`] checks the answer, removes the link's row in the
//!    same commit (MA-5), and gives the drafts of the acts the Gate signs with the Owner's key and
//!    folds in that commit: `machine.paired`, Grant's give with the machine as holder, and the
//!    owner's answer when the link carried one.
//! 4. The joining machine checks the first act against the pin (`core_vault::checkpoint`), and the
//!    `machine.paired` act that arrives against what it answered ([`check_own_pairing`]).
//!
//! Pairing gives a Grant and nothing else ([`PAIRING_GIVES`]); what it never gives is listed as
//! data ([`PAIRING_DOES_NOT_GIVE`], MA-4).

use crate::acts::{KIND_PAIRED, KIND_PROFILE, KIND_REMOVED, KIND_RESTORED_COPY_JOINED, Paired, ProfileAnswer, Removal, RemovalReason, RestoredCopyJoined};
use crate::rows::{KIND_LINK, TABLE_LINK};
use crate::{DeviceClass, MachineClass, MachineId, MachinePart, powers, words};
use core_base::fingerprint::{Id, Purpose};
use core_grant::fold::{Give, act_kinds as grant_kinds};
use core_decls::grant::{Holder, HolderKind};
use core_grant::{GrantKind, GrantPart, Reach};
use core_people::{ActDraft, PersonId};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore, PublicKey, ReceivingKey, Signature};
use core_rows::form::FormError;
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_vault::checkpoint::PairingPin;
use core_vault::{SignedAct, VaultId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

core_base::typed_id!(
    /// The id of a pairing link: its challenge and the machine that showed it.
    pub PairingLinkId, "machine.pairing_link"
);

/// The purpose under which a machine signs its own identity for this vault.
pub const PURPOSE_PAIRING_POSSESSION: Purpose = Purpose::new("machine.pairing_possession");
/// The purpose of the fingerprint of a pin.
pub const PURPOSE_PIN_PRINT: Purpose = Purpose::new("machine.pin_print");

/// What pairing gives: one Grant holding these powers, at the reach the owner chose.
pub const PAIRING_GIVES: &[Name] = &[powers::HOLD];

/// What pairing never gives (MA-4 and table 1.9), as data. Each needs its own act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotGivenByPairing {
    /// "pairing alone never makes a machine run work" (ARCH-0085 2.6): work starts only after the
    /// box enables the service and the compute pack's Settings for the machine allow it.
    RunWork,
    /// Whose it is and what it is for: an Owner's answer (`machine.profile`). A machine cannot say
    /// of itself that it is the owner's.
    Class,
    /// The home machine: the owner's pick (`machine.home_picked`) and Replica's proof of a full copy.
    HomeMachine,
    /// GR-8: an agent's Grant counts on the machine only by `machine.agent_named`.
    NamedForAgent,
    /// Money: the pairing Grant carries no maximum on any line.
    SpendOnALine,
    /// Any power but [`PAIRING_GIVES`]: each is a separate give by someone who holds it.
    OtherPowers,
}

pub const PAIRING_DOES_NOT_GIVE: &[NotGivenByPairing] = &[
    NotGivenByPairing::RunWork,
    NotGivenByPairing::Class,
    NotGivenByPairing::HomeMachine,
    NotGivenByPairing::NamedForAgent,
    NotGivenByPairing::SpendOnALine,
    NotGivenByPairing::OtherPowers,
];

/// A machine that joins for one job (DESIGN.md 3.4 "A temporary machine"): its Grant ends with the
/// job. The provider that makes the box is a pack.
// CHOICE[C41]: a sandbox or rented container that joins for one job is a Machine; its Grant ends with the job; providers are packs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporaryUse {
    /// The job it joins for (Run's or the compute pack's id).
    pub job: Id,
    /// The job's cutoff: the moment by which the job ends on the machine that runs it.
    pub cutoff: Moment,
}

/// The owner's answer a link may carry, so the joining machine is answered as it pairs (identity
/// hub, row "New device": "a link may carry the owner's machine answer").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkAnswer {
    pub owner: PersonId,
    pub class: MachineClass,
}

/// The waiting row of a pairing link, on the machine that showed it (it never travels).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingLink {
    pub id: PairingLinkId,
    // CHOICE[C53]: a pairing link names its only machine, the one that showed it; another machine refuses it.
    pub shown_on: MachineId,
    #[serde(with = "core_rows::form::bytes32")]
    pub challenge: [u8; 32],
    pub pin: PairingPin,
    /// Where the machine's Grant reaches: the whole vault, or one world and what lies under it.
    pub reach: Reach,
    pub answer: Option<LinkAnswer>,
    pub temporary: Option<TemporaryUse>,
    pub shown_at: Moment,
}

impl PairingLink {
    /// The one reader of a link's waiting row. Its body is the stored form (`core_rows::form`,
    /// fields by name).
    pub fn from_row(row: &Row) -> Result<PairingLink, FormError> {
        crate::rows::of_kind(row, &KIND_LINK)?;
        row.read_in_form()
    }
    /// What the joining machine receives: the link's QR payload.
    pub fn offer(&self) -> ChallengeBoundPin {
        ChallengeBoundPin { link: self.id, challenge: self.challenge, pin: self.pin.clone(), shown_on: self.shown_on }
    }
}

/// The challenge-bound pin a new machine receives (identity hub `#checkpoints`): Vault's pin (the
/// vault's id, the checkpoint, the eligible roots and the quorum policy) with this link's challenge.
// TRIAL[machine-11]: Vault's `PairingPin` carries no challenge and is signed by nobody; the binding is the joining machine's own signature over the pin's fingerprint and the challenge, and the pin's trust rests on the channel the link was shown on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeBoundPin {
    pub link: PairingLinkId,
    pub challenge: [u8; 32],
    pub pin: PairingPin,
    pub shown_on: MachineId,
}

impl ChallengeBoundPin {
    /// The fingerprint of the pin.
    pub fn print(&self) -> Id {
        pin_print(&self.pin)
    }
}

/// The draft of `machine.receiving_key`: the machine states the public half of the key it receives
/// sealed things with (card T26: "two keys from its first commit, one to sign and one to receive
/// what is sealed for it"; the key is Secret's `ReceivingKey`, from `Keystore::receiving_key`). The
/// Gate signs it with the machine's own signing key, which is the proof; the keystore holds both
/// keys before the first commit. A hand-over seals for it (`core_secret::seal_for_machine`), read
/// from the signed profile by [`MachinePart::receiving_key`]; a file key never travels (SE-10).
pub fn receiving_key_draft(machine: MachineId, key: ReceivingKey) -> ActDraft {
    ActDraft::of(crate::acts::KIND_RECEIVING_KEY, &crate::acts::ReceivingKeyStated { machine, key })
}

/// The joining machine's answer: its own key, and its signature over the link, the challenge, the
/// pin's fingerprint and that key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingAnswer {
    pub link: PairingLinkId,
    pub key: PublicKey,
    pub possession: Signature,
    /// The device class the joining machine's host declares: a computer from [`answer_pin`]; a
    /// phone's host sets it. The Owner's signature on `machine.paired` approves it.
    pub device: DeviceClass,
}

/// What [`redeem`] gives the Gate: the batch that removes the link's row (expecting it exactly as
/// read), and the drafts to sign with the Owner's key and fold in the same commit, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redeemed {
    pub machine: MachineId,
    pub batch: Batch,
    pub acts: Vec<ActDraft>,
}

pub fn pin_print(pin: &PairingPin) -> Id {
    Id::of(PURPOSE_PIN_PRINT, &[&postcard::to_allocvec(pin).expect("a pin encodes")])
}

/// The statement a joining machine signs: the link, the challenge, the pin's fingerprint, its key,
/// and the device class its host declares, so no one between the host and the Owner's signature
/// changes what the machine said it is.
pub fn pairing_message(link: &PairingLinkId, challenge: &[u8; 32], pin_print: &Id, key: &PublicKey, device: DeviceClass) -> Vec<u8> {
    postcard::to_allocvec(&("machine.paired", link, challenge, pin_print, key, device)).expect("a pairing statement encodes")
}

/// The statement the rooting commit's machine signs: its own identity for this vault.
pub fn first_machine_message(vault: Option<VaultId>, key: &PublicKey) -> Vec<u8> {
    postcard::to_allocvec(&("machine.first_machine", vault, key)).expect("an identity statement encodes")
}

/// The statement a restored copy signs with its new key.
pub fn restored_copy_message(vault: Option<VaultId>, key: &PublicKey, image_of: &Option<MachineId>) -> Vec<u8> {
    postcard::to_allocvec(&("machine.restored_copy_joined", vault, key, image_of)).expect("an identity statement encodes")
}

/// Shows a pairing link on this machine: the owner's yes, through `call`. The challenge is handed
/// in by the Gate. With no root the vault is one machine: no machine pairs (step 2, 4.5 start C).
#[allow(clippy::too_many_arguments)]
pub fn show_link(
    view: &dyn View,
    part: &MachinePart,
    this_machine: MachineId,
    challenge: [u8; 32],
    pin: PairingPin,
    reach: Reach,
    answer: Option<LinkAnswer>,
    temporary: Option<TemporaryUse>,
    at: Moment,
    place: Place,
) -> Result<(PairingLink, Batch), Refusal> {
    if part.everyone_in().is_empty() || part.the_one_machine().is_some() {
        return Err(Refusal::new(words::NO_ROOT, "a vault with no root is one machine: no machine pairs"));
    }
    if !part.is_in(&this_machine) {
        return Err(Refusal::new(words::THIS_MACHINE_NOT_IN, "only a machine that is in shows a pairing link"));
    }
    let id = PairingLinkId::of(&[&challenge, &this_machine.0.to_stored()]);
    let link = PairingLink { id, shown_on: this_machine, challenge, pin, reach, answer, temporary, shown_at: at };
    let key = RowKey::by_id(TABLE_LINK, id.0);
    if view.get(&key).is_some() {
        return Err(Refusal::new(words::LINK_USED, "a link with this challenge was shown before"));
    }
    let draft = Draft::in_form(key.clone(), KIND_LINK, place, &link).map_err(|e| Refusal::new(words::PAYLOAD_UNREADABLE, e.to_string()))?;
    let batch = Batch::new().expect(key, Expected::Absent).put(draft);
    Ok((link, batch))
}

/// The joining machine's side: it signs the offer with its own key, as a computer.
pub fn answer_pin(keystore: &Keystore, key: &KeyHandle, offer: &ChallengeBoundPin) -> Option<PairingAnswer> {
    answer_pin_as(keystore, key, offer, DeviceClass::Computer)
}

/// The same answer for a host that declares its device class: the class is inside the signed statement.
pub fn answer_pin_as(keystore: &Keystore, key: &KeyHandle, offer: &ChallengeBoundPin, device: DeviceClass) -> Option<PairingAnswer> {
    let public = keystore.public(key)?;
    let message = pairing_message(&offer.link, &offer.challenge, &offer.print(), &public, device);
    let (_, possession) = crate::signature::sign_statement(keystore, key, PURPOSE_PAIRING_POSSESSION, &message)?;
    Some(PairingAnswer { link: offer.link, key: public, possession, device })
}

/// On the machine that showed the link: checks the joining machine's answer and gives the batch and
/// the drafts of the pairing commit. A link works once, on this machine only (MA-5): the row is
/// expected exactly as read and removed in the same commit, so a second redeem from the same view
/// is stale at the Store, and one from a later view finds no row.
// TRIAL[machine-20]: the pairing is three signed acts at least, one per notion whose part it changes (Machine's identity, Grant's give, Setting's level, `settings::residence_draft`), because the frame holds one kind and one payload per act and each notion folds only its own kinds (step 2, seam 3); the owner's answer on the link is a fourth.
pub fn redeem(view: &dyn View, this_machine: MachineId, answer: &PairingAnswer) -> Result<Redeemed, Refusal> {
    let key = RowKey::by_id(TABLE_LINK, answer.link.0);
    let row = view.get(&key).ok_or_else(|| Refusal::new(words::LINK_USED, "no such waiting link here: it was used, or shown elsewhere"))?;
    let link = PairingLink::from_row(&row).map_err(|_| Refusal::new(words::PAYLOAD_UNREADABLE, "the link's row does not read"))?;
    if link.shown_on != this_machine {
        return Err(Refusal::new(words::LINK_NOT_HERE, "a pairing link is admitted only by the machine that showed it"));
    }
    let offer = link.offer();
    let message = pairing_message(&link.id, &link.challenge, &offer.print(), &answer.key, answer.device);
    if !core_secret::verify(&answer.key, PURPOSE_PAIRING_POSSESSION, &message, &answer.possession) {
        return Err(Refusal::new(words::BAD_POSSESSION, "the joining machine did not prove its key over this link's challenge, pin and device class"));
    }
    let machine = MachineId::of_key(&answer.key);
    let batch = Batch::new().expect(key.clone(), Expected::Version(row.version())).delete(key);
    let paired = Paired {
        key: answer.key,
        link: link.id,
        challenge: link.challenge,
        pin_print: offer.print(),
        possession: answer.possession.clone(),
        admitted_on: this_machine,
        temporary: link.temporary,
        device: answer.device,
    };
    let mut acts = vec![
        ActDraft::of(KIND_PAIRED, &paired),
        ActDraft::of(grant_kinds::GIVE, &pairing_give(machine, link.reach, link.temporary)),
    ];
    if let Some(a) = link.answer {
        acts.push(ActDraft::of(KIND_PROFILE, &ProfileAnswer { machine, owner: a.owner, class: a.class, revision: 1 }));
    }
    Ok(Redeemed { machine, batch, acts })
}

/// The draft of Grant's give for a paired machine: the machine is the holder; the powers are
/// [`PAIRING_GIVES`]; no role, no line maximum. A temporary machine's Grant ends at its job's
/// cutoff at the latest; the job's end before it is the act `machine.job_ended`
/// ([`crate::removal::job_end_drafts`]).
// TRIAL[machine-7]: no kind of Grant ends with an event; the compute permit ending at the job's cutoff is the latest bound, and the job's end is Machine's act (machine-18); C65 puts that permit in the compute pack (grant-6).
pub fn pairing_give(machine: MachineId, reach: Reach, temporary: Option<TemporaryUse>) -> Give {
    Give {
        holder: Holder::machine(machine.0),
        role: None,
        powers: PAIRING_GIVES.iter().cloned().collect(),
        reach,
        kind: temporary.map_or(GrantKind::Ordinary, |t| GrantKind::ComputePermit { ends: t.cutoff }),
        line_maxima: BTreeMap::new(),
        widens: None,
    }
}

/// MA-4 as a check the Gate runs on a give that rides a pairing commit: it holds no more than
/// [`PAIRING_GIVES`], no role and no line maximum.
pub fn check_pairing_give(give: &Give) -> Result<(), Refusal> {
    let only = give.holder.kind == HolderKind::Machine
        && give.role.is_none()
        && give.line_maxima.is_empty()
        && give.widens.is_none()
        && give.powers.iter().all(|p| PAIRING_GIVES.contains(p));
    if only { Ok(()) } else { Err(Refusal::new(words::PAIRING_GIVES_ONLY, "pairing gives only the power to hold what the Grant's reach admits")) }
}

/// The drafts that end a machine's standing in one commit: the removal, and a take-back of every
/// standing Grant the machine holds, all signed by the Owner who removes it (grant-1: Grant cannot
/// tell a removed machine from a paired one). Until the take-backs count, [`holder_stands`] says no.
/// No check here; [`crate::removal::removal_plan`] checks the machine first (NOTES.md, machine-15).
pub fn removal_drafts(grants: &GrantPart, machine: MachineId, reason: RemovalReason) -> Vec<ActDraft> {
    let mut out = vec![ActDraft::of(KIND_REMOVED, &Removal { machine, reason })];
    out.extend(crate::removal::take_backs(grants, machine));
    out
}

/// Whether a Grant's holder is still there as far as Machine knows: a machine holder only while it
/// is in. The Gate asks this before Grant's judgement for a machine actor.
pub fn holder_stands(part: &MachinePart, holder: &Holder) -> bool {
    holder.kind != HolderKind::Machine || part.is_in(&MachineId(holder.id))
}

/// The joining machine's check of the `machine.paired` act that arrives: it is for this vault,
/// names this machine's key, this link, this challenge and the pin this machine answered.
pub fn check_own_pairing(offer: &ChallengeBoundPin, my_key: &PublicKey, act: &SignedAct) -> Result<(), Refusal> {
    let mismatch = || Refusal::new(words::PIN_MISMATCH, "this pairing act is not the one this machine answered");
    if act.body.kind != KIND_PAIRED || act.body.vault != Some(offer.pin.vault) {
        return Err(mismatch());
    }
    let x: Paired = act.read().ok_or_else(|| Refusal::new(words::PAYLOAD_UNREADABLE, "the pairing act does not read"))?;
    if x.key != *my_key || x.link != offer.link || x.challenge != offer.challenge || x.pin_print != offer.print() || x.admitted_on != offer.shown_on {
        return Err(mismatch());
    }
    Ok(())
}

/// The draft of `machine.first_machine` for the rooting commit: this machine signs its own identity
/// for the vault the rooting names.
pub fn first_machine_draft(keystore: &Keystore, key: &KeyHandle, vault: VaultId, owner: PersonId, class: MachineClass) -> Option<ActDraft> {
    first_machine_draft_on(keystore, key, vault, owner, class, DeviceClass::Computer)
}

/// The same draft for a first machine whose host declared its device class ([`DeviceClass::of_label`]).
pub fn first_machine_draft_on(keystore: &Keystore, key: &KeyHandle, vault: VaultId, owner: PersonId, class: MachineClass, device: DeviceClass) -> Option<ActDraft> {
    let public = keystore.public(key)?;
    let possession = keystore.sign(key, PURPOSE_PAIRING_POSSESSION, &first_machine_message(Some(vault), &public))?;
    Some(ActDraft::of(crate::acts::KIND_FIRST_MACHINE, &crate::acts::FirstMachine { key: public, possession, owner, class, device }))
}

/// The draft of `machine.restored_copy_joined`: a restored install proves its new key.
pub fn restored_copy_draft(keystore: &Keystore, key: &KeyHandle, vault: VaultId, image_of: Option<MachineId>) -> Option<ActDraft> {
    let public = keystore.public(key)?;
    let possession = keystore.sign(key, PURPOSE_PAIRING_POSSESSION, &restored_copy_message(Some(vault), &public, &image_of))?;
    Some(ActDraft::of(KIND_RESTORED_COPY_JOINED, &RestoredCopyJoined { key: public, possession, image_of }))
}
