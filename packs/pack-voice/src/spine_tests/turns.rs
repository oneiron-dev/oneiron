//! Doors of the spine on the bench of `spine_tests`: the turns of a call, as `talk` is asked to write them.

use super::*;

#[test]
fn an_answered_exchange_is_two_turns_in_the_calls_thread_and_the_agents_turn_is_written_when_its_sound_was_played() {
    let mut call = Call::answering(Script::default());
    assert_eq!(call.made(), [], "no turn is written by the act that makes the reply: a reply that fails leaves none behind");
    call.part(3_900, PartIn::Played { epoch: 1, samples: samples_of(FIRST) + samples_of(SECOND) });
    assert_eq!(call.part(4_000, PartIn::Drained { epoch: 1 }), (Vec::new(), None));
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete), turn("The first sentence is here. The second one follows it.", TurnEnd::Complete)], "both turns, in order, once the reply is over");
    // The same drain again, and a late one, write nothing twice.
    call.part(4_100, PartIn::Drained { epoch: 1 });
    assert_eq!(call.made().len(), 2);
}

// Reading line 9: what was PLAYED is what the player confirmed. The old spine wrote everything handed out down as
// said when no count had come, at a drain as at a stop.
#[test]
fn with_no_count_from_the_player_nothing_of_a_reply_is_recorded_as_said_and_a_count_short_of_the_reply_records_the_clauses_it_confirms() {
    // Drained, and the player never reported a count: the person's turn is written, none of the agent's.
    let mut call = Call::answering(Script::default());
    call.part(4_000, PartIn::Drained { epoch: 1 });
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete)]);
    // Drained with a count that covers the first clause alone: the turn holds that clause, marked incomplete.
    let mut call = Call::new(Script::default());
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, start());
    call.part(1_000, utterance(500));
    call.script.made.borrow_mut().clear();
    call.part(3_900, PartIn::Played { epoch: 1, samples: samples_of(FIRST) + 3 });
    call.part(4_000, PartIn::Drained { epoch: 1 });
    assert_eq!(call.made(), [turn("what is the plan", TurnEnd::Complete), turn(FIRST.trim(), TurnEnd::Incomplete)]);
    // A stop the player never acknowledged, with no count before it: nothing is recorded as said when the next
    // reply starts, and nothing when the call ends.
    for ends in [false, true] {
        let mut call = Call::answering(Script::default());
        call.part(2_000, speaking(""));
        assert_eq!(call.part(2_700, speaking("")).0, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
        call.part(4_000, if ends { PartIn::HangUp } else { utterance(500) });
        let turns: Vec<Made> = call.made().into_iter().filter(|made| matches!(made, Made::Turn { .. })).collect();
        assert_eq!(turns, [turn("what is the plan", TurnEnd::Complete)], "ends: {ends}");
    }
}

#[test]
fn a_reply_whose_model_call_ended_without_a_stop_keeps_every_word_as_an_incomplete_turn() {
    // FIX 7808 of the old reply builder: only a stop completes an answer.
    let mut call = Call::answering(Script { finish: Finish::Length, ..Script::default() });
    call.part(3_900, PartIn::Played { epoch: 1, samples: u64::MAX });
    call.part(4_000, PartIn::Drained { epoch: 1 });
    assert_eq!(call.made()[1..], [turn("The first sentence is here. The second one follows it.", TurnEnd::Incomplete)]);
}

