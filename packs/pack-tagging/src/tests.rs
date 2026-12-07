//! The pure parts: the declaration, the check of a tagger's answer and the window, with properties for the rules
//! ported from the old code. Every numbered fix of the old files named here is a case a property can produce.

use crate::check::{Fault, Unread, check, check_moved, check_span_order, kept, onto_shown};
use crate::forms::Vad;
use crate::input::{Shown, WINDOW_CHARS_PER_TOKEN, WindowBounds, live_window};
use crate::slot::{Link, Span, TagAnswer, WireContextLink, WireMoodPart, WireRelation, WireSpeakerLink, WireTarget, WireVad};
use crate::talk::{MessageSeen, TurnSeen, to_hex};
use crate::{body, declaration};
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

const LABEL_MAX: usize = 64;

fn key(name: &str) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, Id::of(Purpose::new("tag.tests"), &[name.as_bytes()]))
}

fn seen(name: &str, texts: &[&str]) -> TurnSeen {
    let messages: Vec<MessageSeen> = texts.iter().enumerate().map(|(n, text)| MessageSeen { key: key(&format!("{name}/{n}")), text: text.to_string() }).collect();
    TurnSeen { key: key(name), place: Place::whole_world(Id::of(Purpose::new("tag.tests"), &[b"home"])), follows: None, side: Some("A".into()), level: 1, named: messages.len(), messages }
}

fn shown(texts: &[&str]) -> Shown {
    Shown::of(seen("turn", texts), vec![seen("before", &["earlier talk"])], vec![seen("after", &["later talk"])]).expect("a turn with text")
}

fn span(message: usize, start: usize, end: usize) -> Span {
    Span { message, start, end, label: "person".into(), confidence: 0.5 }
}

fn answer(spans: Vec<Span>) -> TagAnswer {
    TagAnswer { spans, ..TagAnswer::default() }
}

#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_key_is_normal() {
    let decl = declaration();
    core_pack::validate(&decl).expect("the tag pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(declaration().pin(), decl.pin(), "the same declaration, the same pin");
    assert!(decl.keys.iter().all(|key| key.clone().risky() != *key), "no key of this pack stands before one of the four losses");
}

/// One word of 1 to 12 letters, some of them of two bytes, so a byte offset can fall inside a character.
fn word() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![Just('a'), Just('z'), Just('é'), Just('ß')], 1..12).prop_map(|chars| chars.into_iter().collect())
}

/// A message of words joined by spaces, and one span over each word: an answer that holds every rule.
fn tagged() -> impl Strategy<Value = (String, Vec<Span>)> {
    proptest::collection::vec(word(), 1..40).prop_map(|words| {
        let (mut text, mut spans) = (String::new(), Vec::new());
        for word in words {
            let start = text.len() + usize::from(!text.is_empty());
            text = if text.is_empty() { word } else { format!("{text} {word}") };
            spans.push(span(0, start, text.len()));
        }
        (text, spans)
    })
}

