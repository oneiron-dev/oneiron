//! Stages on named evidence, coded replies, the fit, the cadence, and the accept of what waits.
//!
//! Old code: `crates/oneiron/src/campaign/stage/projector.rs` (the stage write and its head check),
//! `stage/external.rs` (evidence read again; the owner's attestation), `stage/reply.rs` and `stage/reentry.rs`
//! (ported in `stage_moves`), `claims/store.rs` lines 18 to 35 (the fit). The rules kept:
//! - a stage moves only on evidence rows the act itself is shown, read again in this act, never on a bare
//!   intake; with no such row the move is refused `crm.no_evidence` (CRM-I2);
//! - the ladder says which move a class of evidence earns from the stage that stands; a stage does not go back;
//! - a person attests only a move the ladder marks as allowed on a person's word;
//! - a coded reply does what the ladder's route for its code says: a stage, a pause with its wake (FIX 9667), a
//!   referral, a record, an exit or a stop in every campaign.

use super::rows::{self, Head};
use super::{Call, campaign, done, hear, member, refuse, send};
use crate::forms::{AdvanceArgs, AttestArgs, CadenceArgs, CadenceStored, CampaignState, Claimed, FitArgs, FitStored, LastContact, MemberStateSeen, MemberStored, ProposalRef, ReplyArgs, Routed, StageAnswer, StageStored};
use crate::ladder::{Ladder, StageEvidenceClass, StageKey, stage_index, transition_rule};
use crate::member_fold::MemberState;
use crate::stage_moves::{ReplyMove, ReplySnooze, paused_state, reply_move, wake_due};
use crate::{keys, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ClaimId, EntityId, WriterClass, claim_key};
use core_pack_api::rows::store::{Batch, RowKey};

/// The most evidence rows one stage move may name: a ceiling that keeps the process alive, no policy.
pub const EVIDENCE_ROWS_CEILING: usize = 4_096;

/// The campaign's ladder, the person's level, and the stage heads of that campaign that stand with the furthest
/// stage among them (a stage does not go back, so of two heads the further one is where the person stands).
fn standing(call: &Call, campaign: Id, person: EntityId) -> Result<(Ladder, u8, Vec<Head<StageStored>>, Option<StageKey>), Refusal> {
    let (_, _, stored) = campaign::load(call, campaign)?;
    let ladder = rows::ladder(call, stored.ladder.ok_or_else(|| refuse(words::NO_SUCH_ROW, "the campaign names no ladder"))?)?;
    let (_, shown) = rows::person(call, person)?;
    member::of(call, person, campaign)?.ok_or_else(|| refuse(words::NO_SUCH_ROW, "that person is no member of that campaign here"))?;
    let heads: Vec<Head<StageStored>> = rows::claims::<StageStored>(call, &kinds::STAGE, person).into_iter().filter(|head| head.approved && head.value.campaign == campaign).collect();
    let from = heads.iter().map(|head| StageKey(head.value.stage.clone())).max_by_key(|key| stage_index(&ladder, key));
    Ok((ladder, shown.level, heads, from))
}

/// States the stage `to` from `evidence`, and withdraws the heads before where the new one is believed at once.
#[allow(clippy::too_many_arguments)]
fn write(call: &Call, campaign: Id, person: EntityId, level: u8, heads: &[Head<StageStored>], to: &StageKey, class: Option<StageEvidenceClass>, evidence: Vec<RowKey>) -> Result<(ClaimId, bool, Batch), Refusal> {
    let stored = StageStored { campaign, stage: to.0.clone(), evidence_class: class };
    let origin = rows::origin(&[b"stage", &campaign.to_stored(), &person.0.to_stored(), &call.cx.act.to_stored()]);
    let (claim, stated, landed) = rows::state(call, &kinds::STAGE, person, call.cx.place, level, &stored, evidence, origin)?;
    let batch = if landed { rows::withdraw(call, heads)?.and(stated) } else { stated };
    Ok((claim, landed, batch))
}

fn stage_answer(claim: ClaimId, to: &StageKey, landed: bool, batch: Batch) -> Result<Answer, Refusal> {
    Ok(done(&StageAnswer { claim, stage: to.0.clone(), landed }, batch)?.ending_in(if landed { words::ADVANCED } else { words::PROPOSED }))
}

/// The evidence rows of a move, each read again through the act's view: one that is not shown is no evidence.
fn evidence_shown(call: &Call, evidence: &[RowKey]) -> Result<(), Refusal> {
    if evidence.len() > EVIDENCE_ROWS_CEILING {
        return Err(refuse(words::INPUT_UNREADABLE, "a stage move names at most EVIDENCE_ROWS_CEILING (4,096) evidence rows"));
    }
    if evidence.is_empty() || evidence.iter().any(|key| call.core.memory().read_row(call.view, key).is_none()) {
        return Err(refuse(words::NO_EVIDENCE, "a stage moves only on evidence rows this act is shown"));
    }
    Ok(())
}

