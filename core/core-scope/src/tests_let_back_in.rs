//! A person People let back in after an erasure is added to a room or a private thread again by the roster's own act,
//! as any person; a person still out or erased stays refused, and an add made apart from the erasure still loses (SC5).

use crate::log::{ChangeId, History};
use crate::room::{RoomRoster, RoomState};
use crate::roles::RoomRoles;
use crate::test_values::{human, id, person};
use crate::thread::PrivateThread;
use crate::{Axis, Moment, Place, words};

fn a_room_without(who: &str) -> RoomRoster {
    let r = RoomRoster::make(id("room"), Place::whole_world(id("world")), RoomRoles::shipped(), &human(id("first")), Moment(1)).unwrap().roster;
    let r = r.add(&human(id("first")), id(who), History::Full, None, Moment(2)).unwrap().roster;
    r.erase(id(who), id("first"), Moment(3)).roster
}

// Loss guarded: an erased person is added back without People's let-back-in.
#[test]
fn a_room_add_line_for_an_erased_person_is_taken_only_when_people_let_that_person_back_in() {
    let erased = a_room_without("second");
    let back = erased.add_let_back_in(&human(id("first")), crate::VaultStanding::Other, id("second"), History::FromNow, None, Moment(4)).unwrap();
    let after: Vec<ChangeId> = back.line.knew().to_vec();
    assert_eq!(erased.take_line(&back.line, &after, &person(id("first"))).unwrap_err().word, words::PERSON_ERASED, "no let-back-in handed in");
    assert_eq!(erased.take_line(&back.line, &after, &crate::acts::Mover { let_back_in: Some(id("third")), ..person(id("first")) }).unwrap_err().word, words::PERSON_ERASED, "a let-back-in for another person");
    let taken = erased.take_line(&back.line, &after, &crate::acts::Mover { let_back_in: Some(id("second")), ..person(id("first")) }).unwrap();
    assert_eq!(taken.state_of(&id("second")), RoomState::In, "in again, only with People's let-back-in for that person");
    assert_eq!(taken, back.roster);
}

// Guards SC5: an erased person returns to a thread only with People's let-back-in for them.
#[test]
fn a_person_let_back_in_is_added_to_a_private_thread_again_and_one_still_out_stays_refused() {
    let place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
    let t = PrivateThread::start(id("thread"), id("room"), place, &human(id("first")), Moment(1)).unwrap().roster;
    let t = t.add(&human(id("first")), id("second"), History::Full, Moment(2)).unwrap().roster;
    let erased = t.erase(id("second"), id("first"), Moment(3)).roster;
    assert_eq!(erased.add(&human(id("first")), id("second"), History::FromNow, Moment(4)).unwrap_err().word, words::PERSON_ERASED, "still out");
    let back = erased.add_let_back_in(&human(id("first")), crate::VaultStanding::Other, id("second"), History::FromNow, Moment(4)).unwrap();
    assert_eq!(back.roster.sights_of(&id("second")).len(), 1, "in the thread again");
    let after: Vec<ChangeId> = back.line.knew().to_vec();
    assert_eq!(erased.take_line(&back.line, &after, &person(id("first"))).unwrap_err().word, words::PERSON_ERASED, "taken on another machine with no let-back-in");
    assert_eq!(erased.take_line(&back.line, &after, &crate::acts::Mover { let_back_in: Some(id("third")), ..person(id("first")) }).unwrap_err().word, words::PERSON_ERASED, "let back in for another person only");
    assert_eq!(erased.take_line(&back.line, &after, &crate::acts::Mover { let_back_in: Some(id("second")), ..person(id("first")) }).unwrap(), back.roster, "taken for exactly the person let back in");
}
