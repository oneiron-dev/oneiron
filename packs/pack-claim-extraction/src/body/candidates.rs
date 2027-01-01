//! `extract.candidates`: candidates from rows of source content, read through the caller's view (PORT of the old
//! `relation_extraction.rs`: saved relation tags map to candidates by a plain table; with no model nothing is made
//! up). A row is read only when it is shown at the call's place and at the version named; the speaker must be
//! admitted by `extract.speakers`; the quote is found exactly once in its passage (CHOICE[EXTR-8]). A row with no
//! saved tags is read by a model (`model_reading`). An IMPORTED turn proves no speaker: every part of it with words is
//! read, by the model also where saved tags stand (`imported`).

use super::imported::EVERY_SPEAKER;
use super::model_reading::{Reading, read_by_model};
use super::{ExtractBody, done};
use crate::forms::{ByteSpan, Candidate, Cited, CandidatesAsked, CandidatesFound, LeftOut, LeftOutWhy, MadeFrom, SourceAt, Speaker, Subject, Unread, UnreadWhy};
use crate::quote_binding::{QuoteBinding, bind_quote};
use super::reads::per_mille;
use crate::resolve_forms::{Binding, Link, LinkState, ReadArgs as ResolveArgs, ReadOutput as ResolveOutput};
use crate::tag_forms::{Freshness, MadeBy, Mention, Observation, ReadArgs, ReadOutput, Relation, TurnObserved};
use std::collections::BTreeSet;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use crate::talk::{NoText, TextSeen, texts_of};
use crate::{theirs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};

/// The most rows one call names (a ceiling in code: the caller chose the list).
pub const SOURCES_AT_MOST: usize = 4096;

impl CandidatesFound {
    pub(super) fn record(&mut self, source: &SourceAt, candidate: Result<Candidate, LeftOutWhy>) {
        match candidate {
            Ok(candidate) => self.candidates.push(candidate),
            Err(why) => self.left_out.push(LeftOut { source: source.clone(), why }),
        }
    }
}

impl TextSeen {
    pub(super) fn pin(&self) -> SourceAt {
        SourceAt { key: self.text_row.clone(), version: self.version }
    }
}

// The Gate can resume one held call. Once a reading has completed, a later
// hold returns the completed sources instead of replaying their model calls.
enum ModelWalk {
    First,
    Completed,
    Stopped,
}

impl ExtractBody {
    pub(super) fn candidates(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: CandidatesAsked) -> Result<Answer, Refusal> {
        if asked.sources.len() > SOURCES_AT_MOST {
            return Err(Refusal::new(words::OVER_CEILING, format!("at most {SOURCES_AT_MOST} rows in one call")));
        }
        let admitted = self.admitted(cx);
        let mut found = CandidatesFound { candidates: Vec::new(), unread: Vec::new(), left_out: Vec::new() };
        // A source named twice is read once: one serving attempt per (key, version).
        let mut named = BTreeSet::new();
        let mut walk = ModelWalk::First;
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
            let mut texts = match texts_of(view, core, &source.key, &row, &BTreeSet::new()) {
                Ok(texts) => texts,
                Err(no_text) => {
                    let why = match no_text {
                        NoText::NotOfTheTurn => UnreadWhy::NotOfTheTurn,
                        NoText::Excluded => UnreadWhy::ExcludedByNotePolicy,
                        NoText::NotRead => UnreadWhy::NotEligible,
                    };
                    found.unread.push(Unread { source, why });
                    continue;
                }
            };
            let imported = texts.iter().any(|t| t.imported.is_some());
            let admitted: &[Speaker] = if imported { &EVERY_SPEAKER } else { &admitted };
            texts.retain(|t| admitted.contains(&t.speaker) && !t.text.is_empty());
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
            if row.kind == theirs::TURN && let Some(tags) = saved_tags(core, &source, row.place) {
                let links = links_of(core, &source);
                for turn in tags.turns.iter().filter(|t| t.turn == source.key) {
                    for relation in turn.observation.relations.iter().flatten() {
                        let candidate = from_relation(&source, &texts, &tags, &links, &turn.observation, relation);
                        found.record(&source, candidate);
                    }
                }
                // Saved tags do not cover the parts of an imported message.
                if !imported {
                    continue;
                }
            }
            if matches!(walk, ModelWalk::Stopped) {
                found.unread.push(Unread { source, why: UnreadWhy::NotRead });
                continue;
            }
            let hints = self.setting_int(cx, &crate::keys::HINTS_ASK);
            match read_by_model(core, view, cx.place, &source, &texts, hints, admitted, &mut found) {
                Reading::Read { resumed } => {
                    walk = if resumed { ModelWalk::Stopped } else { ModelWalk::Completed };
                }
                Reading::Held(held) if matches!(walk, ModelWalk::First) => return Ok(Answer::waiting_on(held)),
                Reading::Held(_) => {
                    walk = ModelWalk::Stopped;
                    found.unread.push(Unread { source, why: UnreadWhy::NotRead });
                }
                Reading::Unread(why) => found.unread.push(Unread { source, why }),
            }
        }
        let answer = done(&found);
        Ok(if found.candidates.is_empty() { answer } else { answer.ending_in(words::READ) })
    }
}