/// `crm.stage.advance`.
pub(crate) fn advance(call: &Call, named: AdvanceArgs) -> Result<Answer, Refusal> {
    evidence_shown(call, &named.evidence)?;
    let (ladder, level, heads, from) = standing(call, named.campaign, named.person)?;
    let to = StageKey(named.to);
    let rule = transition_rule(&ladder, from.as_ref(), &to).filter(|rule| rule.evidence_class == named.evidence_class);
    let forward = stage_index(&ladder, &to) > from.as_ref().and_then(|from| stage_index(&ladder, from)) || from.is_none();
    if rule.is_none() || !forward {
        return Err(refuse(words::MOVE_NOT_ALLOWED, "the ladder allows no such move on that class of evidence from the stage that stands"));
    }
    let (claim, landed, batch) = write(call, named.campaign, named.person, level, &heads, &to, Some(named.evidence_class), named.evidence)?;
    stage_answer(claim, &to, landed, batch)
}

/// `crm.stage.attest`: a person's word, where the ladder allows it.
pub(crate) fn attest(call: &Call, named: AttestArgs) -> Result<Answer, Refusal> {
    let (ladder, level, heads, from) = standing(call, named.campaign, named.person)?;
    let to = StageKey(named.to);
    let allowed = transition_rule(&ladder, from.as_ref(), &to).is_some_and(|rule| rule.owner_attested_allowed) && call.writer().writer.class == WriterClass::Human;
    if !allowed {
        return Err(refuse(words::MOVE_NOT_ALLOWED, "the ladder allows no such move on a person's word, or the act is no person's own"));
    }
    let (claim, landed, batch) = write(call, named.campaign, named.person, level, &heads, &to, None, Vec::new())?;
    stage_answer(claim, &to, landed, batch)
}

/// `crm.reply.route`: a coded reply of a member, with the reply's row as its evidence.
pub(crate) fn reply(call: &Call, named: ReplyArgs) -> Result<Answer, Refusal> {
    evidence_shown(call, std::slice::from_ref(&named.reply))?;
    let (ladder, level, heads, from) = standing(call, named.campaign, named.person)?;
    let snooze = ReplySnooze { snooze_secs: call.count(&keys::REPLY_SNOOZE_SECS), wake_on_new_trigger: true };
    // The last contact: the reply itself, written from its row.
    let contact = LastContact { at: named.occurred_at, medium: crate::step_rules::EMAIL_CHANNEL.to_owned(), evidence_class: Some(StageEvidenceClass::MeaningfulReply) };
    let before = rows::claims::<LastContact>(call, &kinds::LAST_CONTACT, named.person);
    let origin = rows::origin(&[b"contact", &named.person.0.to_stored(), &call.cx.act.to_stored()]);
    let (_, stated, landed) = rows::state(call, &kinds::LAST_CONTACT, named.person, call.cx.place, level, &contact, vec![named.reply.clone()], origin)?;
    let mut batch = if landed { rows::withdraw(call, &before)?.and(stated) } else { stated };
    let moved = reply_move(&ladder, from.as_ref(), named.code, named.occurred_at, snooze).map_err(|why| refuse(words::LADDER_INVALID, why))?;
    let (routed, word, wake) = match moved {
        ReplyMove::Promote(rule) => {
            let (_, landed, written) = write(call, named.campaign, named.person, level, &heads, &rule.to, Some(rule.evidence_class), vec![named.reply])?;
            batch = batch.and(written);
            (Routed::Advanced { stage: rule.to.0.clone(), landed }, Some(if landed { words::ADVANCED } else { words::PROPOSED }), None)
        }
        ReplyMove::Snooze(wake) => {
            let state = paused_state(wake);
            match member::change(call, named.person, named.campaign, state)? {
                Some((_, key, written)) => {
                    batch = batch.and(written);
                    (Routed::Paused { until: wake_due(wake) }, Some(words::PAUSED), Some((state, key)))
                }
                None => (Routed::Recorded, None, None),
            }
        }
        ReplyMove::Exit => match member::change(call, named.person, named.campaign, MemberState::Exited)? {
            Some((_, _, written)) => {
                batch = batch.and(written);
                (Routed::Exited, Some(words::EXITED), None)
            }
            None => (Routed::Recorded, None, None),
        },
        ReplyMove::Suppress => {
            let (memberships, written) = member::suppress_all(call, named.person)?;
            batch = batch.and(written);
            (Routed::Suppressed { memberships }, Some(words::SUPPRESSED), None)
        }
        ReplyMove::Referral => (Routed::Referral, None, None),
        ReplyMove::NoChange => (Routed::Recorded, None, None),
    };
    let mut answer = done(&routed, batch)?;
    if let Some(word) = word {
        answer = answer.ending_in(word);
    }
    Ok(match wake {
        Some((state, key)) => member::woken(answer, state, key),
        None => answer,
    })
}

