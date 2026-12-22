//! Doors of the spine on the bench of `spine_tests`: hearing a person, making a reply (recall, the hub, the verdict on each sentence) and speaking it.

use super::*;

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
