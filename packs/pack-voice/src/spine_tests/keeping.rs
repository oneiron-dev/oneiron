//! Doors of the spine on the bench of `spine_tests`: `voice.transcripts.keep`, and a call that is private.

use super::*;

// A transcript the owner turned off could be written once keeping is switched back on.
#[test]
fn keeping_switched_off_during_a_call_drops_the_turns_owed() {
    let guest = [Audience::Contact(id("guest"))];
    let turns = |call: &Call| {
        call.made()
            .into_iter()
            .filter(|made| matches!(made, Made::Turn { .. }))
            .collect::<Vec<_>>()
    };
    let mut call = Call::new(Script::default());
    call.part_heard_by(0, start(), &guest).unwrap();
    call.part_heard_by(1_000, utterance(500), &guest).unwrap();
    call.settings
        .insert(keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    call.part_heard_by(2_000, PartIn::Drained { epoch: 1 }, &guest)
        .unwrap();
    assert_eq!(
        turns(&call),
        [],
        "switched off before the exchange settled: its turns are dropped"
    );
    call.settings
        .insert(keys::TRANSCRIPTS_KEEP, Value::Bool(true));
    call.part_heard_by(3_000, utterance(500), &guest).unwrap();
    call.part_heard_by(
        3_400,
        PartIn::Played {
            epoch: 2,
            samples: u64::MAX,
        },
        &guest,
    )
    .unwrap();
    call.part_heard_by(3_500, PartIn::Drained { epoch: 2 }, &guest)
        .unwrap();
    assert_eq!(
        turns(&call),
        [
            turn("what is the plan", TurnEnd::Complete),
            turn(
                "The first sentence is here. The second one follows it.",
                TurnEnd::Complete
            )
        ],
        "only the turns heard after keeping came back on are written"
    );
    call.part_heard_by(3_600, utterance(500), &guest).unwrap();
    call.script.made.borrow_mut().clear();
    call.settings.insert(keys::TRANSCRIPTS_KEEP, Value::Int(1));
    call.part_heard_by(4_000, PartIn::HangUp, &guest).unwrap();
    assert!(
        call.made().is_empty(),
        "a value that does not read as on keeps none: {:?}",
        call.made()
    );
}
