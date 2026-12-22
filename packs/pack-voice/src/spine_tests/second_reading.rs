//! Doors of the second reading of the spine, on the bench of `spine_tests`.

use super::*;
use crate::clauses::{Cadence, ClauseCutter, DEFAULT_MIN_WORDS, DEFAULT_PUNCTUATION};

/// The texts the script was asked to speak, in order.
fn spoken(call: &Call) -> Vec<String> {
    call.made().into_iter().filter_map(|made| if let Made::Speak { text, .. } = made { Some(text) } else { None }).collect()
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
