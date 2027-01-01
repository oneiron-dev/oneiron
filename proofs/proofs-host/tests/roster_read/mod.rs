use crate::a_world;
use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place, Window};
use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use proofs_host::{Build, LetIn, Vault, decode, done};

#[test]
fn the_same_read_again_and_after_a_close_and_an_open_gives_the_same_answer() {
    let mut vault = Vault::open(Build::default());
    let [bob, cat, ana, eve] =
        ["Bob", "Cat", "Ana", "Eve"].map(|name| vault.let_in(name, Some(a_world())));
    let dreamer = vault.let_in_agent("Dreamer", Some(a_world()));
    let kitchen = Id::of(Purpose::new("proofs.host_test"), &[b"the kitchen room"]);
    let place = Place {
        relationship: Axis::One(kitchen),
        ..a_world()
    };
    let room: Id = vault.owner_at(MAKE_ROOM, &Nothing, place);
    let add = |vault: &mut Vault, who: LetIn, history| {
        let args = RoomAdd {
            room,
            who: who.person.0,
            history,
            role: None,
        };
        let answer = vault.call_at(None, ADD_TO_ROOM, &args, place);
        vault.done_or_confirmed(answer, &ADD_TO_ROOM);
    };
    add(&mut vault, bob, History::Full);
    add(&mut vault, cat, History::FromNow);
    let remove = RoomMember {
        room,
        who: bob.person.0,
    };
    let answer = vault.call_at(None, REMOVE_FROM_ROOM, &remove, place);
    vault.done_or_confirmed(answer, &REMOVE_FROM_ROOM);
    add(&mut vault, dreamer, History::Full);
    add(&mut vault, ana, History::FromNow);

    let query = ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    };
    let read = |vault: &mut Vault, reader: LetIn| {
        done(
            vault.call_signed(&reader.key, READ_ROSTER, &query, place),
            &READ_ROSTER,
        )
        .0
    };
    let visible = read(&mut vault, cat);
    assert!(decode::<Option<ScopeRoster>>(&visible).is_some());
    assert_eq!(read(&mut vault, cat), visible);
    let hidden = read(&mut vault, eve);
    assert!(decode::<Option<ScopeRoster>>(&hidden).is_none());
    vault.reopen();
    assert_eq!(read(&mut vault, cat), visible);
    assert_eq!(read(&mut vault, eve), hidden);
}
