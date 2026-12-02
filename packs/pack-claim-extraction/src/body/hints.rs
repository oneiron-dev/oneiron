//! Hints (PORT of the old `batch/lexical_query_hints.rs`): a question a landed claim would answer, kept as a
//! Record of Memory's written from the claim, so Memory's word index finds it and the claim's erase takes it. A
//! search aid, never evidence. The silent stop at eight hints is not carried (brief, section 3).

use super::{ExtractBody, encode, hint_kind, not_eligible, write_context};
use crate::forms::{HintsAsked, HintsChanged};
use crate::hint_text::{HintRefusal, normalize_hints};
use crate::{theirs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ClaimBody, NewRecord, RecordBody, Source, TABLE_CLAIM};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use std::collections::BTreeMap;

/// The field of a hint record that names its claim (the claim's key bytes in hex).
pub const FIELD_CLAIM: &str = "claim";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl ExtractBody {
    /// The claim a hint call names, as the caller's view shows it inside the call's place, and its place; anything
    /// else is not eligible (a claim out of reach reads as one that is not there).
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
    /// one row). Its origin is the claim and this act, never the hint's words (Memory refuses an id made from content).
    pub(super) fn hint_put(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: HintsAsked) -> Result<Answer, Refusal> {
        let (claim, place) = self.claim_shown(cx, view, core, &asked.claim)?;
        let hints = normalize_hints(&asked.hints.iter().map(String::as_str).collect::<Vec<_>>()).map_err(|r| match r {
            HintRefusal::HintTooLong => Refusal::new(words::OVER_CEILING, "a hint is too long"),
            HintRefusal::TooManyHints => Refusal::new(words::OVER_CEILING, "too many hints for one claim"),
        })?;
        let held: Vec<String> = self.hints_of(view, core, &asked.claim).into_iter().map(|(_, text)| text).collect();
        let wcx = write_context(cx, core);
        let mut batch = Batch::new();
        let (mut changed, mut unchanged) = (0u32, 0u32);
        for (n, hint) in hints.into_iter().enumerate() {
            if held.contains(&hint) {
                unchanged += 1;
                continue;
            }
            let origin = [asked.claim.key.as_slice(), b"/hint/", &cx.act.to_stored(), &(n as u32).to_be_bytes()].concat();
            let new = NewRecord {
                place,
                text: hint,
                fields: BTreeMap::from([(FIELD_CLAIM.to_string(), hex(&asked.claim.key))]),
                // Reasoned from evidence already in the vault: the claim. No person's statement is claimed.
                source: Source::Inferred,
                level: claim.level,
                written_from: vec![asked.claim.clone()],
                origin,
            };
            let (_, put) = core.memory().put_record(view, hint_kind(self), &wcx, new)?;
            batch = batch.and(put);
            changed += 1;
        }
        Ok(Answer { output: encode(&HintsChanged { changed, unchanged }), batch, ..Answer::default() })
    }

    /// `extract.hint.drop`: the claim's hint records whose text is asked (empty: every one) are deleted, each by ONE
    /// inner act of the core's `memory.delete` judged for the caller (a body may not delete a record of Memory's in
    /// its own batch). A delete held for an ask is waited on; run again after it, a delete applied before answers
    /// done. The pack deletes hint rows only (brief, sentence 9).
    pub(super) fn hint_drop(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: HintsAsked) -> Result<Answer, Refusal> {
        self.claim_shown(cx, view, core, &asked.claim)?;
        let (mut changed, mut unchanged) = (0u32, 0u32);
        for (key, text) in self.hints_of(view, core, &asked.claim) {
            if !(asked.hints.is_empty() || asked.hints.iter().any(|h| h.trim() == text)) {
                unchanged += 1;
                continue;
            }
            let input = ActInput { place: Some(cx.place), args: postcard::to_allocvec(&key).expect("a row's key encodes"), ..ActInput::default() }.encode();
            match core.call_verb(&theirs::MEMORY_DELETE, &input) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => changed += 1,
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(refusal) => return Err(refusal),
            }
        }
        Ok(Answer { output: encode(&HintsChanged { changed, unchanged }), ..Answer::default() })
    }
}
