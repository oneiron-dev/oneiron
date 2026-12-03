//! Doors of the second reading of the spine, on the bench of `spine_tests`.

use super::*;
use crate::clauses::{Cadence, ClauseCutter, DEFAULT_MIN_WORDS, DEFAULT_PUNCTUATION};

/// The texts the script was asked to speak, in order.
fn spoken(call: &Call) -> Vec<String> {
    call.made().into_iter().filter_map(|made| if let Made::Speak { text, .. } = made { Some(text) } else { None }).collect()
}

// What is judged is the SENTENCE, whole, before anything of it is cut for speech (old
// `voice_cascade/session.rs`, `complete_sentence`). The cadence ends a clause at a comma and at white space after
// six words: a pattern across such a cut is in no clause, and it is in its sentence.
#[test]
fn a_pattern_across_a_six_word_cut_or_across_a_comma_is_judged_in_its_whole_sentence_and_is_not_spoken_and_the_clauses_before_that_sentence_are() {
    for (reply, pattern, before, sentence) in [
        ("Yes, here it is. Your card number is 4111 1111 1111 1111. Keep it safe.", "4111 1111 1111 1111", vec!["Yes,", " here it is."], " Your card number is 4111 1111 1111 1111."),
        ("It is fine. Tell nobody about the red door, at night. Sleep well.", "red door, at night", vec!["It is fine."], " Tell nobody about the red door, at night."),
        // A reply that ends without a sentence end is judged whole at its end.
        ("Well then your code is alpha bravo charlie delta", "alpha bravo", vec![], "Well then your code is alpha bravo charlie delta"),
    ] {
        let mut cutter = ClauseCutter::new(Cadence::new(DEFAULT_PUNCTUATION, DEFAULT_MIN_WORDS).unwrap());
        let mut clauses = cutter.text(reply);
        clauses.extend(cutter.done());
        assert!(clauses.iter().all(|clause| !clause.contains(pattern)), "the cadence cuts inside the pattern: {clauses:?}");
        let mut call = Call::started(Script { reply, stops: Some(pattern), ..Script::default() });
        let (parts, word) = call.part(1_000, utterance(500));
        assert_eq!(spoken(&call), before, "the clauses before the sentence are spoken, and nothing of it or after it");
        assert_eq!(parts.len(), before.len() + 2, "{parts:?}");
        assert!(parts[1..=before.len()].iter().all(|part| matches!(part, PartOut::Sound { epoch: 1, .. })), "{parts:?}");
        assert_eq!(parts.last(), Some(&PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }));
        assert_eq!(word, Some(receipt_words::CUT_BY_VERDICT));
        let judged: Vec<String> = call.made().into_iter().filter_map(|made| if let Made::Judge { text } = made { Some(text) } else { None }).collect();
        assert_eq!(judged.last().map(String::as_str), Some(sentence), "the sentence was judged whole, and nothing after it was asked about");
        assert_eq!(judged.concat().trim_start(), &reply[..reply.find(sentence).unwrap() + sentence.len()], "every sentence up to it was judged once, whole");
    }
}

// With keeping off the kept answer of the hub's speech call would hold the clip of a text said aloud, as it would
// hold a reply's: one rule for both doors, and the same refusal.
#[test]
fn with_keeping_off_voice_say_is_refused_with_the_word_and_the_reason_of_a_call_and_makes_no_nested_call() {
    let mut call = Call::new(Script { voice: Some("provider-voice-0001"), ..Script::default() });
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    let say = |call: &Call| call.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: Some(VoiceWanted { label: "narrator".into(), provider: Name::new("provider") }) }).unwrap(), &[]);
    let refusal = say(&call).unwrap_err();
    assert_eq!(refusal.word, words::KEEPING_OFF_NOT_SERVED);
    assert!(["voice.transcripts.keep", "no inner call", "on to let it through"].iter().all(|said| refusal.why.contains(said)), "{refusal}");
    assert_eq!(call.made(), [], "no voice was asked for and no speech call was made");
    let of_a_call = call.part_heard_by(0, start(), &[]).unwrap_err();
    assert_eq!((&of_a_call.word, &of_a_call.why), (&refusal.word, &refusal.why), "one rule for both doors");
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(true));
    assert!(say(&call).is_ok(), "with keeping on the text is said");
}

