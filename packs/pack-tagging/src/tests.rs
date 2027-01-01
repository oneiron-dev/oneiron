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
fn the_pack_requests_no_risky_setting() {
    let decl = declaration();
    core_pack::validate(&decl).expect("the tag pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert!(decl.keys.iter().all(|key| key.clone().risky() != *key), "no key of this pack stands before one of the four losses");
}

#[test]
fn tag_body_unknown_hook_returns_no_such_entry() {
    use core_pack_api::base::register::Name;
    use core_pack_api::{HookPoint, Phase};
    use proofs_host::models::{Rows, call_of_a_person};

    let cx = call_of_a_person(core_vault::log::log_place(), 1, Default::default());
    let point = HookPoint {
        verb: crate::verbs::TURN,
        phase: Phase::Before,
        args: Vec::new(),
        result: None,
    };
    let hook = Name::new("tag.unknown");
    let refusal = body().hook(&hook, &cx, &Rows::default(), &point).unwrap_err();
    assert_eq!(refusal.word, crate::words::NO_SUCH_ENTRY);
    assert_eq!(refusal.why, "the tagging pack declares no hook tag.unknown");
}

const WORD: &str = "[azéß]{1,11}";

proptest! {
    #[test]
    fn valid_spans_survive_verbatim(words in proptest::collection::vec(WORD, 1..40)) {
        let text = words.join(" ");
        let mut start = 0;
        let spans: Vec<_> = words.iter().map(|word| {
            let end = start + word.len();
            let word = span(0, start, end);
            start = end + 1;
            word
        }).collect();
        let shown = shown(&[&text]);
        let answer = answer(spans.clone());
        prop_assert_eq!(check(&shown, &answer, LABEL_MAX), Ok(()));
        let (mentions, relations, mood, ..) = kept(&shown, &answer, None);
        prop_assert_eq!(mentions.iter().map(|m| (m.start as usize, m.end as usize)).collect::<Vec<_>>(), spans.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>());
        prop_assert!(relations.is_none() && mood.whole.is_none() && mood.parts.is_empty(), "a model with no relation head and no mood head gives none");
    }

    #[test]
    fn a_span_that_ends_inside_a_character_is_refused(before in 0usize..6) {
        let text = format!("{}é after", "a".repeat(before));
        let shown = shown(&[&text]);
        prop_assert_eq!(check(&shown, &answer(vec![span(0, 0, before + 1)]), LABEL_MAX), Err(Fault::BadOffsets));
        prop_assert_eq!(check(&shown, &answer(vec![span(0, 0, before + 2)]), LABEL_MAX), Ok(()));
    }

    #[test]
    fn the_window_is_bounded_in_turns_and_characters_and_only_its_oldest_turn_is_cut(
        texts in proptest::collection::vec(proptest::collection::vec(WORD, 0..4), 0..10),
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
        let eligible: Vec<_> = earlier.iter().take_while(|t| t.named <= 8)
            .filter(|t| !t.messages.is_empty()).take(tokens).collect();
        let text = |t: &TurnSeen| t.messages.iter().map(|m| m.text.as_str()).collect::<String>();
        let available: String = eligible.iter().rev().map(|t| text(t)).collect();
        let kept: String = window.iter().map(text).collect();
        let limit = tokens * WINDOW_CHARS_PER_TOKEN;
        prop_assert_eq!(kept.chars().count(), available.chars().count().min(limit));
        prop_assert!(available.ends_with(&kept));
        prop_assert!(window.len() <= eligible.len());
        for (index, actual) in window.iter().rev().enumerate() {
            let expected = eligible[index];
            prop_assert_eq!(&actual.key, &expected.key);
            if index + 1 < window.len() {
                prop_assert_eq!(&actual.messages, &expected.messages);
            } else {
                prop_assert!(text(expected).ends_with(&text(actual)));
            }
        }
    }
}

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
    for bad in [part(1, 0, 0, 5), part(0, 0, 1, 7), part(0, 0, 2, 0)] {
        assert_eq!(check(&shown, &TagAnswer { mood_parts: vec![bad], ..answer(Vec::new()) }, LABEL_MAX), Err(Fault::BadOffsets));
    }
    for vad in [WireVad { valence: -1.5, ..mood }, WireVad { arousal: -0.1, ..mood }, WireVad { dominance: f32::INFINITY, ..mood }] {
        assert_eq!(check(&shown, &TagAnswer { vad: Some(vad), ..answer(Vec::new()) }, LABEL_MAX), Err(Fault::MoodOutOfRange));
        assert_eq!(check(&shown, &TagAnswer { mood_parts: vec![WireMoodPart { vad, ..part(0, 0, 0, 5) }], ..answer(Vec::new()) }, LABEL_MAX), Err(Fault::MoodOutOfRange));
    }
}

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
    // TAG-SLOT.md omits empty following turns on the wire.
    let id = |name: &str| to_hex(&key(name).key);
    let sent = format!(r#"{{"turn":"{}","messages":[{{"id":"{}","text":"the words"}}],"context":[{{"turn":"{}","messages":[{{"id":"{}","text":"earlier talk"}}],"speaker":"A"}}],"speaker":"A"}}"#, id("turn"), id("turn/0"), id("before"), id("before/0"));
    assert_eq!(serde_json::to_string(&with_before.request).expect("plain data"), sent);
    assert_eq!(with_both.sources().len(), 6, "the turn, the talk it was shown, and every message of them");
}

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
    assert_eq!(onto_shown(&shown, &sent[..1], &tags), Err(Unread::UnsentMessage));
    let other_text = vec![(id(1), "second, before an edit"), (id(0), "first words")];
    assert_eq!(onto_shown(&shown, &other_text, &tags), Err(Unread::UnshownMessage));
    let past = onto_shown(&shown, &sent, &answer(vec![span(2, 0, 3)])).expect("moved");
    assert_eq!(check_moved(&shown, &past, LABEL_MAX), Err(Fault::UnknownMessage));
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.5.0 6aa376580e84a602076f664b2e4465a182ffd84e393d442e88fd65fc83f6469d");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
