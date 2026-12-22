//! Doors of the spine on the bench of `spine_tests`: the turns of a call, as `talk` is asked to write them.

use super::*;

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
