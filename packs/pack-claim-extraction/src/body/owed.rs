//! The owed list (REWRITE of the old `dreamer_prefilter/` screen and receipts and of the sieve's queue): one row
//! per span of source content, keyed by its source, with the screen's score and the version it was read at. A skip
//! is not final (CHOICE[EXTR-3]): the state is read against the floor in force, so a lower floor makes a skipped
//! span owed again at once, and a raised one skips it while it stays listed.

use super::reads::ScreenReading;
use super::{ExtractBody, done, encode, imported, write_context};
use crate::forms::{OwedPage, OwedPageAsked, OwedRow, OwedSeen, OwedState, RecheckAt, SourceAt, SpansChanged, SpansNamed, Swept, TextRead, TurnOf};
use crate::note_policy::sealed_note;
use crate::talk::{NoText, said_now, said_of, texts_of, turn_of_message};
use crate::sieve_rules::{Carry, Rules, SieveBounds};
use crate::{keys, kinds, theirs, words};
use core_pack_api::rows::memory::{MemoryCalls, WriteContext};
use core_pack_api::rows::scope::Place;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, HeardChanges, HeardHow};
use std::collections::BTreeSet;

/// The most spans one page gives (the old owner's door over the sieve's queue, `dreamer_wake/sieve_doors.rs`, gave
/// 1000; brief section 3: "the page bound of 1000 is the read's own page"). A limit of 0 asks for this many.
pub const OWED_PAGE_AT_MOST: u32 = 1000;

/// The most spans one call of `extract.owed.done` or `.reopen` names (a ceiling in code: the caller chose the list).
pub const SPANS_AT_MOST: usize = 4096;

/// The key of a source's owed row: the source's key in its stored form (prefix-free: a scan by it takes in no other
/// source's rows), then a fingerprint of the KEYS of the text rows it was scored from, then `/owed`. An erase of one
/// of those rows closes that key for good (core: an erased key stays shut); the source scored again from the rows
/// left lands at a new key.
pub fn owed_key(source: &RowKey, scored_from: &[TextRead]) -> RowKey {
    let mut key = owed_prefix(source);
    let keys: Vec<Vec<u8>> = scored_from.iter().map(|t| postcard::to_allocvec(&t.key).expect("a row key encodes")).collect();
    let parts: Vec<&[u8]> = keys.iter().map(Vec::as_slice).collect();
    key.extend_from_slice(&core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("extract.owed_from"), &parts).to_stored());
    key.extend_from_slice(b"/owed");
    RowKey::new(kinds::OWED, key)
}

pub fn owed_prefix(source: &RowKey) -> Vec<u8> {
    postcard::to_allocvec(source).expect("a row key encodes")
}

/// The owed rows of one source the view gives, newest scoring first (one stands but between an erase and a sweep).
pub(super) fn owed_of(view: &dyn View, source: &RowKey) -> Vec<(RowKey, Row, OwedRow)> {
    let mut rows: Vec<(RowKey, Row, OwedRow)> = view
        .scan(&kinds::OWED, &owed_prefix(source))
        .into_iter()
        .filter_map(|(key, row)| {
            let owed = owed_row(&row).filter(|o| &o.source.key == source)?;
            Some((RowKey::new(kinds::OWED, key), row, owed))
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.2.scored_at));
    rows
}

/// The most owed rows one stretch of the sweep looks at again (a ceiling in code), read or not yet read.
pub const RECHECK_AT_MOST: usize = 16;

/// The owed rows one stretch looks at again: the next [`RECHECK_AT_MOST`] by key after `after` (the last key the
/// stretch before looked at), wrapping round to the table's start; no row twice. `read` is a range read of the owed
/// table (`from` included, `to` left out, at most `limit` rows), so a stretch reads a bounded number of rows.
pub fn recheck_window<T>(after: Option<&[u8]>, read: impl Fn(&[u8], Option<&[u8]>, usize) -> Vec<(Vec<u8>, T)>) -> Vec<(Vec<u8>, T)> {
    let from = after.map(|key| [key, &[0]].concat()).unwrap_or_default();
    let mut rows = read(&from, None, RECHECK_AT_MOST);
    if rows.len() < RECHECK_AT_MOST && !from.is_empty() {
        rows.extend(read(b"", Some(&from), RECHECK_AT_MOST - rows.len()));
    }
    rows
}

