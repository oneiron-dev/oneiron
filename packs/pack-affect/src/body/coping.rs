//! Coping outcomes and the lookup (old `affect/coping.rs`, `memory/coping_doors.rs`,
//! `memory/coping_lookup.rs`). An outcome is an `affect.coping` claim about the person, stated through
//! Memory's move with the two turns as its sources.

use super::readings::reading_of;
use super::{AffectBody, done, refuse, writer};
use crate::forms::{CopingOutput, CopingRecordArgs, CopingUpdateArgs, CopingValue, CopingWithdrawArgs, LookupArgs, LookupOutput, Vad};
use crate::sums::{Head, Reading, coping_helped, coping_of_text, coping_text, delta, offered_ways, ordered, ratable, with_outcome};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityId, Filter, NewClaim, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, claim_key, claim_of_key};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};

/// The most a confidence may be, in thousandths (the old door: finite in [0, 1]).
const FULL_CONFIDENCE: u32 = 1000;

/// Memory's core verb a coping claim is superseded by: no move of `MemoryCalls` supersedes, so it is a nested call,
/// an act of its own under the caller's powers.
const SUPERSEDE_CLAIM: Name = Name::new("memory.supersede_claim");

impl AffectBody {
    /// `affect.coping.record`: one claim about the person, from the readings of the turn before and after.
    pub(super) fn coping_record(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: CopingRecordArgs = self.args(&verbs::COPING_RECORD, cx, input)?;
        confidence_fits(a.confidence)?;
        person_shown(view, core, a.person)?;
        let change = outcome(cx, view, core, &a.before, &a.after)?;
        let value = CopingValue { way: a.way, delta: change, confidence: a.confidence, helped: coping_helped(&change), seen: 1, baseline: a.before.clone() };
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
        let (id, batch) = core.memory().state_claim(view, self.kind(&kinds::COPING), &writer(cx, core), new)?;
        done(&CopingOutput { claim: claim_key(subject, id), seen: 1 }, batch)
    }

    /// `affect.coping.lookup`: the person's approved, believed outcomes, nearest state first; below the cold-start
    /// count of outcomes also the six general ways at the prior confidence. A claim's state is its baseline turn's
    /// reading AS IT STANDS at the lookup; a claim whose baseline carries none is skipped (old `coping_lookup.rs`).
    pub(super) fn coping_lookup(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: LookupArgs = self.args(&verbs::COPING_LOOKUP, cx, input)?;
        person_shown(view, core, a.person)?;
        let current = turn_reading(cx, view, core, &a.turn)?.vad;
        // Every coping claim the view gives, cut to the person here: the core has no search by a field yet (G11).
        let filter = Filter { kinds: vec![kinds::COPING], ..Filter::default() };
        let mut heads = Vec::new();
        for seen in core.memory().read_rows(view, &TABLE_CLAIM, &filter, 0) {
            let Some(body) = seen.row.read::<ClaimBody>().filter(|b| b.subject == EntityId(a.person) && ratable(b, cx.at)) else { continue };
            let Some(value) = coping_of_text(&body.value) else { continue };
            let Some(state) = reading_of(cx, view, core, &value.baseline)? else { continue };
            heads.push(Head { claim: seen.key, learned_at: body.believed.from.unwrap_or_default(), value, state: state.vad });
        }
        let ways = offered_ways(&current, heads, self.int(cx, &keys::COPING_COLD_START), self.int(cx, &keys::COPING_PRIOR_CONFIDENCE));
        done(&LookupOutput { ways }, Batch::new())
    }

