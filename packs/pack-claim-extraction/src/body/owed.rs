//! The owed list (REWRITE of the old `dreamer_prefilter/` screen and receipts and of the sieve's queue): one row
//! per span of source content, keyed by its source, with the screen's score and the version it was read at. A skip
//! is not final (CHOICE[EXTR-3]): the state is read against the floor in force, so a lower floor makes a skipped
//! span owed again at once, and a raised one skips it while it stays listed.

use super::{ExtractBody, done, encode, owed_kind, write_context};
use crate::forms::{OwedPage, OwedPageAsked, OwedRow, OwedSeen, OwedState, SourceAt, SpansChanged, SpansNamed, Swept};
use crate::talk::texts_of;
use crate::sieve_rules::{Carry, Rules, SieveBounds};
use crate::{keys, kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, HeardChanges, HeardHow};
use std::collections::BTreeSet;

/// The most spans one page gives (the old owner's door over the sieve's queue, `dreamer_wake/sieve_doors.rs`, gave
/// 1000; brief section 3: "the page bound of 1000 is the read's own page"). A limit of 0 asks for this many.
pub const OWED_PAGE_AT_MOST: u32 = 1000;

/// The most spans one call of `extract.owed.done` or `.reopen` names (a ceiling in code: the caller chose the list).
pub const SPANS_AT_MOST: usize = 4096;

/// The key of a source's owed row: the source's key in its stored form, then `/owed`.
pub fn owed_key(source: &RowKey) -> RowKey {
    let mut key = postcard::to_allocvec(source).expect("a row key encodes");
    key.extend_from_slice(b"/owed");
    RowKey::new(kinds::OWED, key)
}

fn owed_row(row: &Row) -> Option<OwedRow> {
    row.read_in_form::<OwedRow>().ok()
}

pub(crate) fn state_of(row: &OwedRow, floor: u16) -> OwedState {
    if row.read.as_ref() == Some(&row.source.version) {
        OwedState::Read
    } else if row.score >= floor {
        OwedState::Owed
    } else {
        OwedState::Skipped
    }
}

impl ExtractBody {
    /// The sieve's bounds from the R1 keys; a set the rules' own check refuses is read as today's.
    fn sieve(&self, cx: &ActContext) -> Rules {
        let n = |key| usize::try_from(self.setting_int(cx, key)).unwrap_or(0);
        let bounds = SieveBounds {
            segment_bytes: n(&keys::SIEVE_SEGMENT_BYTES),
            segment_reach: n(&keys::SIEVE_SEGMENT_REACH),
            inline_code_bytes: n(&keys::SIEVE_INLINE_CODE_BYTES),
            phrase_bytes: n(&keys::SIEVE_PHRASE_BYTES),
            name_bytes: n(&keys::SIEVE_NAME_BYTES),
        };
        Rules::new(bounds).unwrap_or_default()
    }

    /// The sieve's flags over the pieces of one row (PORT of the old `dreamer_wake/sieve/rules.rs` use): how many
    /// dates and how many names its rules see, segment by segment with the carry between them. Rules flag and do
    /// not judge: the counts are features, the score is the screen's.
    fn sieve_flags(&self, cx: &ActContext, texts: &[crate::talk::TextSeen]) -> [(String, u16); 2] {
        let rules = self.sieve(cx);
        let (mut dates, mut names) = (0usize, 0usize);
        for text in texts {
            let (mut at, mut carry) = (0, Carry::default());
            while at < text.text.len() {
                let Ok(segment) = rules.segment(&text.text, at, carry) else { break };
                for span in &segment.spans {
                    if span.class.is_date() { dates += 1 } else { names += 1 }
                }
                // Each segment ends past its start (the rules' own rule); a segment that would not move ends the read.
                if segment.end <= at {
                    break;
                }
                (at, carry) = (segment.end, segment.carry);
            }
        }
        let count = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        [("rule.dates".to_string(), count(dates)), ("rule.names".to_string(), count(names))]
    }

