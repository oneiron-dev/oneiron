//! A house Grant reaches every child place. The room roster still decides membership.

use crate::history::{reply_to, texts};
use crate::laboratory::*;
use crate::scoped_reads::{room_with_two_members, sub_reads};
use core_gate::core_body::part_a::project::READ_SEATS;
use core_gate::core_body::part_a::scope::History;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
use core_pack_api::rows::scope::Window;
use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use core_vault::log::log_place;
use pack_talk::forms::*;
use pack_talk::powers;
use pack_talk::{verbs::*, words::*};
use serde::Deserialize;
use std::collections::BTreeSet;

const TALKS: &[Name] = &[powers::READ, powers::POST];

fn related(lab: &mut Lab, at: Place, who: LetIn, turn: Id) -> [(Name, CallAnswer); 4] {
    sub_reads(lab.room.id, turn, turn).map(|(verb, args)| {
        let answer = lab.call_raw(at, Some(who.key), verb.clone(), args);
        (verb, answer)
    })
}

fn hidden_at(lab: &mut Lab, at: Place, who: LetIn, turn: Id) {
    let args = ReadTurnArgs {
        room: lab.room.id,
        turn,
    };
    let read = lab.call_at(at, Some(who.key), READ_TURN, &args);
    assert_eq!(word(read), NOT_IN_ROOM);
    for (verb, answer) in related(lab, at, who, turn) {
        assert_eq!(word(answer), NOT_IN_ROOM, "{verb}");
    }
}

fn shown_at(lab: &mut Lab, at: Place, who: LetIn, turn: Id) {
    let args = ReadTurnArgs {
        room: lab.room.id,
        turn,
    };
    let read: TurnRead = lab.done_at(at, Some(who.key), READ_TURN, &args);
    assert_eq!(read.turn.unwrap().turn, turn);
}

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
        let turn = lab.say(None, "for the room alone").turn;
        for at in [room.place, house.place] {
            hidden_at(&mut lab, at, seat, turn);
            let key = Some(seat.key);
            let room = room.id;
            let moved = HeadMoveArgs {
                room,
                from: None,
                to: turn,
            };
            let post = lab.call_at(at, key, TURN_POST, &turn_in(room));
            let head = lab.call_at(at, key, HEAD_MOVE, &moved);
            assert_eq!(word(post), NOT_IN_ROOM);
            assert_eq!(word(head), LINK_REFUSED);
            let args = ReadLastActivityArgs { rooms: vec![room] };
            let last: LastActivities = lab.done_at(at, key, READ_LAST_ACTIVITY, &args);
            assert_eq!(last.rooms[0].last_activity_at, None);
            let closed: SessionClosed =
                lab.done_at(at, key, SESSION_CLOSE, &SessionCloseArgs { room });
            assert_eq!(closed.session, None);
        }
        let page = lab.page(Some(seat.key));
        assert!(page.turns.is_empty() && page.head.is_none());
        assert_eq!(texts(&lab.page(Some(member.key))), ["for the room alone"]);
        // The house room is posted to from its own place alone.
        let post = turn_in(house.id);
        let answer = lab.call_at(room.place, Some(seat.key), TURN_POST, &post);
        assert_eq!(word(answer), NOT_IN_ROOM);
    }
}

fn turn_in(room: Id) -> PostArgs {
    turn(placing(room, None), "words")
}

#[test]
fn former_member_empty_subreads_stay_ok() {
    let mut lab = Lab::open();
    let former = lab.agent("former", TALKS);
    let outsider = lab.vault.let_in_agent("outsider", None);
    lab.allow(outsider, TALKS);
    let seen = lab.say(None, "before he left").turn;
    lab.vault.machine.later(1_000);
    lab.leave(former);
    lab.vault.machine.later(1_000);
    let after = lab.say(None, "after he left").turn;
    let at = lab.room.place;
    shown_at(&mut lab, at, former, seen);
    for (verb, answer) in related(&mut lab, at, former, seen) {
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
        let word = lab.refused(Some(former.key), READ_SPAN, &span);
        assert_eq!(word, SHAPE_REFUSED);
    }
    hidden_at(&mut lab, at, outsider, seen);
}

