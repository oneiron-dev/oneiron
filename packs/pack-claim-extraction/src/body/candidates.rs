//! `extract.candidates`: candidates from rows of source content, read through the caller's view (PORT of the old
//! `relation_extraction.rs`: saved relation tags map to candidates by a plain table; with no model nothing is made
//! up). A row is read only when it is shown at the call's place and at the version named; the speaker must be
//! admitted by `extract.speakers`; the quote is found exactly once in its passage (CHOICE[EXTR-8]). A row with no
//! saved tags is read by a model (`model_reading`). An IMPORTED turn proves no speaker: every part of it with words is
//! read, by the model also where saved tags stand (`imported`).

use super::imported::EVERY_SPEAKER;
use super::model_reading::{Reading, read_by_model, served_at_home};
use super::{ExtractBody, done};
use crate::forms::{ByteSpan, Candidate, Cited, CandidatesAsked, CandidatesFound, LeftOut, LeftOutWhy, MadeFrom, SourceAt, Speaker, Subject, Unread, UnreadWhy};
use crate::quote_binding::{QuoteBinding, bind_quote};
use super::reads::per_mille;
use crate::resolve_forms::{Binding, Link, LinkState, ReadArgs as ResolveArgs, ReadOutput as ResolveOutput};
use crate::tag_forms::{Freshness, MadeBy, Mention, ReadArgs, ReadOutput, TurnObserved};
use std::collections::BTreeSet;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use crate::talk::{NoText, TextSeen, texts_of};
use crate::{theirs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};

/// The most rows one call names (a ceiling in code: the caller chose the list).
pub const SOURCES_AT_MOST: usize = 4096;

impl ExtractBody {
    pub(super) fn candidates(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: CandidatesAsked) -> Result<Answer, Refusal> {
        if asked.sources.len() > SOURCES_AT_MOST {
            return Err(Refusal::new(words::OVER_CEILING, format!("at most {SOURCES_AT_MOST} rows in one call")));
        }
        let admitted = self.admitted(cx);
        let mut found = CandidatesFound { candidates: Vec::new(), unread: Vec::new(), left_out: Vec::new() };
        // A source named twice is read once: one serving attempt per (key, version).
        let mut named = BTreeSet::new();
        let mut model_read_completed = false;
        let mut stop_model_reads = false;
        for source in asked.sources {
            if !named.insert(source.clone()) {
                continue;
            }
            let Some(row) = view.get(&source.key).filter(|row| row.place.is_inside(&cx.place)) else {
                found.unread.push(Unread { source, why: UnreadWhy::NotShown });
                continue;
            };
            if row.version() != source.version {
                found.unread.push(Unread { source, why: UnreadWhy::SourceMoved });
                continue;
            }
            let texts = match texts_of(view, core, &source.key, &row, &BTreeSet::new()) {
                Ok(texts) => texts,
                Err(no_text) => {
                    let why = if no_text == NoText::NotOfTheTurn { UnreadWhy::NotOfTheTurn } else { UnreadWhy::NotEligible };
                    found.unread.push(Unread { source, why });
                    continue;
                }
            };
            let imported = texts.iter().any(|t| t.imported.is_some());
            let admitted: &[Speaker] = if imported { &EVERY_SPEAKER } else { &admitted };
            let readable = |t: &TextSeen| admitted.contains(&t.speaker) && !t.text.is_empty();
            let texts: Vec<TextSeen> = texts.into_iter().filter(readable).collect();
            if texts.is_empty() {
                // An imported turn without a word (images alone) has nothing to quote.
                let why = if imported {
                    UnreadWhy::NotEligible
                } else {
                    UnreadWhy::SpeakerNotAdmitted
                };
                found.unread.push(Unread { source, why });
                continue;
            }
            let tags = (row.kind == theirs::TURN).then(|| saved_tags(core, &source, row.place)).flatten();
            if let Some(tags) = tags {
                map_tags(&source, &texts, &tags, &links_of(core, &source), &mut found);
                // The tags of an imported turn stand for none of its parts: the model reads them all the same.
                if !imported {
                    continue;
                }
            }
            if stop_model_reads {
                found.unread.push(Unread {
                    source,
                    why: UnreadWhy::NotRead,
                });
                continue;
            }
            // FAIL CLOSED (G109), opened at home only (good defaults B11, 28 Dec 2026): words public to every route
            // are handed to any model; private and unstamped words only where every offer the purpose `extraction`
            // can be served by runs on this machine (`model.offers` read in this act); restricted and sealed words,
            // and any other row's, are not read, with their reason, and nothing leaves.
            let band = texts.iter().map(|t| t.level).max().unwrap_or(level::PUBLIC);
            let home_only = band > level::PUBLIC;
            let home = home_only && served_at_home(core);
            if !forms_model_call::may_hand_to_model(band, home) {
                found.unread.push(Unread { source, why: UnreadWhy::RouteNotProved });
                continue;
            }
            let hints = self.setting_int(cx, &crate::keys::HINTS_ASK);
            match read_by_model(core, view, cx.place, &source, &texts, hints, admitted, home_only) {
                Reading::Read {
                    candidates,
                    left,
                    resumed,
                } => {
                    found.candidates.extend(candidates);
                    found.left_out.extend(left);
                    model_read_completed = true;
                    if resumed {
                        stop_model_reads = true;
                    }
                }
                Reading::Held(held) => {
                    if !model_read_completed {
                        return Ok(Answer::waiting_on(held));
                    }
                    stop_model_reads = true;
                    found.unread.push(Unread {
                        source,
                        why: UnreadWhy::NotRead,
                    });
                }
                Reading::NotRead => found.unread.push(Unread {
                    source,
                    why: UnreadWhy::NotRead,
                }),
            }
        }
        let answer = done(&found);
        Ok(if found.candidates.is_empty() { answer } else { answer.ending_in(words::READ) })
    }
}

