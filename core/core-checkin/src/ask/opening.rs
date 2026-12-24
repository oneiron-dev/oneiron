//! Compatibility transition wrappers and legacy-tag decoding for missing-power asks.
//!
//! New missing-power asks carry typed [`super::PowerAsk`] directly on [`AskRow`] and move
//! through Check-in's single [`super::open_for_power`] and [`super::answer_with`] paths.
//! Private reach tags (`checkin.opening`, `checkin.opening_program`) are recognized only to
//! decode older stored asks.

use super::{
    AnswerGiven, AnswererNow, AskRow, Asker, Here, KIND_HANDOVER, PowerAsk, PowerEvidence,
    RiskCause,
};
use crate::decide::{AskTo, always_ask};
use crate::{Act, Ladder, ProofKind, Rung, RungKind, words};
use core_base::register::{Name, Refusal};
use core_people::{PersonId, PersonKind};
use core_rows::store::{Batch, View};
use std::collections::{BTreeMap, BTreeSet};

// Legacy private reach tags: read-only compatibility for asks stored before `AskRow::power_ask`.
const LEGACY_OPENING: Name = Name::new("checkin.opening");
const LEGACY_PROGRAM: Name = Name::new("checkin.opening_program");
/// Placeholder power name used only when the legacy `opening::open` wrapper is called without a
/// target power (e.g. unit tests predating `open_for_power`).
const LEGACY_OPENING_POWER: Name = Name::new("checkin.opening");

pub(super) fn tagged(act: &Act) -> bool {
    act.reaches.contains(&LEGACY_OPENING) || act.reaches.contains(&LEGACY_PROGRAM)
}

pub(super) fn is_legacy_opening(row: &AskRow) -> bool {
    row.act.reaches.contains(&LEGACY_OPENING)
}

pub(super) fn is_legacy_program(row: &AskRow) -> bool {
    row.act.reaches.contains(&LEGACY_PROGRAM)
}

/// True when `row` is a missing-power proposal ask (either typed `AskRow::power_ask` or a legacy
/// stored ask tagged with `checkin.opening`).
pub fn is_opening(row: &AskRow) -> bool {
    row.is_power_ask()
}

/// Transition wrapper: files one missing-power ask through [`super::open_for_power`], without
/// inserting private reach tags into `act.reaches`.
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
    let mut owners: BTreeSet<_> = owners.iter().copied().collect();
    let plan = if program {
        if owners.len() != 1 || !owners.contains(&asker.person) {
            return Err(Refusal::new(
                words::OWNER_ONLY,
                "only a sole Owner's program may ask for own proof",
            ));
        }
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
    let power = PowerAsk {
        power: LEGACY_OPENING_POWER,
        cause: if program {
            RiskCause::ProgramOwnProof
        } else {
            RiskCause::RiskyPower
        },
        attached: true,
        program,
    };
    super::open_for_power(view, &plan, act, asker, ladder, power, here)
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

/// Transition wrapper forwarding directly into Check-in's single [`super::answer_with`] settlement.
/// Returns `(batch, settled_new)`: only a new settlement authorizes the Gate to join its own
/// effects to this batch.
pub fn settle(
    view: &dyn View,
    given: &AnswerGiven,
    facts: &Evidence,
    here: &Here,
) -> Result<(Batch, bool), Refusal> {
    let (ask, _) = super::read_ask(view, given.ask)?;
    super::decides_here(&ask, here)?;
    if !ask.is_power_ask() || ask.is_handover() {
        return Err(Refusal::new(words::OTHER_ACT, "this ask is not an opening"));
    }
    let power_evidence = PowerEvidence {
        verified: facts.verified,
        live_authorizers: facts.live_owners.clone(),
        frozen_write: facts.frozen_write,
        grant_decision: facts.grant_decision,
        requires_owner: true,
    };
    let now = AnswererNow {
        may_answer: true,
        live_holders: facts.live_owners.keys().copied().collect(),
    };
    let is_owner = facts.live_owners.contains_key(&given.by);
    let outcome =
        super::answer_with_owner(view, given, &now, Some(&power_evidence), is_owner, here)?;
    let settled_new = !outcome.batch.is_empty();
    Ok((outcome.batch, settled_new))
}
