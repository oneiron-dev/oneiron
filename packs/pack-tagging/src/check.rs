//! What a tagger's answer must satisfy before it is saved: its structure, never its size. An answer with any
//! number of spans or links that holds every rule is saved, a held import's and a model's alike.
//! Old code: `crates/oneiron/src/tagging/output.rs`, rule for rule and in its order.

use crate::forms::{Antecedent, ContextLink, Mention, Mood, MoodPart, Relation, SpeakerLink, SpeakerTarget, Vad};
use crate::input::Shown;
use crate::slot::{Span, TagAnswer, WireTarget, WireVad};

/// Which rule an answer broke. The refusal names it and no part of the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    SpanOrder,
    MoodOutOfRange,
    BadOffsets,
    UnknownMessage,
    BadLabel,
    BadConfidence,
    BadLink,
    UnknownContext,
    BadRelation,
}

/// A nonempty half-open byte range inside `text`, on character boundaries.
fn offsets_fit(text: &str, start: usize, end: usize) -> bool {
    start < end && end <= text.len() && text.is_char_boundary(start) && text.is_char_boundary(end)
}

fn is_confidence(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

/// Valence in -1..1, arousal and dominance in 0..1, all finite.
fn mood_in_range(vad: &WireVad) -> bool {
    [vad.valence, vad.arousal, vad.dominance].iter().all(|v| v.is_finite())
        && (-1.0..=1.0).contains(&vad.valence)
        && (0.0..=1.0).contains(&vad.arousal)
        && (0.0..=1.0).contains(&vad.dominance)
}

fn label_fits(label: &str, label_max: usize) -> bool {
    !label.is_empty() && label.len() <= label_max
}

/// The rules, in the old order: the spans' order; the mood; the windows' moods; each span; the links; the relations.
pub fn check(shown: &Shown, answer: &TagAnswer, label_max: usize) -> Result<(), Fault> {
    check_span_order(answer)?;
    check_moved(shown, answer, label_max)
}

/// The order rule: spans come in (message, start, end) order and never share coordinates, so an index names one
/// span. It holds where the spans were made: for held tags sent in another order, before they are moved.
pub fn check_span_order(answer: &TagAnswer) -> Result<(), Fault> {
    let at = |span: &Span| (span.message, span.start, span.end);
    if answer.spans.windows(2).any(|pair| at(&pair[0]) >= at(&pair[1])) {
        return Err(Fault::SpanOrder);
    }
    Ok(())
}

/// How tags an import sent miss the text its turn shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// The turn shows a message that was not sent with the tags.
    UnsentMessage,
    /// A span names a sent message the turn does not show as it was sent.
    UnshownMessage,
}

/// Moves tags whose spans index `sent` (a message's id and its text, as sent) onto the turn's own messages, by
/// id and text. A span past the list sent stays past the turn's text, which the check refuses as an unknown
/// message. Offsets are left to the check, against the text they now index.
pub fn onto_shown(shown: &Shown, sent: &[(String, &str)], answer: &TagAnswer) -> Result<TagAnswer, Unread> {
    let own = &shown.request.messages;
    if own.iter().any(|message| sent.iter().all(|(id, _)| *id != message.id)) {
        return Err(Unread::UnsentMessage);
    }
    let mut moved = answer.clone();
    for span in &mut moved.spans {
        let Some((id, text)) = sent.get(span.message) else {
            span.message = own.len();
            continue;
        };
        span.message = own.iter().position(|message| message.id == *id && message.text == *text).ok_or(Unread::UnshownMessage)?;
    }
    Ok(moved)
}

