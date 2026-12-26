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
