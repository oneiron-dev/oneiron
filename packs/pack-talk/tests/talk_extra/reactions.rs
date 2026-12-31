//! A mark on a message of a room: whoever may post there puts it and takes it back, every read of the room gives it
//! with who put it, and it is claims of Memory's about that message, judged by the one rule of the chain.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_a::scope::History;
use core_pack_api::Answer;
use core_pack_api::reaction_chain::{BoundIds, ReactionEntry, standing_puts};
use core_pack_api::rows::memory::{
    ClaimBody, EntityId, NewClaim, Source, Stake, TABLE_CLAIM, WriteContext, claim_subject_of,
};
use core_pack_api::rows::scope::Window;
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::{kinds, powers, verbs, words};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const UP: &str = "👍";

/// A turn of two messages in a thread of the room, framed as an exchange: each read of the room has a form for it.
fn in_a_thread(lab: &mut Lab) -> Posted {
    let root = lab.post(None, lab.to(&[]), "What is left to do?").turn;
    let placing = TurnPlacing {
        thread: Some(root),
        head: Some(root),
        ..lab.to(&[])
    };
    let part = |text: &str| PartArgs {
        text: text.into(),
        quote: None,
    };
    let exchange = PostArgs {
        parts: vec![
            part("[oneiron.exchange/1]\nexternal text 5:What?"),
            part("\nlead text 9:Two rows.\nend 0:"),
        ],
        ..turn(placing, "")
    };
    lab.post_with(None, verbs::TURN_POST, &exchange)
}

/// The mark on the last message of `said`.
fn on(said: &Posted, lab: &Lab, mark: &str) -> ReactionArgs {
    ReactionArgs {
        room: lab.room.id,
        turn: said.turn,
        message: said.messages.last().copied(),
        mark: mark.into(),
    }
}

/// One standing mark, and who put it, as a read's JSON gives them.
fn by(mark: &str, who: &[(Id, &str)]) -> Value {
    let who = who.iter();
    let by = who.map(|(id, name)| json!({"reactor": {"Person": id}, "name": name}));
    json!({"mark": mark, "by": by.collect::<Vec<_>>()})
}

/// The marks on a turn of a thread and on its last message, in the JSON of every read that gives the turn to `who`:
/// its own, its thread's, and the room's whole, with the exchanges and as headers alone. All say the same; a row with
/// no mark has no such field (`Null`).
fn marks(lab: &mut Lab, who: Who, turn: Id) -> [Value; 2] {
    let (room, after, rows) = (lab.room.id, None, None);
    let own: TurnRead = lab.done(who, verbs::READ_TURN, &ReadTurnArgs { room, turn });
    let own = own.turn.expect("the turn is shown");
    let thread = own.row.thread.expect("a turn of a thread");
    let of_thread = ReadThreadArgs {
        room,
        thread,
        after,
        rows,
    };
    let of_thread: ThreadPage = lab.done(who, verbs::READ_THREAD, &of_thread);
    let mut pages = vec![(json!({"turns": [own]}), "turns", false)];
    pages.push((json!(of_thread), "turns", false));
    for (limit, exchange, turns) in [
        (None, false, "turns"),
        (None, true, "turns"),
        (Some(BodyLimit(0)), false, "turn_headers"),
    ] {
        let ask = ReadRoomInput {
            room,
            after: None,
            rows,
            order: None,
            limit,
            exchange,
            speech_only: false,
            roots_only: false,
        };
        let page: RoomPageWithSources = lab.done(who, verbs::READ_ROOM, &ask);
        pages.push((json!(page), turns, exchange));
    }
    let given = pages.iter().map(|(page, turns, exchange)| {
        let mut seen = page[turns].as_array().unwrap().iter();
        let seen = seen.find(|seen| seen["turn"] == json!(turn));
        let seen = seen.expect("the read gives the turn");
        assert_eq!(seen["exchange"].is_array(), *exchange, "{seen}");
        let last = seen["messages"].as_array().unwrap().last().unwrap();
        [&seen["reactions"], &last["reactions"]].map(Value::clone)
    });
    let given: Vec<[Value; 2]> = given.collect();
    assert!(given.iter().all(|marks| *marks == given[0]), "{given:#?}");
    given[0].clone()
}