/// Every rule but the order rule, for spans that were moved onto the turn's message order.
pub fn check_moved(shown: &Shown, answer: &TagAnswer, label_max: usize) -> Result<(), Fault> {
    let messages = &shown.turn.messages;
    if answer.vad.is_some_and(|vad| !mood_in_range(&vad)) {
        return Err(Fault::MoodOutOfRange);
    }
    // Each window's mood in range, from a place in one message to a later or equal place, on character boundaries.
    let place = |message: usize, at: usize| messages.get(message).is_some_and(|each| at <= each.text.len() && each.text.is_char_boundary(at));
    for part in &answer.mood_parts {
        if !mood_in_range(&part.vad) {
            return Err(Fault::MoodOutOfRange);
        }
        if !place(part.message, part.start) || !place(part.end_message, part.end) || (part.message, part.start) > (part.end_message, part.end) {
            return Err(Fault::BadOffsets);
        }
    }
    for span in &answer.spans {
        let Some(message) = messages.get(span.message) else { return Err(Fault::UnknownMessage) };
        if !offsets_fit(&message.text, span.start, span.end) {
            return Err(Fault::BadOffsets);
        }
        if !label_fits(&span.label, label_max) {
            return Err(Fault::BadLabel);
        }
        if !is_confidence(span.confidence) {
            return Err(Fault::BadConfidence);
        }
    }
    // Each link of the three kinds names a span of the answer and is the only link its span carries.
    let mut linked = std::collections::BTreeSet::new();
    let mut claim = |span: usize| if span < answer.spans.len() && linked.insert(span) { Ok(()) } else { Err(Fault::BadLink) };
    for link in &answer.links {
        claim(link.span)?;
        if link.antecedent >= link.span {
            return Err(Fault::BadLink);
        }
        if link.confidence.is_some_and(|confidence| !is_confidence(confidence)) {
            return Err(Fault::BadConfidence);
        }
    }
    for link in &answer.context_links {
        claim(link.span)?;
        let Some((_, _, text)) = shown.other_text(&link.turn, &link.message) else { return Err(Fault::UnknownContext) };
        if !offsets_fit(text, link.start, link.end) {
            return Err(Fault::BadOffsets);
        }
        if !is_confidence(link.confidence) {
            return Err(Fault::BadConfidence);
        }
    }
    for link in &answer.speaker_links {
        claim(link.span)?;
        if !is_confidence(link.confidence) {
            return Err(Fault::BadConfidence);
        }
    }
    // Each relation joins two different spans under a label of 1 to the bound, with a confidence in 0..1.
    let spans = answer.spans.len();
    for relation in answer.relations.iter().flatten() {
        let bad = relation.head >= spans || relation.tail >= spans || relation.head == relation.tail;
        if bad || !label_fits(&relation.label, label_max) || !is_confidence(relation.confidence) {
            return Err(Fault::BadRelation);
        }
    }
    Ok(())
}

/// What is kept of a CHECKED answer: one mention per span in span order, so a relation's indexes name the same
/// mentions. `held_mood` is the mood the turn's earlier observation held: a turn read in windows has no measured
/// mood of the whole of it, so that one stays, marked carried.
pub fn kept(shown: &Shown, answer: &TagAnswer, held_mood: Option<Vad>) -> (Vec<Mention>, Option<Vec<Relation>>, Mood, Vec<ContextLink>, Vec<SpeakerLink>) {
    let vad = |v: WireVad| Vad { valence: v.valence, arousal: v.arousal, dominance: v.dominance };
    let n = |index: usize| index as u32;
    let antecedent = |span: usize| answer.links.iter().find(|link| link.span == span).map(|link| Antecedent { mention: n(link.antecedent), confidence: link.confidence });
    let mentions = answer.spans.iter().enumerate().map(|(index, span)| Mention {
        message: n(span.message),
        start: n(span.start),
        end: n(span.end),
        label: span.label.clone(),
        confidence: span.confidence,
        antecedent: antecedent(index),
    });
    let relations = answer.relations.as_ref().map(|all| all.iter().map(|r| Relation { head: n(r.head), tail: n(r.tail), label: r.label.clone(), confidence: r.confidence }).collect());
    let parts: Vec<MoodPart> = answer.mood_parts.iter().map(|p| MoodPart { message: n(p.message), start: n(p.start), end_message: n(p.end_message), end: n(p.end), vad: vad(p.vad) }).collect();
    let mood = match answer.vad {
        Some(whole) => Mood { whole: Some(vad(whole)), carried: false, parts },
        None if !parts.is_empty() => Mood { whole: held_mood, carried: held_mood.is_some(), parts },
        None => Mood::default(),
    };
    let context_links = answer.context_links.iter().filter_map(|link| {
        let (turn, message, _) = shown.other_text(&link.turn, &link.message)?;
        Some(ContextLink { mention: n(link.span), turn: turn.key.clone(), message: n(message), start: n(link.start), end: n(link.end), confidence: link.confidence })
    });
    let target = |t: WireTarget| if t == WireTarget::Speaker { SpeakerTarget::Speaker } else { SpeakerTarget::Addressee };
    let speaker_links = answer.speaker_links.iter().map(|link| SpeakerLink { mention: n(link.span), target: target(link.target), confidence: link.confidence });
    (mentions.collect(), relations, mood, context_links.collect(), speaker_links.collect())
}
