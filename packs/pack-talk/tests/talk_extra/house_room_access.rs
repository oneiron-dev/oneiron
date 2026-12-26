//! Who reads a room at the root of the house: a Grant that reaches the whole world opens no room its holder is not in,
//! and a room shows itself only at a place its turns are seen from.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_a::project::READ_SEATS;
use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, History, START_THREAD, ThreadAdd};
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
use core_pack_api::rows::scope::Window;
use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::{powers, verbs, words};
use serde::Deserialize;
use std::collections::BTreeSet;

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

#[derive(Debug, Deserialize)]
struct ProjectSeats {
    lead: Option<Id>,
    board: Vec<Id>,
    members: Vec<Id>,
    #[allow(dead_code)]
    parents: Vec<Id>,
}

fn default_house_place() -> Place {
    core_vault::log::log_place()
}

fn house_roster_in_now(lab: &mut Lab, house: Room) -> BTreeSet<Id> {
    let roster: Option<ScopeRoster> = lab.vault.owner(
        READ_ROSTER,
        &ScopeRosterQuery {
            of: house.id,
            within: Window::ALWAYS,
            labels: false,
        },
        house.place,
    );
    roster
        .expect("owner reads house room roster")
        .members
        .into_iter()
        .filter(|m| m.in_now)
        .map(|m| m.who)
        .collect()
}

fn admit_agent_without_join(lab: &mut Lab, label: &str) -> LetIn {
    let agent = lab.vault.let_in_agent(label, None);
    lab.vault.name_agent(agent.person);
    agent
}

/// Vault with a house room at the default place: admitting a new agent puts it on the house room's
/// roster with its role-free Talk Grant (no separate room-join act), lets it read and post with its
/// own key, and grants no project seat or access to child rooms.
#[test]
fn admitted_agent_automatically_joins_existing_house_room_and_stays_isolated() {
    let mut lab = Lab::open();
    let house_place = default_house_place();
    let house = lab.make_room(house_place);
    lab.enter(house);
    let welcome = lab.post(None, lab.to(&[]), "welcome home");

    let child = lab.make_room(inside(house_place, "other company"));
    let proj_place = lab.vault.start_project("child proj", house_place.world);
    let Axis::One(proj_id) = proj_place.project else {
        panic!("expected started project place");
    };
    let proj_room = lab.make_room(proj_place);

    lab.enter(child);
    let secret_child = lab.post(None, lab.to(&[]), "private child turn").turn;
    lab.enter(proj_room);
    let secret_proj = lab.post(None, lab.to(&[]), "private project turn").turn;
    lab.enter(house);

    // Admit a new agent with NO `scope.add_to_room` and NO `grant.give`.
    let agent = admit_agent_without_join(&mut lab, "auto-house-agent");
    assert_eq!(
        house_roster_in_now(&mut lab, house),
        [lab.owner, agent.person.0].into()
    );

    // Exactly one standing root Grant: role-free, Ordinary, At(house_place), Talk read+post.
    let root_grants: Vec<_> = lab
        .vault
        .standing_grants()
        .into_iter()
        .filter(|g| {
            g.holder == Holder::person(agent.person)
                && (g.reach == Reach::Vault || g.reach == Reach::At(house_place))
        })
        .collect();
    assert_eq!(root_grants.len(), 1, "{root_grants:?}");
    assert_eq!(root_grants[0].role, None);
    assert_eq!(root_grants[0].kind, GrantKind::Ordinary);
    assert_eq!(root_grants[0].reach, Reach::At(house_place));
    assert_eq!(
        root_grants[0].powers,
        [powers::READ, powers::POST].into_iter().collect()
    );

    // Reads and posts in the house room with its own key.
    assert_eq!(texts(&lab.page(Some(agent.key))), ["welcome home"]);
    let posted = lab.post(Some(agent.key), lab.to(&[]), "agent reporting in");
    assert_ne!(posted.turn, welcome.turn);
    assert_eq!(
        texts(&lab.page(Some(agent.key))),
        ["welcome home", "agent reporting in"]
    );
    assert_eq!(
        lab.read_turn(Some(agent.key), posted.turn)
            .turn
            .map(|t| t.turn),
        Some(posted.turn)
    );

    // Grants no project seat and no access to child relationship or started project rooms.
    let seats: Option<ProjectSeats> = lab.vault.owner(READ_SEATS, &proj_id, proj_place);
    let seats = seats.expect("started project has seats");
    assert!(
        !seats.members.contains(&agent.person.0)
            && !seats.board.contains(&agent.person.0)
            && seats.lead != Some(agent.person.0)
    );
    for (target, secret) in [(child, secret_child), (proj_room, secret_proj)] {
        lab.enter(target);
        let empty = lab.page(Some(agent.key));
        assert!(empty.turns.is_empty() && empty.head.is_none());
        hidden_at(&mut lab, target.place, agent, secret);
        assert_eq!(
            lab.refused(Some(agent.key), verbs::TURN_POST, &turn_in(target.id)),
            words::NOT_IN_ROOM
        );
    }

    // Reopening the vault preserves automatic membership and access.
    lab.enter(house);
    lab.vault.reopen();
    assert_eq!(
        house_roster_in_now(&mut lab, house),
        [lab.owner, agent.person.0].into()
    );
    let reopened = lab.post(Some(agent.key), lab.to(&[]), "after reopen");
    assert_ne!(reopened.turn, posted.turn);
}

