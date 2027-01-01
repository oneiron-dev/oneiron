//! A pack cannot read the roster. The Gate checks its single job-end recipient.

use crate::laboratory::*;
use core_pack_api::decls::grant::powers::READ;
use pack_talk::forms::*;
use pack_talk::{powers, verbs, words};
use proofs_host::calling_pack::{self, Called, TABLE_CALLED};

fn told(lab: &mut Lab, people: &[Id]) -> Option<String> {
    let placing = TurnPlacing {
        addressed: people.iter().copied().map(Addressed::Person).collect(),
        ..placing(lab.room.id, None)
    };
    lab.through_pack(verbs::TURN_JOB_END, &turn(placing, "the job is over"));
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
