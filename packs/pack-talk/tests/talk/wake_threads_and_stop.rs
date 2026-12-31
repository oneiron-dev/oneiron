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

fn mark_and_tail(lab: &mut Lab, lead: Id) -> (WakeMark, Vec<Id>) {
    let key = mark_key(lab.room.id, Some(lead));
    let row = &lab.rows(&kinds::WAKE_MARK)[&key];
    let (mark, rest) = postcard::take_from_bytes::<WakeMark>(&row.body).unwrap();
    let tail = if rest.is_empty() {
        Vec::new()
    } else {
        postcard::from_bytes::<Vec<Id>>(rest).unwrap()
    };
    (mark, tail)
}

fn gated_wake(lab: &mut Lab, who: Who, verb: Name, lead: Id, filter: &WakeFilter) -> WakeLine {
    let args = WakeArgs {
        filter: Some(filter.clone()),
        ..lab.wake_args(lead)
    };
    lab.done(who, verb, &WakeInput::Plain(args))
}

#[test]
fn wake_hold_declined_side_thread_ping_and_evicted_pings_do_not_pin_cursor() {
    // (a) Under `WakeGate::Mentions` and `WakeGate::MentionsAndOwner`, declined peer pings in
    // side thread B are covered by later eligible turns on trunk or thread A, advancing
    // `mark.read_on` and draining `taken_since_cursor`, while admitted side-thread turns stay
    // pending and later pings remain visible.
    {
        let mut lab = Lab::open();
        let by = Some(lab.carrier("carrier").key);
        let lead = lab.lead("lead").person.0;
        let peer = Some(lab.person("peer").key);
        let room = lab.room.id;
        let reply = |root, head, addressed: &[Id]| TurnPlacing {
            thread: Some(root),
            addressed: addressed.iter().copied().map(Addressed::Person).collect(),
            ..placing(room, Some(head))
        };

        // Peer authors both thread trunks so unaddressed peer replies in B are gated into pings.
        let root_b = lab.post(peer, lab.to(&[]), "side thread B").turn;
        let root_a = lab.post(peer, lab.to(&[]), "thread A").turn;
        assert!(lab.take(by, lead).taken);

        let mentions = WakeFilter {
            gate: WakeGate::Mentions,
            admit: vec![],
        };
        let ping_b1 = lab
            .post(peer, reply(root_b, root_b, &[]), "declined ping in B")
            .turn;
        let read_ping = gated_wake(&mut lab, by, verbs::WAKE_READ, lead, &mentions);
        assert_eq!(read_ping.line, "nothing due");
        assert_eq!(
            read_ping.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
            vec![ping_b1]
        );

        // Eligible trunk turn covers the earlier side-thread ping and drains the cursor.
        let trunk_el = lab.post(peer, lab.to(&[lead]), "hey lead on trunk");
        let taken_trunk = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
        assert!(taken_trunk.taken);
        assert_eq!(taken_trunk.turns, vec![expected(&trunk_el, None)]);
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, trunk_el.turn);
        assert!(tail.is_empty());
        let after_trunk = gated_wake(&mut lab, by, verbs::WAKE_READ, lead, &mentions);
        assert_eq!(after_trunk.line, "nothing due");
        assert!(after_trunk.pings.is_empty());

        // Declined ping in B followed by an eligible turn in thread A likewise advances and drains.
        let ping_b2 = lab
            .post(
                peer,
                reply(root_b, ping_b1, &[]),
                "second declined ping in B",
            )
            .turn;
        let a_el = lab.post(peer, reply(root_a, root_a, &[lead]), "hey lead in A");
        let taken_a = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
        assert!(taken_a.taken);
        assert_eq!(taken_a.turns, vec![expected(&a_el, Some(root_a))]);
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, a_el.turn);
        assert!(tail.is_empty());

        // Under `WakeGate::MentionsAndOwner`: earlier side-thread ping is covered, cursor advances
        // to the Owner turn, tail stays empty, and a ping strictly AFTER the Owner turn stays visible.
        let mentions_and_owner = WakeFilter {
            gate: WakeGate::MentionsAndOwner,
            admit: vec![],
        };
        let ping_b3 = lab
            .post(
                peer,
                reply(root_b, ping_b2, &[]),
                "declined ping before owner",
            )
            .turn;
        let owner_trunk = lab.post(None, lab.to(&[]), "owner word on trunk");
        let later_ping = lab.post(
            peer,
            reply(root_b, ping_b3, &[]),
            "ping strictly after owner turn",
        );
        let taken_owner = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions_and_owner);
        assert!(taken_owner.taken);
        assert_eq!(taken_owner.turns, vec![expected(&owner_trunk, None)]);
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, owner_trunk.turn);
        assert!(tail.is_empty());
        let after_owner = gated_wake(&mut lab, by, verbs::WAKE_READ, lead, &mentions_and_owner);
        assert_eq!(after_owner.line, "nothing due");
        assert_eq!(
            after_owner.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
            vec![later_ping.turn]
        );

        // An admitted side-thread turn enters `eligible` (not `pings`), so an Owner trunk batch
        // takes first while keeping the admitted side-thread turn pending for the very next wake.
        let owner_trunk2 = lab.post(None, lab.to(&[]), "second owner word on trunk");
        let admitted = WakeFilter {
            gate: WakeGate::MentionsAndOwner,
            admit: vec![later_ping.turn],
        };
        let first_take = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &admitted);
        assert!(first_take.taken);
        assert_eq!(first_take.turns, vec![expected(&owner_trunk2, None)]);
        let (pinned, pinned_tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(pinned.read_on.unwrap().turn, owner_trunk.turn);
        assert_eq!(pinned_tail, vec![owner_trunk2.turn]);

        let second_take = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &admitted);
        assert!(second_take.taken);
        assert_eq!(second_take.turns, vec![expected(&later_ping, Some(root_b))]);
        let (drained, drained_tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(drained.read_on.unwrap().turn, owner_trunk2.turn);
        assert!(drained_tail.is_empty());
    }

    // (b) When > WAKE_PINGS_MAX (22+) declined pings accumulate, empty WAKE_TAKE polls and `/stop`
    // takes advance `mark.read_on` past evicted oldest pings while keeping all 16 newest visible
    // pings intact and keeping `taken_since_cursor` strictly bounded.
    {
        let mut lab = Lab::open();
        let by = Some(lab.carrier("carrier").key);
        let lead = lab.lead("lead").person.0;
        let peer = Some(lab.person("peer").key);
        let mentions = WakeFilter {
            gate: WakeGate::Mentions,
            admit: vec![],
        };

        let mut pings = Vec::new();
        for i in 0..22 {
            pings.push(
                lab.post(peer, lab.to(&[]), &format!("declined ping {i}"))
                    .turn,
            );
        }

        // Empty WAKE_TAKE poll advances `read_on` to the newest evicted ping (`pings[5]`),
        // preserving all 16 newest visible pings (`pings[6..22]`) and an empty tail.
        let empty = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
        assert!(!empty.taken);
        assert_eq!(empty.line, "nothing due");
        assert_eq!(empty.pings.len(), WAKE_PINGS_MAX);
        assert_eq!(
            empty.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
            pings[6..22].to_vec()
        );
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, pings[5]);
        assert!(tail.is_empty());
        let read_after = gated_wake(&mut lab, by, verbs::WAKE_READ, lead, &mentions);
        assert_eq!(
            read_after.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
            pings[6..22].to_vec()
        );

        // Interleave `/stop` takes with further declined pings past `WAKE_PINGS_MAX`:
        // `read_on` keeps advancing past evicted pings, older consumed stops are pruned,
        // and `taken_since_cursor` remains strictly bounded.
        let stop1 = lab.post(None, lab.to(&[]), "/stop").turn;
        for i in 22..28 {
            pings.push(
                lab.post(peer, lab.to(&[]), &format!("declined ping {i}"))
                    .turn,
            );
        }
        let take_stop1 = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
        assert!(take_stop1.taken);
        assert_eq!(take_stop1.stop_turn, Some(stop1));
        assert!(take_stop1.turns.is_empty());
        assert_eq!(
            take_stop1.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
            pings[12..28].to_vec()
        );
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, pings[11]);
        assert_eq!(tail, vec![stop1]);

        for i in 28..44 {
            pings.push(
                lab.post(peer, lab.to(&[]), &format!("declined ping {i}"))
                    .turn,
            );
        }
        let stop2 = lab.post(None, lab.to(&[]), "/stop again").turn;
        let take_stop2 = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
        assert!(take_stop2.taken);
        assert_eq!(take_stop2.stop_turn, Some(stop2));
        assert!(take_stop2.turns.is_empty());
        assert_eq!(
            take_stop2.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
            pings[28..44].to_vec()
        );
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, pings[27]);
        assert_eq!(tail, vec![stop2]);

        // Empty polls preserve `stop2` while it is ahead of `read_on`, then prune it once
        // further evicted pings push `read_on` past `stop2`, keeping all 16 visible pings intact.
        for i in 44..49 {
            pings.push(
                lab.post(peer, lab.to(&[]), &format!("declined ping {i}"))
                    .turn,
            );
        }
        let poll1 = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
        assert!(!poll1.taken);
        assert_eq!(poll1.stop_turn, None);
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, pings[32]);
        assert_eq!(tail, vec![stop2]);

        for i in 49..61 {
            pings.push(
                lab.post(peer, lab.to(&[]), &format!("declined ping {i}"))
                    .turn,
            );
        }
        let poll2 = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &mentions);
        assert!(!poll2.taken);
        assert_eq!(poll2.stop_turn, None);
        assert_eq!(
            poll2.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
            pings[45..61].to_vec()
        );
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, pings[44]);
        assert!(tail.is_empty());

        // The oldest still-visible ping (`pings[45]`) remains intact and can still be admitted.
        let admit_visible = WakeFilter {
            gate: WakeGate::Mentions,
            admit: vec![pings[45]],
        };
        let wake_admitted = gated_wake(&mut lab, by, verbs::WAKE_TAKE, lead, &admit_visible);
        assert!(wake_admitted.taken);
        assert_eq!(
            wake_admitted
                .turns
                .iter()
                .map(|t| t.turn)
                .collect::<Vec<_>>(),
            vec![pings[45]]
        );
        let (mark, tail) = mark_and_tail(&mut lab, lead);
        assert_eq!(mark.read_on.unwrap().turn, pings[45]);
        assert!(tail.is_empty());
        let remaining = gated_wake(&mut lab, by, verbs::WAKE_READ, lead, &mentions);
        assert_eq!(
            remaining.pings.iter().map(|p| p.turn).collect::<Vec<_>>(),
            pings[46..61].to_vec()
        );
    }
}
