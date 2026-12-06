//! A restored copy that has not joined, and the two ways it joins (step 2, 3.11 and 4.5, "A
//! restored copy"; step 3, 1.13, the rows "restored, not joined").

use super::rows::{CopyStateRow, JoinedBy, copy_state_draft, copy_state_row};
use super::{COPY_BACK_LIFE, CopyBackMove, CopyBackState, WORK_MADE_CURRENT, copy_state, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_secret::PublicKey;
use core_rows::store::{Batch, Expected, Row, View};
use core_vault::{ActId, Ancestry, SignedAct, VaultId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The owner's act that no other machine is left: "A disaster restore joins as the vault"
/// (ARCH-0038 `#restore-unjoined-work`). A kind of signed act whose rule this part keeps.
pub const KIND_ACT_NO_OTHER_MACHINE_LEFT: Name = Name::new("replica.no_other_machine_left");

/// The payload of [`KIND_ACT_NO_OTHER_MACHINE_LEFT`]: it names the copy that joins, so it cannot
/// join another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoOtherMachineLeft {
    pub storage: Id,
    pub vault: VaultId,
}

/// What may run on a copy (step 3, 1.13, "What runs on a copy that has not joined").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkOnCopy {
    /// A read, the owner's live chat included ("because it only reads").
    Read,
    /// Taking in what arrives (`receive`).
    Receive,
    Pairing,
    /// The owner's act that joins.
    OwnersJoin,
    /// The drain of this copy's own markers.
    DrainOwnMarkers,
    /// Claiming a run or starting a due row.
    Claim,
    /// A send that leaves the vault, the owner's own included.
    Send,
    /// A hold on a line.
    Hold,
}

fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

/// RP-12: on a copy that has not joined, only reads, the join's own work and the copy's own drains
/// run; no run is claimed, no due row started, no send leaves and no hold is written. The Gate asks
/// this at `tick` and at `call`.
// CHOICE[C46]: tick claims no work that came with the image and call lets no send leave; the join's own work and reads run.
// CHOICE[C58]: until it joins, only reads, the work needed to join, and the copy's own drains.
pub fn may_run(view: &dyn View, work: WorkOnCopy) -> Result<(), Refusal> {
    if copy_state(view).joined {
        return Ok(());
    }
    COPY_BACK_LIFE.go(CopyBackState::RestoredNotJoined, CopyBackMove::Work, CopyBackState::RestoredNotJoined)?;
    match work {
        WorkOnCopy::Read | WorkOnCopy::Receive | WorkOnCopy::Pairing | WorkOnCopy::OwnersJoin | WorkOnCopy::DrainOwnMarkers => Ok(()),
        WorkOnCopy::Claim | WorkOnCopy::Send | WorkOnCopy::Hold => {
            Err(refuse(words::WAITS_FOR_JOIN, "this copy has not joined a live machine: the work waits until it joins"))
        }
    }
}

/// RP-15, second half: a copy that has not joined vouches for no other. The Gate asks this before
/// this copy signs an act that could join another copy.
pub fn may_vouch(view: &dyn View) -> bool {
    copy_state(view).joined
}

fn unjoined(view: &dyn View) -> Result<(Row, CopyStateRow), Refusal> {
    match copy_state_row(view) {
        Some((row, body)) if !body.joined => Ok((row, body)),
        _ => Err(refuse(words::NOT_RESTORED_UNJOINED, "this copy did not come back from an image or an archive, or has joined")),
    }
}

/// Pairing gives a restored copy an enrolment of its own; this records it. It is the join's own
/// work, so it runs on a copy that has not joined.
pub fn record_own_enrolment(view: &dyn View, enrolment: ActId) -> Result<Batch, Refusal> {
    let (row, mut body) = unjoined(view)?;
    COPY_BACK_LIFE.go(CopyBackState::RestoredNotJoined, CopyBackMove::Work, CopyBackState::RestoredNotJoined)?;
    body.enrolment = Some(enrolment);
    let draft = copy_state_draft(&body);
    Ok(Batch::new().expect(draft.key.clone(), Expected::Version(row.version())).put(draft))
}

fn joined(row: &Row, mut body: CopyStateRow, by: JoinedBy) -> Batch {
    body.joined = true;
    body.joined_by = Some(by);
    let storage = body.storage;
    let draft = copy_state_draft(&body);
    Batch::new()
        .expect(draft.key.clone(), Expected::Version(row.version()))
        .put(draft)
        .owe(WORK_MADE_CURRENT, storage.to_stored().to_vec())
}

