//! Doors of the spine on the bench of `spine_tests`: hearing a person, making a reply (recall, the hub, the verdict on each sentence) and speaking it.

use super::*;

#[test]
fn one_spoken_question_is_heard_once_answered_once_and_spoken_clause_by_clause_in_order() {
    let mut call = Call::started(Script::default());
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    let (parts, word) = call.part(1_000, utterance(500));
    let sounds: Vec<(u64, usize)> = parts.iter().filter_map(|p| if let PartOut::Sound { epoch: 1, sound } = p { Some((sound.clause, sound.pcm.len())) } else { None }).collect();
    assert_eq!(parts.first(), Some(&PartOut::Heard { text: "what is the plan".into() }));
    assert_eq!(sounds, [(0, FIRST.len() * SAMPLES_A_BYTE * 2), (1, SECOND.len() * SAMPLES_A_BYTE * 2)], "one stretch of sound a clause, in order");
    assert_eq!(parts.last(), Some(&PartOut::ReplyRendered { epoch: 1 }));
    assert_eq!(word, None, "a part that cut nothing ends in no word");
    assert_eq!(
        call.made(),
        [
            Made::Hear { wav_bytes: 44 + RATE as usize },
            Made::Reply { messages: vec![(Role::User, "what is the plan".into())] },
            Made::Speak { text: FIRST.into(), voice: None },
            Made::Speak { text: SECOND.into(), voice: None },
        ]
    );
}

#[test]
fn a_verdict_that_does_not_deliver_cuts_the_reply_at_its_sentence_and_nothing_of_that_sentence_or_after_it_reaches_a_speech_call() {
    // The second sentence is stopped: both were judged when the reply was made, before any state was answered, and
    // only the first is spoken and handed out.
    let mut call = Call::started(Script { stops: Some("second"), ..Script::default() });
    let (parts, word) = call.part(1_000, utterance(500));
    assert!(matches!(parts[1], PartOut::Sound { epoch: 1, .. }) && parts.len() == 3, "{parts:?}");
    assert_eq!(parts[2], PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }, "no sound of the stopped sentence is handed out");
    assert_eq!(word, Some(receipt_words::CUT_BY_VERDICT));
    let made = call.made();
    assert_eq!(
        made[2..],
        [Made::Judge { text: FIRST.into() }, Made::Judge { text: SECOND.into() }, Made::Speak { text: FIRST.into(), voice: None }, turn("what is the plan", TurnEnd::Complete)],
        "every sentence is judged before anything of the reply is spoken; the person's turn is kept"
    );
    // What the person heard of it waits for the player's count, as after any stop of a reply that gave out sound.
    call.script.made.borrow_mut().clear();
    call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    assert_eq!(call.made(), [turn(FIRST, TurnEnd::Incomplete)], "the agent's turn holds the sentence that was played, and no word of the stopped one");
    // The first sentence is stopped: nothing is spoken, and the next reply's model is told so.
    let mut call = Call::started(Script { stops: Some("first"), ..Script::default() });
    let (parts, _) = call.part(1_000, utterance(500));
    assert_eq!(parts[1..], [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }], "no sound of the stopped reply is handed out");
    assert_eq!(call.made()[2..], [Made::Judge { text: FIRST.into() }, turn("what is the plan", TurnEnd::Complete)], "the agent said nothing");
    call.script.stops = Some("no such word");
    call.script.made.borrow_mut().clear();
    call.part(2_000, PartIn::Sound { pcm: vec![0; 16_000], stopped: true });
    let made = call.made();
    let Made::Reply { messages } = &made[1] else { panic!("{made:?}") };
    assert_eq!(messages[0], (Role::System, "What the person heard of the answer above: nothing; none of it was spoken.".to_string()));
}