/// The Owner's mark on a message is in every read with his name, once however often he puts it, until he takes it
/// back. This build has no channels: the room is bound to no platform.
#[test]
fn a_mark_stands_once_in_every_read_of_the_room_until_who_put_it_takes_it_back() {
    let mut lab = Lab::open();
    let said = in_a_thread(&mut lab);
    let up = on(&said, &lab, UP);
    let none = [Value::Null, Value::Null];
    let anns = [Value::Null, json!([by(UP, &[(lab.owner, "Ann")])])];
    assert_eq!(marks(&mut lab, None, said.turn), none);
    for (verb, stands, written) in [
        (verbs::REACTION_PUT, true, true),
        (verbs::REACTION_PUT, true, false),
        (verbs::REACTION_TAKE_BACK, false, true),
        (verbs::REACTION_TAKE_BACK, false, false),
        (verbs::REACTION_PUT, true, true),
    ] {
        let told: Reacted = lab.done(None, verb.clone(), &up);
        assert_eq!(told, Reacted { stands, written }, "{verb}");
        let now = if stands { &anns } else { &none };
        assert_eq!(&marks(&mut lab, None, said.turn), now, "{verb}");
    }
}

/// The same mark of two people is one mark with two names, the first to put it first whatever their clocks say, and
/// each takes back their own alone. A mark on the turn as a whole stands on the turn, beside those of its messages.
#[test]
fn the_same_mark_of_two_people_is_one_mark_with_two_names() {
    let mut lab = Lab::open();
    let bo = lab.person("Bo");
    let said = in_a_thread(&mut lab);
    let up = on(&said, &lab, UP);
    let whole = ReactionArgs {
        message: None,
        ..on(&said, &lab, "🎉")
    };
    let (key, bo, ann) = (Some(bo.key), (bo.person.0, "Bo"), (lab.owner, "Ann"));
    lab.vault.machine.later(1_000);
    for (who, mark) in [(key, &up), (None, &up), (key, &whole)] {
        lab.vault.machine.at(lab.vault.now() - 100);
        let told: Reacted = lab.done(who, verbs::REACTION_PUT, mark);
        assert!(told.written);
    }
    let on_the_turn = json!([by("🎉", &[bo])]);
    let both = [on_the_turn.clone(), json!([by(UP, &[bo, ann])])];
    assert_eq!(marks(&mut lab, None, said.turn), both);
    let _: Reacted = lab.done(key, verbs::REACTION_TAKE_BACK, &up);
    let hers = [on_the_turn, json!([by(UP, &[ann])])];
    assert_eq!(marks(&mut lab, None, said.turn), hers);
}

/// Whoever may post in the room marks in it, an agent too, under the powers it posts with; whoever may not is refused
/// as their post is. One let in from now on is not shown an older message: they cannot mark it, and stop nobody else.
#[test]
fn whoever_may_post_in_the_room_marks_the_messages_they_are_shown() {
    let mut lab = Lab::open();
    let talks = &[powers::READ, powers::POST];
    let agent = lab.agent("lead", talks);
    let reader = lab.agent("reader", &talks[..1]);
    let outsider = lab.vault.let_in_agent("outsider", None);
    lab.vault.name_agent(outsider.person);
    lab.allow(outsider, talks);
    let said = in_a_thread(&mut lab);
    let up = on(&said, &lab, UP);
    lab.vault.machine.later(1_000);
    let late = lab.vault.let_in("late", Some(lab.room.place));
    lab.join_with(late.person.0, History::FromNow);

    let told: Reacted = lab.done(Some(agent.key), verbs::REACTION_PUT, &up);
    assert!(told.stands && told.written);
    let leads = json!([by(UP, &[(agent.person.0, "lead")])]);
    assert_eq!(marks(&mut lab, None, said.turn), [Value::Null, leads]);

    let unseen = lab.refused(Some(late.key), verbs::REACTION_PUT, &up);
    assert_eq!(unseen, words::LINK_REFUSED);
    let next = lab.post(None, placing(lab.room.id, None), "And now?");
    let on_the_next = on(&next, &lab, UP);
    let told: Reacted = lab.done(Some(late.key), verbs::REACTION_PUT, &on_the_next);
    assert!(told.written);

    let post = turn(placing(lab.room.id, None), "words");
    for who in [reader, outsider] {
        let as_a_post = lab.refused(Some(who.key), verbs::TURN_POST, &post);
        for verb in [verbs::REACTION_PUT, verbs::REACTION_TAKE_BACK] {
            let word = lab.refused(Some(who.key), verb.clone(), &up);
            assert_eq!(word, as_a_post, "{verb}");
        }
    }
}

