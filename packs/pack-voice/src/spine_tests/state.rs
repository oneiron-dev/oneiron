//! Doors of the spine on the bench of `spine_tests`: the state a caller hands back, and the end of a call.

use super::*;

#[test]
fn hanging_up_ends_the_call_once_and_a_part_after_it_is_refused() {
    let mut call = Call::answering(Script::default());
    let (parts, word) = call.part(2_000, PartIn::HangUp);
    assert_eq!(parts, [PartOut::Ended], "the end is told, never as a cut");
    assert_eq!(word, Some(receipt_words::ENDED));
    for part in [utterance(100), PartIn::HangUp, PartIn::Roster] {
        assert_eq!(call.part_heard_by(3_000, part, &[]).unwrap_err().word, words::CALL_ENDED);
    }
}

#[test]
fn a_part_is_refused_when_it_does_not_follow_from_the_state() {
    let mut call = Call::new(Script::default());
    assert_eq!(call.part_heard_by(0, utterance(100), &[]).unwrap_err().word, words::NOT_STARTED, "a first part that is no start");
    call.part(500, start());
    assert_eq!(call.part_heard_by(600, start(), &[]).unwrap_err().word, words::NOT_STARTED, "a second start");
    assert_eq!(call.part_heard_by(499, PartIn::Roster, &[]).unwrap_err().word, words::PART_REFUSED, "a moment that goes back");
    let odd = PartIn::Sound { pcm: vec![0; 3], stopped: false };
    assert!(call.part_heard_by(700, odd, &[]).is_ok(), "half a sample waits for its other half");
    let good = call.state.clone().unwrap();
    for bad in [Vec::new(), vec![9], [good.clone(), vec![0]].concat(), good[..good.len() - 1].to_vec()] {
        call.state = Some(bad);
        assert_eq!(call.part_heard_by(800, PartIn::Roster, &[]).unwrap_err().word, words::STATE_UNREADABLE);
    }
    // A text of more pieces than the ceiling is refused before any speech call, and the refusal names the ceiling.
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(1));
    let long = SayAsked { text: "a".repeat(crate::heard::MAX_HEARD_CLAUSES + 1), voice: None };
    let refusal = call.body_call(&verbs::SAY, postcard::to_allocvec(&long).unwrap(), &[]).unwrap_err();
    assert!(refusal.word == words::PART_REFUSED && refusal.why.contains("MAX_HEARD_CLAUSES") && call.made().is_empty(), "{refusal}");
    let unheard = CallStart { sample_rate: 0, channels: 1, language: "en".into(), thread: None, voice: None };
    call.state = None;
    assert_eq!(call.part_heard_by(0, PartIn::Start(unheard), &[]).unwrap_err().word, words::SOUND_REFUSED);
}

// Reading line 1 (the state a caller hands back is data, never truth).
#[test]
fn a_state_is_taken_once_and_only_from_the_actor_and_at_the_place_it_was_handed_to_and_the_calls_row_holds_no_word_and_goes_with_the_call() {
    let mut call = Call::started(Script::default());
    let after_start = call.state.clone();
    call.part(1_000, utterance(500));
    let after_reply = call.state.clone();
    let refused = |call: &mut Call, state: &Option<Vec<u8>>, part: PartIn| {
        let kept = call.state.replace(state.clone().unwrap());
        let refusal = call.part_heard_by(5_000, part, &[]).unwrap_err();
        call.state = kept;
        refusal.word
    };
    // An older state (a replay: the floor, the words heard and the turns owed of an earlier moment) is refused.
    assert_eq!(refused(&mut call, &after_start, utterance(500)), words::STATE_UNREADABLE);
    // The current state with one byte changed is refused, wherever the byte sits.
    let current = after_reply.clone().unwrap();
    for at in (1..current.len()).step_by(current.len() / 23 + 1) {
        let mut changed = current.clone();
        changed[at] ^= 0x01;
        let word = refused(&mut call, &Some(changed), PartIn::Roster);
        assert!(word == words::STATE_UNREADABLE || word == words::CALL_ENDED, "byte {at}: {word}");
    }
    // Another proved actor, and the same actor at another place, hand the current state in: refused.
    let owner = std::mem::replace(&mut call.actor, Holder::person(id("someone else")));
    assert!([words::STATE_UNREADABLE, words::CALL_ENDED].contains(&refused(&mut call, &after_reply, PartIn::Roster)));
    call.actor = owner;
    let home = std::mem::replace(&mut call.place, Place::whole_world(id("elsewhere")));
    assert!([words::STATE_UNREADABLE, words::CALL_ENDED].contains(&refused(&mut call, &after_reply, PartIn::Roster)));
    call.place = home;
    // None of that moved the call: its own next part is done.
    call.part(5_000, PartIn::Played { epoch: 1, samples: 1 });
    // One row for the call, and no word and no sound in it: not what was heard, not the reply.
    {
        let rows = call.rows.borrow();
        assert_eq!(rows.0.len(), 1, "one small row a call");
        let (key, row) = rows.0.iter().next().unwrap();
        assert!(key.key.starts_with(&id("owner").to_stored()) && key.key[33] == b'/', "the row is keyed by the person, so it goes with them");
        assert!(row.body.len() < 256, "{} bytes", row.body.len());
        for words in ["what is the plan", "The first sentence"] {
            assert!(!row.body.windows(words.len()).any(|window| window == words.as_bytes()));
        }
    }
    // The part that ends the call deletes the row, and a state handed in after it finds no call.
    call.part(6_000, PartIn::HangUp);
    assert!(call.rows.borrow().0.is_empty(), "the call's row is deleted when the call ends");
    assert_eq!(call.part_heard_by(7_000, PartIn::Roster, &[]).unwrap_err().word, words::CALL_ENDED);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    // Reading line 1: nothing a caller hands in as a state makes the body panic, and none is taken that the
    // pack did not hand out last.
    #[test]
    fn no_bytes_handed_in_as_a_state_are_taken_or_make_the_body_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512), at in any::<proptest::sample::Index>(), flip in 1_u8..=255) {
        let mut call = Call::started(Script::default());
        call.part(1_000, utterance(500));
        let current = call.state.clone().unwrap();
        let mut changed = current.clone();
        let at = at.index(changed.len());
        changed[at] ^= flip;
        for state in [bytes, changed, current[..at].to_vec()] {
            call.state = Some(state);
            prop_assert!(call.part_heard_by(2_000, PartIn::Roster, &[]).is_err());
        }
    }
}
