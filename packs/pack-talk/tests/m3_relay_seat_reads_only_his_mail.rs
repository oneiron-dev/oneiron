//! Delegate grants, room bindings and the relay's poll cursor.

mod laboratory;
#[path = "laboratory/relay.rs"]
mod relay;

use crate::relay::{denied, relay_seats};
use core_gate::core_body::part_a::scope::History;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::powers::READ as MEMORY;
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder, Reach, roles};
use laboratory::*;
use pack_talk::forms::*;
use pack_talk::{effects, kinds, powers, verbs};
use proofs_host::refused;
use serde_json::json;

const READ: &[Name] = &[powers::RELAY_READ];

/// Reads one item a page to the end: what the pages say, the first cursor and the last mark.
fn walk(lab: &mut Lab, relay: LetIn, binding: Id) -> (Vec<String>, String, String) {
    let (mut texts, mut cursors) = (Vec::new(), Vec::<String>::new());
    loop {
        let args = lab.mail_args(binding, None, cursors.last().map(String::as_str), 1);
        let page: RelayRead = lab.done(Some(relay.key), verbs::RELAY_READ, &args);
        texts.extend(said(&page).iter().map(|(_, text)| text.to_string()));
        match (page.next, page.mark) {
            (Some(next), None) => {
                assert!(
                    !cursors.contains(&next),
                    "mail pagination repeated a cursor"
                );
                cursors.push(next);
            }
            (None, Some(mark)) => return (texts, cursors.remove(0), mark),
            other => panic!("a page gives one of its two cursors: {other:?}"),
        }
    }
}

#[test]
fn delegate_alone_or_wrong_binding_reads_nothing() {
    let (mut lab, lead, relay) = relay_seats();
    let key = Some(relay.key);
    let grant = lab.delegate(relay, READ);
    let unbound = lab.mail_args(id("no binding"), None, None, 10);
    denied(lab.call(key, verbs::RELAY_READ, &unbound));

    let one = lab.bind(grant, lead, "one");
    let grant = lab.delegate(relay, READ);
    let two = lab.bind(grant, lead, "two");
    for text in ["first?", "second?"] {
        lab.post(Some(lead.key), lab.to(&[lab.owner]), text);
    }
    let (_, next, mark) = walk(&mut lab, relay, one);
    for (binding, after, page) in [
        (two, None, Some(&next)),
        (two, Some(&mark), None),
        (one, Some(&next), None),
        (one, None, Some(&mark)),
    ] {
        let args = lab.mail_args(
            binding,
            after.map(|s| s.as_str()),
            page.map(|s| s.as_str()),
            1,
        );
        denied(lab.call(key, verbs::RELAY_READ, &args));
    }
    let args = lab.mail_args(one, None, None, 1);
    denied(lab.call(None, verbs::RELAY_READ, &args));
    let room = id("another room");
    denied(lab.call(key, verbs::RELAY_READ, &RelayReadArgs { room, ..args }));
    // A binding reads by its own Grant alone, whatever the seat holds beside it.
    let grant = lab.delegate(relay, &[powers::RELAY_SAY, powers::RELAY_PRESS]);
    let says = lab.bind(grant, lead, "says");
    let args = lab.mail_args(says, None, None, 1);
    denied(lab.call(key, verbs::RELAY_READ, &args));

    let wake = lab.wake_args(lead.person.0);
    let post = turn(lab.to(&[lab.owner]), "mine");
    let room = Some(lab.room.id);
    for answer in [
        lab.call(key, verbs::READ_ASKS, &()),
        lab.call(key, verbs::READ_PLACE_ASKS, &PlaceAsksArgs { room }),
        lab.call(key, verbs::TURN_POST, &post),
        lab.call(key, verbs::TURN_JOB_END, &post),
        lab.call(key, verbs::WAKE_READ, &wake),
        lab.call(key, verbs::WAKE_TAKE, &wake),
    ] {
        assert_eq!(word(answer).as_str(), "grant.missing_power");
    }
}

