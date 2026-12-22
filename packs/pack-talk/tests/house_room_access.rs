//! Who reads a room at the root of the house: a Grant that reaches the whole world opens no room its holder is not in,
//! and a room shows itself only at a place its turns are seen from.

mod laboratory;

use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, History, START_THREAD, ThreadAdd};
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::{Holder, Reach};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::{powers, verbs, words};

const TALKS: &[Name] = &[powers::READ, powers::POST];

/// Every read of `turn` or of what hangs on it, by `who` at `at`.
fn sub_reads(lab: &mut Lab, at: Place, who: LetIn, turn: Id) -> Vec<(Name, CallAnswer)> {
    let (room, after, rows, key) = (lab.room.id, None, None, Some(who.key));
    let thread = ReadThreadArgs {
        room,
        thread: turn,
        after,
        rows,
    };
    let replies = ReadRepliesArgs {
        room,
        turn,
        after,
        rows,
    };
    let span = ReadSpanArgs {
        room,
        after: turn,
        through: turn,
        session: None,
        include_forks: false,
    };
    let models = ReadTurnModelsArgs {
        room,
        thread: Some(turn),
        after,
    };
    vec![
        (
            verbs::READ_THREAD,
            lab.call_at(at, key, verbs::READ_THREAD, &thread),
        ),
        (
            verbs::READ_REPLIES,
            lab.call_at(at, key, verbs::READ_REPLIES, &replies),
        ),
        (
            verbs::READ_SPAN,
            lab.call_at(at, key, verbs::READ_SPAN, &span),
        ),
        (
            verbs::READ_TURN_MODELS,
            lab.call_at(at, key, verbs::READ_TURN_MODELS, &models),
        ),
    ]
}

/// The turn cannot be read there, nor anything that hangs on it.
fn hidden_at(lab: &mut Lab, at: Place, who: LetIn, turn: Id) {
    let room = lab.room.id;
    let read = lab.call_at(
        at,
        Some(who.key),
        verbs::READ_TURN,
        &ReadTurnArgs { room, turn },
    );
    assert_eq!(word(read), words::NOT_IN_ROOM);
    for (verb, answer) in sub_reads(lab, at, who, turn) {
        assert_eq!(word(answer), words::NOT_IN_ROOM, "{verb}");
    }
}

fn shown_at(lab: &mut Lab, at: Place, who: LetIn, turn: Id) {
    let room = lab.room.id;
    let read = lab.call_at(
        at,
        Some(who.key),
        verbs::READ_TURN,
        &ReadTurnArgs { room, turn },
    );
    let read: TurnRead = decode(&done(read, &verbs::READ_TURN).0);
    assert_eq!(read.turn.unwrap().turn, turn);
}

/// In the house room, with talk's powers over the whole world: another company's room and a project's are closed.
#[test]
fn nonmember_with_root_talk_grant_is_isolated_from_child_relationship_and_started_project_rooms() {
    let mut lab = Lab::open();
    let house = lab.room;
    let seat = lab.agent("house seat", TALKS);
    let child = lab.make_room(inside(house.place, "another company"));
    let project = lab.vault.start_project("company b", house.place.world);
    let project = lab.make_room(project);
    for room in [child, project] {
        lab.enter(room);
        let member = lab.person(&format!("member of {:?}", room.id));
        let turn = lab.post(None, lab.to(&[]), "for the room alone").turn;
        for at in [room.place, house.place] {
            hidden_at(&mut lab, at, seat, turn);
            let key = Some(seat.key);
            let post = laboratory::turn(placing(room.id, None), "intrusion");
            assert_eq!(
                word(lab.call_at(at, key, verbs::TURN_POST, &post)),
                words::NOT_IN_ROOM
            );
            let moved = HeadMoveArgs {
                room: room.id,
                from: None,
                to: turn,
            };
            assert_eq!(
                word(lab.call_at(at, key, verbs::HEAD_MOVE, &moved)),
                words::LINK_REFUSED
            );
            let rooms = vec![room.id];
            let last = lab.call_at(
                at,
                key,
                verbs::READ_LAST_ACTIVITY,
                &ReadLastActivityArgs { rooms },
            );
            let last: LastActivities = decode(&done(last, &verbs::READ_LAST_ACTIVITY).0);
            assert_eq!(last.rooms[0].last_activity_at, None);
            let close = SessionCloseArgs { room: room.id };
            let closed = lab.call_at(at, key, verbs::SESSION_CLOSE, &close);
            let closed: SessionClosed = decode(&done(closed, &verbs::SESSION_CLOSE).0);
            assert_eq!(closed.session, None);
        }
        let page = lab.page(Some(seat.key));
        assert!(page.turns.is_empty() && page.head.is_none());
        assert_eq!(texts(&lab.page(Some(member.key))), ["for the room alone"]);
        // The house room is posted to from its own place alone.
        let post = turn_in(house.id);
        let answer = lab.call_at(room.place, Some(seat.key), verbs::TURN_POST, &post);
        assert_eq!(word(answer), words::NOT_IN_ROOM);
    }
}

