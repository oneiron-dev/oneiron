//! Hints (PORT of the old `batch/lexical_query_hints.rs`): a question a landed claim would answer, kept as a
//! Record of Memory's written from the claim, so Memory's word index finds it and the claim's erase takes it. A
//! search aid, never evidence. The silent stop at eight hints is not carried (brief, section 3).

use super::{ExtractBody, encode, hint_kind, not_eligible, write_context};
use crate::forms::{HintNamed, HintsAsked, HintsChanged};
use crate::hint_text::{HINTS_PER_CLAIM_MAX, HintRefusal, normalize_hints};
use crate::{theirs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, NewRecord, RecordBody, Source, TABLE_CLAIM, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use std::collections::{BTreeMap, BTreeSet};

/// The field of a hint record that names its claim (the claim's key bytes in hex).
pub const FIELD_CLAIM: &str = "claim";

impl ExtractBody {
    /// The claim a hint call names, as the caller's view shows it inside the call's place, and its place, in any
    /// state; anything else is not eligible (a claim out of reach reads as one that is not there).
    fn claim_shown(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, claim: &RowKey) -> Result<(ClaimBody, Place), Refusal> {
        if claim.table != TABLE_CLAIM {
            return Err(not_eligible("a hint names a claim of Memory's"));
        }
        let row = core.memory().read_row(view, claim).filter(|row| row.place.is_inside(&cx.place));
        row.and_then(|row| Some((row.read::<ClaimBody>()?, row.place))).ok_or_else(|| not_eligible("no claim at that key is shown to the caller here"))
    }

    /// The hint records written from the claim, with their texts, as the view gives them.
    fn hints_of(&self, view: &dyn View, core: &dyn CoreCalls, claim: &RowKey) -> Vec<(RowKey, String)> {
        let memory = core.memory();
        memory
            .rows_written_from(view, claim)
            .into_iter()
            .filter_map(|key| {
                let row = memory.read_row(view, &key).filter(|row| row.kind == crate::kinds::HINT)?;
                Some((key, row.read::<RecordBody>()?.text))
            })
            .collect()
    }

    /// `extract.hint.put`: every hint asked that the claim does not hold yet becomes one record (a hint put twice is
    /// one row); the answer names the rows this act made. Its origin is the claim and this act, never the hint's words (Memory refuses an id made from content).
    pub(super) fn hint_put(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: HintsAsked) -> Result<Answer, Refusal> {
        let (claim, place) = self.claim_shown(cx, view, core, &asked.claim)?;
        // Old `batch/lexical_query_hints.rs` indexed a claim's hints only once it was active: an approved belief
        // that stands (not proposed, rejected, replaced or withdrawn). The rule gates the put only: a drop takes a
        // hint of any claim shown, so a dead claim's hints can leave the word index.
        if claim.approval != ApprovalState::Approved || claim.belief != BeliefState::Believed {
            return Err(not_eligible("hints hang on an approved claim that is still believed"));
        }
        let too_many = || Refusal::new(words::OVER_CEILING, "too many hints for one claim");
        let given: Vec<_> = asked.hints.iter().map(String::as_str).collect();
        let hints = normalize_hints(&given).map_err(|r| match r {
            HintRefusal::HintTooLong => Refusal::new(words::OVER_CEILING, "a hint is too long"),
            HintRefusal::TooManyHints => too_many(),
        })?;
        let held: BTreeSet<_> = self
            .hints_of(view, core, &asked.claim)
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        let new_count = hints.iter().filter(|hint| !held.contains(*hint)).count();
        if held.len() + new_count > HINTS_PER_CLAIM_MAX {
            return Err(too_many());
        }
        let wcx = write_context(cx, core);
        let mut batch = Batch::new();
        let (mut changed, mut unchanged, mut made) = (0u32, 0u32, Vec::new());
        for (n, hint) in hints.into_iter().enumerate() {
            if held.contains(&hint) {
                unchanged += 1;
                continue;
            }
            let origin = [asked.claim.key.as_slice(), b"/hint/", &cx.act.to_stored(), &(n as u32).to_be_bytes()].concat();
            let new = NewRecord {
                place,
                text: hint,
                fields: BTreeMap::from([(FIELD_CLAIM.to_string(), core_pack_api::base::hex::encode(&asked.claim.key))]),
                // Reasoned from evidence already in the vault: the claim. No person's statement is claimed.
                source: Source::Inferred,
                level: claim.level,
                written_from: vec![asked.claim.clone()],
                origin,
                occurred: None,
            };
            let (id, put) = core.memory().put_record(view, hint_kind(self), &wcx, new)?;
            batch = batch.and(put);
            made.push(record_key(id));
            changed += 1;
        }
        Ok(Answer { output: encode(&HintsChanged { changed, unchanged, made }), batch, ..Answer::default() })
    }

    /// `extract.hint.drop`: ONE hint of the claim, named by its record's key (as `extract.hint.put` answered it), is
    /// deleted by ONE inner act of the core's `memory.delete` judged for the caller (a body may not delete a record
    /// of Memory's in its own batch; until the core gives one atomic delete of several rows, need CE1-N2, a call
    /// takes one). A row shown that is no hint of that claim is refused: the pack deletes hint rows only (brief,
    /// sentence 9). A delete held for an ask is waited on; on the run again after the yes the hint is gone from the
    /// view and the same inner call answers as it did, so the count is the act's.
    pub(super) fn hint_drop(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: HintNamed) -> Result<Answer, Refusal> {
        self.claim_shown(cx, view, core, &asked.claim)?;
        let shown = core.memory().read_row(view, &asked.hint);
        if asked.hint.table != TABLE_RECORD || (shown.is_some() && !self.hints_of(view, core, &asked.claim).iter().any(|(key, _)| key == &asked.hint)) {
            return Err(not_eligible("the row named is no hint of that claim shown to the caller"));
        }
        let input = ActInput { place: Some(cx.place), args: postcard::to_allocvec(&asked.hint).expect("a row's key encodes"), ..ActInput::default() }.encode();
        let changed = match core.call_verb(&theirs::MEMORY_DELETE, &input) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => 1,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            // Not shown and not deleted by this act: nothing changed.
            InnerCall::Refused(_) if shown.is_none() => 0,
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let answer = Answer { output: encode(&HintsChanged { changed, unchanged: 1 - changed, made: Vec::new() }), ..Answer::default() };
        Ok(if changed == 1 { answer.ending_in(words::HINT_DROPPED) } else { answer })
    }
}