proptest! {
    /// Old `tagging/output.rs`, FIX 9944 and 10166: the check is of structure, never of size.
    #[test]
    fn an_answer_with_any_number_of_spans_that_holds_every_rule_is_kept_span_for_span((text, spans) in tagged()) {
        let shown = shown(&[&text]);
        let answer = answer(spans.clone());
        prop_assert_eq!(check(&shown, &answer, LABEL_MAX), Ok(()));
        let (mentions, relations, mood, ..) = kept(&shown, &answer, None);
        prop_assert_eq!(mentions.iter().map(|m| (m.start as usize, m.end as usize)).collect::<Vec<_>>(), spans.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>());
        prop_assert!(relations.is_none() && mood.whole.is_none() && mood.parts.is_empty(), "a model with no relation head and no mood head gives none");
    }

    /// One broken rule refuses the answer, whatever else holds, with the fault of that rule.
    #[test]
    fn one_span_that_breaks_a_rule_refuses_the_whole_answer((text, spans) in tagged(), pick in any::<prop::sample::Index>(), rule in 0usize..7) {
        let shown = shown(&[&text]);
        let at = pick.index(spans.len());
        let mut broken = spans.clone();
        let fault = match rule {
            0 => { broken[at].end = text.len() + 1; Fault::BadOffsets }
            1 => { broken[at].end = broken[at].start; Fault::BadOffsets }
            2 => { broken[at].message = 1; Fault::UnknownMessage }
            3 => { broken[at].label = String::new(); Fault::BadLabel }
            4 => { broken[at].label = "l".repeat(LABEL_MAX + 1); Fault::BadLabel }
            5 => { broken[at].confidence = f32::NAN; Fault::BadConfidence }
            _ => { broken[at].confidence = 1.5; Fault::BadConfidence }
        };
        // A later span that shares the broken one's message keeps the order rule out of the way.
        broken.truncate(at + 1);
        prop_assert_eq!(check(&shown, &answer(broken), LABEL_MAX), Err(fault));
        // The order rule: the same spans, one of them twice, never pass.
        let mut twice = spans.clone();
        twice.insert(at, spans[at].clone());
        prop_assert_eq!(check(&shown, &answer(twice), LABEL_MAX), Err(Fault::SpanOrder));
    }

    /// An offset inside a character of two bytes is no offset of the text.
    #[test]
    fn a_span_that_ends_inside_a_character_is_refused(before in 0usize..6) {
        let text = format!("{}é after", "a".repeat(before));
        let shown = shown(&[&text]);
        prop_assert_eq!(check(&shown, &answer(vec![span(0, 0, before + 1)]), LABEL_MAX), Err(Fault::BadOffsets));
        prop_assert_eq!(check(&shown, &answer(vec![span(0, 0, before + 2)]), LABEL_MAX), Ok(()));
    }

    /// Old `tagging/input.rs`: the live window holds at most its tokens in turns and sixteen characters for each
    /// token, oldest first, whole but for the oldest, which is cut from the left; a turn with no text is passed
    /// over, and a turn that names more messages than the bound ends the window before it.
    #[test]
    fn the_window_is_bounded_in_turns_and_characters_and_only_its_oldest_turn_is_cut(
        texts in proptest::collection::vec(proptest::collection::vec(word(), 0..4), 0..10),
        tokens in 0usize..6,
        large in proptest::option::of(0usize..10),
    ) {
        let earlier: Vec<TurnSeen> = texts.iter().enumerate().map(|(n, words)| {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            let mut turn = seen(&format!("e{n}"), &words);
            if large == Some(n) { turn.named = 9; }
            turn
        }).collect();
        let window = live_window(earlier.clone(), WindowBounds { tokens, messages_per_turn: 8 });
        let chars = |turn: &TurnSeen| turn.messages.iter().map(|m| m.text.chars().count()).sum::<usize>();
        prop_assert!(window.len() <= tokens);
        prop_assert!(window.iter().map(chars).sum::<usize>() <= tokens * WINDOW_CHARS_PER_TOKEN);
        // Oldest first: the kept turns are the nearest ones with text, in the reverse of the order handed in.
        let reach = large.map_or(earlier.len(), |n| n.min(earlier.len()));
        let with_text: Vec<&TurnSeen> = earlier[..reach].iter().filter(|turn| !turn.messages.is_empty()).collect();
        let expected: Vec<&RowKey> = with_text.iter().take(window.len()).rev().map(|turn| &turn.key).collect();
        prop_assert_eq!(window.iter().map(|turn| &turn.key).collect::<Vec<_>>(), expected);
        for (n, kept) in window.iter().enumerate() {
            let whole = with_text.iter().find(|turn| turn.key == kept.key).expect("a turn that was handed in");
            if n > 0 {
                prop_assert_eq!(&kept.messages, &whole.messages, "every turn but the oldest is whole");
            }
            let (kept_text, whole_text): (String, String) = (kept.messages.iter().map(|m| m.text.as_str()).collect(), whole.messages.iter().map(|m| m.text.as_str()).collect());
            prop_assert!(whole_text.ends_with(&kept_text), "what is cut is cut from the left");
        }
    }
}

/// Old `tagging/output.rs` and `tagging/save.rs`, FIX 9518: a turn read in several windows carries the windows'
/// moods and no mood of the whole; the mood its earlier observation held stays, marked carried.
#[test]
fn the_moods_of_a_turn_read_in_windows_are_checked_and_the_earlier_mood_stays_marked_carried() {
    let shown = shown(&["first message", "second"]);
    let mood = WireVad { valence: -0.5, arousal: 0.25, dominance: 1.0 };
    let part = |message, start, end_message, end| WireMoodPart { message, start, end_message, end, vad: mood };
    let windows = TagAnswer { mood_parts: vec![part(0, 0, 0, 5), part(0, 5, 1, 6)], ..answer(Vec::new()) };
    assert_eq!(check(&shown, &windows, LABEL_MAX), Ok(()));
    let held = Vad { valence: 0.1, arousal: 0.2, dominance: 0.3 };
    let carried = kept(&shown, &windows, Some(held)).2;
    assert_eq!((carried.whole, carried.carried, carried.parts.len()), (Some(held), true, 2), "none is made up from the parts");
    let first = kept(&shown, &windows, None).2;
    assert_eq!((first.whole, first.carried), (None, false), "a turn's first observation carries nothing");
    let measured = kept(&shown, &TagAnswer { vad: Some(mood), ..windows.clone() }, Some(held)).2;
    assert_eq!((measured.whole.map(|vad| vad.valence), measured.carried), (Some(-0.5), false), "a measured mood replaces the one held");
    // A window that ends before it starts, or past its message, and a mood out of its range.
    for bad in [part(1, 0, 0, 5), part(0, 0, 1, 7), part(0, 0, 2, 0)] {
        assert_eq!(check(&shown, &TagAnswer { mood_parts: vec![bad], ..answer(Vec::new()) }, LABEL_MAX), Err(Fault::BadOffsets));
    }
    for vad in [WireVad { valence: -1.5, ..mood }, WireVad { arousal: -0.1, ..mood }, WireVad { dominance: f32::INFINITY, ..mood }] {
        assert_eq!(check(&shown, &TagAnswer { vad: Some(vad), ..answer(Vec::new()) }, LABEL_MAX), Err(Fault::MoodOutOfRange));
        assert_eq!(check(&shown, &TagAnswer { mood_parts: vec![WireMoodPart { vad, ..part(0, 0, 0, 5) }], ..answer(Vec::new()) }, LABEL_MAX), Err(Fault::MoodOutOfRange));
    }
}