fn turn_in(room: Id) -> PostArgs {
    turn(placing(room, None), "words")
}

/// One who left still reads what he saw, and what hangs on it as empty; a span of what he never saw has no shape.
#[test]
fn former_member_empty_subreads_stay_ok() {
    let mut lab = Lab::open();
    let former = lab.agent("former", TALKS);
    let outsider = lab.vault.let_in_agent("outsider", None);
    lab.allow(outsider, TALKS);
    let seen = lab.post(None, lab.to(&[]), "before he left").turn;
    lab.vault.machine.later(1_000);
    lab.leave(former);
    lab.vault.machine.later(1_000);
    let after = lab.post(None, lab.to(&[]), "after he left").turn;
    let at = lab.room.place;
    shown_at(&mut lab, at, former, seen);
    for (verb, answer) in sub_reads(&mut lab, at, former, seen) {
        done(answer, &verb);
    }
    for (through, include_forks) in [(after, false), (seen, true)] {
        let span = ReadSpanArgs {
            room: lab.room.id,
            after: seen,
            through,
            session: None,
            include_forks,
        };
        let word = lab.refused(Some(former.key), verbs::READ_SPAN, &span);
        assert_eq!(word, words::SHAPE_REFUSED);
    }
    hidden_at(&mut lab, at, outsider, seen);
}

/// A member of a room asks for it at its own place, and not at the root nor beside it.
#[test]
fn wrong_place_subreads_refuse_not_in_room_for_child_room_member() {
    let mut lab = Lab::open();
    let root = lab.room.place;
    let child = lab.make_room(inside(root, "child"));
    lab.enter(child);
    let member = lab.agent("member", &[]);
    lab.vault
        .give(Holder::person(member.person), None, TALKS, Reach::At(root));
    let turn = lab.post(None, lab.to(&[]), "in the child's room").turn;
    shown_at(&mut lab, child.place, member, turn);
    for at in [root, inside(root, "sibling")] {
        hidden_at(&mut lab, at, member, turn);
    }
}

/// A Grant at a private thread's place shows there no turn of the room to one who is not in the thread.
#[test]
fn private_thread_non_member_cross_place_subreads_refuse_not_in_room() {
    let mut lab = Lab::open();
    let [within, without] = ["in the thread", "not in it"].map(|label| lab.agent(label, TALKS));
    let turn = lab.post(None, lab.to(&[]), "on the trunk").turn;
    let (room, at) = (lab.room.id, world("the thread"));
    let thread: Id = decode(&lab.owner_placed(START_THREAD, at, &room));
    let who = within.person.0;
    let history = History::Full;
    lab.owner_placed(
        ADD_TO_THREAD,
        at,
        &ThreadAdd {
            thread,
            who,
            history,
        },
    );
    lab.vault
        .give(Holder::person(without.person), None, TALKS, Reach::At(at));
    let home = lab.room.place;
    shown_at(&mut lab, home, without, turn);
    hidden_at(&mut lab, at, without, turn);
}

/// One who left and only ever saw a turn at a narrower place reads it there, and nothing of the room at the root.
#[test]
fn former_member_with_only_narrower_private_thread_turn_is_refused_at_root() {
    let mut lab = Lab::open();
    let before = lab.post(None, lab.to(&[]), "before he came");
    lab.vault.machine.later(1_000);
    let former = lab.vault.let_in_agent("former", None);
    lab.join_with(former.person.0, History::FromNow);
    lab.allow(former, TALKS);
    let (room, narrower) = (lab.room, inside(lab.room.place, "narrower"));
    // No verb of this build writes a turn at a place inside its room's.
    let turn = id("narrow turn");
    let row = lab.turn_row(turn, lab.owner, &before, &[], narrower, level::PRIVATE);
    let place = narrower;
    lab.enter(Room { place, ..room });
    lab.plant(vec![row]);
    lab.enter(room);
    lab.vault.machine.later(1_000);
    lab.leave(former);
    shown_at(&mut lab, narrower, former, turn);
    hidden_at(&mut lab, room.place, former, turn);
}