#[test]
fn relay_read_shows_only_lead_words_to_bind_giver() {
    let (mut lab, lead, relay) = relay_seats();
    lab.allow(lead, &[powers::CARRY_ANSWER, powers::JOB_END]);
    let peer = lab.person("peer");
    let (owner, by) = (lab.owner, Some(lead.key));
    let root = lab.post(None, lab.to(&[lead.person.0]), "how is it going?");
    lab.post(by, lab.to(&[owner]), "asked before the bind");
    lab.post(
        by,
        lab.answering(&root, &[owner]),
        "replied before the bind",
    );
    let grant = lab.delegate(relay, READ);
    let binding = lab.bind(grant, lead, "phone");
    lab.post(by, lab.answering(&root, &[owner]), "replied after it");
    let text = "answer to ask 00: a linked reply keeps its words";
    lab.post(by, lab.answering(&root, &[owner]), text);

    for header in ["answer to ask", "answer to request"] {
        lab.post(
            by,
            lab.to(&[owner]),
            &format!("{header} 00: linked to nothing"),
        );
    }
    lab.say(by, "to nobody");
    lab.post(by, lab.to(&[peer.person.0]), "to the peer");
    lab.post(by, lab.to(&[owner, peer.person.0]), "to both");
    lab.post(Some(peer.key), lab.to(&[owner]), "by the peer");
    let thread = TurnPlacing {
        thread: Some(root.turn),
        head: Some(root.turn),
        ..lab.to(&[owner])
    };
    lab.post(by, thread, "in a thread");
    let part = half(lab.to(&[owner]), "half an ask");
    lab.post_with(by, verbs::TURN_POST, &part);
    let mut ends = turn(lab.to(&[owner]), "the job ended");
    ends.placing.head = None;
    lab.post_with(by, verbs::TURN_JOB_END, &ends);
    let request = lab.note(None, "request job: check", &["request", "request-job"], "x");
    let room = lab.room.id;
    let carried = CarryArgs {
        room,
        ask: request,
        text: "carried".into(),
    };
    let _: Posted = lab.done(by, verbs::TURN_CARRY_ANSWER, &carried);
    let again = AskAgainArgs {
        room,
        ask: AskAgain {
            turn: root.turn,
            how: AskHow::MakeAgain,
        },
    };
    let _: Posted = lab.done(by, verbs::TURN_ASK_AGAIN, &again);
    // The last: every turn after a restricted one is stored as restricted.
    let above = restricted(lab.to(&[owner]), "above the phone's band");
    lab.post_with(by, verbs::TURN_POST, &above);

    let page = lab.mail(relay, binding, None);
    assert_eq!(
        said(&page),
        [
            ("ask", "asked before the bind"),
            ("text", "replied after it"),
            ("text", text)
        ]
    );
    assert!(page.next.is_none() && page.mark.is_some() && page.line.is_none());
}

#[test]
fn relay_read_pages_without_repeat_or_loss() {
    let (mut lab, lead, relay) = relay_seats();
    let (owner, by) = (lab.owner, Some(lead.key));
    let root = lab.post(None, lab.to(&[lead.person.0]), "status?");
    let grant = lab.delegate(relay, READ);
    let binding = lab.bind(grant, lead, "phone");
    lab.post(by, lab.to(&[owner]), "ask");
    lab.say(by, "to nobody");
    lab.post(by, lab.answering(&root, &[owner]), "one");
    lab.post(by, lab.answering(&root, &[owner]), "two");
    let (texts, next, mark) = walk(&mut lab, relay, binding);
    assert_eq!(texts, ["ask", "one", "two"]);
    lab.post(by, lab.answering(&root, &[owner]), "three");
    let args = lab.mail_args(binding, None, Some(&next), 10);
    let rest: RelayRead = lab.done(Some(relay.key), verbs::RELAY_READ, &args);
    assert_eq!(said(&rest), [("text", "one"), ("text", "two")]);
    let poll = lab.mail(relay, binding, Some(&mark));
    assert_eq!(said(&poll), [("ask", "ask"), ("text", "three")]);
}

