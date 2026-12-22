//! The Gate's opening proposals. Only the Gate knows the program provenance, the attached
//! write and whether Grant decided a Give. Check-in keeps just the ask and its settlement.

use super::{AnswerGiven, AskRow, Asker, Here, KIND_HANDOVER, Reply};
use crate::decide::{AskTo, always_ask, own_proofs};
use crate::{Act, Ladder, ProofKind, Rung, RungKind, words};
use core_base::register::{Name, Refusal};
use core_people::{PersonId, PersonKind};
use core_rows::store::{Batch, View};
use std::collections::{BTreeMap, BTreeSet};

// Private, non-guard effects. Neither the verb's class nor a caller's frame distinguishes
// these asks from ordinary asks about the same act.
const OPENING: Name = Name::new("checkin.opening");
const PROGRAM: Name = Name::new("checkin.opening_program");

pub(super) fn tagged(act: &Act) -> bool {
    act.reaches.contains(&OPENING) || act.reaches.contains(&PROGRAM)
}

pub fn is_opening(row: &AskRow) -> bool {
    row.act.reaches.contains(&OPENING)
}

/// File one ask, without replacing any other proposal. `program` is the Gate's trusted
/// provenance for a program running as the sole Owner, never a claim by the caller.
pub fn open(
    view: &dyn View,
    act: &Act,
    asker: &Asker,
    owners: &[PersonId],
    program: bool,
    here: &Here,
) -> Result<(AskRow, Batch), Refusal> {
    if act.reads_only || tagged(act) || act.reaches.contains(&KIND_HANDOVER) {
        return Err(Refusal::new(
            words::OTHER_ACT,
            "an opening needs an untagged write",
        ));
    }
    let mut act = act.clone();
    act.reaches.insert(OPENING);
    let mut owners: BTreeSet<_> = owners.iter().copied().collect();
    let plan = if program {
        if owners.len() != 1 || !owners.contains(&asker.person) {
            return Err(Refusal::new(
                words::OWNER_ONLY,
                "only a sole Owner's program may ask for own proof",
            ));
        }
        act.reaches.insert(PROGRAM);
        let mut plan = always_ask(AskTo::OwnProof(asker.person), None);
        plan.proof.answer = Some([ProofKind::HolderKey].into());
        plan
    } else {
        let never = asker.never_answers();
        owners.retain(|p| !never.contains(&p.0));
        always_ask(AskTo::Ladder, None)
    };
    let mut ladder = Ladder {
        rungs: Vec::new(),
        skipped: Vec::new(),
    };
    if owners.is_empty() {
        ladder.skipped.push(RungKind::Owners);
    } else {
        ladder.rungs.push(Rung {
            kind: RungKind::Owners,
            people: owners.into_iter().collect(),
            waits_ms: None,
        });
    }
    let asker = Asker {
        slot: None,
        cutoff: None,
        longer_wait_ms: None,
        ..asker.clone()
    };
    super::file_ask(view, &plan, &act, &asker, ladder, here)
}

/// Facts the Gate verifies for this exact answer, inside the deciding write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub verified: Option<PersonId>,
    pub live_owners: BTreeMap<PersonId, PersonKind>,
    /// An attached write with one local spend, not a separately folded act.
    pub frozen_write: bool,
    /// The Gate decided a Give for this requester.
    pub grant_decision: bool,
}

impl Evidence {
    fn check(&self, ask: &AskRow, given: &AnswerGiven) -> Result<(), Refusal> {
        if self.verified != Some(given.by) {
            return Err(Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "the Gate must verify the direct answerer",
            ));
        }
        let Some(&kind) = self.live_owners.get(&given.by) else {
            return Err(Refusal::new(
                words::NOT_AN_OWNER,
                "only a live Owner answers an opening",
            ));
        };
        if !own_proofs(kind).contains(&given.proof) {
            return Err(Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "this proof cannot confirm for this Owner",
            ));
        }
        let program = ask.act.reaches.contains(&PROGRAM);
        // OwnProof alone is not authority to answer one's own opening. Require the
        // separate program tag and recheck the sole Owner and key, even on denial.
        match (program, ask.to) {
            (false, AskTo::Ladder) => {}
            (true, AskTo::OwnProof(actor))
                if actor == ask.asker
                    && self.live_owners.len() == 1
                    && ask.reached().contains(&actor)
                    && given.proof == ProofKind::HolderKey => {}
            _ => {
                return Err(Refusal::new(
                    words::PROOF_NOT_ACCEPTED,
                    "only a sole Owner's program allows own proof with a key",
                ));
            }
        }
        match given.reply {
            Reply::Deny => Ok(()),
            Reply::ApproveOnce if self.frozen_write => Ok(()),
            Reply::ApproveAlways if !program && self.grant_decision => Ok(()),
            _ => Err(Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "this opening does not allow that reply",
            )),
        }
    }
}

/// Only a new settlement authorizes the Gate to join its own effects to this batch.
pub fn settle(
    view: &dyn View,
    given: &AnswerGiven,
    facts: &Evidence,
    here: &Here,
) -> Result<(Batch, bool), Refusal> {
    let (mut ask, prior) = super::read_ask(view, given.ask)?;
    super::decides_here(&ask, here)?;
    if !is_opening(&ask) || ask.is_handover() {
        return Err(Refusal::new(words::OTHER_ACT, "this ask is not an opening"));
    }
    facts.check(&ask, given)?;
    super::check_proof(&ask, given)?;
    if super::replay(&ask, given)?.is_some() {
        return Ok((Batch::new(), false));
    }
    super::check_answerer(&ask, given, here.now)?;
    let settlement = ask.cast(given, here.now);
    let batch = super::settle_answer(view, &mut ask, settlement)?;
    Ok((batch.and(super::put_ask(&ask, Some(&prior))), true))
}
