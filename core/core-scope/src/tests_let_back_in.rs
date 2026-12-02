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

#[test]
fn a_person_let_back_in_is_added_to_a_room_again_by_its_own_act_and_one_still_out_stays_refused() {
    let erased = a_room_without("second");
    assert_eq!(erased.add(&human(id("first")), id("second"), History::FromNow, None, Moment(4)).unwrap_err().word, words::PERSON_ERASED, "still out");
    let back = erased.add_let_back_in(&human(id("first")), crate::VaultStanding::Other, id("second"), History::FromNow, None, Moment(4)).unwrap();
    assert_eq!(back.roster.state_of(&id("second")), RoomState::In, "added again, by the room's own act");
    let windows: Vec<Option<Moment>> = back.roster.sights_of(&id("second")).iter().map(|sight| sight.window.from).collect();
    assert_eq!(windows, [Some(Moment(4))], "from the add again only: no window from before the erasure comes back");

    // The same line, judged again on another machine: taken only when the Gate hands that People let the person back in.
    let after: Vec<ChangeId> = back.line.knew().to_vec();
    assert_eq!(erased.take_line(&back.line, &after, &person(id("first"))).unwrap_err().word, words::PERSON_ERASED);
    let taken = erased.take_line(&back.line, &after, &crate::acts::Mover { let_back_in: Some(id("second")), ..person(id("first")) }).unwrap();
    assert_eq!(taken, back.roster);

    // An add made apart from the erasure still loses to it, let back in or not (SC5).
    let base = RoomRoster::make(id("room"), Place::whole_world(id("world")), RoomRoles::shipped(), &human(id("first")), Moment(1)).unwrap().roster;
    let base = base.add(&human(id("first")), id("second"), History::Full, None, Moment(2)).unwrap().roster;
    let apart = base.leave(&human(id("second")), Moment(3)).unwrap().roster;
    let apart = apart.add(&human(id("first")), id("second"), History::FromNow, None, Moment(4)).unwrap().roster;
    let met = base.erase(id("second"), id("first"), Moment(3)).roster.merge(&apart).unwrap();
    assert_eq!(met.state_of(&id("second")), RoomState::NotIn, "the erasure wins over an add that did not know it");
}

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
    assert_eq!(erased.take_line(&back.line, &after, &person(id("first"))).unwrap_err().word, words::PERSON_ERASED);
    assert_eq!(erased.take_line(&back.line, &after, &crate::acts::Mover { let_back_in: Some(id("second")), ..person(id("first")) }).unwrap(), back.roster);
}