/// The turn's current saved observation, through `tag.read` at the turn's own place, when it COVERS the turn as the
/// old `relation_extraction.rs` required (`covered_set_in_txn`): fresh (`Current`: neither the turn nor the talk
/// shown with it changed since, no retag owed), made by the tagger the vault arms (`MadeBy::Tagger`; held tags carry
/// the import's word for their model, no proof), holding the relations its model returned, with a relation map in
/// force. `None` otherwise, and when the caller is shown none (a refused read holds nothing of the turn's for this
/// caller): no candidate comes from offsets that may no longer fit the words, and the row is read by a model.
fn saved_tags(core: &dyn CoreCalls, source: &SourceAt, place: Place) -> Option<ReadOutput> {
    let args = postcard::to_allocvec(&ReadArgs { turns: vec![source.key.clone()] }).ok()?;
    let input = ActInput { place: Some(place), args, ..ActInput::default() }.encode();
    let InnerCall::Done(bytes) = core.call_verb(&theirs::TAG_READ, &input) else { return None };
    let read = postcard::from_bytes::<ReadOutput>(&bytes).ok()?;
    let covers = |t: &TurnObserved| {
        t.turn == source.key && t.state == Freshness::Current && t.observation.envelope.made_by == MadeBy::Tagger && t.observation.relations.is_some()
    };
    (!read.relations.is_empty() && read.turns.iter().any(covers)).then_some(read)
}

