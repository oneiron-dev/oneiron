//! Doors of the third reading of the spine, on the bench of `spine_tests`.

use super::*;

fn holds(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|window| window == text.as_bytes())
}

/// One part with no `More` after it, whose whole answer (the state and the parts) is searched for `withheld`.
fn part_searched(call: &mut Call, at_ms: u64, part: PartIn, withheld: &[&str]) -> Vec<PartOut> {
    let asked = SessionPart { state: call.state.clone(), at_ms, part };
    let answer = call.body_call(&verbs::SESSION, postcard::to_allocvec(&asked).unwrap(), &[]).expect("the part is done");
    for text in withheld {
        assert!(!holds(&answer.output, text), "the answer of the part at {at_ms} ms holds {text:?} of a sentence that was stopped, or of what follows it");
    }
    let parts: SessionParts = postcard::from_bytes(&answer.output).unwrap();
    call.state = Some(parts.state);
    parts.parts
}

// NOTHING UNJUDGED LEAVES THE BODY, in sound or in state. Every sentence of a reply is judged by the part that makes
// the reply, before any state is answered; the state carries only the sentences that passed. A sentence a rule
// stops, and everything after it, is in no state, no answer and no turn: not before the stop is told, and not after.
#[test]
fn every_sentence_of_a_reply_is_judged_before_any_state_is_answered_and_no_state_answer_or_turn_holds_a_stopped_sentence_or_what_follows_it() {
    let withheld = ["Your card number", "4111", "Keep it safe"];
    let mut call = Call::started(Script { reply: "Yes, here it is. Your card number is 4111 1111 1111 1111. Keep it safe.", stops: Some("4111 1111 1111 1111"), ..Script::default() });
    let parts = part_searched(&mut call, 1_000, utterance(500), &withheld);
    assert!(matches!(&parts[..], [PartOut::Heard { .. }, PartOut::Sound { epoch: 1, .. }]), "{parts:?}");
    let judged = |call: &Call| call.made().into_iter().filter_map(|made| if let Made::Judge { text } = made { Some(text) } else { None }).collect::<Vec<_>>();
    assert_eq!(judged(&call), ["Yes, here it is.", " Your card number is 4111 1111 1111 1111."], "every sentence up to the stopped one was judged before the first state was answered, and none after it");
    let parts = part_searched(&mut call, 1_000, PartIn::More { epoch: 1 }, &withheld);
    assert!(matches!(&parts[..], [PartOut::Sound { epoch: 1, .. }]), "{parts:?}");
    assert_eq!(part_searched(&mut call, 1_000, PartIn::More { epoch: 1 }, &withheld), [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }]);
    assert_eq!(judged(&call).len(), 2, "no sentence is judged twice, and none after the stop");
    // After the stop too: before the player's acknowledgement, with it, and in the reply that follows.
    part_searched(&mut call, 1_100, PartIn::Roster, &withheld);
    part_searched(&mut call, 1_200, PartIn::Played { epoch: 1, samples: samples_of("Yes,") + samples_of(" here it is.") }, &withheld);
    part_searched(&mut call, 2_000, utterance(500), &withheld);
    part_searched(&mut call, 3_000, PartIn::HangUp, &withheld);
    let told: Vec<String> = call.made().into_iter().filter_map(|made| match made {
        Made::Turn { text, .. } => Some(text),
        Made::Reply { messages } => Some(messages.into_iter().map(|(_, text)| text).collect()),
        Made::Speak { text, .. } => Some(text),
        _ => None,
    }).collect();
    assert!(told.iter().any(|text| text.contains("here it is")), "what passed is spoken and written: {told:?}");
    assert!(told.iter().all(|text| withheld.iter().all(|kept_back| !text.contains(kept_back))), "no turn, no speech call and no later reply's model is handed a stopped sentence: {told:?}");
}

// The start of a call clears the rows of that person's calls whose caller is gone. A row says whether turns of its
// call are owed (a flag, no word), and such a row is spared: an ended call that still owes turns waits for the
// `HangUp` again that writes them, however long it takes.
#[test]
fn a_stale_call_that_ended_owing_turns_keeps_its_row_through_that_persons_next_start_and_a_hang_up_again_writes_the_turns() {
    let mut call = Call::answering(Script { talk: false, ..Script::default() });
    let (parts, _) = call.part_heard_by(2_000, PartIn::HangUp, &[]).expect("the end is answered");
    assert!(matches!(&parts[..], [PartOut::Ended, PartOut::NotDone { .. }]), "{parts:?}");
    // More than the ceiling goes by, and the same person starts another call at the same place.
    call.now += crate::forms::CALL_ROW_LIVE_MS + 1;
    let ended_owing = call.state.take();
    call.part(0, start());
    assert_eq!(call.rows.borrow().0.len(), 2, "the row of the call that owes turns is spared, beside the new call's");
    call.state = ended_owing;
    call.script.talk = true;
    assert_eq!(call.part_heard_by(2_200, PartIn::HangUp, &[]).map_err(|refusal| refusal.word), Ok((vec![PartOut::Ended], Some(receipt_words::ENDED))), "the hang-up again is taken");
    assert!(call.made().contains(&turn("what is the plan", TurnEnd::Complete)), "the turns owed are written: {:?}", call.made());
    assert_eq!(call.rows.borrow().0.len(), 1, "and the row of the ended call goes with them");
}