/// Old `tagging/output.rs`, FIX 10167: a link names a span of the answer and is the only link its span carries;
/// a link in the turn points back; a link out of the turn names a turn and a message the input sent, an earlier
/// one or a later one of a second reading.
#[test]
fn a_span_carries_one_link_and_a_link_out_of_the_turn_names_talk_the_input_sent() {
    let shown = shown(&["she met him there"]);
    let spans = || vec![span(0, 0, 3), span(0, 8, 11), span(0, 12, 17)];
    let out = |span, turn: &str, message: &str| WireContextLink { span, turn: to_hex(&key(turn).key), message: to_hex(&key(message).key), start: 0, end: 5, confidence: 0.5 };
    let linked = TagAnswer {
        links: vec![Link { span: 1, antecedent: 0, confidence: None }],
        context_links: vec![out(0, "before", "before/0"), out(2, "after", "after/0")],
        ..answer(spans())
    };
    assert_eq!(check(&shown, &linked, LABEL_MAX), Ok(()));
    let (mentions, _, _, context_links, _) = kept(&shown, &linked, None);
    assert_eq!(mentions[1].antecedent.as_ref().map(|a| a.mention), Some(0));
    assert_eq!(context_links.iter().map(|link| (link.mention, link.turn.clone(), link.message)).collect::<Vec<_>>(), vec![(0, key("before"), 0), (2, key("after"), 0)]);
    let with = |change: fn(&mut TagAnswer)| {
        let mut answer = answer(spans());
        change(&mut answer);
        check(&shown, &answer, LABEL_MAX)
    };
    assert_eq!(with(|a| a.links = vec![Link { span: 1, antecedent: 1, confidence: None }]), Err(Fault::BadLink), "a link points back");
    assert_eq!(with(|a| a.links = vec![Link { span: 3, antecedent: 0, confidence: None }]), Err(Fault::BadLink), "a link names a span of the answer");
    assert_eq!(with(|a| a.links = vec![Link { span: 1, antecedent: 0, confidence: Some(2.0) }]), Err(Fault::BadConfidence));
    assert_eq!(
        with(|a| {
            a.links = vec![Link { span: 1, antecedent: 0, confidence: None }];
            a.speaker_links = vec![WireSpeakerLink { span: 1, target: WireTarget::Speaker, confidence: 0.5 }];
        }),
        Err(Fault::BadLink),
        "a span carries at most one link of the three kinds"
    );
    let unknown = TagAnswer { context_links: vec![out(0, "nowhere", "before/0")], ..answer(spans()) };
    assert_eq!(check(&shown, &unknown, LABEL_MAX), Err(Fault::UnknownContext));
    let past = TagAnswer { context_links: vec![WireContextLink { end: 99, ..out(0, "before", "before/0") }], ..answer(spans()) };
    assert_eq!(check(&shown, &past, LABEL_MAX), Err(Fault::BadOffsets));
}

