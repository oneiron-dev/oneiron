//! Coping outcomes and the lookup (old `affect/coping.rs`, `memory/coping_doors.rs`,
//! `memory/coping_lookup.rs`). An outcome is an `affect.coping` claim about the person, stated through
//! Memory's move with the two turns as its sources.

use super::readings::reading_of;
use super::{AffectBody, done, refuse, writer};
use crate::forms::{CopingOutput, CopingRecordArgs, CopingUpdateArgs, CopingValue, CopingWithdrawArgs, LookupArgs, LookupOutput};
use crate::sums::{Head, coping_helped, coping_of_text, coping_text, delta, offered_ways, with_outcome};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityId, Filter, NewClaim, Source, Stake, TABLE_CLAIM, claim_key, claim_of_key};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};

/// The most a confidence may be, in thousandths (the old door: finite in [0, 1]).
const FULL_CONFIDENCE: u32 = 1000;

/// Memory's core verbs a coping claim is superseded and withdrawn by: no move of `MemoryCalls` does either (G45), so
/// each is a nested call, an act of its own under the caller's powers.
const SUPERSEDE_CLAIM: Name = Name::new("memory.supersede_claim");
const WITHDRAW_CLAIM: Name = Name::new("memory.withdraw_claim");

impl AffectBody {
    /// `affect.coping.record`: one claim about the person, from the readings of the turn before and after.
    pub(super) fn coping_record(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: CopingRecordArgs = self.args(&verbs::COPING_RECORD, cx, input)?;
        if a.confidence > FULL_CONFIDENCE {
            return Err(refuse(words::READING_OUT_OF_RANGE, format!("a confidence is at most {FULL_CONFIDENCE} thousandths")));
        }
        let before = turn_reading(view, core, &a.before)?;
        let after = turn_reading(view, core, &a.after)?;
        let change = delta(&before, &after);
        let value = CopingValue { way: a.way, delta: change, confidence: a.confidence, helped: coping_helped(&change), seen: 1, before };
        let subject = EntityId(a.person);
        let new = NewClaim {
            subject,
            predicate: kinds::COPING,
            value: coping_text(&value),
            holds: Window::ALWAYS,
            place: cx.place,
            source: Source::Observed,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: vec![a.before, a.after],
            origin: cx.act.to_stored().to_vec(),
        };
        let (id, batch) = core.memory().state_claim(view, self.kind(&kinds::COPING), &writer(cx), new)?;
        done(&CopingOutput { claim: claim_key(subject, id), seen: 1 }, batch)
    }

    /// `affect.coping.lookup`: the person's live outcomes, nearest state first; below the cold-start count of
    /// outcomes also the six general ways at the prior confidence.
    pub(super) fn coping_lookup(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: LookupArgs = self.args(&verbs::COPING_LOOKUP, cx, input)?;
        let current = turn_reading(view, core, &a.turn)?;
        let filter = Filter { kinds: vec![kinds::COPING], ..Filter::default() };
        let heads: Vec<Head> = core
            .memory()
            .read_rows(view, &TABLE_CLAIM, &filter, 0)
            .into_iter()
            .filter_map(|seen| {
                let body = seen.row.read::<ClaimBody>()?;
                if body.subject != EntityId(a.person) || !body.believed_at(cx.at) {
                    return None;
                }
                Some(Head { claim: seen.key, learned_at: body.believed.from.unwrap_or_default(), value: coping_of_text(&body.value)? })
            })
            .collect();
        let cold_start = self.int(cx, &keys::COPING_COLD_START);
        let prior = self.int(cx, &keys::COPING_PRIOR_CONFIDENCE);
        let ways = offered_ways(&current, heads, cold_start, prior);
        Ok(Answer { output: postcard::to_allocvec(&LookupOutput { ways }).expect("plain data"), ..Answer::default() })
    }
}