#[test]
fn wrong_place_subreads_refuse_not_in_room_for_child_room_member() {
    let mut lab = Lab::open();
    let root = lab.room.place;
    let child = lab.make_room(inside(root, "child"));
    lab.enter(child);
    let member = lab.agent("member", &[]);
    lab.vault
        .give(Holder::person(member.person), None, TALKS, Reach::At(root));
    let turn = lab.say(None, "in the child's room").turn;
    shown_at(&mut lab, child.place, member, turn);
    for at in [root, inside(root, "sibling")] {
        hidden_at(&mut lab, at, member, turn);
    }
}

#[test]
fn private_thread_non_member_cross_place_subreads_refuse_not_in_room() {
    let mut lab = Lab::open();
    let [within, without] = ["in the thread", "not in it"].map(|label| lab.agent(label, TALKS));
    let turn = lab.say(None, "on the trunk").turn;
    let at = world("the thread");
    lab.private_thread(at, [within]);
    lab.vault
        .give(Holder::person(without.person), None, TALKS, Reach::At(at));
    let home = lab.room.place;
    shown_at(&mut lab, home, without, turn);
    hidden_at(&mut lab, at, without, turn);
}

#[test]
fn former_member_with_only_narrower_private_thread_turn_is_refused_at_root() {
    let mut lab = Lab::open();
    let before = lab.say(None, "before he came");
    lab.vault.machine.later(1_000);
    let former = lab.vault.let_in_agent("former", None);
    lab.join_with(former.person.0, History::FromNow);
    lab.allow(former, TALKS);
    let (room, narrower) = (lab.room, inside(lab.room.place, "narrower"));
    // No verb of this build writes a turn at a place inside its room's.
    let turn = id("narrow turn");
    let row = lab.turn_row(turn, lab.owner, &before, &[], narrower, level::PRIVATE);
    lab.plant_at(narrower, vec![row]);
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

fn roster(lab: &mut Lab, members: &[LetIn]) {
    let house = lab.room;
    let query = ScopeRosterQuery {
        of: house.id,
        within: Window::ALWAYS,
        labels: false,
    };
    let roster: Option<ScopeRoster> = lab.vault.owner(READ_ROSTER, &query, house.place);
    let current: BTreeSet<_> = roster
        .unwrap()
        .members
        .into_iter()
        .filter(|m| m.in_now)
        .map(|m| m.who)
        .collect();
    let expected = std::iter::once(lab.owner).chain(members.iter().map(|m| m.person.0));
    assert_eq!(current, expected.collect());
}

fn admit(lab: &mut Lab, name: &str) -> LetIn {
    let agent = lab.vault.let_in_agent(name, None);
    lab.vault.name_agent(agent.person);
    agent
}

fn no_grants(lab: &mut Lab, who: LetIn) {
    let holder = Holder::person(who.person);
    assert!(
        lab.vault
            .standing_grants()
            .iter()
            .all(|g| g.holder != holder)
    );
}

fn assert_house_grant(lab: &mut Lab, who: LetIn) {
    let root = Reach::At(lab.room.place);
    let grants: Vec<_> = lab
        .vault
        .standing_grants()
        .into_iter()
        .filter(|g| {
            g.holder == Holder::person(who.person) && (g.reach == root || g.reach == Reach::Vault)
        })
        .collect();
    let [grant] = grants.as_slice() else {
        panic!("expected one house grant, got {grants:?}")
    };
    assert_eq!(grant.role, None);
    assert_eq!(grant.kind, GrantKind::Ordinary);
    assert_eq!(grant.reach, root);
    assert_eq!(grant.powers, TALKS.iter().cloned().collect());
}

#[test]
fn automatic_house_membership_preserves_project_and_child_isolation_in_either_creation_order() {
    for admitted_first in [false, true] {
        let mut lab = Lab::open();
        let root = log_place();
        let admitted = admitted_first.then(|| admit(&mut lab, "preexisting"));
        if let Some(agent) = admitted {
            no_grants(&mut lab, agent);
        }

        let house = lab.make_room(root);
        lab.enter(house);
        let welcome = lab.say(None, "welcome home");
        let child = lab.make_room(inside(root, "other company"));
        let project = lab.vault.start_project("child proj", root.world);
        let Axis::One(project_id) = project.project else {
            panic!("expected started project")
        };
        let targets = [child, lab.make_room(project)].map(|room| {
            lab.enter(room);
            (room, lab.say(None, "secret").turn)
        });

        lab.enter(house);
        let agent = admitted.unwrap_or_else(|| admit(&mut lab, "newcomer"));
        roster(&mut lab, &[agent]);
        assert_house_grant(&mut lab, agent);
        let key = Some(agent.key);
        assert_eq!(texts(&lab.page(key)), ["welcome home"]);
        let posted = lab.say(key, "reporting in");
        assert_ne!(posted.turn, welcome.turn);
        assert_eq!(texts(&lab.page(key)), ["welcome home", "reporting in"]);
        shown_at(&mut lab, root, agent, posted.turn);
        let seats: Option<ProjectSeats> = lab.vault.owner(READ_SEATS, &project_id, project);
        let seats = seats.unwrap();
        assert!(!seats.members.contains(&agent.person.0));
        assert!(!seats.board.contains(&agent.person.0));
        assert_ne!(seats.lead, Some(agent.person.0));
        for (target, secret) in targets {
            lab.enter(target);
            let page = lab.page(key);
            assert!(page.turns.is_empty() && page.head.is_none());
            hidden_at(&mut lab, target.place, agent, secret);
            assert_eq!(
                lab.refused(key, TURN_POST, &turn_in(target.id)),
                NOT_IN_ROOM
            );
        }
        lab.enter(house);
        lab.vault.reopen();
        roster(&mut lab, &[agent]);
        let next = lab.say(key, "after reopen");
        assert_ne!(next.turn, posted.turn);
    }
}

fn house() -> Lab {
    let mut lab = Lab::open();
    let house = lab.make_room(log_place());
    lab.enter(house);
    lab
}

fn excluded(lab: &mut Lab, who: Who, turn: Option<Id>) {
    let room = lab.room.id;
    lab.refused(who, READ_ROOM, &room_args(room));
    if let Some(turn) = turn {
        lab.refused(who, READ_TURN, &ReadTurnArgs { room, turn });
    }
    lab.refused(who, TURN_POST, &turn_in(room));
}

#[test]
fn vault_removal_revokes_roster_and_grants_immediately() {
    let mut lab = house();
    let [victim, survivor] = ["removed", "surviving"].map(|n| admit(&mut lab, n));
    let first = lab.say(Some(victim.key), "before removal");
    roster(&mut lab, &[victim, survivor]);
    lab.vault.remove_person(victim.person);
    roster(&mut lab, &[survivor]);
    no_grants(&mut lab, victim);
    excluded(&mut lab, Some(victim.key), Some(first.turn));
    let key = Some(survivor.key);
    let next = lab.say(key, "survivor continues");
    assert_ne!(next.turn, first.turn);
    assert_eq!(
        texts(&lab.page(key)),
        ["before removal", "survivor continues"]
    );
}

#[test]
fn unadmitted_external_key_cannot_read_or_post_in_house_room() {
    let mut lab = house();
    let owner_turn = lab.say(None, "owner house words");
    let external = lab.vault.unadmitted_key();
    excluded(&mut lab, Some(external), Some(owner_turn.turn));
    assert_eq!(texts(&lab.page(None)), ["owner house words"]);
}

#[test]
fn removed_house_room_agent_stays_out_on_another_admission_until_explicitly_rejoined() {
    let mut lab = house();
    let a = admit(&mut lab, "removed");
    let first = lab.say(Some(a.key), "before removal");
    roster(&mut lab, &[a]);
    lab.vault.machine.later(1_000);
    lab.leave(a);
    roster(&mut lab, &[]);
    excluded(&mut lab, Some(a.key), None);
    let b = admit(&mut lab, "newcomer");
    roster(&mut lab, &[b]);
    let next = lab.say(Some(b.key), "newcomer");
    assert_ne!(next.turn, first.turn);
    assert_eq!(
        texts(&lab.page(Some(b.key))),
        ["before removal", "newcomer"]
    );
    excluded(&mut lab, Some(a.key), None);
    lab.join(a);
    roster(&mut lab, &[a, b]);
    let back = lab.say(Some(a.key), "back");
    assert_ne!(back.turn, next.turn);
}
#[test]
fn trunk_post_and_room_wide_writes_at_private_thread_place_refuse_not_in_room() {
    use core_pack_api::rows::conversation::{TABLE_CONVERSATION, TABLE_TURN};
    use pack_talk::kinds::{HEAD, ROOM_BY_PLACE, ROOM_INDEX};
    let (mut lab, a, b) = room_with_two_members();
    let home = world("home");
    let at = inside(home, "private-thread-disjoint");
    lab.private_thread(at, [a, b]);
    let (room, author) = (lab.room.id, Some(a.key));
    let none_at = |lab: &mut Lab, tables: &[Name]| {
        for table in tables {
            assert!(
                lab.rows(table).values().all(|row| row.place != at),
                "{table}"
            );
        }
    };
    let refuse_trunk = |lab: &mut Lab| {
        let answer = lab.call_at(at, author, TURN_POST, &turn_in(room));
        assert_eq!(word(answer), NOT_IN_ROOM);
        none_at(
            lab,
            &[
                TABLE_CONVERSATION,
                TABLE_TURN,
                HEAD,
                ROOM_INDEX,
                ROOM_BY_PLACE,
            ],
        );
    };
    refuse_trunk(&mut lab);
    let anchor = lab.say(author, "first real trunk turn").turn;
    assert_eq!(texts(&lab.page(Some(b.key))), ["first real trunk turn"]);
    refuse_trunk(&mut lab);
    let post = turn(
        reply_to(room, anchor, anchor),
        "legitimate private thread turn",
    );
    let posted: Posted = lab.done_at(at, author, TURN_POST, &post);

    let ask = AskAgain {
        turn: posted.turn,
        how: AskHow::MakeAgain,
    };
    let react = |turn| ReactionArgs {
        room,
        turn,
        message: None,
        mark: "+1".into(),
    };
    let answer = lab.call_at(at, Some(b.key), TURN_ASK_AGAIN, &AskAgainArgs { room, ask });
    assert_eq!(word(answer), NOT_IN_ROOM);
    for (to, reason) in [(anchor, LINK_REFUSED), (posted.turn, SHAPE_REFUSED)] {
        let args = HeadMoveArgs {
            room,
            from: None,
            to,
        };
        assert_eq!(word(lab.call_at(at, author, HEAD_MOVE, &args)), reason);
    }
    let close = lab.call_at(at, author, SESSION_CLOSE, &SessionCloseArgs { room });
    assert_eq!(word(close), NOT_IN_ROOM);
    let reaction = lab.call_at(at, author, REACTION_PUT, &react(anchor));
    assert_eq!(word(reaction), LINK_REFUSED);
    let result: Reacted = lab.done_at(at, author, REACTION_PUT, &react(posted.turn));
    assert!(result.stands && result.written);
    none_at(&mut lab, &[TABLE_CONVERSATION, HEAD, ROOM_INDEX]);
}
