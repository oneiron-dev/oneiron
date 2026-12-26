//! A pack tells a room that a job of its own is over (`talk.turn.job_end`). It is in no room and is shown no roster: the
//! core says of the one person the end is for whether it is in the room, and an end for another, or for two, is refused.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_pack_api::ActInput;
use core_pack_api::decls::grant::powers::READ;
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::{powers, verbs, words};
use proofs_host::calling_pack::{self, Called, TABLE_CALLED};

/// The word the pack's own job end for `people` was refused with, if it was.
fn told(lab: &mut Lab, people: &[Id]) -> Option<String> {
    let placing = TurnPlacing {
        addressed: people.iter().copied().map(Addressed::Person).collect(),
        ..placing(lab.room.id, None)
    };
    let frame = ActInput {
        place: Some(lab.room.place),
        args: raw(&turn(placing, "the job is over")),
        ..ActInput::default()
    };
    let asked = calling_pack::args_for(&verbs::TURN_JOB_END, &frame);
    let kept = lab.call_raw(lab.room.place, None, calling_pack::CALL, asked);
    done(kept, &calling_pack::CALL);
    lab.vault.ticks(4);
    let (_, called) = lab.rows(&TABLE_CALLED).pop_last().expect("the pack called");
    called.read::<Called>().expect("in its form").refused
}

#[test]
fn a_packs_job_end_is_for_one_who_is_in_the_room() {
    let (caller, its_body) =
        calling_pack::calling_as_itself([verbs::TURN_JOB_END, powers::JOB_END, READ]);
    let more = Build::default().with_pack(caller, its_body);
    let mut lab = Lab::with(pack_talk::declaration(), more);
    let carrier = Some(lab.carrier("carrier").key);
    let [starter, other] = ["starter", "other"].map(|label| lab.person(label).person.0);
    let at = Some(lab.room.place);
    let outside = lab.vault.let_in("outside", at).person.0;

    for people in [&[outside][..], &[starter, other]] {
        let refused = told(&mut lab, people);
        assert_eq!(refused.as_deref(), Some(words::NOT_IN_ROOM.as_str()));
    }
    assert!(lab.page(None).turns.is_empty());

    assert_eq!(told(&mut lab, &[starter]), None);
    let ends = lab.page(None).turns;
    let [end] = ends.as_slice() else {
        panic!("one turn: {ends:?}")
    };
    assert_eq!(
        (end.row.mark, &end.row.addressed_to),
        (Some(TurnMark::JobEnd), &vec![starter])
    );
    let due = "due now: a job's end in the room";
    assert_eq!(lab.wake(carrier, starter).line, due);
}