// An act stays where it was judged: a caller lists, and a start clears, only that person's calls AT THE PLACE of
// the act. The same person's call at another place is not listed here, and its stale row is not deleted from here.
#[test]
fn a_callers_own_call_at_another_place_is_not_listed_here_and_its_stale_row_is_not_cleared_by_a_start_here() {
    use crate::forms::{CALL_ROW_LIVE_MS, SessionsLive};
    let live = |call: &Call| postcard::from_bytes::<SessionsLive>(&call.body_call(&verbs::SESSIONS, Vec::new(), &[]).unwrap().output).unwrap().calls;
    let mut call = Call::started(Script::default());
    let home = std::mem::replace(&mut call.place, Place::whole_world(id("another place")));
    assert_eq!(live(&call), [], "the call at home is not listed at another place");
    call.now += CALL_ROW_LIVE_MS + 1;
    call.state = None;
    call.part(0, start());
    assert_eq!(call.rows.borrow().0.len(), 2, "a start deletes no row at a place its act was not judged at");
    assert_eq!(live(&call).len(), 1, "the call started here is listed here");
    call.place = home;
    assert_eq!(live(&call), [], "and at home only the stale call stands, which is not listed");
}

// A call whose caller left while a reply played owes the person's turn only in a state nobody hands back: such a
// call is not marked as owing turns (only an ended call is), it is not resumed after the ceiling, and the person's
// next start after the ceiling deletes its row.
#[test]
fn a_call_left_while_a_reply_played_is_not_resumed_after_the_ceiling_and_loses_its_row_at_that_persons_next_start() {
    let mut call = Call::answering(Script::default());
    call.now += crate::forms::CALL_ROW_LIVE_MS + 1;
    let left = call.state.take();
    call.state = left.clone();
    assert_eq!(call.one_part(2_000, PartIn::Drained { epoch: 1 }, &[]).map_err(|refusal| refusal.word), Err(words::CALL_ENDED), "a state of a call no part touched for the ceiling is not taken");
    call.state = None;
    call.part(0, start());
    assert_eq!(call.rows.borrow().0.len(), 1, "the row of the call left mid-reply is deleted by the start: only the new call's stands");
    call.state = left;
    assert_eq!(call.one_part(2_000, PartIn::Drained { epoch: 1 }, &[]).map_err(|refusal| refusal.word), Err(words::CALL_ENDED));
}

// A refusal of the verdict on a later sentence of a reply stops the reply there, as a verdict stop: the sentences
// before it are spoken, and the part that heard the person is done (sent again, it would hear and pay again).
#[test]
fn a_refused_verdict_on_a_later_sentence_keeps_the_sentences_before_it_and_stops_the_reply_there() {
    let mut call = Call::started(Script { stops: Some("never in this reply"), judge_refuses: Some("second"), ..Script::default() });
    let (parts, word) = call.part_heard_by(1_000, utterance(500), &[]).expect("the part that heard the person is done");
    assert!(matches!(parts.first(), Some(PartOut::Heard { .. })) && matches!(parts.last(), Some(PartOut::StopPlaying { epoch: 1, word }) if *word == receipt_words::CUT_BY_VERDICT), "{parts:?}");
    assert_eq!(word, Some(receipt_words::CUT_BY_VERDICT));
    let spoken: String = call.made().into_iter().filter_map(|made| if let Made::Speak { text, .. } = made { Some(text) } else { None }).collect();
    assert_eq!(spoken, FIRST, "the sentence before the refused one is spoken, and nothing of it or after it");
    // A refusal on the FIRST sentence refuses the part.
    let mut call = Call::started(Script { stops: Some("never in this reply"), judge_refuses: Some("first"), ..Script::default() });
    assert_eq!(call.part_heard_by(1_000, utterance(500), &[]).unwrap_err().word, words::CALL_REFUSED);
}
