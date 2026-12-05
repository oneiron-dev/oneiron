//! The roster read joins a reader's overlapping sights (second reading of c-roster-1, LOW): a reader put out and added
//! again with the full history sees the whole history twice over, and a member in all along is listed with ONE stretch.

use crate::log::History;
use crate::room::RoomRoster;
use crate::roles::RoomRoles;
use crate::test_values::{human, id};
use crate::{Moment, Place, VaultStanding, Window};

#[test]
fn a_member_in_across_a_readers_two_full_history_sights_is_listed_with_one_stretch() {
    let first = human(id("first"));
    let r = RoomRoster::make(id("room"), Place::whole_world(id("world")), RoomRoles::shipped(), &first, Moment(1)).unwrap().roster;
    let r = r.add(&first, id("member"), History::FromNow, None, Moment(2)).unwrap().roster;
    let r = r.add(&first, id("reader"), History::Full, None, Moment(3)).unwrap().roster;
    let r = r.remove_by(&first, VaultStanding::Other, id("reader"), Moment(4)).unwrap().roster;
    let r = r.add(&first, id("reader"), History::Full, None, Moment(5)).unwrap().roster;
    assert_eq!(r.sights_of(&id("reader")).len(), 2, "two sights, both from the room's start");
    let seen = r.read_by(&id("reader"), VaultStanding::Other, &Window::ALWAYS).expect("the reader is in");
    let member = seen.iter().find(|m| m.who == id("member")).expect("the member is listed");
    assert_eq!(member.stretches, [Window { from: Some(Moment(2)), until: None }], "one stretch, not one for each sight");
}
