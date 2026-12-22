//! Doors of the spine on the bench of `spine_tests`: the floor: cuts, stops, holds and who can hear.

use super::*;

#[test]
fn a_stop_the_player_never_acknowledges_settles_on_the_count_it_reported_before_when_the_call_ends() {
    // FIX 4899 of the old speech driver: a count reported BEFORE the stop stands when no acknowledgement follows;
    // the end of the call settles it. (With no count at all nothing is recorded as said: the test of reading
    // line 9, above.)
    let mut call = Call::answering(Script::default());
    call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    call.part(2_000, speaking(""));
    call.part(2_700, speaking(""));
    let (parts, word) = call.part(3_000, PartIn::HangUp);
    assert_eq!((parts, word), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete), turn(FIRST, TurnEnd::Incomplete)]);
}

#[test]
fn speech_held_for_the_sustained_hold_takes_the_floor_with_no_clear_word() {
    let mut call = Call::answering(Script::default());
    assert_eq!(call.part(2_000, speaking("")), (Vec::new(), None));
    assert_eq!(call.part(2_599, speaking("")), (Vec::new(), None), "one millisecond short of voice.cut.sustained");
    assert_eq!(call.part(2_600, speaking("")).0, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
    assert_eq!(call.part(2_900, speaking("")), (Vec::new(), None), "one cut for one run of speech");
}

#[test]
fn someone_who_enters_during_a_reply_stops_it_and_the_receipt_ends_in_the_roster_word() {
    let guest = [Audience::Contact(id("guest"))];
    let mut call = Call::answering(Script::default());
    let (parts, word) = call.part_heard_by(2_000, PartIn::Roster, &guest).unwrap();
    assert_eq!(parts, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_ROSTER_CHANGED }]);
    assert_eq!(word, Some(receipt_words::CUT_ROSTER_CHANGED));
    // The next reply is made for the new audience: what was said to the old one is not carried into it.
    call.script.made.borrow_mut().clear();
    call.part_heard_by(3_000, utterance(500), &guest).unwrap();
    let made = call.made();
    assert!(made.contains(&Made::Reply { messages: vec![(Role::User, "what is the plan".into())] }), "{made:?}");
    // The same roster again changes nothing; the guest leaving is a change too.
    assert_eq!(call.part_heard_by(3_100, PartIn::Roster, &guest).unwrap(), (Vec::new(), None));
    // (A stop retires its reply's number, so the reply after the cut of reply 1 is reply 3.)
    assert_eq!(call.part(3_200, PartIn::Roster).0, [PartOut::StopPlaying { epoch: 3, word: receipt_words::CUT_ROSTER_CHANGED }]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]
}