/// Old `tagging/output.rs`: a relation joins two different spans of the answer under a label within the bound;
/// any number of relations holds, and two may join the same spans.
#[test]
fn a_relation_joins_two_different_spans_of_the_answer() {
    let shown = shown(&["she met him there"]);
    let relation = |head, tail, label: &str, confidence| WireRelation { head, tail, label: label.into(), confidence };
    let with = |relations| check(&shown, &TagAnswer { relations: Some(relations), ..answer(vec![span(0, 0, 3), span(0, 8, 11)]) }, LABEL_MAX);
    assert_eq!(with(vec![relation(0, 1, "met", 0.5), relation(0, 1, "met", 0.5), relation(1, 0, "knows", 1.0)]), Ok(()));
    assert_eq!(with(Vec::new()), Ok(()), "read, and none found");
    for bad in [relation(0, 0, "met", 0.5), relation(0, 2, "met", 0.5), relation(2, 0, "met", 0.5), relation(0, 1, "", 0.5), relation(0, 1, &"l".repeat(65), 0.5), relation(0, 1, "met", -0.1)] {
        assert_eq!(with(vec![bad]), Err(Fault::BadRelation));
    }
}

/// Old `tagging/input.rs`: the earlier talk and the later turns enter the input's hash; the hash of the turn's
/// own text does not move with them; a turn with no text owes nothing.
#[test]
fn the_inputs_hash_follows_what_the_tagger_is_shown_and_the_text_hash_only_the_turn() {
    let alone = Shown::of(seen("turn", &["the words"]), Vec::new(), Vec::new()).expect("text");
    assert_eq!(alone.hash, alone.text_hash, "a turn read alone: one hash");
    let with_before = Shown::of(seen("turn", &["the words"]), vec![seen("before", &["earlier talk"])], Vec::new()).expect("text");
    let with_both = shown(&["the words"]);
    assert_eq!((with_before.text_hash, with_both.text_hash), (alone.text_hash, alone.text_hash));
    assert!(with_before.hash != alone.hash && with_both.hash != with_before.hash, "the window and the later turns enter the hash");
    let edited = Shown::of(seen("turn", &["the word"]), Vec::new(), Vec::new()).expect("text");
    assert_ne!(edited.text_hash, alone.text_hash);
    assert!(Shown::of(seen("turn", &[]), vec![seen("before", &["earlier talk"])], Vec::new()).is_none(), "a turn with no text owes nothing");
    // The request as a tagger is sent it (the file TAG-SLOT.md): later turns are left out when there are none.
    let id = |name: &str| to_hex(&key(name).key);
    let sent = format!(r#"{{"turn":"{}","messages":[{{"id":"{}","text":"the words"}}],"context":[{{"turn":"{}","messages":[{{"id":"{}","text":"earlier talk"}}],"speaker":"A"}}],"speaker":"A"}}"#, id("turn"), id("turn/0"), id("before"), id("before/0"));
    assert_eq!(serde_json::to_string(&with_before.request).expect("plain data"), sent);
    assert_eq!(with_both.sources().len(), 6, "the turn, the talk it was shown, and every message of them");
}

/// Old `tagging/held.rs`: tags an import sent in its own order of messages land only when they read all of the
/// turn's text; the order rule is asked where the spans were made, the other rules where they now stand.
#[test]
fn held_tags_sent_in_another_order_are_moved_onto_the_turns_messages_or_refused_as_unread() {
    let shown = shown(&["first words", "second"]);
    let id = |n: usize| to_hex(&key(&format!("turn/{n}")).key);
    // Sent second message first: the spans index that order, and are in order there.
    let sent = vec![(id(1), "second"), (id(0), "first words")];
    let tags = answer(vec![span(0, 0, 6), span(1, 0, 5), span(1, 6, 11)]);
    assert_eq!(check_span_order(&tags), Ok(()));
    let moved = onto_shown(&shown, &sent, &tags).expect("every message was sent as the turn shows it");
    assert_eq!(moved.spans.iter().map(|s| (s.message, s.start, s.end)).collect::<Vec<_>>(), vec![(1, 0, 6), (0, 0, 5), (0, 6, 11)]);
    assert_eq!(check_moved(&shown, &moved, LABEL_MAX), Ok(()), "moved spans are not asked the order rule again");
    assert_eq!(check(&shown, &moved, LABEL_MAX), Err(Fault::SpanOrder), "which they would break where they now stand");
    // The turn shows a message that was not sent with the tags.
    assert_eq!(onto_shown(&shown, &sent[..1], &tags), Err(Unread::UnsentMessage));
    // A span names a sent message the turn does not show as it was sent.
    let other_text = vec![(id(1), "second, before an edit"), (id(0), "first words")];
    assert_eq!(onto_shown(&shown, &other_text, &tags), Err(Unread::UnshownMessage));
    // A span past the list sent stays past the turn's text: an unknown message at the check.
    let past = onto_shown(&shown, &sent, &answer(vec![span(2, 0, 3)])).expect("moved");
    assert_eq!(check_moved(&shown, &past, LABEL_MAX), Err(Fault::UnknownMessage));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 5bfc78a6489e3ba721ea6e3b2e701733d8f458ce8570e9fbe53e9fb98f7cd87a");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