#[test]
fn relay_read_rechecks_open_asks_from_saved_mark() {
    let (mut lab, lead, relay) = relay_seats();
    let (owner, by, to) = (lab.owner, Some(lead.key), [lead.person.0]);
    let grant = lab.delegate(relay, READ);
    let binding = lab.bind(grant, lead, "phone");
    let asks = ["a", "b", "c"].map(|text| lab.post(by, lab.to(&[owner]), text));
    let args = lab.mail_args(binding, None, None, 1);
    let first: RelayRead = lab.done(Some(relay.key), verbs::RELAY_READ, &args);
    lab.post(None, lab.answering(&asks[1], &to), "to b");
    let args = lab.mail_args(binding, None, first.next.as_deref(), 9);
    let rest: RelayRead = lab.done(Some(relay.key), verbs::RELAY_READ, &args);
    assert_eq!(said(&rest), [("ask", "c")]);
    let mark = rest.mark.unwrap();
    let poll = lab.mail(relay, binding, Some(&mark));
    assert_eq!(said(&poll), [("ask", "a"), ("ask", "c")]);
    let thread = TurnPlacing {
        thread: Some(asks[0].turn),
        head: Some(asks[0].turn),
        ..lab.answering(&asks[0], &to)
    };
    lab.post(None, thread, "to a, in its thread");
    assert_eq!(said(&lab.mail(relay, binding, Some(&mark))), [("ask", "c")]);
}

#[test]
fn relay_read_answers_paused_with_no_items() {
    let (mut lab, lead, relay) = relay_seats();
    let grant = lab.delegate(relay, READ);
    let binding = lab.bind(grant, lead, "phone");
    let mark = lab.mail(relay, binding, None).mark;
    lab.post(Some(lead.key), lab.to(&[lab.owner]), "waiting");
    lab.say_wakes(None, "paused");
    let paused = |mark: Option<String>| RelayRead {
        items: Vec::new(),
        next: None,
        mark,
        line: Some("paused".into()),
    };
    assert_eq!(lab.mail(relay, binding, None), paused(None));
    assert_eq!(
        lab.mail(relay, binding, mark.as_deref()),
        paused(mark.clone())
    );
    lab.say_wakes(None, "resumed");
    let resumed = lab.mail(relay, binding, mark.as_deref());
    assert_eq!(said(&resumed), [("ask", "waiting")]);

    let enrolled = lab.make_room(world("enrolled"));
    lab.enter(enrolled);
    lab.join(lead);
    lab.allow(lead, &[powers::POST, MEMORY]);
    lab.enrol(60, 10);
    lab.say_wakes(None, "resumed");
    lab.vault.machine.later(1_000);
    let late = lab.vault.let_in_agent("late relay", None);
    lab.join_with(late.person.0, History::FromNow);
    let grant = lab.delegate(late, READ);
    let binding = lab.bind(grant, lead, "late");
    lab.post(Some(lead.key), lab.to(&[lab.owner]), "after it came");
    assert_eq!(lab.mail(late, binding, None), paused(None));
    lab.say_wakes(None, "resumed");
    assert_eq!(
        said(&lab.mail(late, binding, None)),
        [("ask", "after it came")]
    );
}

