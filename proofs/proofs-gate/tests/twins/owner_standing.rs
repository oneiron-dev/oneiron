//! c-roster-1. A move proved with an owner's device still carries the owner's
//! signature. The fold at reopen must give it the same standing as the live body.

use core_gate::core_body::part_a::scope::{
    ADD_TO_THREAD, History, LEAVE_THREAD, REMOVE_FROM_THREAD, START_THREAD, ThreadAdd, ThreadMember,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Window;
use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use proofs_gate::scene::Scene;
use proofs_gate::{Who, decode, done, done_as, encode};

#[test]
fn h4_an_owner_moves_a_threads_people_with_either_key_inside_the_thread_and_outside_it() {
    let (mut vault, devices, base, garden) = super::one_place();
    let at = Scene::private_thread_place(garden);
    let device = Who::Device(base.owners_device);
    let mut act = |who, verb, args| done(vault.act(&devices, who, &verb, args, at)).0;
    let thread: Id = decode(&act(Who::Owner, START_THREAD, encode(&base.room)));
    let add = |who| encode(&ThreadAdd { thread, who, history: History::FromNow });
    let other = base.other_person.0;
    act(Who::Owner, ADD_TO_THREAD, add(base.reader_person.0));
    act(device, ADD_TO_THREAD, add(other));
    act(Who::Owner, LEAVE_THREAD, encode(&thread));
    act(device, REMOVE_FROM_THREAD, encode(&ThreadMember { thread, who: other }));
    act(Who::Owner, ADD_TO_THREAD, add(other));

    let mut reopened = vault.copy();
    let query = encode(&ScopeRosterQuery { of: thread, within: Window::ALWAYS, labels: false });
    for vault in [&mut vault, &mut reopened] {
        let read = vault.act(&devices, Who::Device(base.reader), &READ_ROSTER, query.clone(), at);
        let roster = done_as::<Option<ScopeRoster>>(read).expect("the reader is in the thread");
        let member = roster.member(&other).expect("the other person was in while the reader was");
        assert!(member.in_now, "the add from outside counted: {member:?}");
        assert_eq!(member.stretches.len(), 2, "the add, remove and add again counted: {member:?}");
        assert!(roster.member(&base.owner.0).is_some_and(|m| !m.in_now), "the Owner left: {roster:?}");
    }
}
