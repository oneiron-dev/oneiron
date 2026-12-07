//! The Owner's standing in Scope's moves is the one the fold rebuilds (second reading of c-roster-1, MED): the body
//! judges the key that SIGNS the act, as the fold of Scope's signed acts does. On the machine that keeps the Owner's
//! key, that key signs every act of his, also one he proves with a key on a device of his own: his moves of a thread's
//! people stand at owner grade, in the thread and outside it, whichever key he proves with. Every move is read back
//! by a member after the vault is closed and opened again, so a line the fold rebuilt on another standing (and so
//! counted for nothing) would be missing from the roster.

use core_gate::CallAnswer;
use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, History, LEAVE_THREAD, REMOVE_FROM_THREAD, START_THREAD, ThreadAdd, ThreadMember};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Axis, Place, Window};
use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{Who, decode, encode, id};

fn landed(what: &str, answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        CallAnswer::Held { .. } => panic!("{what}: the act was held"),
        CallAnswer::Refused { refusal, .. } => panic!("{what}: refused with {}: {}", refusal.word, refusal.why),
    }
}

#[test]
fn h4_an_owner_moves_a_threads_people_with_either_key_inside_the_thread_and_outside_it() {
    let world = id("the home world");
    let garden = Place { world, facet: Axis::Whole, relationship: Axis::One(id("the garden's thread")), project: Axis::Whole };
    let thread_place = Place { relationship: Axis::One(id("another person's own thread")), ..garden };
    let (mut vault, devices, base) = Scene::base(ReaderOf::OnePlace, garden, thread_place);
    let at = Scene::private_thread_place(garden);
    let device = Who::Device(base.owners_device);
    let mut act = |who: Who, what: &str, verb: &core_pack_api::base::register::Name, args: Vec<u8>| landed(what, vault.act(&devices, who, verb, args, at));
    let thread: Id = decode(&act(Who::Owner, "the Owner starts a thread of the room", &START_THREAD, encode(&base.room)));
    let add = |who: core_people::PersonId| encode(&ThreadAdd { thread, who: who.0, history: History::FromNow });
    let other = encode(&ThreadMember { thread, who: base.other_person.0 });
    // In the thread: one add with the Owner's own key, one with his device's.
    act(Who::Owner, "in the thread, with the Owner's key: the reader", &ADD_TO_THREAD, add(base.reader_person));
    act(device, "in the thread, with the device's key: the other person", &ADD_TO_THREAD, add(base.other_person));
    act(Who::Owner, "the Owner leaves the thread", &LEAVE_THREAD, encode(&thread));
    // Outside it: a remove with the device's key, an add again with the Owner's.
    act(device, "outside the thread, with the device's key: the other person out", &REMOVE_FROM_THREAD, other);
    act(Who::Owner, "outside the thread, with the Owner's key: the other person in again", &ADD_TO_THREAD, add(base.other_person));
    // Closed and opened again (the copy opens from the folders the close left), the fold runs over the log again.
    let mut reopened = vault.copy();
    let asked = encode(&ScopeRosterQuery { of: thread, within: Window::ALWAYS, labels: false });
    for vault in [&mut vault, &mut reopened] {
        let read = landed("the reader reads the thread", vault.act(&devices, Who::Device(base.reader), &READ_ROSTER, asked.clone(), at));
        let roster: ScopeRoster = decode::<Option<ScopeRoster>>(&read).expect("the reader is in the thread");
        let seen = roster.member(&base.other_person.0).expect("the other person was in while the reader was");
        assert!(seen.in_now, "the add from outside counted: {seen:?}");
        assert_eq!(seen.stretches.len(), 2, "the add in the thread, the remove and the add from outside each counted: {seen:?}");
        assert!(roster.member(&base.owner.0).is_some_and(|m| !m.in_now), "the Owner left: {roster:?}");
    }
}