    /// The entry that hears source content: each written or changed row is scored and its owed row written (one
    /// row per source; a version read before is owed again). An archived source's row is deleted; an erased
    /// source's row went with the erase (it names the source). No model, no text kept.
    pub(super) fn sweep(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let memory = core.memory();
        let wcx = write_context(cx, core);
        let known = BTreeSet::new();
        let (mut scored, mut unchanged) = (0u32, 0u32);
        let mut batch = core_pack_api::rows::store::Batch::new();
        for change in heard.changes {
            let key = owed_key(&change.key);
            let standing = view.get(&key);
            match change.how {
                HeardHow::Archived | HeardHow::Erased => {
                    if standing.is_some() {
                        batch = batch.delete(key);
                    }
                    continue;
                }
                HeardHow::Written | HeardHow::Changed => {}
            }
            let Some(row) = view.get(&change.key) else { continue };
            let Some(texts) = texts_of(view, memory, &change.key, &row, memory.writer()) else { continue };
            let version = row.version();
            if standing.as_ref().and_then(owed_row).is_some_and(|o| o.source.version == version) {
                unchanged += 1;
                continue;
            }
            // A turn's score is its best piece's: one message worth reading makes the turn worth reading. Its
            // features are that piece's axes, then the sieve's flags over every piece.
            let best = texts.iter().map(|t| self.score(cx, &t.text, t.speaker, &known).1).max_by_key(|s| s.score);
            let (score, mut features) = best.map(|s| (s.score, s.features)).unwrap_or_default();
            features.extend(self.sieve_flags(cx, &texts));
            let new = OwedRow { source: SourceAt { key: change.key.clone(), version }, score, features, scored_at: cx.at, read: None };
            let draft = Draft::in_form(key, kinds::OWED, row.place, &new).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the owed row encodes"))?;
            match memory.put_table_row(view, owed_kind(self), &wcx, draft, &[change.key.clone()]) {
                Ok(put) => {
                    batch = batch.and(put);
                    scored += 1;
                }
                // A source closed by an erase or not shown to the pack's own Grant: passed over; the stretch goes on.
                Err(r) if ["memory.not_shown", "memory.row_erased"].contains(&r.word.as_str()) => unchanged += 1,
                Err(r) => return Err(r),
            }
        }
        let answer = Answer { output: encode(&Swept { scored, unchanged }), batch, ..Answer::default() };
        Ok(if scored > 0 { answer.ending_in(words::SCORED) } else { answer })
    }

    /// The work list, best first (score high to low, then key), as the caller's view gives it: a row is read by the
    /// readers of its source, so a reader sees only spans of content they may read.
    pub(super) fn owed_page(&self, cx: &ActContext, view: &dyn View, asked: OwedPageAsked) -> Result<Answer, Refusal> {
        let floor = self.floor(cx);
        let mut spans: Vec<OwedSeen> = view
            .scan(&kinds::OWED, b"")
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::OWED && row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| {
                let owed = owed_row(&row)?;
                let state = state_of(&owed, floor);
                Some(OwedSeen { row: RowKey::new(kinds::OWED, key), source: owed.source, state, score: owed.score, features: owed.features, floor, scored_at: owed.scored_at })
            })
            .filter(|seen| asked.state.is_none_or(|s| s == seen.state))
            .collect();
        spans.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.row.key.cmp(&b.row.key)));
        if let Some(after) = &asked.after {
            match spans.iter().position(|s| &s.row == after) {
                Some(at) => {
                    spans.drain(..=at);
                }
                None => spans.clear(),
            }
        }
        let limit = if asked.limit == 0 { OWED_PAGE_AT_MOST } else { asked.limit.min(OWED_PAGE_AT_MOST) } as usize;
        let next = (spans.len() > limit).then(|| spans[limit - 1].row.clone());
        spans.truncate(limit);
        Ok(done(&OwedPage { spans, next }))
    }

    /// `extract.owed.done` (`read`) and `extract.owed.reopen`: the read mark of each span the caller may read, at
    /// the version named. A span whose source moved since is left as it is (`extract.source_moved` when every span
    /// named moved).
    pub(super) fn owed_mark(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: SpansNamed, read: bool) -> Result<Answer, Refusal> {
        if asked.spans.len() > SPANS_AT_MOST {
            return Err(Refusal::new(words::OVER_CEILING, format!("at most {SPANS_AT_MOST} spans in one call")));
        }
        let memory = core.memory();
        let wcx = write_context(cx, core);
        let (mut changed, mut unchanged, mut moved) = (0u32, 0u32, 0u32);
        let mut batch = core_pack_api::rows::store::Batch::new();
        for span in &asked.spans {
            let key = owed_key(&span.key);
            let Some(row) = view.get(&key).filter(|row| row.place.is_inside(&cx.place)) else {
                unchanged += 1;
                continue;
            };
            let Some(mut owed) = owed_row(&row) else {
                unchanged += 1;
                continue;
            };
            if owed.source.version != span.version {
                moved += 1;
                unchanged += 1;
                continue;
            }
            let mark = read.then(|| span.version.clone());
            if owed.read == mark {
                unchanged += 1;
                continue;
            }
            owed.read = mark;
            let draft = Draft::in_form(key, kinds::OWED, row.place, &owed).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the owed row encodes"))?;
            batch = batch.and(memory.put_table_row(view, owed_kind(self), &wcx, draft, &[span.key.clone()])?);
            changed += 1;
        }
        if changed == 0 && moved > 0 && moved as usize == asked.spans.len() {
            return Err(Refusal::new(words::SOURCE_MOVED, "every span named moved since the version named"));
        }
        Ok(Answer { output: encode(&SpansChanged { changed, unchanged }), batch, ..Answer::default() })
    }
}