#[test]
fn relay_read_fails_at_once_when_grant_taken_back() {
    let (mut lab, lead, relay) = relay_seats();
    let grant = lab.delegate(relay, READ);
    let binding = lab.bind(grant, lead, "phone");
    for text in ["one?", "two?"] {
        lab.post(Some(lead.key), lab.to(&[lab.owner]), text);
    }
    let (_, next, mark) = walk(&mut lab, relay, binding);
    let shut = |lab: &mut Lab, binding| {
        for (after, page) in [(None, None), (Some(&mark), None), (None, Some(&next))] {
            let args = lab.mail_args(
                binding,
                after.map(|s| s.as_str()),
                page.map(|s| s.as_str()),
                9,
            );
            let word = lab.refused(Some(relay.key), verbs::RELAY_READ, &args);
            assert!(
                ["relay.denied", "grant.missing_power"].contains(&word.as_str()),
                "{word}"
            );
        }
    };
    for who in [lead, relay] {
        lab.leave(who);
        shut(&mut lab, binding);
        lab.join(who);
    }
    assert_eq!(lab.mail(relay, binding, None).items.len(), 2);
    lab.take_back(grant);
    shut(&mut lab, binding);
    lab.vault.reopen();
    shut(&mut lab, binding);
    let short = lab.delegate_for(relay, READ, 5_000);
    shut(&mut lab, binding);
    let anew = lab.bind(short, lead, "phone");
    assert_eq!(lab.mail(relay, anew, None).items.len(), 2);
    lab.vault.tick_after(10_000);
    shut(&mut lab, anew);
}

#[test]
fn relay_bind_rechecks_grant_when_resumed_after_checkin_hold() {
    let (mut lab, lead, relay) = relay_seats();
    let second = lab.vault.let_in_owner("second owner");
    let grant = lab.delegate(relay, READ);
    lab.vault.always_ask_for_effect(effects::ROWS);
    let args = lab.bind_args(grant, lead, "phone");
    let CallAnswer::Held { held, .. } = lab.call(None, verbs::RELAY_BIND, &args) else {
        panic!("the bind waits")
    };
    lab.take_back(grant);
    lab.vault.answer_the_ask_as(Some(second.key), held);
    let (_, refused) = lab.vault.ticks_and_refusals(8);
    assert_eq!(refused[0].word, pack_talk::words::RELAY_DENIED);
    assert!(lab.rows(&kinds::RELAY_BINDING).is_empty());
}

#[test]
fn relay_bind_refuses_invalid_scope_before_checkin_hold() {
    let (mut lab, lead, relay) = relay_seats();
    let peer = lab.person("peer");
    let outsider = lab.vault.let_in_agent("outsider", None);
    let second = lab.vault.let_in_owner("second owner");
    lab.join(second);
    let elsewhere = lab.make_room(world("elsewhere"));
    let child = lab.make_room(inside(lab.room.place, "child"));
    let home = lab.enter(child);
    lab.join(lead);
    lab.join(relay);
    lab.enter(home);

    let live = lab.delegate(relay, READ);
    lab.bind(live, lead, "live");
    let good = lab.delegate(relay, READ);
    let gone = lab.delegate(relay, READ);
    lab.take_back(gone);
    let ends = Moment(lab.vault.now() + 600_000);
    let mut give = |holder: LetIn, role, powers: &[Name], kind| {
        let (holder, reach) = (Holder::person(holder.person), Reach::At(home.place));
        lab.vault.give_of_kind(holder, role, powers, reach, kind).0
    };
    let delegate = GrantKind::Delegate { ends };
    let never = GrantKind::DelegateEnding {
        end: EndChoice::Never,
    };
    let wrong = [
        gone,
        live,
        id("no grant"),
        give(peer, None, READ, delegate),
        give(lead, None, READ, delegate),
        give(relay, None, READ, GrantKind::Ordinary),
        give(relay, None, READ, never),
        give(relay, Some(roles::DELEGATE), READ, delegate),
        give(relay, None, &[powers::RELAY_READ, powers::READ], delegate),
    ];
    give(peer, None, &[powers::RELAY_BIND], GrantKind::Ordinary);
    lab.vault.always_ask_for_effect(effects::ROWS);

    for grant in wrong {
        let args = lab.bind_args(grant, lead, "new");
        denied(lab.call(None, verbs::RELAY_BIND, &args));
    }
    let args = lab.bind_args(good, lead, "new");
    let with_lead = |lead: Id| RelayBindArgs {
        lead,
        ..args.clone()
    };
    let in_room = |room: Id| RelayBindArgs {
        room,
        ..args.clone()
    };
    for (who, at, args) in [
        (None, home, lab.bind_args(good, lead, "live")),
        (None, home, lab.bind_args(good, lead, " ")),
        (None, home, with_lead(relay.person.0)),
        (None, home, with_lead(lab.owner)),
        (None, home, with_lead(outsider.person.0)),
        (None, home, in_room(elsewhere.id)),
        (None, elsewhere, in_room(elsewhere.id)),
        (None, child, in_room(child.id)),
        (Some(second.key), home, args.clone()),
        (Some(peer.key), home, args.clone()),
    ] {
        denied(lab.call_at(at.place, who, verbs::RELAY_BIND, &args));
    }
    let powerless = lab.refused(Some(lead.key), verbs::RELAY_BIND, &args);
    assert_eq!(powerless.as_str(), "grant.missing_power");
    let CallAnswer::Held { held, .. } = lab.call(None, verbs::RELAY_BIND, &args) else {
        panic!("a good bind waits")
    };
    lab.vault.answer_the_ask_as(Some(second.key), held);
    lab.vault.ticks(8);
    let again = lab.call(None, verbs::RELAY_BIND, &lab.bind_args(good, lead, "third"));
    assert_eq!(refused(again).word, pack_talk::words::RELAY_DENIED);
    let mut wrong = json!(args);
    wrong["extra"] = json!(true);
    assert!(serde_json::from_value::<RelayBindArgs>(wrong).is_err());
}