#[test]
fn a_reply_is_made_from_what_recall_found_for_the_roster_of_that_moment_and_then_the_transcript() {
    let guest = [Audience::Contact(id("guest"))];
    let mut call = Call::new(Script { recall: Some((Mark::Full, "- the plan is to leave at nine")), ..Script::default() });
    call.settings.insert(keys::RECALL_DEADLINE, Value::Int(80));
    call.part_heard_by(0, start(), &guest).unwrap();
    call.part_heard_by(1_000, utterance(500), &guest).unwrap();
    let made = call.made();
    // Recall is asked at the call's place, with the roster as its audience: its view narrows to what each
    // listener may read. The numbers are the Settings' (`voice.recall.deadline`, `voice.early_recall.rows`).
    assert_eq!(made[1], Made::Recall { question: "what is the plan".into(), rows: Some(32), deadline_ms: Some(80), effort: Some("call".into()), heard_by: guest.to_vec(), at_the_calls_place: true }, "{made:?}");
    assert_eq!(made[2], Made::Reply { messages: vec![(Role::User, "- the plan is to leave at nine".into()), (Role::User, "what is the plan".into())] });
    // A reply that found nothing, or was skipped, adds nothing to the reply's request.
    let mut none = Call::started(Script { recall: Some((Mark::Abstained, "nothing of note")), ..Script::default() });
    none.part(1_000, utterance(500));
    assert!(none.made().contains(&Made::Reply { messages: vec![(Role::User, "what is the plan".into())] }), "{:?}", none.made());
}

#[test]
fn an_utterance_longer_than_voice_utterance_max_seconds_is_heard_as_several_calls_and_answered_once() {
    let mut call = Call::started(Script { heard: vec!["one", "two", "three"], ..Script::default() });
    call.settings.insert(keys::UTTERANCE_MAX_SECONDS, Value::Int(1));
    let (parts, _) = call.part(3_000, utterance(2_500));
    assert_eq!(parts[0], PartOut::Heard { text: "one two three".into() });
    let made = call.made();
    assert_eq!(made[..3], [Made::Hear { wav_bytes: 44 + 32_000 }, Made::Hear { wav_bytes: 44 + 32_000 }, Made::Hear { wav_bytes: 44 + 16_000 }]);
    assert_eq!(made.iter().filter(|m| matches!(m, Made::Reply { .. })).count(), 1);
}

// Reading line 2: an act that waits on an inner act is kept by the Gate with its whole input until the yes; the
// input of a part is the person's sound and the call's state. So no act of this body waits.
#[test]
fn a_part_of_a_call_and_a_say_whose_inner_call_is_held_end_refused_and_never_wait_and_the_same_part_sent_again_is_done() {
    let mut call = Call::started(Script { speech_held: true, ..Script::default() });
    let sequence_before = call.rows.borrow().0.values().next().unwrap().version();
    let refusal = call.part_heard_by(1_000, utterance(500), &[]).unwrap_err();
    assert_eq!(refusal.word, words::INNER_ACT_HELD);
    assert!(refusal.why.contains("model.speak") && refusal.why.contains("send it again"), "{refusal}");
    assert_eq!(call.rows.borrow().0.values().next().unwrap().version(), sequence_before, "the refused part moved nothing");
    // The ask is answered: the same part with the same state is done.
    call.script.speech_held = false;
    let (parts, _) = call.part(1_000, utterance(500));
    assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 1 })), "{parts:?}");
    let held = Call::new(Script { speech_held: true, ..Script::default() });
    let refusal = held.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: None }).unwrap(), &[]).unwrap_err();
    assert_eq!(refusal.word, words::INNER_ACT_HELD);
}

// Reading line 5: the egress check judges each ORIGINAL clause whole, before it is cut into the pieces speech
// takes. The old spine judged the pieces, and a pattern that lay across a cut was never seen.
#[test]
fn a_pattern_that_lies_across_the_cut_of_a_long_clause_stops_the_reply_and_no_piece_of_it_is_spoken() {
    let mut call = Call::started(Script { stops: Some("first sentence"), ..Script::default() });
    // Ten bytes a piece: the first clause is cut inside the pattern ("The first " and "sentence ").
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(10));
    assert!(crate::speakable::pieces(FIRST, 10).iter().all(|piece| !piece.contains("first sentence")), "no piece holds the pattern");
    let (parts, word) = call.part(1_000, utterance(500));
    assert_eq!(parts, [PartOut::Heard { text: "what is the plan".into() }, PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }]);
    assert_eq!(word, Some(receipt_words::CUT_BY_VERDICT));
    let made = call.made();
    assert!(made.contains(&Made::Judge { text: FIRST.into() }), "the clause was judged whole: {made:?}");
    assert!(made.iter().all(|made| !matches!(made, Made::Speak { .. })), "nothing of the stopped reply was spoken: {made:?}");
}

