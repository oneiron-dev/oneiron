//! A place holds one room (q43): a second room at a place where one stands is refused by name, and nothing is written;
//! a room at another place is made.

use super::super::testing::*;
use super::*;
use core_people::PersonKind;
use core_rows::scope::Place;

fn rooms(b: &Bench) -> Vec<RoomRoster> {
    b.store.snapshot().scan(&TABLE_ROOM, b"").into_iter().map(|(_, row)| RoomRoster::from_bytes(&row.body).expect("a room's row reads")).collect()
}

#[test]
fn a_second_room_at_a_place_that_holds_one_is_refused_by_name_and_a_room_at_another_place_is_made() {
    let mut b = Bench::new();
    let owner = b.person("owner", PersonKind::Human);
    b.owner(owner);
    let ana = b.person("ana", PersonKind::Human);
    let first: Id = output(&b.call(&MAKE_ROOM, owner, world(), &Nothing).expect("the first room at the place is made"));

    for who in [owner, ana] {
        let refused = b.call(&MAKE_ROOM, who, world(), &Nothing).expect_err("a second room at the place is refused");
        assert_eq!(refused.word, core_scope::words::PLACE_HAS_A_ROOM, "{refused}");
        assert!(refused.why.contains(&first.to_hex()), "the refusal names the room that stands there: {}", refused.why);
        assert!(refused.why.contains(&place_text(&world())), "the refusal names the place: {}", refused.why);
        assert!(refused.why.contains("draw a place"), "the refusal names the way out: {}", refused.why);
        assert_eq!(rooms(&b).len(), 1, "nothing is written");
    }

    let elsewhere = Place { relationship: core_rows::scope::Axis::One(id("a place of its own")), ..world() };
    let second: Id = output(&b.call(&MAKE_ROOM, ana, elsewhere, &Nothing).expect("a room at a place of its own is made"));
    assert_ne!(second, first);
    let made = rooms(&b);
    assert_eq!(made.len(), 2);
    assert!(made.iter().any(|r| r.room() == second && r.place() == &elsewhere), "the new room stands at its own place");
}

/// The place is written as `id` prints it and `--place` takes it.
#[test]
fn a_place_is_named_as_its_json() {
    let p = Place { facet: core_rows::scope::Axis::One(id("a facet")), ..world() };
    assert_eq!(
        place_text(&p),
        format!("{{\"world\":\"{}\",\"facet\":{{\"One\":\"{}\"}},\"relationship\":\"Whole\",\"project\":\"Whole\"}}", id("world").to_hex(), id("a facet").to_hex())
    );
}
