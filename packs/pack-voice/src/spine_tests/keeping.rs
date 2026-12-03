//! Doors of the spine on the bench of `spine_tests`: `voice.transcripts.keep`, and a call that is private.

use super::*;

#[test]
fn keeping_switched_off_during_a_call_drops_the_turns_owed_and_writes_none_and_a_value_that_does_not_read_keeps_none() {
    // Old `voice_host/record.rs`, `keeps_turns`: the switch is read at each turn.
    let guest = [Audience::Contact(id("guest"))];
    let turns = |call: &Call| call.made().into_iter().filter(|made| matches!(made, Made::Turn { .. })).collect::<Vec<_>>();
    let mut call = Call::new(Script::default());
    call.part_heard_by(0, start(), &guest).unwrap();
    call.part_heard_by(1_000, utterance(500), &guest).unwrap();
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    call.part_heard_by(2_000, PartIn::Drained { epoch: 1 }, &guest).unwrap();
    assert_eq!(turns(&call), [], "switched off before the exchange settled: its turns are dropped");
    // Switched on again: kept from the next turn; what was owed before is gone.
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(true));
    call.part_heard_by(3_000, utterance(500), &guest).unwrap();
    call.part_heard_by(3_400, PartIn::Played { epoch: 2, samples: u64::MAX }, &guest).unwrap();
    call.part_heard_by(3_500, PartIn::Drained { epoch: 2 }, &guest).unwrap();
    assert_eq!(turns(&call), [turn("what is the plan", TurnEnd::Complete), turn("The first sentence is here. The second one follows it.", TurnEnd::Complete)]);
    call.part_heard_by(3_600, utterance(500), &guest).unwrap();
    // A value that does not read keeps none.
    call.script.made.borrow_mut().clear();
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Int(1));
    call.part_heard_by(4_000, PartIn::HangUp, &guest).unwrap();
    assert!(call.made().is_empty(), "{:?}", call.made());
}

// Reading lines 3 and 8 (the audience a caller submits is not proof; an empty roster is not the Owner's private
// call). Until a host proves who is present (the core's need G119) no call is taken for the caller's own.
#[test]
fn no_call_is_private_without_proof_with_keeping_off_a_call_with_an_empty_roster_is_refused_like_any_other_and_a_call_does_not_become_private_when_its_guest_leaves() {
    let turns = |call: &Call| call.made().into_iter().filter(|made| matches!(made, Made::Turn { .. })).count();
    // Nobody is named in any frame, and keeping is off: the old spine took this for the caller's own call and
    // kept its turns whatever the switch said. It is a call like any other: with keeping off it does not start.
    let mut unproved = Call::new(Script::default());
    unproved.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    assert_eq!(unproved.part_heard_by(0, start(), &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
    // A call with a guest, who leaves: the roster is empty from then on, and the call is no more private for it.
    // Keeping is switched off after the reply: its turns are dropped, and the call hears nothing more.
    let guest = [Audience::Contact(id("guest"))];
    let mut left = Call::new(Script::default());
    left.part_heard_by(0, start(), &guest).unwrap();
    left.part(500, PartIn::Roster);
    left.part(1_000, utterance(500));
    left.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    left.part(2_000, PartIn::Drained { epoch: 1 });
    assert_eq!(left.part_heard_by(2_500, utterance(500), &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
    left.part(3_000, PartIn::HangUp);
    assert_eq!(turns(&left), 0, "{:?}", left.made());
}

// Reading line 6: with keeping off NOTHING of a call may be kept anywhere the pack can reach, and the hub's
// hearing and speaking calls keep their answers. Until it has twins of them that keep none, such a call does not
// start, hear or speak; the old spine heard and spoke through the kept calls and wrote only no turn.
#[test]
fn with_keeping_off_a_call_does_not_start_hear_or_speak_and_the_refusal_names_the_key_and_a_live_call_is_still_stopped_and_ended() {
    let mut call = Call::new(Script::default());
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    let refusal = call.part_heard_by(0, start(), &[]).unwrap_err();
    assert_eq!(refusal.word, words::KEEPING_OFF_NOT_SERVED);
    assert!(["voice.transcripts.keep", "model.transcribe.unkept", "model.speak.unkept", "on to let it through"].iter().all(|said| refusal.why.contains(said)), "{refusal}");
    assert!(call.rows.borrow().0.is_empty() && call.made().is_empty(), "no call started");
    // A live call whose keeping is switched off in the middle of a reply: no further clause, no hearing.
    let mut call = Call::new(Script::default());
    call.asks_for_more = false;
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, start());
    call.part(1_000, utterance(500));
    call.script.made.borrow_mut().clear();
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    assert_eq!(call.part_heard_by(1_100, PartIn::More { epoch: 1 }, &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
    assert_eq!(call.part_heard_by(1_200, utterance(500), &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
    // The parts that stop and end a call are taken, and no turn of it is written.
    assert_eq!(call.part(1_300, PartIn::Played { epoch: 1, samples: 10 }), (Vec::new(), None));
    assert_eq!(call.part(1_400, PartIn::HangUp), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    assert_eq!(call.made(), [], "nothing was heard, nothing spoken and nothing written");
    assert!(call.rows.borrow().0.is_empty());
}

// Reading line 7 (the key's strictest value), through the Setting's own fold over the pack's own declaration: a
// vault whose accepted default of the key is lost reads the strictest value, and that value is OFF.
#[test]
fn where_voice_transcripts_keep_cannot_be_read_the_settings_own_fold_hands_the_body_off_and_the_call_is_refused_and_the_default_stays_on() {
    let declared = declaration().keys;
    let key = declared.iter().find(|key| key.name == keys::TRANSCRIPTS_KEEP).unwrap();
    assert_eq!(key.default, Value::Bool(true), "keeping is on by default");
    let table = core_setting::KeyTable::build(declared.iter().cloned().map(|key| (key.name.clone(), key))).unwrap();
    let in_force = core_setting::value_in_force(&Rows::default(), &table, &keys::TRANSCRIPTS_KEEP, &core_setting::ReadAt::vault()).unwrap();
    assert_eq!((in_force.value.clone(), in_force.source), (Value::Bool(false), core_setting::Source::DefaultLost));
    let mut call = Call::new(Script::default());
    call.settings.insert(keys::TRANSCRIPTS_KEEP, in_force.value);
    assert_eq!(call.part_heard_by(0, start(), &[]).unwrap_err().word, words::KEEPING_OFF_NOT_SERVED);
}
