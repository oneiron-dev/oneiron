//! A room's status in its log: who may set it, what it leaves alone, and how two machines meet.

use crate::acts::{RosterActs, Rosters};
use crate::log::RoomStatus::{Active, Archived};
use crate::log::{Basis, Change, ChangeWhat, History, RoomStatus};
use crate::roles::{ADMIN, MEMBER, OWNER, RoomRoles};
use crate::room::{RoomRoster, RoomState};
use crate::test_values::{human, id, person};
use crate::thread::PrivateThread;
use crate::two_threads::{act, room_of_three};
use crate::{Axis, Moment, Place, VaultStanding, words};
use core_base::register::{Name, WORD_NO_SUCH_MOVE};
use core_rows::act::FoldRule;
use proptest::prelude::*;

/// The maker, a second member who may set roles too, and one of each role that may not.
fn room() -> RoomRoster {
    let first = human(id("first"));
    let place = Place::whole_world(id("world"));
    let made = RoomRoster::make(id("room"), place, RoomRoles::shipped(), &first, Moment(1));
    let mut room = made.unwrap().roster;
    for (who, role, at) in [
        ("owner", OWNER, 2),
        ("admin", ADMIN, 3),
        ("member", MEMBER, 4),
    ] {
        let added = room.add(&first, id(who), History::Full, Some(role), Moment(at));
        room = added.unwrap().roster;
    }
    room
}

fn tried(
    room: &RoomRoster,
    who: &str,
    standing: VaultStanding,
    status: RoomStatus,
) -> Result<Option<RoomRoster>, Name> {
    room.set_status_by(&human(id(who)), standing, status)
        .map(|changed| changed.map(|c| c.roster))
        .map_err(|refusal| refusal.word)
}

fn set(room: &RoomRoster, who: &str, status: RoomStatus) -> RoomRoster {
    let changed = tried(room, who, VaultStanding::Other, status);
    changed.unwrap().expect("another status")
}

#[test]
fn whoever_sets_the_roles_sets_the_status_and_it_moves_nobody() {
    let other = VaultStanding::Other;
    let room = room();
    assert_eq!(room.status(), None, "never archived");
    assert_eq!(
        tried(&room, "owner", other, Active),
        Ok(None),
        "it is active already"
    );
    let archived = tried(&room, "owner", other, Archived).unwrap().unwrap();
    assert_eq!(archived.status(), Some(Archived));
    assert_eq!(tried(&archived, "first", other, Archived), Ok(None));
    let restored = tried(&archived, "first", other, Active).unwrap().unwrap();
    assert_eq!(restored.status(), Some(Active));
    for after in [&archived, &restored] {
        assert_eq!(after.roster(), room.roster());
        assert_eq!(after.state_of(&id("room")), RoomState::NotIn);
        assert_eq!(
            after.sights_of(&id("member")),
            room.sights_of(&id("member"))
        );
        assert_eq!(&RoomRoster::from_bytes(&after.to_bytes()).unwrap(), after);
    }
    // Who may not is told so first, whatever the room's status is.
    for (who, standing, word) in [
        ("admin", VaultStanding::Admin, words::ROLE_LACKS_POWER),
        ("member", other, words::ROLE_LACKS_POWER),
        ("outside", other, words::NOT_A_MEMBER),
    ] {
        for status in [Active, Archived] {
            assert_eq!(tried(&archived, who, standing, status), Err(word.clone()));
        }
    }
    // The vault's Owner, as for every move of a room, need not be in it.
    let by_the_owner = tried(&room, "outside", VaultStanding::Owner, Archived);
    assert_eq!(by_the_owner.unwrap().unwrap().status(), Some(Archived));
}

#[test]
fn a_status_line_is_judged_again_where_it_arrives() {
    let room = room();
    let written_at = |at: u64, who: &str, on: Basis, of: &str, status: RoomStatus| -> Change {
        let what = ChangeWhat::SetStatus {
            room: id(of),
            status,
        };
        room.log().write(Moment(at), id(who), on, what).1
    };
    // The room's last line was written at 4.
    let written =
        |who: &str, on: Basis, of: &str, status: RoomStatus| written_at(4, who, on, of, status);
    let took = |line: &Change, who: &str, standing: VaultStanding| {
        let mover = crate::acts::Mover {
            standing,
            ..person(id(who))
        };
        room.take_line(line, line.knew(), &mover)
            .map(|room| room.status())
            .map_err(|refusal| refusal.word)
    };
    let (other, owner) = (VaultStanding::Other, VaultStanding::Owner);
    let good = written("owner", Basis::Roster, "room", Archived);
    assert_eq!(took(&good, "owner", other), Ok(Some(Archived)));
    let outside = written("outside", Basis::Outside, "room", Archived);
    assert_eq!(took(&outside, "outside", owner), Ok(Some(Archived)));
    assert_eq!(took(&outside, "outside", other), Err(words::NOT_A_MEMBER));
    let no_power = written("member", Basis::Roster, "room", Archived);
    assert_eq!(
        took(&no_power, "member", other),
        Err(words::ROLE_LACKS_POWER)
    );
    let already = written("owner", Basis::Roster, "room", Active);
    assert_eq!(took(&already, "owner", other), Err(words::LOG_LINE_ALTERED));
    let later = written_at(5, "owner", Basis::Roster, "room", Archived);
    assert_eq!(took(&later, "owner", other), Err(words::LOG_LINE_ALTERED));
    let of_another = written("owner", Basis::Roster, "another room", Archived);
    assert_eq!(
        took(&of_another, "owner", other),
        Err(words::LOG_LINE_ALTERED)
    );
}