/// The key of the recheck's cursor row: a fingerprint of the owed key it holds. An erase of the row's source closes
/// that key alone; the next stretch then finds no cursor and starts at the table's start.
fn recheck_at_key(owed: &[u8]) -> RowKey {
    RowKey::by_id(kinds::RECHECK_AT, core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("extract.recheck_at"), &[owed]))
}

/// The owed row's source still stands at the version scored, and every text row scored still SAYS what was read.
fn says_as_read(view: &dyn View, core: &dyn CoreCalls, owed: &OwedRow) -> bool {
    view.get(&owed.source.key).is_some_and(|r| r.version() == owed.source.version)
        && owed.scored_from.iter().all(|at| {
            at.said
                .is_some_and(|said| said_now(view, core, &at.key) == Some((at.version, said)))
        })
}

/// The key of the row that ties a message to its turn: a fingerprint of the message's key, so that the row holds no
/// word of the message and the tie is found from the key an erase is told by.
pub fn turn_of_key(message: &RowKey) -> RowKey {
    let at = postcard::to_allocvec(message).expect("a row key encodes");
    RowKey::by_id(kinds::TURN_OF, core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("extract.turn_of"), &[&at]))
}

/// A source closed by an erase or not shown to the pack's own Grant: passed over; the stretch goes on.
fn passed_over(r: &Refusal) -> bool {
    ["memory.not_shown", "memory.row_erased"].contains(&r.word.as_str())
}

fn owed_row(row: &Row) -> Option<OwedRow> {
    row.read_in_form::<OwedRow>().ok()
}

/// The feature that marks an owed row whose text bypassed the screen (past a scratch budget):
/// such a span passed unscored and stays owed whatever the floor in force.
pub const UNSCORED_FEATURE: &str = "unscored";