impl AffectBody {
    /// `affect.coping.update`: one more outcome of the same way; the new claim supersedes the old with the count
    /// raised and the running means of the change and the confidence (old `update_coping_outcome_from_turn_vad`).
    pub(super) fn coping_update(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: CopingUpdateArgs = self.args(&verbs::COPING_UPDATE, cx, input)?;
        if a.confidence > FULL_CONFIDENCE {
            return Err(refuse(words::READING_OUT_OF_RANGE, format!("a confidence is at most {FULL_CONFIDENCE} thousandths")));
        }
        let (subject, old_id, old, place) = live_coping(view, core, &a.claim, cx)?;
        let change = delta(&turn_reading(view, core, &a.before)?, &turn_reading(view, core, &a.after)?);
        let value = with_outcome(&old, change, a.confidence).ok_or_else(|| refuse(words::TOO_MANY, "the count of outcomes would overflow".into()))?;
        // Memory's `memory.newer_claim` form: the old claim, then the claim as `memory.state_claim` takes it.
        let claim = (kinds::COPING, subject, kinds::COPING, coping_text(&value), Window::ALWAYS, Source::Observed, Stake::Ordinary, level::PRIVATE, vec![a.claim.clone(), a.before, a.after], Vec::<u8>::new());
        let seen = value.seen;
        nested(core, &SUPERSEDE_CLAIM, place, &(old_id, claim), |key| CopingOutput { claim: key.unwrap_or(a.claim.clone()), seen })
    }

    /// `affect.coping.withdraw`: the live coping claim is no longer believed.
    pub(super) fn coping_withdraw(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: CopingWithdrawArgs = self.args(&verbs::COPING_WITHDRAW, cx, input)?;
        let (subject, id, old, place) = live_coping(view, core, &a.claim, cx)?;
        nested(core, &WITHDRAW_CLAIM, place, &(subject, id), |_| CopingOutput { claim: a.claim.clone(), seen: old.seen })
    }
}

/// The live coping claim at `key` this act is shown, with its value.
fn live_coping(view: &dyn View, core: &dyn CoreCalls, key: &RowKey, cx: &ActContext) -> Result<(EntityId, ClaimId, CopingValue, Place), Refusal> {
    let (subject, id) = claim_of_key(key).ok_or_else(|| refuse(words::NOT_A_CLAIM, "the key named is not a claim's".into()))?;
    let row = core.memory().read_row(view, key).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the claim is not shown to this act".into()))?;
    let body = row.read::<ClaimBody>().filter(|b| row.kind == kinds::COPING && b.belief == core_pack_api::rows::memory::BeliefState::Believed && b.holds_at(cx.at));
    let value = body.and_then(|b| coping_of_text(&b.value)).ok_or_else(|| refuse(words::NOT_COPING, "the claim is not a live coping claim".into()))?;
    Ok((subject, id, value, row.place))
}

/// A nested call of one of Memory's core verbs; its answer is the claim's key. A held inner act is answered as
/// waiting on it; one applied before (the act ran again) is done.
fn nested<A: serde::Serialize>(core: &dyn CoreCalls, verb: &Name, place: Place, args: &A, output: impl Fn(Option<RowKey>) -> CopingOutput) -> Result<Answer, Refusal> {
    // At the claim's own place, inside this act's (the Gate refuses any other).
    let input = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    match core.call_verb(verb, &input.encode()) {
        InnerCall::Done(bytes) => done(&output(postcard::from_bytes::<RowKey>(&bytes).ok()), core_pack_api::rows::store::Batch::new()),
        InnerCall::DoneNotAtHand(_) => done(&output(None), core_pack_api::rows::store::Batch::new()),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// The reading of a turn the act is shown, or the refusal that names it missing.
fn turn_reading(view: &dyn View, core: &dyn CoreCalls, turn: &RowKey) -> Result<crate::forms::Vad, Refusal> {
    reading_of(view, core, turn)?.map(|r| r.vad).ok_or_else(|| refuse(words::NO_READING, "a turn named carries no reading this act is shown".into()))
}
