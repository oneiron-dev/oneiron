//! The owner's answer given after the pairing (step 3, 1.9, the rows "paired: say whose it is and
//! what it is for" and "held: confirm; or let it drop"). A machine may pair first, on a link that
//! carries no answer, and be answered later: the table has that row, and the act kind is
//! `machine.profile`. Each move here gives the draft the Gate signs with an Owner's key; the fold
//! ([`crate::fold_act`]) judges the signer again.

use crate::acts::{AnswerRef, KIND_ANSWER_CONFIRMED, KIND_ANSWER_DROPPED, KIND_PROFILE, ProfileAnswer, live_machine};
use crate::{MACHINE_LIFE, MachineClass, MachineId, MachineMove, MachinePart, MachineState, words};
use core_people::{ActDraft, PersonId};
use core_base::register::Refusal;
use core_vault::ActId;

/// "Say whose it is and what it is for", made after the pairing: the draft of `machine.profile`
/// for a machine that is paired with no answer, or held on a carried answer. Its revision is one
/// above every answer the part holds of the machine, so the act stands above every answer it saw.
/// An answered machine is refused: a new answer there is the table's "change its role" or
/// "settle".
pub fn answer_later(part: &MachinePart, machine: MachineId, owner: PersonId, class: MachineClass) -> Result<ActDraft, Refusal> {
    live_machine(part, &machine)?;
    let from = part.state(&machine);
    if !matches!(from, MachineState::Paired | MachineState::Held) {
        return Err(Refusal::new(words::ALREADY_ANSWERED, "an Owner has answered for this machine: change its role or settle instead"));
    }
    MACHINE_LIFE.go(from, MachineMove::Answer, MachineState::Answered)?;
    let revision = part.answers(&machine).iter().map(|a| a.revision).max().unwrap_or(0) + 1;
    Ok(ActDraft::of(KIND_PROFILE, &ProfileAnswer { machine, owner, class, revision }))
}

/// The act of the carried answer that holds the machine.
fn held_answer(part: &MachinePart, machine: &MachineId) -> Result<ActId, Refusal> {
    live_machine(part, machine)?;
    match crate::merge::derive(part.answers(machine)) {
        (MachineState::Held, Some(a)) => Ok(a.act),
        _ => Err(Refusal::new(words::NOT_HELD, "the machine is not held on a carried answer")),
    }
}

/// "Confirm" a held answer: the draft of `machine.answer_confirmed`, signed by an Owner.
pub fn confirm_held(part: &MachinePart, machine: MachineId) -> Result<ActDraft, Refusal> {
    let answer = held_answer(part, &machine)?;
    MACHINE_LIFE.go(MachineState::Held, MachineMove::Confirm, MachineState::Answered)?;
    Ok(ActDraft::of(KIND_ANSWER_CONFIRMED, &AnswerRef { machine, answer }))
}

/// "Let it drop": the draft of `machine.answer_dropped` (NOTES.md, machine-2: the table writes
/// nothing, and a fold changes only by an act). The machine is paired again, or still held when
/// another carried answer stands beside the dropped one.
pub fn let_drop(part: &MachinePart, machine: MachineId) -> Result<ActDraft, Refusal> {
    let answer = held_answer(part, &machine)?;
    let mut after = part.answers(&machine).to_vec();
    for a in after.iter_mut().filter(|a| a.act == answer) {
        a.dropped_by = Some(answer);
    }
    MACHINE_LIFE.go(MachineState::Held, MachineMove::LetDrop, crate::merge::derive(&after).0)?;
    Ok(ActDraft::of(KIND_ANSWER_DROPPED, &AnswerRef { machine, answer }))
}
