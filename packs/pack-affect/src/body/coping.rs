//! Coping outcomes and the lookup (old `affect/coping.rs`, `memory/coping_doors.rs`,
//! `memory/coping_lookup.rs`). An outcome is an `affect.coping` claim about the person, stated through
//! Memory's move with the two turns as its sources.

use super::readings::reading_of;
use super::{AffectBody, done, refuse, writer};
use crate::forms::{CopingOutput, CopingRecordArgs, CopingValue, LookupArgs, LookupOutput};
use crate::sums::{Head, coping_helped, coping_of_text, coping_text, delta, offered_ways};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ClaimBody, EntityId, Filter, NewClaim, Source, Stake, TABLE_CLAIM, claim_key};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The most a confidence may be, in thousandths (the old door: finite in [0, 1]).
const FULL_CONFIDENCE: u32 = 1000;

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

/// The reading of a turn the act is shown, or the refusal that names it missing.
fn turn_reading(view: &dyn View, core: &dyn CoreCalls, turn: &RowKey) -> Result<crate::forms::Vad, Refusal> {
    reading_of(view, core, turn)?.map(|r| r.vad).ok_or_else(|| refuse(words::NO_READING, "a turn named carries no reading this act is shown".into()))
}