/// An agent admitted BEFORE the house room exists joins automatically once the house room is made.
#[test]
fn preexisting_agent_automatically_joins_house_room_when_created() {
    let mut lab = Lab::open();
    let house_place = default_house_place();

    let agent = admit_agent_without_join(&mut lab, "preexisting-agent");
    assert!(
        lab.vault
            .standing_grants()
            .into_iter()
            .all(|g| g.holder != Holder::person(agent.person)),
        "no house-room Grant before the house room exists"
    );

    let house = lab.make_room(house_place);
    lab.enter(house);
    assert_eq!(
        house_roster_in_now(&mut lab, house),
        [lab.owner, agent.person.0].into()
    );

    let opened = lab.post(None, lab.to(&[]), "house opened");
    assert_eq!(texts(&lab.page(Some(agent.key))), ["house opened"]);
    let reply = lab.post(Some(agent.key), lab.to(&[]), "preexisting agent speaking");
    assert_ne!(reply.turn, opened.turn);
    assert_eq!(
        texts(&lab.page(Some(agent.key))),
        ["house opened", "preexisting agent speaking"]
    );
}

/// Removing an agent from the vault takes it off the house room's roster and refuses reads/posts
/// immediately while leaving other admitted agents unaffected.
#[test]
fn removed_from_vault_agent_is_immediately_off_house_room_and_refused() {
    let mut lab = Lab::open();
    let house = lab.make_room(default_house_place());
    lab.enter(house);

    let victim = admit_agent_without_join(&mut lab, "removed-vault-agent");
    let survivor = admit_agent_without_join(&mut lab, "surviving-vault-agent");
    let first = lab.post(Some(victim.key), lab.to(&[]), "before removal");
    assert_eq!(
        house_roster_in_now(&mut lab, house),
        [lab.owner, victim.person.0, survivor.person.0].into()
    );

    lab.vault.remove_person(victim.person);
    assert_eq!(
        house_roster_in_now(&mut lab, house),
        [lab.owner, survivor.person.0].into()
    );
    assert!(
        lab.vault
            .standing_grants()
            .into_iter()
            .all(|g| g.holder != Holder::person(victim.person)),
        "removed agent holds no standing Grant"
    );

    let read_args = ReadRoomArgs {
        room: house.id,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    let _ = lab.refused(Some(victim.key), verbs::READ_ROOM, &read_args);
    let _ = lab.refused(
        Some(victim.key),
        verbs::READ_TURN,
        &ReadTurnArgs {
            room: house.id,
            turn: first.turn,
        },
    );
    let _ = lab.refused(Some(victim.key), verbs::TURN_POST, &turn_in(house.id));

    let next = lab.post(Some(survivor.key), lab.to(&[]), "survivor continues");
    assert_ne!(next.turn, first.turn);
    assert_eq!(
        texts(&lab.page(Some(survivor.key))),
        ["before removal", "survivor continues"]
    );
}

/// An unadmitted / external key cannot read or post in the house room.
#[test]
fn unadmitted_external_key_cannot_read_or_post_in_house_room() {
    let mut lab = Lab::open();
    let house = lab.make_room(default_house_place());
    lab.enter(house);
    let owner_turn = lab.post(None, lab.to(&[]), "owner house words");

    let external = lab.vault.unadmitted_key();
    let read_args = ReadRoomArgs {
        room: house.id,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    let _ = lab.refused(Some(external), verbs::READ_ROOM, &read_args);
    let _ = lab.refused(
        Some(external),
        verbs::READ_TURN,
        &ReadTurnArgs {
            room: house.id,
            turn: owner_turn.turn,
        },
    );
    let _ = lab.refused(Some(external), verbs::TURN_POST, &turn_in(house.id));
    assert_eq!(texts(&lab.page(None)), ["owner house words"]);
}

/// An agent removed from the house room by `scope.remove_from_room` while staying in the vault
/// stays out when another agent is admitted, until explicitly added back.
#[test]
fn owner_removed_house_room_agent_stays_out_when_another_agent_is_admitted() {
    let mut lab = Lab::open();
    let house = lab.make_room(default_house_place());
    lab.enter(house);

    let agent_a = admit_agent_without_join(&mut lab, "house-removed-a");
    let first = lab.post(Some(agent_a.key), lab.to(&[]), "a before removal");
    assert_eq!(
        house_roster_in_now(&mut lab, house),
        [lab.owner, agent_a.person.0].into()
    );

    lab.vault.machine.later(1_000);
    lab.leave(agent_a);
    assert_eq!(house_roster_in_now(&mut lab, house), [lab.owner].into());
    let read_args = ReadRoomArgs {
        room: house.id,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    let _ = lab.refused(Some(agent_a.key), verbs::READ_ROOM, &read_args);
    let _ = lab.refused(Some(agent_a.key), verbs::TURN_POST, &turn_in(house.id));

    // Admitting agent B adds B and does NOT bring A back.
    let agent_b = admit_agent_without_join(&mut lab, "house-newcomer-b");
    assert_eq!(
        house_roster_in_now(&mut lab, house),
        [lab.owner, agent_b.person.0].into()
    );
    let b_post = lab.post(Some(agent_b.key), lab.to(&[]), "b speaking in house");
    assert_ne!(b_post.turn, first.turn);
    assert_eq!(
        texts(&lab.page(Some(agent_b.key))),
        ["a before removal", "b speaking in house"]
    );
    let _ = lab.refused(Some(agent_a.key), verbs::READ_ROOM, &read_args);
    let _ = lab.refused(Some(agent_a.key), verbs::TURN_POST, &turn_in(house.id));

    // Explicit `scope.add_to_room` brings A back.
    lab.join(agent_a);
    assert_eq!(
        house_roster_in_now(&mut lab, house),
        [lab.owner, agent_a.person.0, agent_b.person.0].into()
    );
    let back = lab.post(Some(agent_a.key), lab.to(&[]), "a welcomed back");
    assert_ne!(back.turn, b_post.turn);
}

/// Fix 1 regression: a trunk post (`placing.thread = None`) at a private thread's disjoint place
/// MUST refuse cleanly with `talk.not_in_room` (both in an empty room with no trunk turns yet and
/// in a populated room), writing zero room-wide rows; and `AskAgain`, `HeadMove`, `SessionClose`,
/// and `React` at a private thread's place never write `TABLE_CONVERSATION`, `talk.head`, or
/// room-wide index markers there.
#[test]
fn trunk_post_and_room_wide_writes_at_private_thread_place_refuse_not_in_room() {
    use core_pack_api::rows::conversation::{TABLE_CONVERSATION, TABLE_TURN};
    use pack_talk::kinds;

    let mut lab = Lab::open();
    let room = lab.make_room(inside(world("home"), "empty-room"));
    lab.enter(room);
    let a = lab.vault.let_in("thread-member-a", Some(world("home")));
    let b = lab.vault.let_in("thread-member-b", Some(world("home")));
    lab.join(a);
    lab.join(b);
    for who in [a, b] {
        lab.vault.give(
            Holder::person(who.person),
            None,
            TALKS,
            Reach::At(world("home")),
        );
    }

    let thread_place = inside(world("home"), "private-thread-disjoint");
    let thread: Id = decode(&lab.owner_placed(START_THREAD, thread_place, &room.id));
    for who in [a.person.0, b.person.0] {
        lab.owner_placed(
            ADD_TO_THREAD,
            thread_place,
            &ThreadAdd {
                thread,
                who,
                history: History::Full,
            },
        );
    }

    let rows_at = |lab: &mut Lab, table: &Name, place: Place| -> usize {
        lab.rows(table)
            .values()
            .filter(|row| row.place == place)
            .count()
    };

    // 1. Empty room (NO trunk turns yet): trunk post at private thread's place must refuse
    // cleanly with `talk.not_in_room` and write ZERO rows.
    let trunk_post = turn(placing(room.id, None), "illegal trunk at thread place");
    let ans_empty = lab.call_at(thread_place, Some(a.key), verbs::TURN_POST, &trunk_post);
    assert_eq!(
        word(ans_empty),
        words::NOT_IN_ROOM,
        "trunk post in empty room at private thread place must refuse talk.not_in_room"
    );
    for table in [
        &TABLE_CONVERSATION,
        &TABLE_TURN,
        &kinds::HEAD,
        &kinds::ROOM_INDEX,
        &kinds::ROOM_BY_PLACE,
    ] {
        assert_eq!(
            rows_at(&mut lab, table, thread_place),
            0,
            "no {table} row written at thread_place"
        );
    }

    // Subsequent trunk post at `room.place` must succeed cleanly (room was NOT bricked).
    let anchor = lab
        .post(Some(a.key), lab.to(&[]), "first real trunk turn")
        .turn;
    assert_eq!(texts(&lab.page(Some(b.key))), ["first real trunk turn"]);

    // 2. Populated room: trunk post (`placing.thread = None`) at private thread's place must
    // still refuse cleanly with `talk.not_in_room` (NOT `gate.kept_row_outside_its_reading`).
    let ans_pop = lab.call_at(thread_place, Some(a.key), verbs::TURN_POST, &trunk_post);
    assert_eq!(
        word(ans_pop),
        words::NOT_IN_ROOM,
        "trunk post in populated room at private thread place must refuse talk.not_in_room"
    );

    // Legitimate private-thread post (`placing.thread = Some(anchor)`) succeeds.
    let thread_post = turn(
        TurnPlacing {
            thread: Some(anchor),
            ..placing(room.id, Some(anchor))
        },
        "legitimate private thread turn",
    );
    let posted: Posted = decode(
        &done(
            lab.call_at(thread_place, Some(a.key), verbs::TURN_POST, &thread_post),
            &verbs::TURN_POST,
        )
        .0,
    );

    // 3. Audit `AskAgain`, `HeadMove`, `SessionClose`, and `React` at the private thread's place:
    // none may write `TABLE_CONVERSATION`, `talk.head`, or room-wide index markers there.
    let ask_again = AskAgainArgs {
        room: room.id,
        ask: AskAgain {
            turn: posted.turn,
            how: AskHow::MakeAgain,
        },
    };
    assert_eq!(
        word(lab.call_at(thread_place, Some(b.key), verbs::TURN_ASK_AGAIN, &ask_again)),
        words::NOT_IN_ROOM,
        "AskAgain at private thread place must refuse talk.not_in_room"
    );

    let head_move_trunk = HeadMoveArgs {
        room: room.id,
        from: None,
        to: anchor,
    };
    assert_eq!(
        word(lab.call_at(
            thread_place,
            Some(a.key),
            verbs::HEAD_MOVE,
            &head_move_trunk
        )),
        words::LINK_REFUSED,
        "HeadMove targeting trunk turn at private thread place must refuse"
    );
    let head_move_thread = HeadMoveArgs {
        room: room.id,
        from: None,
        to: posted.turn,
    };
    assert_eq!(
        word(lab.call_at(
            thread_place,
            Some(a.key),
            verbs::HEAD_MOVE,
            &head_move_thread
        )),
        words::SHAPE_REFUSED,
        "HeadMove targeting thread turn at private thread place must refuse"
    );

    let session_close = SessionCloseArgs { room: room.id };
    assert_eq!(
        word(lab.call_at(
            thread_place,
            Some(a.key),
            verbs::SESSION_CLOSE,
            &session_close
        )),
        words::NOT_IN_ROOM,
        "SessionClose at private thread place must refuse talk.not_in_room"
    );

    let react_trunk = ReactionArgs {
        room: room.id,
        turn: anchor,
        message: None,
        mark: "+1".into(),
    };
    assert_eq!(
        word(lab.call_at(thread_place, Some(a.key), verbs::REACTION_PUT, &react_trunk)),
        words::LINK_REFUSED,
        "React on trunk turn at private thread place must refuse"
    );
    let react_thread = ReactionArgs {
        room: room.id,
        turn: posted.turn,
        message: None,
        mark: "+1".into(),
    };
    let reacted: Reacted = decode(
        &done(
            lab.call_at(
                thread_place,
                Some(a.key),
                verbs::REACTION_PUT,
                &react_thread,
            ),
            &verbs::REACTION_PUT,
        )
        .0,
    );
    assert!(reacted.stands && reacted.written);

    for table in [&TABLE_CONVERSATION, &kinds::HEAD, &kinds::ROOM_INDEX] {
        assert_eq!(
            rows_at(&mut lab, table, thread_place),
            0,
            "no room-wide {table} row may ever sit at thread_place"
        );
    }
}
