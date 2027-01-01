use super::laboratory::*;
use crate::history::{pings, reply_to};
use pack_talk::forms::*;
use pack_talk::{keys, verbs};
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
    let a = lab.say(Some(author.key), "A").turn;
    let b = lab.say(Some(author.key), "B").turn;
    assert!(!lab.take(by, lead).taken);
    let reply = |root, head| reply_to(room, root, head);
    let a1 = lab.post(peer, reply(a, a), "first in A");
    let b1 = lab.post(peer, reply(b, b), "first in B");
    let trunk = lab.say(peer, "trunk");
    let stop = lab.say(None, "/stop").turn;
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
        let (mark, _) = lab.mark(lead);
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
    let (mut lab, by, lead, peer) = gated_room();
    lab.enrol(1, 100);
    let revision = lab.say_wakes(None, "resumed").to_hex();
    for (who, text) in [(peer, "/stop"), (None, "/stopwatch"), (None, "/stopped")] {
        let post = lab.say(who, text);
        let read = lab.wake(by, lead);
        assert_eq!(read.stop_turn, None);
        assert_eq!(read.turns, [expected(&post, None)]);
        assert!(lab.take(by, lead).taken);
    }

    lab.set(keys::WAKE_DEBOUNCE_MS, json!(3_500));
    let mentions = filter(WakeGate::Mentions, &[]);
    let gated = |lab: &mut Lab, verb| lab.gated(by, verb, lead, &mentions);
    let bare = lab.say(None, "/stop").turn;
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

    let ping = lab.say(peer, "for the gate");
    lab.say(None, "  /stop\n");
    let question = lab.post(None, lab.to(&[lead]), "first question");
    let later = lab.say(peer, "later ping");
    let newest = lab.say(None, "/stop please").turn;
    let settling = gated(&mut lab, verbs::WAKE_READ);
    assert!(settling.line.contains("settling"));
    assert!(settling.turns.is_empty());
    assert_eq!(settling.stop_turn, Some(newest));
    let stop = gated(&mut lab, verbs::WAKE_TAKE);
    assert!(stop.taken && stop.turns.is_empty());
    assert_eq!(stop.line, "taken: owner stop");
    assert_eq!(stop.stop_turn, Some(newest));
    let (mark, _) = lab.mark(lead);
    assert!(mark.took.is_empty());
    assert_eq!(mark.read_on.unwrap().turn, bare);
    assert_eq!(gated(&mut lab, verbs::WAKE_READ).stop_turn, None);
    lab.vault.machine.later(4_000);
    let due = gated(&mut lab, verbs::WAKE_READ);
    assert_eq!(due.pings[0].turn, ping.turn);
    assert_eq!(due.turns, [expected(&question, None)]);
    assert!(gated(&mut lab, verbs::WAKE_TAKE).taken);
    let pending = gated(&mut lab, verbs::WAKE_READ);
    assert_eq!(pings(&pending), [later.turn]);
    assert_eq!(lab.take(by, lead).turns, [expected(&later, None)]);

    let next = lab.say(None, "next question");
    lab.vault.machine.later(4_000);
    let awake = lab.wake(by, lead);
    assert_eq!(awake.turns, [expected(&next, None)]);
    assert_eq!(awake.stop_turn, None);
    assert_eq!(awake.clock.unwrap().stop_revision, revision);
    lab.say_wakes(None, "paused");
    lab.say(None, "/stop");
    let paused = lab.wake(by, lead);
    assert_eq!(paused.line, "paused");
    assert!(paused.turns.is_empty() && paused.stop_turn.is_none());
}

fn gated_room() -> (Lab, Who, Id, Who) {
    let mut lab = Lab::open();
    let by = Some(lab.carrier("carrier").key);
    let lead = lab.lead("lead").person.0;
    let peer = Some(lab.person("peer").key);
    (lab, by, lead, peer)
}