/// The turn's links, mention to entity, through `entity-resolution`'s `resolve.read`; none when that pack is not
/// installed or the read is refused (the subject is then named by its words).
fn links_of(core: &dyn CoreCalls, source: &SourceAt) -> Vec<Link> {
    let Ok(args) = postcard::to_allocvec(&ResolveArgs::Turns(vec![source.key.clone()])) else { return Vec::new() };
    match core.call_verb(&theirs::RESOLVE_READ, &ActInput { args, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes::<ResolveOutput>(&bytes).map(|out| out.links).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// One candidate for each saved relation that maps: its predicate from the relation map in force, its subject the
/// head mention's words of the kind the label map gives (a label the map does not hold names nothing: no guess
/// from its spelling), its value the tail's words. The passage is the message's text; the quote runs from the
/// first mention's start to the last one's end, and must be found exactly once in the passage.
fn map_tags(source: &SourceAt, texts: &[TextSeen], tags: &ReadOutput, links: &[Link], found: &mut CandidatesFound) {
    let left = |why| LeftOut { source: source.clone(), why };
    for turn in tags.turns.iter().filter(|t| t.turn == source.key) {
        let observation = &turn.observation;
        for relation in observation.relations.iter().flatten() {
            let Some(predicate) = tags.relations.get(&relation.label) else {
                found.left_out.push(left(LeftOutWhy::Unmapped));
                continue;
            };
            if predicate.trim().is_empty() {
                found.left_out.push(left(LeftOutWhy::Unstated));
                continue;
            }
            let mention = |i: u32| observation.mentions.get(i as usize);
            let (Some(head), Some(tail)) = (mention(relation.head), mention(relation.tail)) else {
                found.left_out.push(left(LeftOutWhy::Unplaced));
                continue;
            };
            // The head's subject: the entity its link knows (old `relation_extraction.rs`: a listed entity), else the
            // head's words of the kind the label map gives; a label the map does not hold names nothing.
            let known = links.iter().find(|l| (l.mention.message, l.mention.start, l.mention.end) == (head.message, head.start, head.end) && l.state != LinkState::Unsure);
            let known = known.and_then(|l| if let Binding::Known(EntityId(e)) = l.binding { Some(RowKey::by_id(TABLE_ENTITY, e)) } else { None });
            // A mapped kind is needed only to NAME a subject by its words (old `relation_extraction.rs` 424 to 433
            // took a listed linked entity first).
            let kind = tags.labels.get(&head.label);
            if known.is_none() && kind.is_none() {
                found.left_out.push(left(LeftOutWhy::NoSubject));
                continue;
            }
            let message = |m: &Mention| observation.messages.get(m.message as usize);
            let shown = message(head).filter(|key| Some(*key) == message(tail)).and_then(|key| texts.iter().find(|t| &t.text_row == key));
            let Some(text) = shown else {
                found.left_out.push(left(LeftOutWhy::Unplaced));
                continue;
            };
            let words = |m: &Mention| text.text.get(m.start as usize..m.end as usize);
            let (from, to) = (head.start.min(tail.start) as usize, head.end.max(tail.end) as usize);
            let (Some(name), Some(value), Some(quote)) = (words(head), words(tail), text.text.get(from..to)) else {
                found.left_out.push(left(LeftOutWhy::Unplaced));
                continue;
            };
            let (span, folded) = match bind_quote(Some(&text.text), quote) {
                QuoteBinding::Bound { start, end, whitespace_folded } => (ByteSpan { start: start as u32, end: end as u32 }, whitespace_folded),
                QuoteBinding::QuoteAmbiguous => {
                    found.left_out.push(left(LeftOutWhy::QuoteTwice));
                    continue;
                }
                _ => {
                    found.left_out.push(left(LeftOutWhy::QuoteNotFound));
                    continue;
                }
            };
            found.candidates.push(Candidate {
                source: source.clone(),
                place: text.place,
                text_row: text.text_row.clone(),
                passage: ByteSpan { start: 0, end: text.text.len() as u32 },
                quote: span,
                whitespace_folded: folded,
                subject: match (known, kind) {
                    (Some(entity), _) => Subject::Entity { entity },
                    (None, Some(kind)) => Subject::Named { kind: kind.clone(), name: name.to_string() },
                    (None, None) => continue,
                },
                predicate: predicate.clone(),
                value: value.to_string(),
                confidence: per_mille(relation.confidence),
                speaker: text.speaker,
                imported: text.imported.is_some() || text.speaker == Speaker::Counterparty,
                made_from: MadeFrom::SavedTags,
                hints: Vec::new(),
                evidence: vec![Cited { text: SourceAt { key: text.text_row.clone(), version: text.version }, quote: span, whitespace_folded: folded }],
                witnesses: vec![SourceAt { key: text.text_row.clone(), version: text.version }],
            });
        }
    }
}