/// The first way to join: this copy's fold came to hold `act`, which has this install's own
/// enrolment among its ancestors and was signed by a machine that is itself joined (ARCH-0086 1.6).
///
/// Whether the signer is joined is not a fact of the fold: each copy keeps its own state. So the
/// Gate hands in the keys of the machines it holds as joined, and this copy's own keys: an act
/// signed by a key this copy holds is this copy, or a copy of its image, and never joins it.
// TRIAL[replica-copies-8]: "signed by a machine which is itself joined" has nothing to check against in the frame; joined signers are handed in.
pub fn join_through_joined_machine(
    view: &dyn View,
    ancestry: &Ancestry,
    act: &SignedAct,
    joined_signers: &BTreeSet<PublicKey>,
    own_keys: &BTreeSet<PublicKey>,
) -> Result<Batch, Refusal> {
    let (row, body) = unjoined(view)?;
    let enrolment = body.enrolment.ok_or_else(|| refuse(words::NO_OWN_ENROLMENT, "this copy has no enrolment of its own yet"))?;
    if !core_vault::log::counts_in_log(view, act) || !ancestry.contains(&act.id()) || !ancestry.is_ancestor(&enrolment, &act.id()) {
        return Err(refuse(words::ENROLMENT_NOT_AN_ANCESTOR, "the act does not have this install's own enrolment among its ancestors"));
    }
    if own_keys.contains(&act.body.signer) {
        return Err(refuse(words::SIGNER_IS_THIS_COPY, "the act is signed by a key this copy holds"));
    }
    if !joined_signers.contains(&act.body.signer) {
        return Err(refuse(words::SIGNER_NOT_JOINED, "the act is not signed by a machine that is itself joined"));
    }
    COPY_BACK_LIFE.go(CopyBackState::RestoredNotJoined, CopyBackMove::JoinThroughJoinedMachine, CopyBackState::Joined)?;
    Ok(joined(&row, body, JoinedBy::ThroughJoinedMachine(act.id())))
}

fn owners_word(act: &SignedAct, owner_keys: &BTreeSet<PublicKey>) -> Result<NoOtherMachineLeft, Refusal> {
    let word = || refuse(words::NOT_OWNERS_WORD, "the act is not the owner's word that no other machine is left");
    if act.body.kind != KIND_ACT_NO_OTHER_MACHINE_LEFT || !act.verify() || !owner_keys.contains(&act.body.signer) {
        return Err(word());
    }
    act.read::<NoOtherMachineLeft>().ok_or_else(word)
}

/// The second way to join: the owner says, by an owner's act signed with a proof key, that no
/// other machine is left. The credential that opens the image proves nobody's will, so the act's
/// signer must be one of the owner's keys the Gate hands in.
///
/// "Restored, not joined, and no other machine is left" is no state anything moves into: it is
/// this copy's row read together with the owner's act that says so.
// TRIAL[replica-copies-9]: the table's state "and no other machine is left" is the owner's word, not a stored state; it is derived here.
pub fn join_on_owners_word(view: &dyn View, act: &SignedAct, owner_keys: &BTreeSet<PublicKey>) -> Result<Batch, Refusal> {
    let (row, body) = unjoined(view)?;
    let said = owners_word(act, owner_keys)?;
    if said.storage != body.storage {
        return Err(refuse(words::NOT_OWNERS_WORD, "the owner's act names another copy"));
    }
    COPY_BACK_LIFE.go(CopyBackState::RestoredNotJoinedNoOtherMachineLeft, CopyBackMove::JoinOnOwnersWord, CopyBackState::Joined)?;
    Ok(joined(&row, body, JoinedBy::OwnersWord(act.id())))
}

/// The owner's act by which this copy joined on his word that no other machine is left, when it joined that way: the
/// policy of encryption its backup held is then not sealed under until the owner states the policy again in an act
/// written after this one (the switch's design, part 15, R7). `None` for a copy that joined through a joined machine
/// (the live chain came with the join), that has not joined, or that never came back from an image or an archive.
pub fn joined_on_owners_word(view: &dyn View) -> Option<ActId> {
    match copy_state_row(view)?.1.joined_by? {
        JoinedBy::OwnersWord(act) => Some(act),
        JoinedBy::ThroughJoinedMachine(_) => None,
    }
}

/// This part's share of the folded state: the copies that joined on the owner's word, by storage id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopiesPart {
    pub joined_on_owners_word: BTreeMap<Id, ActId>,
}

/// The rule of this part's kind of signed act, for the Gate's fold. `owner_keys` are the keys
/// that were the owner's at the act's parents (People and Grant say so; handed down).
pub fn fold_act(part: &mut CopiesPart, act: &SignedAct, owner_keys: &BTreeSet<PublicKey>) -> Result<(), Refusal> {
    let said = owners_word(act, owner_keys)?;
    part.joined_on_owners_word.entry(said.storage).or_insert(act.id());
    Ok(())
}
