//! A Grant permits calls at the project. Only its current seats qualify someone for work.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_pack_api::rows::scope::Place;
use laboratory::*;
use pack_tasks::forms::*;
use pack_tasks::{kinds, verbs, words};
use proofs_host::{LetIn, refused};

const OFF: core_pack_api::base::register::Name = words::NOT_ON_ROSTER;

#[test]
fn live_project_roster() {
    let mut t = Tasks::open();
    let place = t.v.start_project("Roster", id("world"));
    let (b, o) = (t.v.let_in("B", Some(place)), t.v.let_in("O", Some(place)));
    t.v.set_project_seats(place, &[b.person], None);
    let no = |t: &mut Tasks, who: Option<LetIn>, verb, args: &[u8]| {
        let args = frame(args.to_vec());
        refused(t.v.call(who.map(|who| who.key), verb, args, place)).word
    };
    let create = |t: &mut Tasks, args: &CreateArgs| {
        let made: Created = t.v.owner(verbs::CREATE, args, place);
        made.task
    };
    let first = create(&mut t, &open("check the cover"));
    let second = create(&mut t, &open("check the index"));
    let give = |task, to: LetIn| AssignArgs { task, to: who(&to) };

    // One gift off the roster stops the whole dispatch, also from the wider world.
    let gives = vec![give(first, b), give(second, o)];
    let wide = Place::whole_world(id("world"));
    let dispatch =
        t.v.owner_answer(verbs::DISPATCH, &DispatchArgs { gives }, wide);
    assert_eq!(refused(dispatch).word, OFF);
    let facts = t
        .stored()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::FACT);
    assert_eq!(facts.count(), 2, "who made each task, and nothing more");
    assert_eq!(
        no(&mut t, None, verbs::ASSIGN, &bytes(&give(second, o))),
        OFF
    );
    assert_eq!(
        no(&mut t, None, verbs::CREATE, &bytes(&given("the title", &o))),
        OFF
    );
    assert_eq!(no(&mut t, Some(o), verbs::TAKE, &bytes(&of(second))), OFF);
    let _: Moved = t.v.done_by(Some(b.key), verbs::TAKE, &of(second), place);
    let _: Moved = t.v.done_by(
        Some(b.key),
        verbs::FINISH,
        &result(second, None, "checked"),
        place,
    );
    let _: Moved = t.v.owner(verbs::ASSIGN, &give(first, b), place);
    let _: Moved = t.v.done_by(Some(b.key), verbs::ACCEPT, &of(first), place);
    let waiting = create(&mut t, &given("check the title", &b));

    // The seats change, the Grants do not: B finishes, accepts and is named no more; the lead and the board are.
    t.v.set_project_seats(place, &[], Some(o.person));
    assert_eq!(
        no(
            &mut t,
            Some(b),
            verbs::FINISH,
            &bytes(&result(first, None, "checked"))
        ),
        OFF
    );
    assert_eq!(
        no(&mut t, Some(b), verbs::ACCEPT, &bytes(&of(waiting))),
        OFF
    );
    assert_eq!(
        no(&mut t, None, verbs::REDO, &bytes(&note(second, ""))),
        OFF
    );
    let to = t.v.owner_person().into();
    let _: Moved =
        t.v.owner(verbs::REASSIGN, &AssignArgs { task: waiting, to }, place);
    let _: Moved = t.v.owner(verbs::REASSIGN, &give(first, o), place);
    let _: Moved = t.v.done_by(Some(o.key), verbs::ACCEPT, &of(first), place);
    let done: Moved = t.v.done_by(
        Some(o.key),
        verbs::FINISH,
        &result(first, None, "checked"),
        place,
    );
    assert_eq!(done.state, TaskState::Done);
}