/// An older writer can leave the markers in place but add mail outside the index.
#[test]
fn relay_poll_keeps_both_indexed_and_unindexed_asks() {
    let (mut lab, lead, relay) = relay_seats();
    let grant = lab.delegate(relay, READ);
    let binding = lab.bind(grant, lead, "phone");
    lab.post(Some(lead.key), lab.to(&[lab.owner]), "indexed");
    let mark = lab.mail(relay, binding, None).mark.unwrap();

    pack_talk::writes_room_index(false);
    lab.post(Some(lead.key), lab.to(&[lab.owner]), "unindexed");
    pack_talk::writes_room_index(true);
    let page = lab.mail(relay, binding, Some(&mark));
    assert_eq!(said(&page), [("ask", "indexed"), ("ask", "unindexed")]);
}

/// A vault of talk 0.8.0, which has no relay, takes the relay up, and a room whose turns have no index is read whole.
#[test]
fn relay_upgrade_accepts_and_reads_old_unindexed_room() {
    let old = include_bytes!("talk-0.8.0.bin");
    let old = core_pack_api::Declaration::decode(old).unwrap();
    let mut lab = Lab::with(old, Build::default());
    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));
    pack_talk::writes_room_index(false);
    let root = lab.post(None, lab.to(&[lead.person.0]), "status?");
    lab.post(Some(lead.key), lab.to(&[lab.owner]), "an old ask");
    let talk = pack_talk::declaration();
    lab.link(talk.clone());
    let steered = proofs_host::Steered::pinned(talk.pin(), pack_talk::body(), lab.steps.clone());
    let bodies = &mut lab.vault.build.bodies;
    *bodies
        .iter_mut()
        .find(|b| b.pin().name == talk.name)
        .unwrap() = std::sync::Arc::new(steered);
    lab.vault.reopen();
    lab.vault.accept_upgrade(&talk);
    lab.vault.reopen();
    let grant = lab.delegate(relay, READ);
    let binding = lab.bind(grant, lead, "phone");
    lab.post(
        Some(lead.key),
        lab.answering(&root, &[lab.owner]),
        "a reply",
    );
    pack_talk::writes_room_index(true);
    let page = lab.mail(relay, binding, None);
    assert_eq!(said(&page), [("ask", "an old ask"), ("text", "a reply")]);
}
