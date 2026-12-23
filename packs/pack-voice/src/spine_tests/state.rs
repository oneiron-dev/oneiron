//! Doors of the spine on the bench of `spine_tests`: the state a caller hands back, and the end of a call.

use super::*;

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

// Another caller holding the handed-back bytes could continue the call as its audience.
#[test]
fn a_state_handed_back_by_another_actor_is_not_taken() {
    let mut call = Call::started(Script::default());
    call.part(1_000, utterance(500));
    let handed_to = call.actor;
    call.actor = Holder::person(id("another caller"));
    let refused = call.part_heard_by(2_000, PartIn::Roster, &[]).unwrap_err();
    assert_eq!(
        refused.word,
        words::STATE_UNREADABLE,
        "the state was handed to another actor: {refused}"
    );
    call.actor = handed_to;
    let (parts, _) = call
        .part_heard_by(2_000, PartIn::Roster, &[])
        .expect("the actor it was handed to continues the call");
    assert!(parts.is_empty(), "{parts:?}");
}