// The hub's names page, part 0a (a caller held first), and the rule of the landing that made a cover name its
// rows: each kind of call of the hub this body makes names the fill turn of the act's place, and no other call
// names a row.
#[test]
fn every_call_of_the_hub_names_the_fill_turn_of_the_acts_place_and_no_other_nested_call_names_a_row() {
    let mut call = Call::started(Script { stops: Some("no such word"), recall: Some((Mark::Full, "found")), ..Script::default() });
    call.part(1_000, utterance(500));
    call.part(1_900, PartIn::Played { epoch: 1, samples: u64::MAX });
    call.part(2_000, PartIn::Drained { epoch: 1 });
    let fill_turn = RowKey::new(Name::new("model.fill"), postcard::to_allocvec(&Place::whole_world(id("home"))).unwrap());
    let named = call.script.named.borrow().clone();
    for hub in [names::MODEL_TRANSCRIBE_UNKEPT, names::MODEL_GENERATE_UNKEPT, names::MODEL_SPEAK_UNKEPT] {
        let binds: Vec<_> = named.iter().filter(|(verb, _)| verb == &hub).map(|(_, binds)| binds.clone()).collect();
        assert!(!binds.is_empty() && binds.iter().all(|binds| binds == &[fill_turn.clone()]), "{hub}: {binds:?}");
    }
    let others: BTreeSet<Name> = named.iter().filter(|(verb, binds)| !names::HUB_CALLS.contains(verb) && binds.is_empty()).map(|(verb, _)| verb.clone()).collect();
    assert_eq!(others, [names::EGRESS_JUDGE, names::RECALL_ASK, names::TALK_TURN_POST].into_iter().collect(), "{named:?}");
    assert!(named.iter().all(|(verb, binds)| names::HUB_CALLS.contains(verb) || binds.is_empty()));
}

// Reading line 24: a reply whose model call ended CANCELLED is not spoken (a reply cut short by its length is:
// the test of FIX 7808 above).
#[test]
fn a_reply_whose_model_call_was_cancelled_is_not_spoken_and_the_part_is_refused() {
    let mut call = Call::started(Script { finish: Finish::Cancelled, ..Script::default() });
    let refusal = call.part_heard_by(1_000, utterance(500), &[]).unwrap_err();
    assert!(refusal.word == words::CALL_REFUSED && refusal.why.contains("cancelled"), "{refusal}");
    assert!(call.made().iter().all(|made| !matches!(made, Made::Speak { .. } | Made::Judge { .. })), "{:?}", call.made());
}

// Reading lines 19, 22 and 28, as the mends of lines 3 and 4 left them: a clause whose speech call is refused
// stays the next clause and nothing rendered before it is lost; a final that meets a reply still live is kept and
// answered by the next ended sound.
#[test]
fn a_clause_whose_speech_is_refused_stays_next_and_a_final_that_meets_a_live_reply_is_kept_for_the_next_ended_sound() {
    let mut call = Call::new(Script::default());
    call.asks_for_more = false;
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, start());
    let (parts, _) = call.part(1_000, utterance(500));
    assert!(matches!(parts.last(), Some(PartOut::Sound { sound, .. }) if sound.clause == 0), "{parts:?}");
    call.script.refuses = Some(names::MODEL_SPEAK_UNKEPT);
    assert_eq!(call.part_heard_by(1_100, PartIn::More { epoch: 1 }, &[]).unwrap_err().word, words::CALL_REFUSED);
    call.script.refuses = None;
    let (parts, _) = call.part(1_200, PartIn::More { epoch: 1 });
    assert!(matches!(&parts[..], [PartOut::Sound { sound, .. }, PartOut::ReplyRendered { epoch: 1 }] if sound.clause == 1 && sound.pcm.len() == SECOND.len() * SAMPLES_A_BYTE * 2), "the same clause, once speech serves again: {parts:?}");
    // Fifty milliseconds of speech with words, under the cut hold, while the reply plays: told, not answered.
    let mut call = Call::answering(Script { heard: vec!["what is the plan", "and then what"], ..Script::default() });
    assert_eq!(call.part(2_000, utterance(50)).0, [PartOut::Heard { text: "and then what".into() }]);
    assert_eq!(call.made(), [Made::Hear { wav_bytes: 44 + RATE as usize / 10 }], "no reply replaces the one that plays");
    call.part(3_000, PartIn::Drained { epoch: 1 });
    call.script.made.borrow_mut().clear();
    let (parts, _) = call.part(3_100, PartIn::Sound { pcm: Vec::new(), stopped: true });
    assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 2 })), "{parts:?}");
    assert!(call.made().contains(&Made::Reply { messages: vec![(Role::User, "and then what".into())] }), "the kept words are answered: {:?}", call.made());
}