/// One entry as a platform's mark will land: the same kind about the same message, with the platform's own id of the
/// add. No verb of this build writes it.
fn mirrored(lab: &mut Lab, args: &ReactionArgs, about: &RowKey) {
    let said = json!({
        "mark": args.mark, "put": true, "occurred_at": 1, "origin": "add-1",
        "by": {"Outside": {"platform": "telegram", "address": "@cy"}},
    });
    let about = about.clone();
    lab.steps.next(verbs::REACTION_PUT, move |call| {
        let declared = pack_talk::declaration().kinds;
        let kind = declared.iter().find(|kind| kind.name == kinds::REACTION);
        let memory = call.core.memory();
        let writer = WriteContext {
            writer: memory.writer().expect("a person writes it"),
            at: call.cx.at,
        };
        let claim = NewClaim {
            subject: EntityId(id("set by the move")),
            predicate: kinds::REACTION,
            value: said.to_string(),
            holds: Window::ALWAYS,
            place: call.cx.place,
            source: Source::Observed,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"add-1".to_vec(),
        };
        let kind = kind.expect("talk declares the kind");
        let (_, batch) =
            memory.state_claim_about_record(call.view, kind, &writer, &about, claim)?;
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    });
    let put = lab.call(None, verbs::REACTION_PUT, args);
    done(put, &verbs::REACTION_PUT);
}

/// What the stored claims of the kind say, as the entries of the chain on the row at `about`, the oldest first.
fn entries(lab: &mut Lab, about: &RowKey) -> Vec<ReactionEntry> {
    let claims = lab.rows(&TABLE_CLAIM).into_values();
    let mut entries: Vec<ReactionEntry> = claims
        .filter(|row| row.kind == kinds::REACTION)
        .map(|row| {
            let claim: ClaimBody = row.read().expect("a claim of Memory's");
            assert_eq!(Some(claim.subject), claim_subject_of(about));
            let mut said: Value = serde_json::from_str(&claim.value).unwrap();
            ReactionEntry {
                turn: about.clone(),
                by: serde_json::from_value(said["by"].take()).unwrap(),
                mark: said["mark"].as_str().unwrap().into(),
                put: said["put"].as_bool().unwrap(),
                occurred_at: serde_json::from_value(said["occurred_at"].take()).unwrap(),
                origin: said["origin"].as_str().map(Into::into),
            }
        })
        .collect();
    entries.sort_by_key(|entry| entry.occurred_at);
    entries
}

/// A mark is claims of Memory's about its message, one for each put and each take-back, and no row of Talk's own. The
/// chain's shared rule refuses by name, and says of those claims, a platform's among them, what the reads give. They go
/// with the erase of the turn.
#[test]
fn a_mark_is_claims_about_its_message_that_stand_by_the_chains_rule_and_go_with_its_turn() {
    let mut lab = Lab::open();
    let said = in_a_thread(&mut lab);
    let up = on(&said, &lab, UP);
    let no_mark = on(&said, &lab, "");
    let word = lab.refused(None, verbs::REACTION_PUT, &no_mark);
    assert_eq!(word, words::MARK_REFUSED);
    let word = lab.refused(None, verbs::REACTION_TAKE_BACK, &up);
    assert_eq!(word, words::NO_REACTION);

    let about = message_row_key(up.room, up.turn, up.message.unwrap());
    let before: BTreeSet<RowKey> = lab.stored().into_iter().map(|(key, _)| key).collect();
    for verb in [
        verbs::REACTION_PUT,
        verbs::REACTION_TAKE_BACK,
        verbs::REACTION_PUT,
    ] {
        let told: Reacted = lab.done(None, verb, &up);
        assert!(told.written);
    }
    mirrored(&mut lab, &up, &about);
    let new = lab.stored().into_iter().map(|(key, _)| key);
    let new = new.filter(|key| !before.contains(key));
    let of_talk = new.filter(|key| key.table.as_str().starts_with("talk."));
    assert_eq!(of_talk.collect::<Vec<_>>(), []);

    let stored = entries(&mut lab, &about);
    assert_eq!(stored.len(), 4, "{stored:#?}");
    let standing = standing_puts(&stored, &BoundIds::new()).into_iter();
    let standing = standing.filter(|(_, puts)| !puts.is_empty());
    let standing: Vec<(Reactor, String)> = standing
        .map(|((by, mark), _)| (by.clone(), mark.to_owned()))
        .collect();
    let [_, seen] = marks(&mut lab, None, said.turn);
    let seen: Vec<ReactionSeen> = serde_json::from_value(seen).unwrap();
    let who = |seen: ReactionSeen| {
        let mark = seen.mark;
        let by = seen.by.into_iter();
        by.map(move |who| (who.reactor, mark.clone()))
    };
    let mut read: Vec<(Reactor, String)> = seen.into_iter().flat_map(who).collect();
    read.sort();
    assert_eq!(read, standing);
    let outside = |(by, _): &(Reactor, String)| matches!(by, Reactor::Outside { .. });
    let outside = standing.iter().filter(|by| outside(by)).count();
    assert_eq!((standing.len(), outside), (2, 1), "{standing:?}");

    let place = lab.room.place;
    lab.vault.erase(&turn_row_key(up.room, up.turn), place);
    assert_eq!(entries(&mut lab, &about), []);
}