/// An imported turn or an unscored over-budget span is owed whatever its score: the screen weighs
/// live talk within its scratch budget, so neither is dropped below a positive floor.
pub(crate) fn state_of(row: &OwedRow, floor: u16) -> OwedState {
    if row.read.as_ref() == Some(&row.source.version) {
        OwedState::Read
    } else if row.score >= floor
        || row
            .features
            .iter()
            .any(|(name, _)| name == imported::FEATURE || name == UNSCORED_FEATURE)
    {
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
    fn sieve_flags(rules: &Rules, texts: &[crate::talk::TextSeen]) -> [(String, u16); 2] {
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
    /// source's row went with the erase (it names the source). Then it looks again at the next [`RECHECK_AT_MOST`]
    /// owed rows after the last one looked at, read or not: one whose texts no longer say what was scored (an edit by
    /// `memory.edit_document` moves no version and is heard by nobody) is scored again, and owed again. No model, no
    /// text kept.
    pub(super) fn sweep(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
        let mut heard = HeardChanges::read(input)?;
        // A seal is taken after every other row: where its note changed or went in this same stretch, the note's own
        // change decides.
        heard.changes.sort_by_key(|change| change.kind == theirs::NOTES_SEAL);
        let memory = core.memory();
        let wcx = write_context(cx, core);
        let rules = self.sieve(cx);
        let (mut scored, mut unchanged) = (0u32, 0u32);
        let mut batch = core_pack_api::rows::store::Batch::new();
        let mut scored_now = BTreeSet::new();
        // The messages this stretch heard, by key: the sweep stands outside every conversation's place, where a scan
        // gives it no message, and an imported turn keeps its words in its messages alone.
        let written = |how| matches!(how, HeardHow::Written | HeardHow::Changed);
        let messages: BTreeSet<RowKey> = heard
            .changes
            .iter()
            .filter(|change| change.kind == theirs::MESSAGE && written(change.how))
            .map(|change| change.key.clone())
            .collect();
        for change in heard.changes {
            // Heard to be read, not to be owed: a kind is no source.
            if change.kind == theirs::NOTES_KIND {
                continue;
            }
            // A message heard: the turn it names is scored again (texts_of checks the turn names it back). Its erase
            // took the turn's owed row with it (the message is one of its sources).
            // A message erased (or archived) is told by its key alone: its turn is found by the pack's own tie row,
            // which went nowhere with the message (it names the turn only), and is scored again from the messages
            // left; the tie goes.
            let source = if change.kind == theirs::MESSAGE {
                let named = view.get(&change.key).and_then(|m| turn_of_message(&m));
                let ties = [turn_of_key(&change.key), imported::tie_key(&change.key)];
                match (change.how, named) {
                    (HeardHow::Written | HeardHow::Changed, Some(turn)) => turn,
                    (HeardHow::Erased | HeardHow::Archived, _) => {
                        let mut found = None;
                        for tie in ties {
                            if let Some(TurnOf { turn }) = view.get(&tie).and_then(|r| r.read_in_form::<TurnOf>().ok()) {
                                batch = batch.delete(tie);
                                found.get_or_insert(turn);
                            }
                        }
                        let Some(turn) = found else { continue };
                        turn
                    }
                    _ => continue,
                }
            } else if change.kind == theirs::NOTES_SEAL {
                // Set or gone, the note it hangs on is judged again by the seal as it stands now.
                let Some(note) = sealed_note(&change.key) else { continue };
                note
            } else {
                change.key.clone()
            };
            if !scored_now.insert(source.clone()) {
                continue;
            }
            let standing = owed_of(view, &source);
            if ![theirs::MESSAGE, theirs::NOTES_SEAL].contains(&change.kind) && matches!(change.how, HeardHow::Archived | HeardHow::Erased) {
                for (key, _, _) in standing {
                    batch = batch.delete(key);
                }
                continue;
            }
            let standing = standing.into_iter().next().map(|(_, _, owed)| owed);
            match self.score_one(cx, view, core, &wcx, &rules, &source, &messages, standing)? {
                Some(put) => {
                    batch = batch.and(put);
                    scored += 1;
                }
                None => unchanged += 1,
            }
        }
        // The next owed rows after the last one looked at, a bounded number a stretch, read or not yet read.
        let cursors = view.scan(&kinds::RECHECK_AT, b"");
        let after = cursors.first().and_then(|(_, row)| row.read_in_form::<RecheckAt>().ok()).map(|at| at.after);
        let looked = recheck_window(after.as_deref(), |from, to, limit| view.scan_range(&kinds::OWED, from, to, limit));
        for (_, row) in &looked {
            let Some(owed) = owed_row(row).filter(|owed| !scored_now.contains(&owed.source.key)) else { continue };
            // No longer says what was scored: scored again (the new row carries no read mark).
            if says_as_read(view, core, &owed) {
                continue;
            }
            let source = &owed.source.key;
            if let Some(put) =
                self.score_one(cx, view, core, &wcx, &rules, source, &messages, None)?
            {
                batch = batch.and(put);
                scored += 1;
            }
        }
        batch = self.move_cursor(view, memory, &wcx, &cursors, &looked, batch)?;
        let answer = Answer { output: encode(&Swept { scored, unchanged }), batch, ..Answer::default() };
        Ok(if scored > 0 { answer.ending_in(words::SCORED) } else { answer })
    }

    /// The cursor row moves to the last row looked at whose source it may name (it names that source: it goes with
    /// its erase); the cursor standing goes. Nothing looked at: the cursor stays.
    fn move_cursor(&self, view: &dyn View, memory: &dyn MemoryCalls, wcx: &WriteContext, cursors: &[(Vec<u8>, Row)], looked: &[(Vec<u8>, Row)], batch: core_pack_api::rows::store::Batch) -> Result<core_pack_api::rows::store::Batch, Refusal> {
        for (key, row) in looked.iter().rev() {
            let Some(owed) = owed_row(row) else { continue };
            let at = recheck_at_key(key);
            let draft = Draft::in_form(at.clone(), kinds::RECHECK_AT, row.place, &RecheckAt { after: key.clone() }).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the cursor row encodes"))?;
            match memory.put_table_row(
                view,
                self.kind(&kinds::RECHECK_AT),
                wcx,
                draft,
                std::slice::from_ref(&owed.source.key),
            ) {
                Ok(put) => {
                    let standing = cursors.iter().map(|(key, _)| RowKey::new(kinds::RECHECK_AT, key.clone())).filter(|key| key != &at);
                    return Ok(standing.fold(batch.and(put), |batch, key| batch.delete(key)));
                }
                // A source the pack's own Grant may not name: an earlier row looked at holds the cursor.
                Err(r) if passed_over(&r) || r.word.as_str() == "memory.source_not_shown" => continue,
                Err(r) => return Err(r),
            }
        }
        Ok(batch)
    }

    /// Scores one source and gives its owed row's write; `None`: the row standing already holds this very reading
    /// (or the source is gone, or gives no text, or is closed to the pack's own Grant).
    #[allow(clippy::too_many_arguments)]
    fn score_one(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        wcx: &WriteContext,
        rules: &Rules,
        source: &RowKey,
        heard: &BTreeSet<RowKey>,
        standing: Option<OwedRow>,
    ) -> Result<Option<core_pack_api::rows::store::Batch>, Refusal> {
        let Some(row) = view.get(source) else { return Ok(None) };
        let memory = core.memory();
        let texts = match texts_of(view, core, source, &row, heard) {
            Ok(texts) => texts,
            Err(NoText::Excluded) => Vec::new(),
            Err(NoText::NotRead | NoText::NotOfTheTurn) => return Ok(None),
        };
        // No text left (a turn whose every message was erased): no row is owed, and a standing one goes.
        if texts.is_empty() {
            let standing: Vec<RowKey> = owed_of(view, source).into_iter().map(|(key, _, _)| key).collect();
            return Ok((!standing.is_empty()).then(|| standing.into_iter().fold(core_pack_api::rows::store::Batch::new(), |batch, key| batch.delete(key))));
        }
        let version = row.version();
        let scored_from: Vec<TextRead> = texts.iter().map(|t| TextRead { key: t.text_row.clone(), version: t.version, said: Some(said_of(&t.text)) }).collect();
        if standing.is_some_and(|o| o.source.version == version && o.scored_from == scored_from) {
            return Ok(None);
        }
        // A turn's score is its best scored piece's: one worth reading makes the turn worth
        // reading. Its features are that piece's axes, then the sieve's flags over every piece.
        // If any piece bypassed screening past scratch limits, mark it unscored so a positive
        // floor never turns it into Skipped.
        let readings: Vec<ScreenReading> =
            texts.iter().map(|t| self.score(cx, &t.text, t.speaker, &BTreeSet::new())).collect();
        let unscored = readings.iter().any(ScreenReading::is_unscored);
        let best = readings
            .into_iter()
            .filter_map(|reading| match reading {
                ScreenReading::Scored { score, features, .. } => Some((score, features)),
                ScreenReading::Unscored { .. } => None,
            })
            .max_by_key(|(score, _)| *score);
        let (score, mut features) = best.unwrap_or_default();
        features.extend(Self::sieve_flags(rules, &texts));
        if unscored {
            features.push((UNSCORED_FEATURE.to_string(), 1));
        }
        if texts.iter().any(|t| t.imported.is_some()) {
            features.push((imported::FEATURE.to_string(), 1));
        }
        // Each message of a turn is tied to its turn by a row naming the turn only (written once). The parts of an
        // imported message share its tie: an erase is told by the message's key.
        let tie = |text: &crate::talk::TextSeen| match &text.imported {
            Some(part) => Some(imported::tie_key(&part.message)),
            None => (row.kind == theirs::TURN && &text.text_row != source)
                .then(|| imported::tie_key(&text.text_row)),
        };
        let ties: BTreeSet<RowKey> = texts.iter().filter_map(tie).collect();
        let ties: Vec<(RowKey, Place)> = ties.into_iter().map(|key| (key, row.place)).collect();
        let new = OwedRow { source: SourceAt { key: source.clone(), version }, score, features, scored_at: cx.at, read: None, scored_from, checked_at: None };
        let tied = TurnOf { turn: source.clone() };
        let key = owed_key(source, &new.scored_from);
        // A row of this source at another key (scored from other text rows) goes: one row a source.
        let others = owed_of(view, source).into_iter().map(|(other, _, _)| other).filter(|other| other != &key);
        let put = self.put_owed(view, memory, wcx, key.clone(), row.place, &new).map(|put| others.fold(put, |put, other| put.delete(other))).and_then(|mut put| {
            for (key, place) in ties.into_iter().filter(|(key, _)| view.get(key).and_then(|r| r.read_in_form::<TurnOf>().ok()).as_ref() != Some(&tied)) {
                let draft = Draft::in_form(key, kinds::TURN_OF, place, &tied).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the tie row encodes"))?;
                put = put.and(memory.put_table_row(
                    view,
                    self.kind(&kinds::TURN_OF),
                    wcx,
                    draft,
                    std::slice::from_ref(source),
                )?);
            }
            Ok(put)
        });
        match put {
            Ok(put) => Ok(Some(put)),
            Err(r) if passed_over(&r) => Ok(None),
            Err(r) => Err(r),
        }
    }

    /// An owed row's write. EVERY row scored is a source of it: a reader not shown one of them is shown no feature
    /// inferred from it, and an erase of one takes the row with it.
    fn put_owed(&self, view: &dyn View, memory: &dyn MemoryCalls, wcx: &WriteContext, key: RowKey, place: Place, owed: &OwedRow) -> Result<core_pack_api::rows::store::Batch, Refusal> {
        let source = &owed.source.key;
        let sources: Vec<RowKey> = std::iter::once(source.clone()).chain(owed.scored_from.iter().map(|s| s.key.clone()).filter(|k| k != source)).collect();
        let draft = Draft::in_form(key, kinds::OWED, place, owed).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the owed row encodes"))?;
        memory.put_table_row(view, self.kind(&kinds::OWED), wcx, draft, &sources)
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

    /// Settlement enqueues pinned owed spans `(owed_key, source_version)`. Pass them directly
    /// to `owed_mark` so a post-settle edit or later message never inherits a newer version or
    /// key; if every pinned span moved since settlement, end cleanly as a no-op.
    pub(super) fn settle_read(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        spans: Vec<SourceAt>,
    ) -> Result<Answer, Refusal> {
        let unchanged = u32::try_from(spans.len()).unwrap_or(u32::MAX);
        match self.owed_mark(cx, view, core, SpansNamed { spans }, true) {
            Err(r) if r.word == words::SOURCE_MOVED => {
                Ok(done(&SpansChanged { changed: 0, unchanged }))
            }
            other => other,
        }
    }

    /// `extract.owed.done` (`read`) and `extract.owed.reopen`: the read mark of each span the caller may read, at
    /// the version named. A span whose source moved since is left as it is (`extract.source_moved` when every span
    /// named moved).
    ///
    /// A span is named by its source, or by the key of its owed row as the page gave it (`OwedSeen::row`). That key
    /// holds for the very texts the row was scored from: a mark by it never falls on an owed row made after a later
    /// message came in under the same turn, whose own version does not move.
    pub(super) fn owed_mark(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: SpansNamed, read: bool) -> Result<Answer, Refusal> {
        if asked.spans.len() > SPANS_AT_MOST {
            return Err(Refusal::new(words::OVER_CEILING, format!("at most {SPANS_AT_MOST} spans in one call")));
        }
        let memory = core.memory();
        let wcx = write_context(cx, core);
        let (mut changed, mut unchanged, mut moved) = (0u32, 0u32, 0u32);
        let mut batch = core_pack_api::rows::store::Batch::new();
        for span in &asked.spans {
            let named = if span.key.table == kinds::OWED {
                view.get(&span.key).and_then(|row| Some((span.key.clone(), owed_row(&row)?, row))).map(|(key, owed, row)| (key, row, owed))
            } else {
                owed_of(view, &span.key).into_iter().next()
            };
            let Some((key, row, mut owed)) = named.filter(|(_, row, _)| row.place.is_inside(&cx.place)) else {
                unchanged += 1;
                continue;
            };
            // A read mark is set only against what was read as it STILL SAYS it: the source at the version named, and
            // every text row scored at the version scored and with the same text (an edit by `memory.edit_document`
            // moves no version). A change since makes the span owed again at the sweep's next stretch.
            if owed.source.version != span.version || (read && !says_as_read(view, core, &owed)) {
                moved += 1;
                unchanged += 1;
                continue;
            }
            let mark = read.then_some(span.version);
            if owed.read == mark {
                unchanged += 1;
                continue;
            }
            owed.read = mark;
            batch = batch.and(self.put_owed(view, memory, &wcx, key, row.place, &owed)?);
            changed += 1;
        }
        if moved > 0 && moved as usize == asked.spans.len() {
            return Err(Refusal::new(words::SOURCE_MOVED, "every span named moved since the version named"));
        }
        Ok(Answer { output: encode(&SpansChanged { changed, unchanged }), batch, ..Answer::default() })
    }
}