    /// `affect.coping.update`: one more outcome of the same way from the claim's own baseline turn; the new claim
    /// supersedes the old with the count raised and the running means of the change and the confidence (old
    /// `update_coping_outcome_from_turn_vad`).
    pub(super) fn coping_update(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: CopingUpdateArgs = self.args(&verbs::COPING_UPDATE, cx, input)?;
        confidence_fits(a.confidence)?;
        let (subject, old_id, old, place) = live_coping(view, core, &a.claim, cx)?;
        if a.before != old.baseline {
            return Err(refuse(words::NOT_THE_BASELINE, "the baseline turn of a new outcome is the coping claim's own".into()));
        }
        let change = outcome(cx, view, core, &a.before, &a.after)?;
        let value = with_outcome(&old, change, a.confidence).ok_or_else(|| refuse(words::TOO_MANY, "the count of outcomes would overflow".into()))?;
        // Memory's `memory.newer_claim` form: the old claim, then the claim as `memory.state_claim` takes it. At the
        // claim's own place, inside this act's (the Gate refuses any other).
        let claim = (kinds::COPING, subject, kinds::COPING, coping_text(&value), Window::ALWAYS, Source::Observed, Stake::Ordinary, level::PRIVATE, vec![a.claim.clone(), a.before, a.after], Vec::<u8>::new());
        let input = ActInput { place: Some(place), args: postcard::to_allocvec(&(old_id, claim)).expect("plain data"), ..ActInput::default() };
        let output = |key: Option<RowKey>| CopingOutput { claim: key.unwrap_or(a.claim.clone()), seen: value.seen };
        // A held inner act is answered as waiting on it; one applied before (the act ran again) is done.
        match core.call_verb(&SUPERSEDE_CLAIM, &input.encode()) {
            InnerCall::Done(bytes) => done(&output(postcard::from_bytes::<RowKey>(&bytes).ok()), Batch::new()),
            InnerCall::DoneNotAtHand(_) => done(&output(None), Batch::new()),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    /// `affect.coping.withdraw`: the live coping claim is no longer believed (Memory's move, from this pack's seat).
    pub(super) fn coping_withdraw(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let a: CopingWithdrawArgs = self.args(&verbs::COPING_WITHDRAW, cx, input)?;
        let (_, _, old, _) = live_coping(view, core, &a.claim, cx)?;
        let batch = core.memory().withdraw_claim(view, &writer(cx, core), &a.claim)?;
        done(&CopingOutput { claim: a.claim, seen: old.seen }, batch)
    }
}

fn confidence_fits(confidence: u32) -> Result<(), Refusal> {
    if confidence > FULL_CONFIDENCE {
        return Err(refuse(words::READING_OUT_OF_RANGE, format!("a confidence is at most {FULL_CONFIDENCE} thousandths")));
    }
    Ok(())
}

/// The person a coping claim is about is an entity this act is shown (old `memory/coping_doors.rs`: the person
/// readable). NAMES[talk]: the old door also asked that the person is the SPEAKER of both turns; a turn's speaker
/// is a name of `talk`, which has published none.
fn person_shown(view: &dyn View, core: &dyn CoreCalls, person: Id) -> Result<(), Refusal> {
    let shown = core.memory().read_row(view, &RowKey::by_id(TABLE_ENTITY, person)).is_some();
    shown.then_some(()).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the person is not shown to this act".into()))
}

/// The change of one outcome: the later turn's reading minus the baseline's, of two turns in order (`sums::ordered`).
fn outcome(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, before: &RowKey, after: &RowKey) -> Result<Vad, Refusal> {
    let (b, a) = (turn_reading(cx, view, core, before)?, turn_reading(cx, view, core, after)?);
    if !ordered((before, &b), (after, &a), cx.at) {
        return Err(refuse(words::TURNS_NOT_ORDERED, "a coping outcome needs two turns, the baseline's reading no newer than the later one's, none from after now".into()));
    }
    Ok(delta(&b.vad, &a.vad))
}

/// The live coping claim at `key` this act is shown (approved, believed, holding now), with its value.
fn live_coping(view: &dyn View, core: &dyn CoreCalls, key: &RowKey, cx: &ActContext) -> Result<(EntityId, ClaimId, CopingValue, Place), Refusal> {
    let (subject, id) = claim_of_key(key).ok_or_else(|| refuse(words::NOT_A_CLAIM, "the key named is not a claim's".into()))?;
    let row = core.memory().read_row(view, key).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the claim is not shown to this act".into()))?;
    let body = row.read::<ClaimBody>().filter(|b| row.kind == kinds::COPING && ratable(b, cx.at) && b.holds_at(cx.at));
    let value = body.and_then(|b| coping_of_text(&b.value)).ok_or_else(|| refuse(words::NOT_COPING, "the claim is not a live coping claim".into()))?;
    Ok((subject, id, value, row.place))
}

/// The reading of a turn the act is shown, or the refusal that names it missing.
fn turn_reading(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, turn: &RowKey) -> Result<Reading, Refusal> {
    reading_of(cx, view, core, turn)?.ok_or_else(|| refuse(words::NO_READING, "a turn named carries no reading this act is shown".into()))
}