#[test]
fn with_the_pack_talk_not_installed_the_reply_is_spoken_a_cut_still_stops_the_player_and_the_part_that_settles_the_turns_is_refused_and_names_them() {
    let mut call = Call::started(Script { talk: false, ..Script::default() });
    let (parts, _) = call.part(1_000, utterance(500));
    assert!(matches!(parts.last(), Some(PartOut::ReplyRendered { epoch: 1 })));
    let before = call.state.clone();
    let refusal = call.part_heard_by(2_000, PartIn::Drained { epoch: 1 }, &[]).unwrap_err();
    assert_eq!(refusal.word, words::CALL_REFUSED);
    assert!(refusal.why.contains("talk.turn.post") && refusal.why.contains("pack.not_installed"), "{refusal}");
    // The refused part changed nothing the caller holds; a cut is not stopped by a turn that cannot be written.
    call.state = before;
    call.part(2_100, speaking(""));
    assert_eq!(call.part(2_300, speaking("wait stop")).0, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
    // The turns stay owed: the next utterance, which settles them first, is refused before any reply is made.
    call.script.made.borrow_mut().clear();
    assert_eq!(call.part_heard_by(3_000, utterance(500), &[]).unwrap_err().word, words::CALL_REFUSED);
    assert_eq!(call.made(), [Made::Hear { wav_bytes: 44 + RATE as usize }], "no reply was asked for");
}

#[test]
fn the_end_of_a_call_is_told_when_its_turns_cannot_be_written_and_a_hang_up_again_writes_them_once_and_deletes_the_calls_row() {
    let mut call = Call::answering(Script { talk: false, ..Script::default() });
    let (parts, word) = call.part_heard_by(2_000, PartIn::HangUp, &[]).expect("the end is answered");
    let [PartOut::Ended, PartOut::NotDone { word: not_done, why }] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((not_done, word), (&words::CALL_REFUSED, Some(receipt_words::ENDED)));
    assert!(why.contains("talk.turn.post"), "{why}");
    assert_eq!(call.rows.borrow().0.len(), 1, "the call's row stays while its turns are owed");
    // The call HAS ended: no other part is taken.
    assert_eq!(call.part_heard_by(2_100, utterance(500), &[]).unwrap_err().word, words::CALL_ENDED);
    // The pack `talk` serves again: a HangUp again writes the turn owed, once, and the row goes.
    call.script.talk = true;
    assert_eq!(call.part(2_200, PartIn::HangUp), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    let turns: Vec<Made> = call.made().into_iter().filter(|made| matches!(made, Made::Turn { .. })).collect();
    assert_eq!(turns.first(), Some(&turn("what is the plan", TurnEnd::Complete)), "{turns:?}");
    assert!(turns.iter().enumerate().all(|(nth, one)| !turns[..nth].contains(one)), "each turn owed is written once: {turns:?}");
    assert!(call.rows.borrow().0.is_empty());
    assert_eq!(call.part_heard_by(2_300, PartIn::HangUp, &[]).unwrap_err().word, words::CALL_ENDED, "and the call is over for good");
}

// Reading line 10: the two turns of an exchange are posted by two nested acts that commit apart, and a part that
// is refused after them is handed in again under a fresh act. Each turn carries a once-key made from the call, the
// exchange and the turn's place in it: the same turn carries the same key again, and no two turns share one.
#[test]
fn a_part_refused_after_it_posted_turns_and_sent_again_posts_them_under_the_same_once_keys_and_every_turn_of_a_call_has_its_own() {
    let mut call = Call::answering(Script::default());
    // The reply is cut while the pack `talk` refuses: both turns of the exchange stay owed.
    call.script.talk = false;
    call.part(1_500, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    call.part(2_000, speaking(""));
    call.part(2_130, speaking("wait stop"));
    call.part(2_200, PartIn::Played { epoch: 1, samples: samples_of(FIRST) });
    assert_eq!(call.script.once.borrow().len(), 0, "nothing was posted");
    // The next utterance settles the turns owed first, and then its reply's model call is refused: the whole
    // part is refused AFTER two turns were posted, and the caller hands the same part in again.
    call.script.talk = true;
    call.script.refuses = Some(names::MODEL_GENERATE_UNKEPT);
    assert_eq!(call.part_heard_by(3_000, utterance(500), &[]).unwrap_err().word, words::CALL_REFUSED);
    let first: Vec<Option<Id>> = call.script.once.borrow().clone();
    assert!(first.len() == 2 && first[0].is_some() && first[1].is_some() && first[0] != first[1], "{first:?}");
    call.script.refuses = None;
    call.part(3_000, utterance(500));
    assert_eq!(call.script.once.borrow()[2..], first[..], "the same two turns, posted again under the same keys: written once");
    // The turns of the next exchange have keys of their own.
    call.part(5_000, PartIn::Played { epoch: 3, samples: u64::MAX });
    call.part(5_100, PartIn::Drained { epoch: 3 });
    let all: Vec<Option<Id>> = call.script.once.borrow().clone();
    assert_eq!(all.len(), 6, "{:?}", call.made());
    assert!(all[4].is_some() && all[5].is_some() && all[4] != all[5] && !first.contains(&all[4]) && !first.contains(&all[5]), "{all:?}");
    // Another call's first exchange shares no key with this one's.
    let mut other = Call::new(Script::default());
    other.acts.set(1_000);
    other.part(0, start());
    other.part(1_000, utterance(500));
    other.part(2_000, PartIn::Drained { epoch: 1 });
    assert!(!all.contains(&other.script.once.borrow()[0]));
}