/// `crm.fit.set`: one verdict of the caller for one profile; the caller's verdict before is withdrawn.
pub(crate) fn fit_set(call: &Call, named: FitArgs) -> Result<Answer, Refusal> {
    let (_, shown) = rows::person(call, named.person)?;
    let mine = call.writer().writer.id;
    let before: Vec<Head<FitStored>> = rows::claims::<FitStored>(call, &kinds::FIT, named.person).into_iter().filter(|head| head.value.profile == named.profile && head.writer == mine).collect();
    let origin = rows::origin(&[b"fit", &named.profile.to_stored(), &named.person.0.to_stored(), &call.cx.act.to_stored()]);
    let (claim, stated, _) = rows::state(call, &kinds::FIT, named.person, call.cx.place, shown.level, &FitStored { profile: named.profile, fit: named.fit }, Vec::new(), origin)?;
    done(&Claimed { claim }, rows::withdraw(call, &before)?.and(stated))
}

/// `crm.cadence.set`: how often the owner wants contact with this person; the cadence before is withdrawn.
pub(crate) fn cadence_set(call: &Call, named: CadenceArgs) -> Result<Answer, Refusal> {
    let (_, shown) = rows::person(call, named.person)?;
    let before = rows::claims::<CadenceStored>(call, &kinds::CADENCE, named.person);
    let origin = rows::origin(&[b"cadence", &named.person.0.to_stored(), &call.cx.act.to_stored()]);
    let (claim, stated, _) = rows::state(call, &kinds::CADENCE, named.person, call.cx.place, shown.level, &CadenceStored { every_secs: named.every_secs }, Vec::new(), origin)?;
    done(&Claimed { claim }, rows::withdraw(call, &before)?.and(stated))
}

/// `crm.proposal.accept`: a person accepts a claim of this pack that waits (Memory refuses a writer who is none).
pub(crate) fn accept(call: &Call, named: ProposalRef) -> Result<Answer, Refusal> {
    let gone = || refuse(words::NO_SUCH_ROW, "no claim of this pack with that id waits here");
    let row = call.core.memory().read_row(call.view, &claim_key(named.person, named.claim)).ok_or_else(gone)?;
    let kind = [kinds::MEMBER, kinds::STAGE, kinds::LAST_CONTACT].into_iter().find(|kind| kind == &row.kind).ok_or_else(gone)?;
    let batch = call.core.memory().accept_claim(call.view, call.kind(&kind), &call.writer(), named.person, named.claim)?;
    if kind != kinds::MEMBER {
        return done(&Claimed { claim: named.claim }, batch);
    }
    // An accepted membership head stands in the place of the heads it was worked out from; it lifts no stop.
    let others = member::replaced_by(call, named.person, named.claim).ok_or_else(|| refuse(words::MEMBER_NOT_DUE, "the membership is suppressed: an accept lifts no stop"))?;
    let answer = done(&Claimed { claim: named.claim }, rows::withdraw(call, &others)?.and(batch))?;
    let accepted = rows::claims::<MemberStored>(call, &kinds::MEMBER, named.person).into_iter().find(|head| head.id == named.claim).ok_or_else(gone)?;
    // An enrolment the job proposed from a saved query's "entered" is accepted only while that entry into the
    // query still stands: `saved-query` is asked again, and a Left of the same epoch since refuses the accept.
    if let (MemberStateSeen::Enrolled, Some((query, epoch))) = (accepted.value.state, accepted.value.derivation) {
        if hear::epoch_has_left(call, query, named.person, epoch)? {
            return Err(refuse(words::MEMBER_NOT_DUE, "the entry into the saved query this enrolment was proposed from has ended since"));
        }
    }
    // An accepted enrolment into a launched campaign is due its first step.
    let launched = campaign::load(call, accepted.value.campaign).ok().filter(|(_, _, stored)| stored.state == CampaignState::Launched);
    match launched {
        Some((row, _, _)) if accepted.value.state == MemberStateSeen::Enrolled => Ok(send::arm_first(call, answer, row.place, accepted.value.campaign, named.person, accepted.value.enrollment)?.0),
        _ => Ok(answer),
    }
}