// A caller that crashes or never hangs up leaves its call's row. The row is live for a ceiling of the code after
// its last part; `voice.sessions` lists the caller's own calls whose row is live, and a start of that person
// deletes the rest.
#[test]
fn voice_sessions_lists_the_callers_own_calls_whose_row_is_live_and_a_row_older_than_the_ceiling_is_not_listed_and_is_deleted_at_the_next_start_of_that_person() {
    use crate::forms::{CALL_ROW_LIVE_MS, CallLive, SessionsLive};
    let live = |call: &Call| postcard::from_bytes::<SessionsLive>(&call.body_call(&verbs::SESSIONS, Vec::new(), &[]).unwrap().output).unwrap().calls;
    let mut call = Call::new(Script::default());
    assert_eq!(live(&call), [], "no call was started");
    call.part(0, start());
    assert_eq!(live(&call), [CallLive { place: call.place, started: Moment(1_000) }], "a started call is listed, with its place and its start");
    // A part keeps it live; then its caller is gone, with no end.
    call.now += CALL_ROW_LIVE_MS;
    call.part(10, PartIn::Roster);
    call.now += CALL_ROW_LIVE_MS;
    assert_eq!(live(&call).len(), 1, "live to the ceiling after its last part");
    call.now += 1;
    assert_eq!(live(&call), [], "past the ceiling the call is not listed");
    assert_eq!(call.rows.borrow().0.len(), 1, "its row still stands");
    // Another person's start leaves it; the next start of that person deletes it, and a state of it finds no call.
    let (gone, owner) = (call.state.take(), call.actor);
    call.actor = Holder::person(id("someone else"));
    call.part(0, start());
    assert_eq!(call.rows.borrow().0.len(), 2);
    (call.actor, call.state) = (owner, None);
    call.part(0, start());
    let rows = call.rows.borrow().0.len();
    assert_eq!(rows, 2, "the stale row went with the start, and the new call has its own");
    assert_eq!(live(&call), [CallLive { place: call.place, started: Moment(call.now) }], "a caller lists their own live call, and not the other person's");
    call.actor = Holder::person(id("a third person"));
    assert_eq!(live(&call), [], "nobody lists another person's call");
    call.actor = owner;
    call.state = gone;
    assert_eq!(call.part_heard_by(20, PartIn::Roster, &[]).unwrap_err().word, words::CALL_ENDED);
    // An ended call is not listed.
    call.state = None;
    let mut ended = Call::started(Script::default());
    ended.part(10, PartIn::HangUp);
    assert_eq!(live(&ended), []);
}

// The Gate ends a held inner act with an outer act that ends REFUSED (the door through the Gate under `tests/`).
// A part that told a stop is ANSWERED, so it ends DONE, and the held inner act of an act that ends done would
// stand, with its input, at an ask it is resumed for nobody. So a part that told a stop asks no nested call that
// can be held after it: the reply is left for the part sent next, which tells no stop, and a hold there ends it
// refused, so that the Gate ends the held act with it.
#[test]
fn a_part_that_told_a_stop_asks_no_nested_call_that_can_be_held_after_it_and_a_hold_in_the_part_sent_next_ends_that_part_refused() {
    let mut call = Call::answering(Script::default());
    call.script.speech_held = true;
    let (parts, word) = call.part_heard_by(2_000, utterance(700), &[]).expect("the stop is answered: the act ends done");
    let [PartOut::StopPlaying { epoch: 1, .. }, PartOut::Heard { .. }, PartOut::NotDone { word: not_done, why }] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((not_done, word), (&words::LEFT_FOR_THE_NEXT_PART, Some(receipt_words::CUT_BY_SPEAKER)));
    assert!(why.contains("reply"), "{why}");
    let made = call.made();
    let after_the_stop = &made[made.iter().position(|made| matches!(made, Made::Hear { .. })).expect("the sound was heard before the stop") + 1..];
    assert!(after_the_stop.iter().all(|made| matches!(made, Made::Turn { .. })), "no nested call but a turn's post after the stop: {made:?}");
    let refusal = call.part_heard_by(2_050, PartIn::Sound { pcm: Vec::new(), stopped: true }, &[]).unwrap_err();
    assert_eq!(refusal.word, words::INNER_ACT_HELD, "the part sent next told no stop, and a hold ends it refused");
    assert!(matches!(call.made().last(), Some(Made::Speak { .. })), "{:?}", call.made());
}

// An answer that is not at hand: the act ran again and finds a nested call done before, whose answer is kept
// nowhere. The refusal does not tell the caller to ask again as if that cost nothing: a part or a text sent again
// is a new act, and its nested calls are made a second time.
#[test]
fn an_answer_not_at_hand_ends_the_act_and_its_refusal_says_that_sending_again_makes_the_calls_a_second_time() {
    let call = Call::new(Script { not_at_hand: Some(names::MODEL_SPEAK_UNKEPT), ..Script::default() });
    let refusal = call.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: None }).unwrap(), &[]).unwrap_err();
    assert_eq!(refusal.word, words::ANSWER_NOT_AT_HAND);
    assert!(!refusal.why.contains("ask again") && refusal.why.contains("model.speak") && refusal.why.contains("a second time"), "{refusal}");
}
