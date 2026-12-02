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
