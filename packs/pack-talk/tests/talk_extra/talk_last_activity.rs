//! `talk.read.last_activity`: for each room asked, in that order, the moment of the newest turn the caller is shown.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use laboratory::*;
use pack_talk::forms::*;
use pack_talk::verbs;

fn last(lab: &mut Lab, who: LetIn, at: Place, rooms: &[Room]) -> Vec<Option<Moment>> {
    let rooms: Vec<Id> = rooms.iter().map(|room| room.id).collect();
    let args = ReadLastActivityArgs {
        rooms: rooms.clone(),
    };
    let answer = lab.call_at(at, Some(who.key), verbs::READ_LAST_ACTIVITY, &args);
    let told: LastActivities = decode(&done(answer, &verbs::READ_LAST_ACTIVITY).0);
    assert_eq!(told.rooms.iter().map(|r| r.room).collect::<Vec<_>>(), rooms);
    told.rooms.iter().map(|r| r.last_activity_at).collect()
}

/// One who left is given the newest turn of before; a room the caller is not in, or asked for at another place, gives
/// none; the same with the room's index and without it.
#[test]
fn a_turn_the_caller_is_not_shown_never_gives_its_moment_and_a_room_it_cannot_read_gives_none() {
    for indexed in [true, false] {
        let mut lab = Lab::open();
        let (a, c) = (lab.room, lab.make_room(world("room c")));
        let (stays, left) = (lab.person("stays"), lab.person("left"));
        pack_talk::writes_room_index(indexed);
        let mut post = |lab: &mut Lab| {
            let turn = lab.post(None, lab.to(&[]), "words").turn;
            lab.vault.machine.later(1_000);
            lab.read_turn(None, turn).turn.unwrap().row.at
        };
        let before = post(&mut lab);
        lab.leave(left);
        let after = post(&mut lab);
        lab.enter(c);
        let member = lab.person("of room c");
        let elsewhere = post(&mut lab);
        pack_talk::writes_room_index(true);
        assert_eq!(last(&mut lab, stays, a.place, &[a, c]), [Some(after), None]);
        assert_eq!(last(&mut lab, left, a.place, &[c, a]), [None, Some(before)]);
        assert_eq!(
            last(&mut lab, member, c.place, &[a, c]),
            [None, Some(elsewhere)]
        );
    }
}

#[test]
fn newest_turn_at_includes_visible_private_thread_turns_in_by_place_index() {
    let mut lab = Lab::open();
    let home = lab.room.place;
    let room = lab.make_room(inside(home, "trunk"));
    lab.enter(room);
    let [member, other] = ["member", "other"].map(|label| {
        let person = lab.vault.let_in(label, Some(home));
        lab.join(person);
        person
    });
    let anchor = lab.post(None, lab.to(&[]), "trunk").turn;
    let trunk = lab.read_turn(None, anchor).turn.unwrap().row.at;
    assert!(!lab.rows(&pack_talk::kinds::ROOM_INDEX).is_empty());

    lab.vault.machine.later(1_000);
    let at = inside(home, "private");
    lab.private_thread(at, member);
    let reply = TurnPlacing {
        thread: Some(anchor),
        ..placing(room.id, Some(anchor))
    };
    let post = turn(reply, "private reply");
    let answer = lab.call_at(at, Some(member.key), verbs::TURN_POST, &post);
    let (_, receipt) = done(answer, &verbs::TURN_POST);
    assert!(receipt.at > trunk);
    assert!(
        receipt
            .changed
            .iter()
            .any(|key| key.table == pack_talk::kinds::ROOM_BY_PLACE)
    );

    assert_eq!(last(&mut lab, member, at, &[room]), [Some(receipt.at)]);
    assert_eq!(last(&mut lab, other, at, &[room]), [None]);
    assert_eq!(last(&mut lab, member, room.place, &[room]), [Some(trunk)]);
}
