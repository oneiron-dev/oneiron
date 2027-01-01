//! A grant permits calls at the project. Only its current seats qualify someone for work.

use crate::laboratory::*;
use core_pack_api::rows::scope::Place;
use pack_tasks::forms::*;
use pack_tasks::{kinds, verbs, words::NOT_ON_ROSTER};
use proofs_host::{LetIn, refused};

#[test]
fn live_project_roster() {
    let mut t = Tasks::open().in_project("Roster");
    let [b, o] = ["B", "O"].map(|name| t.member(name));
    t.v.set_project_seats(t.place, &[b.person], None);
    let first = t.create(None, &open("check the cover"));
    let second = t.create(None, &open("check the index"));
    let give = |task, to: LetIn| AssignArgs { task, to: who(&to) };

    // A single off-roster assignment rejects the entire world-wide dispatch.
    let gives = vec![give(first, b), give(second, o)];
    let world = Place::whole_world(t.place.world);
    let dispatch = t.v.owner_answer(verbs::DISPATCH, &DispatchArgs { gives }, world);
    assert_eq!(refused(dispatch).word, NOT_ON_ROSTER);
    let facts = t.stored().into_iter().filter(|(key, _)| key.table == kinds::FACT);
    assert_eq!(facts.count(), 2, "only the two creations");
    assert_eq!(t.no(None, verbs::ASSIGN, &give(second, o)), NOT_ON_ROSTER);
    assert_eq!(t.no(None, verbs::CREATE, &given("the title", &o)), NOT_ON_ROSTER);
    assert_eq!(t.no(Some(&o), verbs::TAKE, &of(second)), NOT_ON_ROSTER);
    t.begin(Some(&b), verbs::TAKE, second);
    t.moved(Some(&b), verbs::FINISH, &result(second, None, "checked"));
    t.moved(None, verbs::ASSIGN, &give(first, b));
    t.begin(Some(&b), verbs::ACCEPT, first);
    let waiting = t.create(None, &given("check the title", &b));

    // The grants are unchanged. B can no longer accept, finish, or be reassigned.
    t.v.set_project_seats(t.place, &[], Some(o.person));
    let finish = result(first, None, "checked");
    assert_eq!(t.no(Some(&b), verbs::FINISH, &finish), NOT_ON_ROSTER);
    assert_eq!(t.no(Some(&b), verbs::ACCEPT, &of(waiting)), NOT_ON_ROSTER);
    assert_eq!(t.no(None, verbs::REDO, &note(second, "")), NOT_ON_ROSTER);
    let to = t.v.owner_person().into();
    t.moved(None, verbs::REASSIGN, &AssignArgs { task: waiting, to });
    t.moved(None, verbs::REASSIGN, &give(first, o));
    t.begin(Some(&o), verbs::ACCEPT, first);
    assert_eq!(t.moved(Some(&o), verbs::FINISH, &finish).state, TaskState::Done);
}
