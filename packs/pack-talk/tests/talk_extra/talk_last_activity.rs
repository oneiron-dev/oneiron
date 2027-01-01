//! `talk.read.last_activity`: for each room asked, in that order, the moment of the newest turn the caller is shown.

use super::publisher::observe;
use crate::history::{child_room, reply_to};
use crate::laboratory::*;
use core_pack_api::VerbPattern;
use pack_talk::forms::*;
use pack_talk::kept_forms::conversation_row_key;
use pack_talk::verbs;

fn last(lab: &mut Lab, who: LetIn, at: Place, rooms: &[Room]) -> Vec<Option<Moment>> {
    let rooms: Vec<Id> = rooms.iter().map(|room| room.id).collect();
    let args = ReadLastActivityArgs {
        rooms: rooms.clone(),
    };
    let told: LastActivities = lab.done_at(at, Some(who.key), verbs::READ_LAST_ACTIVITY, &args);
    assert_eq!(told.rooms.iter().map(|r| r.room).collect::<Vec<_>>(), rooms);
    told.rooms.iter().map(|r| r.last_activity_at).collect()
}

#[test]
fn a_turn_the_caller_is_not_shown_never_gives_its_moment_and_a_room_it_cannot_read_gives_none() {
    for indexed in [true, false] {
        let mut lab = Lab::open();
        let (a, c) = (lab.room, lab.make_room(world("room c")));
        let (stays, left) = (lab.person("stays"), lab.person("left"));
        pack_talk::writes_room_index(indexed);
        let post = |lab: &mut Lab| {
            let turn = lab.say(None, "words").turn;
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
    let (mut lab, [member, other]) = child_room("trunk", ["member-a", "member-b"]);
    let room = lab.room;
    let anchor = lab.say(None, "trunk").turn;
    let trunk = lab.read_turn(None, anchor).turn.unwrap().row.at;
    assert!(!lab.rows(&pack_talk::kinds::ROOM_INDEX).is_empty());

    lab.vault.machine.later(1_000);
    let at = inside(world("home"), "private");
    lab.private_thread(at, [member]);
    let reply = reply_to(room.id, anchor, anchor);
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

#[test]
fn newest_turn_at_reads_by_place_index_not_legacy_room_index_when_marker_covers_place() {
    let mut lab = observe(vec![VerbPattern::Exact(verbs::READ_LAST_ACTIVITY)]);
    let room = lab.room;
    let home = room.place;
    let member = lab.vault.let_in("member", Some(home));
    lab.join(member);

    let anchor = lab.say(None, "trunk").turn;
    let trunk = lab.read_turn(None, anchor).turn.unwrap().row.at;
    assert!(!lab.rows(&pack_talk::kinds::ROOM_INDEX).is_empty());
    assert!(!lab.rows(&pack_talk::kinds::ROOM_BY_PLACE).is_empty());

    let conv = conversation_row_key(room.id).key;
    for (label, at) in [("home", home), ("inside(home, sub)", inside(home, "sub"))] {
        let args = ReadLastActivityArgs {
            rooms: vec![room.id],
        };
        let answer = lab.call_at(at, Some(member.key), verbs::READ_LAST_ACTIVITY, &args);
        let (bytes, receipt) = done(answer, &verbs::READ_LAST_ACTIVITY);
        let told: LastActivities = decode(&bytes);
        assert_eq!(told.rooms.len(), 1);
        let newest = &told.rooms[0];
        assert_eq!(
            (newest.room, newest.last_activity_at),
            (room.id, Some(trunk)),
            "{label}"
        );
        let rows = lab.served(&receipt);
        use pack_talk::kinds::{ROOM_BY_PLACE, ROOM_INDEX};
        assert!(
            rows.iter().any(|k| k.table == ROOM_BY_PLACE
                && k.key
                    .strip_prefix(conv.as_slice())
                    .and_then(|s| s.strip_prefix(b"/by_place/p/"))
                    .and_then(|s| s.get(33..))
                    .is_some_and(|tail| tail.starts_with(b"/d/"))),
            "missing newest-by-place row at {label}"
        );
        let marker = [conv.as_slice(), b"/index"].concat();
        let legacy: Vec<_> = rows.iter().filter(|k| k.table == ROOM_INDEX).collect();
        assert!(
            !legacy.is_empty() && legacy.iter().all(|k| k.key == marker),
            "{label}: {legacy:?}"
        );
    }
}