#[test]
fn a_private_thread_takes_no_status() {
    let place = Place {
        relationship: Axis::One(id("thread")),
        ..Place::whole_world(id("world"))
    };
    let first = human(id("first"));
    let started = PrivateThread::start(id("thread"), id("room"), place, &first, Moment(1));
    let thread = started.unwrap().roster;
    let what = ChangeWhat::SetStatus {
        room: id("thread"),
        status: Archived,
    };
    let (_, line) = thread
        .log()
        .write(Moment(2), id("first"), Basis::Roster, what);
    let refused = thread.take_line(&line, line.knew(), &person(id("first")));
    assert_eq!(refused.unwrap_err().word, WORD_NO_SUCH_MOVE);
}

#[test]
fn a_status_falls_with_a_footing_taken_away_apart_from_it() {
    let room = room();
    let first = human(id("first"));
    let removed = room.remove(&first, id("owner"), Moment(5)).unwrap().roster;
    let archived = set(&room, "owner", Archived);
    for met in [removed.merge(&archived), archived.merge(&removed)] {
        let met = met.unwrap();
        assert_eq!(met.state_of(&id("owner")), RoomState::Out);
        assert_eq!(met.status(), None, "it was set on a footing that is gone");
    }
    // A removal that knew of the status leaves it standing: it was good when it was set.
    let later = archived
        .remove(&first, id("owner"), Moment(6))
        .unwrap()
        .roster;
    assert_eq!(later.status(), Some(Archived));
}

#[test]
fn the_fold_takes_the_status_and_no_owner_opening_is_named_for_it() {
    let (made, second, third) = room_of_three();
    let first = human(id("first"));
    let standing = VaultStanding::Other;
    let archived = third.roster.set_status_by(&first, standing, Archived);
    let archived = archived.unwrap().unwrap();
    let a = act(1, "first", made.as_act(), &[]);
    let b = act(2, "first", second.as_act(), &[&a]);
    let c = act(3, "first", third.as_act(), &[&b]);
    let d = act(4, "first", archived.as_act(), &[&c]);
    let mut part = Rosters::default();
    for one in [&a, &b, &c, &d] {
        let mover = person(id("first"));
        RosterActs.fold_act(&mut part, one, &mover).unwrap();
    }
    let room = &part.rooms[&archived.roster.room()];
    assert_eq!(room, &archived.roster);
    assert_eq!(room.status(), Some(Archived));
    assert_eq!(part.owner_open_act(&d), None);
}

/// The room after one change of its status by each of `by`.
fn changed(mut room: RoomRoster, by: &[bool]) -> RoomRoster {
    for first in by {
        let status = match room.status() {
            Some(Archived) => Active,
            _ => Archived,
        };
        room = set(&room, if *first { "first" } else { "owner" }, status);
    }
    room
}

fn by() -> impl Strategy<Value = Vec<bool>> {
    proptest::collection::vec(any::<bool>(), 0..4)
}

proptest! {
    /// Two machines that changed the status without knowing of each other agree once they meet.
    /// The same change by the same person is one line. After the last line they share: where only
    /// one changed it, its status stands; where both did, an archive stands until a restore that
    /// knew of it. Nobody's membership moves.
    #[test]
    fn two_machines_meet_in_one_status(before in by(), here in by(), there in by()) {
        let base = changed(room(), &before);
        let (a, b) = (changed(base.clone(), &here), changed(base.clone(), &there));
        let met = a.merge(&b).unwrap();
        prop_assert_eq!(&met, &b.merge(&a).unwrap());
        prop_assert_eq!(&met, &met.merge(&a).unwrap());
        prop_assert_eq!(met.roster(), base.roster());
        let shared = here.iter().zip(&there).take_while(|(x, y)| x == y).count();
        let expected = match (here.len() == shared, there.len() == shared) {
            (true, _) => b.status(),
            (_, true) => a.status(),
            _ => a.status().max(b.status()),
        };
        prop_assert_eq!(met.status(), expected);
        if expected == Some(Archived) {
            prop_assert_eq!(set(&met, "first", Active).status(), Some(Active));
        }
    }
}