/// Only current observations produced by the armed tagger have trustworthy offsets.
/// Held tags carry the import's unverified model name.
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

/// The quote spans both mentions in a single message and must be unique there.
fn from_relation(
    source: &SourceAt,
    texts: &[TextSeen],
    tags: &ReadOutput,
    links: &[Link],
    observation: &Observation,
    relation: &Relation,
) -> Result<Candidate, LeftOutWhy> {
    use LeftOutWhy::*;

    let predicate = tags.relations.get(&relation.label).ok_or(Unmapped)?;
    if predicate.trim().is_empty() {
        return Err(Unstated);
    }
    let head = observation.mentions.get(relation.head as usize).ok_or(Unplaced)?;
    let tail = observation.mentions.get(relation.tail as usize).ok_or(Unplaced)?;
    let link = links.iter().find(|link| {
        let at = &link.mention;
        (at.message, at.start, at.end) == (head.message, head.start, head.end) && link.state != LinkState::Unsure
    });
    let known = match link.map(|link| &link.binding) {
        Some(Binding::Known(EntityId(id))) => Some(RowKey::by_id(TABLE_ENTITY, *id)),
        _ => None,
    };
    let kind = tags.labels.get(&head.label);
    if known.is_none() && kind.is_none() {
        return Err(NoSubject);
    }
    let message = |m: &Mention| observation.messages.get(m.message as usize);
    let key = message(head).filter(|key| Some(*key) == message(tail)).ok_or(Unplaced)?;
    let text = texts.iter().find(|t| &t.text_row == key).ok_or(Unplaced)?;
    let words = |m: &Mention| text.text.get(m.start as usize..m.end as usize).ok_or(Unplaced);
    let name = words(head)?;
    let value = words(tail)?;
    let span = head.start.min(tail.start) as usize..head.end.max(tail.end) as usize;
    let quote = text.text.get(span).ok_or(Unplaced)?;
    let (quote, whitespace_folded) = match bind_quote(Some(&text.text), quote) {
        QuoteBinding::Bound { start, end, whitespace_folded } => {
            (ByteSpan { start: start as u32, end: end as u32 }, whitespace_folded)
        }
        QuoteBinding::QuoteAmbiguous => return Err(QuoteTwice),
        _ => return Err(QuoteNotFound),
    };
    let subject = match known {
        Some(entity) => Subject::Entity { entity },
        None => Subject::Named { kind: kind.ok_or(NoSubject)?.clone(), name: name.to_string() },
    };
    Ok(Candidate {
        source: source.clone(),
        place: text.place,
        text_row: text.text_row.clone(),
        passage: ByteSpan { start: 0, end: text.text.len() as u32 },
        quote,
        whitespace_folded,
        subject,
        predicate: predicate.clone(),
        value: value.to_string(),
        confidence: per_mille(relation.confidence),
        speaker: text.speaker,
        imported: text.imported.is_some() || text.speaker == Speaker::Counterparty,
        made_from: MadeFrom::SavedTags,
        hints: Vec::new(),
        evidence: vec![Cited { text: text.pin(), quote, whitespace_folded }],
        witnesses: vec![text.pin()],
    })
}
