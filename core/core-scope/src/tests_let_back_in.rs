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
