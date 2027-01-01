//! A reaction is a Memory claim on a message. Only writers can put or retract one.

use crate::history::{reply_to, thread_args};
use crate::laboratory::*;
use crate::scoped_reads::room_projection;
use core_gate::core_body::part_a::scope::History;
use core_pack_api::Answer;
use core_pack_api::reaction_chain::ReactionEntry;
use core_pack_api::rows::memory::{
    ClaimBody, EntityId, NewClaim, Source, Stake, TABLE_CLAIM, WriteContext, claim_subject_of,
};
use core_pack_api::rows::scope::Window;
use pack_talk::forms::*;
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::{kinds, powers, verbs, words};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const UP: &str = "👍";

/// A turn of two messages in a thread of the room, framed as an exchange: each read of the room has a form for it.
fn in_a_thread(lab: &mut Lab) -> Posted {
    let root = lab.say(None, "What is left to do?").turn;
    let placing = reply_to(lab.room.id, root, root);
    let exchange = multipart(
        placing,
        &[
            "[oneiron.exchange/1]\nexternal text 5:What?",
            "\nlead text 9:Two rows.\nend 0:",
        ],
    );
    lab.post_with(None, verbs::TURN_POST, &exchange)
}

fn on(said: &Posted, lab: &Lab, mark: &str) -> ReactionArgs {
    ReactionArgs {
        room: lab.room.id,
        turn: said.turn,
        message: said.messages.last().copied(),
        mark: mark.into(),
    }
}

fn by(mark: &str, who: &[(Id, &str)]) -> Value {
    let who = who.iter();
    let by = who.map(|(id, name)| json!({"reactor": {"Person": id}, "name": name}));
    json!({"mark": mark, "by": by.collect::<Vec<_>>()})
}

// A missing reaction field must remain absent from every JSON projection.
fn marks(lab: &mut Lab, who: Who, turn: Id) -> [Value; 2] {
    let room = lab.room.id;
    let own: TurnRead = lab.done(who, verbs::READ_TURN, &ReadTurnArgs { room, turn });
    let own = own.turn.expect("the turn is shown");
    let thread = own.row.thread.expect("a turn of a thread");
    let of_thread = thread_args(room, thread);
    let of_thread: ThreadPage = lab.done(who, verbs::READ_THREAD, &of_thread);
    let reactions = |seen: &Value| {
        let last = seen["messages"].as_array().unwrap().last().unwrap();
        [seen["reactions"].clone(), last["reactions"].clone()]
    };
    let direct = json!(own);
    assert!(!direct["exchange"].is_array());
    let wanted = reactions(&direct);
    let check = |turns: &Value, exchange: bool| {
        let mut turns = turns.as_array().unwrap().iter();
        let seen = turns.find(|seen| seen["turn"] == json!(turn)).unwrap();
        assert_eq!(seen["exchange"].is_array(), exchange, "{seen}");
        assert_eq!(reactions(seen), wanted);
    };
    check(&json!(of_thread)["turns"], false);
    for (limit, exchange, turns) in [
        (None, false, "turns"),
        (None, true, "turns"),
        (Some(BodyLimit(0)), false, "turn_headers"),
    ] {
        let ask = ReadRoomInput {
            limit,
            exchange,
            ..room_projection(room)
        };
        let page: RoomPageWithSources = lab.done(who, verbs::READ_ROOM, &ask);
        check(&json!(page)[turns], exchange);
    }
    wanted
}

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

// Simulate an older platform import. The public verb cannot write an external mark.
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

fn entries(lab: &mut Lab, about: &RowKey) -> Vec<ReactionEntry> {
    let claims = lab.rows(&TABLE_CLAIM).into_values();
    let mut entries: Vec<ReactionEntry> = claims
        .filter(|row| row.kind == kinds::REACTION)
        .map(|row| {
            let claim: ClaimBody = row.read().expect("a claim of Memory's");
            assert_eq!(Some(claim.subject), claim_subject_of(about));
            let mut said: Value = serde_json::from_str(&claim.value).unwrap();
            said["turn"] = json!(about);
            of_json(said)
        })
        .collect();
    entries.sort_by_key(|entry| entry.occurred_at);
    entries
}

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
    let before: BTreeSet<RowKey> = lab
        .vault
        .rows_and_reopen()
        .into_iter()
        .map(|(key, _)| key)
        .collect();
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
    mirrored(&mut lab, &up, &about);
    let new = lab.vault.rows_and_reopen().into_iter().map(|(key, _)| key);
    let new = new.filter(|key| !before.contains(key));
    let of_talk = new.filter(|key| key.table.as_str().starts_with("talk."));
    assert_eq!(of_talk.collect::<Vec<_>>(), []);

    let stored = entries(&mut lab, &about);
    assert_eq!(stored.len(), 4, "{stored:#?}");
    let ann = Reactor::Person(lab.owner);
    let cy = Reactor::Outside {
        platform: Name::new("telegram"),
        address: "@cy".into(),
    };
    assert!(stored.iter().all(|claim| claim.mark == UP));
    let own: Vec<_> = stored
        .iter()
        .filter(|e| e.by == ann)
        .map(|e| e.put)
        .collect();
    assert_eq!(own, [true, false, true]);
    let imported = stored.iter().find(|e| e.by == cy).unwrap();
    assert!(imported.put);
    assert_eq!(imported.origin.as_deref(), Some("add-1"));

    let [_, seen] = marks(&mut lab, None, said.turn);
    let [reaction]: [ReactionSeen; 1] = of_json(seen);
    assert_eq!(reaction.mark, UP);
    assert_eq!(reaction.by.len(), 2);
    let by: BTreeSet<_> = reaction.by.into_iter().map(|who| who.reactor).collect();
    assert_eq!(by, BTreeSet::from([ann, cy]));

    let place = lab.room.place;
    lab.vault.erase(&turn_row_key(up.room, up.turn), place);
    assert_eq!(entries(&mut lab, &about), []);
}