#[test]
fn a_declined_ping_yields_to_later_turns_but_an_admitted_ping_holds_the_cursor() {
    let (mut lab, by, lead, peer) = gated_room();
    let room = lab.room.id;
    let side = lab.say(peer, "side thread B").turn;
    let other = lab.say(peer, "thread A").turn;
    assert!(lab.take(by, lead).taken);

    let pending = |lab: &mut Lab, gate: &WakeFilter, ids: &[Id]| {
        let line = lab.gated(by, verbs::WAKE_READ, lead, gate);
        assert_eq!(line.line, "nothing due");
        assert_eq!(pings(&line), ids);
    };
    let take = |lab: &mut Lab, gate: &WakeFilter, post: &Posted, thread, cursor, tail: &[Id]| {
        let line = lab.gated(by, verbs::WAKE_TAKE, lead, gate);
        assert!(line.taken);
        assert_eq!(line.turns, [expected(post, thread)]);
        lab.assert_cursor(lead, Some(cursor), tail);
    };
    let ping = |lab: &mut Lab, head| lab.post(peer, reply_to(room, side, head), "ping");
    let mentions = filter(WakeGate::Mentions, &[]);
    let first = ping(&mut lab, side);
    pending(&mut lab, &mentions, &[first.turn]);
    let trunk = lab.post(peer, lab.to(&[lead]), "hey lead on trunk");
    take(&mut lab, &mentions, &trunk, None, trunk.turn, &[]);
    pending(&mut lab, &mentions, &[]);

    let second = ping(&mut lab, first.turn);
    let mut reply = reply_to(room, other, other);
    reply.addressed.push(Addressed::Person(lead));
    let addressed = lab.post(peer, reply, "hey lead in A");
    take(
        &mut lab,
        &mentions,
        &addressed,
        Some(other),
        addressed.turn,
        &[],
    );

    let owners = filter(WakeGate::MentionsAndOwner, &[]);
    let third = ping(&mut lab, second.turn);
    let owner = lab.say(None, "owner word on trunk");
    let later = ping(&mut lab, third.turn);
    take(&mut lab, &owners, &owner, None, owner.turn, &[]);
    pending(&mut lab, &owners, &[later.turn]);

    // Owner priority puts the newer turn in the tail until the admitted ping is taken.
    let next = lab.say(None, "more owner words");
    let admitted = filter(WakeGate::MentionsAndOwner, &[later.turn]);
    take(&mut lab, &admitted, &next, None, owner.turn, &[next.turn]);
    take(&mut lab, &admitted, &later, Some(side), next.turn, &[]);
}

#[test]
fn even_with_stops_only_evicted_pings_leave_the_pending_window() {
    let (mut lab, by, lead, peer) = gated_room();
    let mentions = filter(WakeGate::Mentions, &[]);
    let mut sent = Vec::new();
    let mut second_stop = None;
    assert_eq!(WAKE_PINGS_MAX, 16);
    for (start, end) in [(6, 22), (12, 28), (28, 44), (33, 49), (45, 61)] {
        let mut stop = (end == 28).then(|| lab.say(None, "/stop").turn);
        for i in sent.len()..end {
            sent.push(lab.say(peer, &format!("declined ping {i}")).turn);
        }
        if end == 44 {
            second_stop = Some(lab.say(None, "/stop again").turn);
            stop = second_stop;
        }
        let taken = lab.gated(by, verbs::WAKE_TAKE, lead, &mentions);
        assert_eq!(taken.taken, stop.is_some());
        assert_eq!(taken.stop_turn, stop);
        assert!(taken.turns.is_empty());
        assert_eq!(pings(&taken), sent[start..end]);
        // This stop remains ahead of the cursor through one empty poll.
        let tail = if end == 49 { second_stop } else { stop };
        lab.assert_cursor(lead, Some(sent[start - 1]), tail.as_slice());
        let read = lab.gated(by, verbs::WAKE_READ, lead, &mentions);
        assert_eq!(read.line, "nothing due");
        assert_eq!(pings(&read), sent[start..end]);
        if stop.is_none() {
            assert_eq!(taken.line, "nothing due");
        }
    }
    let admit = filter(WakeGate::Mentions, &[sent[45]]);
    let taken = lab.gated(by, verbs::WAKE_TAKE, lead, &admit);
    assert!(taken.taken);
    assert_eq!(taken.turns.len(), 1);
    assert_eq!(taken.turns[0].turn, sent[45]);
    lab.assert_cursor(lead, Some(sent[45]), &[]);
    let remaining = lab.gated(by, verbs::WAKE_READ, lead, &mentions);
    assert_eq!(pings(&remaining), sent[46..]);
}
