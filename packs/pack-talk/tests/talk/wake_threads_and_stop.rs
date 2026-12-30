use super::laboratory::*;
use pack_talk::forms::*;
use pack_talk::placed::WakeInput;
use pack_talk::{keys, kinds, verbs};
use serde_json::json;

fn expected(post: &Posted, thread: Option<Id>) -> WakeTurn {
    WakeTurn {
        turn: post.turn,
        thread,
        message: post.messages.last().copied(),
    }
}

#[test]
fn wake_take_returns_one_thread_at_a_time_with_turn_thread_and_message_and_leaves_other_threads_due()
 {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let author = lab.person("lead");
    let lead = author.person.0;
    let peer = Some(lab.person("peer").key);
    lab.enrol(1, 100);
    lab.say_wakes(None, "resumed");
    let room = lab.room.id;
    let a = lab.post(Some(author.key), lab.to(&[]), "A").turn;
    let b = lab.post(Some(author.key), lab.to(&[]), "B").turn;
    let key = mark_key(room, Some(lead));
    assert!(!lab.take(by, lead).taken);
    let reply = |root, head| TurnPlacing {
        thread: Some(root),
        ..placing(room, Some(head))
    };
    let a1 = lab.post(peer, reply(a, a), "first in A");
    let b1 = lab.post(peer, reply(b, b), "first in B");
    let trunk = lab.post(peer, lab.to(&[]), "trunk");
    let stop = lab.post(None, lab.to(&[]), "/stop").turn;
    let mut parts = turn(reply(b, b1.turn), "Owner in B");
    parts.parts.push(PartArgs {
        text: "newest message".into(),
        quote: None,
    });
    let b2 = lab.post_with(None, verbs::TURN_POST, &parts);
    lab.set(keys::WAKE_DEBOUNCE_MS, json!(3_500));
    lab.vault.machine.later(4_000);
    let token = lab.wake(by, lead).clock.unwrap().due_token.unwrap();
    let a2 = lab.post(peer, reply(a, a1.turn), "more in A");
    let read = lab.wake(by, lead);
    assert_eq!(
        read.clock.unwrap().due_token,
        Some(token),
        "A cannot delay or rename B"
    );
    lab.vault.machine.later(4_000);

    // The first Owner words select B, but the reply list stays oldest first. With
    // no Owner words left, A precedes the trunk even though A also has the last post.
    let batches = [
        vec![expected(&b1, Some(b)), expected(&b2, Some(b))],
        vec![expected(&a1, Some(a)), expected(&a2, Some(a))],
        vec![expected(&trunk, None)],
    ];
    for (i, turns) in batches.into_iter().enumerate() {
        let args = WakeArgs {
            page: Some(1),
            ..lab.wake_args(lead)
        };
        let due: WakeLine = lab.done(by, verbs::WAKE_READ, &args);
        assert!(due.line.starts_with("due now: "), "{}", due.line);
        assert_eq!(due.turns, turns);
        assert_eq!(due.stop_turn, (i == 0).then_some(stop));
        let taken: WakeLine = lab.done(by, verbs::WAKE_TAKE, &args);
        assert!(taken.taken);
        assert_eq!(taken.turns, turns);
        let mark: WakeMark = lab.rows(&kinds::WAKE_MARK)[&key].read().unwrap();
        if i == 0 {
            assert_eq!(mark.took, [b2.turn, b1.turn]);
            assert_eq!(mark.read_on.unwrap().turn, b);
            lab.vault.reopen();
        } else if i == 2 {
            assert_eq!(mark.read_on.unwrap().turn, a2.turn);
        }
    }
    let quiet = lab.wake(by, lead);
    assert_eq!(quiet.line, "nothing due");
    assert!(quiet.turns.is_empty());
    assert_eq!(quiet.stop_turn, None);
}

#[test]
fn owner_stop_word_sets_stop_turn_without_pausing_or_waking_and_ignores_peer_stop() {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let lead = lab.lead("lead").person.0;
    let peer = Some(lab.person("peer").key);
    lab.enrol(1, 100);
    let revision = lab.say_wakes(None, "resumed").to_hex();
    for (who, text) in [(peer, "/stop"), (None, "/stopwatch"), (None, "/stopped")] {
        let post = lab.post(who, lab.to(&[]), text);
        let read = lab.wake(by, lead);
        assert_eq!(read.stop_turn, None);
        assert_eq!(read.turns, [expected(&post, None)]);
        assert!(lab.take(by, lead).taken);
    }

    lab.set(keys::WAKE_DEBOUNCE_MS, json!(3_500));
    let args = WakeInput::Plain(WakeArgs {
        filter: Some(WakeFilter {
            gate: WakeGate::Mentions,
            admit: vec![],
        }),
        ..lab.wake_args(lead)
    });
    let gated = |lab: &mut Lab, verb| -> WakeLine { lab.done(by, verb, &args) };
    let bare = lab.post(None, lab.to(&[]), "/stop").turn;
    let read = gated(&mut lab, verbs::WAKE_READ);
    assert_eq!(read.line, "nothing due");
    assert!(read.pings.is_empty() && read.turns.is_empty());
    assert_eq!(read.stop_turn, Some(bare));
    assert_eq!(read.clock.unwrap().due_token, None);
    let consumed = gated(&mut lab, verbs::WAKE_TAKE);
    assert!(consumed.taken && consumed.turns.is_empty());
    assert_eq!(consumed.line, "taken: owner stop");
    assert_eq!(consumed.stop_turn, Some(bare));
    assert_eq!(lab.wake(by, lead).stop_turn, None);

    let ping = lab.post(peer, lab.to(&[]), "for the gate");
    lab.post(None, lab.to(&[]), "  /stop\n");
    let question = lab.post(None, lab.to(&[lead]), "first question");
    let later = lab.post(peer, lab.to(&[]), "later ping");
    let newest = lab.post(None, lab.to(&[]), "/stop please").turn;
    let settling = gated(&mut lab, verbs::WAKE_READ);
    assert!(settling.line.contains("settling"));
    assert!(settling.turns.is_empty());
    assert_eq!(settling.stop_turn, Some(newest));
    let stop = gated(&mut lab, verbs::WAKE_TAKE);
    assert!(stop.taken && stop.turns.is_empty());
    assert_eq!(stop.line, "taken: owner stop");
    assert_eq!(stop.stop_turn, Some(newest));
    let key = mark_key(lab.room.id, Some(lead));
    let mark: WakeMark = lab.rows(&kinds::WAKE_MARK)[&key].read().unwrap();
    assert!(mark.took.is_empty());
    assert_eq!(mark.read_on.unwrap().turn, bare);
    assert_eq!(gated(&mut lab, verbs::WAKE_READ).stop_turn, None);
    lab.vault.machine.later(4_000);
    let due = gated(&mut lab, verbs::WAKE_READ);
    assert_eq!(due.pings[0].turn, ping.turn);
    assert_eq!(due.turns, [expected(&question, None)]);
    assert!(gated(&mut lab, verbs::WAKE_TAKE).taken);
    let pending = gated(&mut lab, verbs::WAKE_READ);
    assert_eq!(
        pending.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
        [later.turn]
    );
    assert_eq!(lab.take(by, lead).turns, [expected(&later, None)]);

    let next = lab.post(None, lab.to(&[]), "next question");
    lab.vault.machine.later(4_000);
    let awake = lab.wake(by, lead);
    assert_eq!(awake.turns, [expected(&next, None)]);
    assert_eq!(awake.stop_turn, None);
    assert_eq!(awake.clock.unwrap().stop_revision, revision);
    lab.say_wakes(None, "paused");
    lab.post(None, lab.to(&[]), "/stop");
    let paused = lab.wake(by, lead);
    assert_eq!(paused.line, "paused");
    assert!(paused.turns.is_empty() && paused.stop_turn.is_none());
}
