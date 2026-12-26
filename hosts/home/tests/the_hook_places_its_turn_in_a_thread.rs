//! A hook start and end told a thread place their one turn in that thread after its last turn,
//! keep the room's trunk untouched, and write nothing when any placing name is refused.

use host_node::hook::{ADDRESSED_VAR, ANSWERS_VAR, NOT_KEPT_WHOLE, REPLY_VIEW_VAR, THREAD_VAR};
use proofs_host::program::{Home, Seat, fed, now_ms, text, wait_for, world};
use proofs_host::threads::passed;
use serde_json::{Value, json};
use std::process::Command;

fn run_hook(
    home: &Home,
    seat: &Seat,
    place: &Value,
    room: &Value,
    args: &[&str],
    event: &str,
    env: &[(&str, &str)],
) -> (String, String) {
    let mut cmd = home.hook_at(seat, place, room, args);
    cmd.envs(env.iter().copied());
    let out = fed(&mut cmd, event.as_bytes());
    assert!(out.status.success(), "{args:?}: {out:?}");
    (
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn wait_after_turn(turn: &Value) {
    let at = turn["row"]["at"].as_u64().unwrap_or(0);
    wait_for("the clock to pass the turn", || {
        (now_ms() > at).then_some(())
    });
}

fn post_trunk(
    home: &Home,
    seat: &Seat,
    place: &Value,
    room: &Value,
    words: &str,
    addressed: Value,
) -> (Value, Value) {
    let args = home.post_at(place, room, words, addressed);
    let mut answer = home.call_as(seat, place, "talk.turn.post", args.clone());
    assert_eq!(
        answer["result"]["answer"], "done",
        "{words} ({args}): {answer}"
    );
    let done = answer["result"].take();
    passed(&done);
    (
        done["output"]["turn"].clone(),
        done["output"]["messages"][0].clone(),
    )
}

fn post_trunk_after(
    home: &Home,
    seat: &Seat,
    place: &Value,
    room: &Value,
    head: Value,
    words: &str,
    addressed: Value,
) -> (Value, Value) {
    let args = json!({
        "placing": {
            "room": room,
            "thread": null,
            "head": head,
            "answers": null,
            "addressed": addressed,
            "once_for": null,
            "continues": null,
            "regenerates": null,
            "started_session": null,
        },
        "parts": [{"text": words, "quote": null}],
        "end": "Complete",
    });
    let mut answer = home.call_as(seat, place, "talk.turn.post", args.clone());
    assert_eq!(
        answer["result"]["answer"], "done",
        "{words} ({args}): {answer}"
    );
    let done = answer["result"].take();
    passed(&done);
    (
        done["output"]["turn"].clone(),
        done["output"]["messages"][0].clone(),
    )
}

fn post_reply(
    home: &Home,
    seat: &Seat,
    room: &Value,
    thread: &Value,
    after: &Value,
    words: &str,
    addressed: Value,
) -> (Value, Value) {
    let args = json!({
        "placing": {
            "room": room,
            "thread": thread,
            "head": after,
            "answers": null,
            "addressed": addressed,
            "once_for": null,
            "continues": null,
            "regenerates": null,
            "started_session": null,
        },
        "parts": [{"text": words, "quote": null}],
        "end": "Complete",
    });
    let done = home.act(seat, "talk.turn.post", args);
    passed(&done);
    (
        done["output"]["turn"].clone(),
        done["output"]["messages"][0].clone(),
    )
}

fn read_turn(home: &Home, seat: &Seat, room: &Value, turn: &Value) -> Value {
    let out = home.by(seat, "talk.read.turn", json!({"room": room, "turn": turn}));
    out["turn"].clone()
}

fn read_thread_turns(home: &Home, room: &Value, thread: &Value) -> Vec<Value> {
    let page = home.owner(
        "talk.read.thread",
        json!({"room": room, "thread": thread, "after": null, "rows": 50}),
    );
    page["turns"].as_array().cloned().unwrap_or_default()
}

fn trunk_turns_in(home: &Home, place: &Value, room: &Value) -> (Value, Vec<Value>) {
    let page = home.owner_at(
        place,
        "talk.read.room",
        json!({"room": room, "after": null, "rows": 50}),
    );
    let trunk: Vec<Value> = page["turns"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t["row"]["thread"].is_null())
        .collect();
    (page["head"].clone(), trunk)
}

fn stop_event(session: &str, asked: &str, said: &str) -> String {
    json!({
        "hook_event_name": "Stop",
        "session_id": session,
        "asked": asked,
        "said": said,
    })
    .to_string()
}

fn joined_messages(turn: &Value) -> String {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_hook_start_told_a_thread_writes_its_turn_in_that_thread_and_its_end_ends_it() {
    let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
    home.never_ask();
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    home.member(&alice);
    home.member(&bob);
    let room = home.room(&[&alice, &bob]);

    let (p, msg_p) = post_trunk(
        &home,
        &alice,
        &home.place,
        &room,
        "Is the gate painted yet?",
        json!([{"Person": bob.id}]),
    );

    let (out, err) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &[
            "start",
            "--session",
            "thread-s1",
            "--query",
            "check the gate",
            "--thread",
            text(&p),
            "--answers",
            text(&msg_p),
            "--addressed",
            text(&alice.id),
        ],
        "",
        &[],
    );
    assert_eq!(err, "");
    assert!(
        out.contains("Is the gate painted yet?"),
        "start in a thread must show the post it answers: {out}"
    );

    let replies = read_thread_turns(&home, &room, &p);
    assert_eq!(
        replies.len(),
        1,
        "expected one opened reply in thread: {replies:?}"
    );
    let t1_id = replies[0]["turn"].clone();
    let t1 = read_turn(&home, &bob, &room, &t1_id);
    assert_eq!(t1["row"]["thread"], p);
    assert_eq!(t1["row"]["follows"], p);
    assert_eq!(t1["row"]["answers"], msg_p);
    assert_eq!(t1["row"]["addressed_to"], json!([alice.id]));
    assert_eq!(t1["end"], "Incomplete");

    let (head_after_start, trunk_after_start) = trunk_turns_in(&home, &home.place, &room);
    assert_eq!(
        head_after_start, p,
        "room head must not move for a thread start"
    );
    assert_eq!(trunk_after_start.len(), 1);

    let (end_out, end_err) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &["end", "--session", "thread-s1"],
        &stop_event("thread-s1", "check the gate", "Painted green on Friday."),
        &[],
    );
    assert_eq!(end_err, "");
    assert!(
        end_out.contains(&format!("kept turn {}", text(&t1_id))),
        "end must keep the same opened turn: {end_out}"
    );

    let t1_done = read_turn(&home, &bob, &room, &t1_id);
    assert_eq!(t1_done["turn"], t1_id);
    assert_eq!(t1_done["end"], "Complete");
    assert_eq!(t1_done["row"]["thread"], p);
    assert_eq!(t1_done["row"]["follows"], p);
    assert_eq!(t1_done["row"]["answers"], msg_p);
    assert_eq!(t1_done["row"]["addressed_to"], json!([alice.id]));
    assert!(joined_messages(&t1_done).contains("Painted green on Friday."));

    let replies_after_end = read_thread_turns(&home, &room, &p);
    assert_eq!(
        replies_after_end.len(),
        1,
        "one exchange must write no second turn: {replies_after_end:?}"
    );
    let (head_after_end, trunk_after_end) = trunk_turns_in(&home, &home.place, &room);
    assert_eq!(
        head_after_end, p,
        "room head must not move for a thread end"
    );
    assert_eq!(trunk_after_end.len(), 1, "trunk must hold no new turn");
}

#[test]
fn a_second_exchange_follows_the_threads_last_turn() {
    let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
    home.never_ask();
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    let carol = home.seat("carol");
    home.member(&alice);
    home.member(&bob);
    home.member(&carol);
    let room = home.room(&[&alice, &bob, &carol]);

    let (p, msg_p) = post_trunk(
        &home,
        &alice,
        &home.place,
        &room,
        "Check the north fence",
        json!([{"Person": bob.id}]),
    );

    let (_, err1) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &[
            "start",
            "--session",
            "ex1",
            "--query",
            "inspect north fence",
            "--thread",
            text(&p),
            "--answers",
            text(&msg_p),
            "--addressed",
            text(&alice.id),
        ],
        "",
        &[],
    );
    assert_eq!(err1, "");
    let (_, end_err1) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &["end", "--session", "ex1", "--thread", text(&p)],
        &stop_event("ex1", "inspect north fence", "Two slats are warped."),
        &[],
    );
    assert_eq!(end_err1, "");

    let replies1 = read_thread_turns(&home, &room, &p);
    assert_eq!(replies1.len(), 1);
    let t1 = replies1[0]["turn"].clone();
    assert_eq!(replies1[0]["row"]["follows"], p);
    assert_eq!(replies1[0]["end"], "Complete");
    wait_after_turn(&replies1[0]);

    let (t2, msg_t2) = post_reply(
        &home,
        &carol,
        &room,
        &p,
        &t1,
        "North post is loose too.",
        json!([{"Person": bob.id}]),
    );

    let env = [
        (THREAD_VAR, text(&p)),
        (ANSWERS_VAR, text(&msg_t2)),
        (ADDRESSED_VAR, text(&carol.id)),
    ];
    let (out2, err2) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &["start", "--session", "ex2", "--query", "tighten north post"],
        "",
        &env,
    );
    assert_eq!(err2, "");
    assert!(
        out2.contains("North post is loose too."),
        "second start in thread must show the reply it answers: {out2}"
    );

    let replies2 = read_thread_turns(&home, &room, &p);
    assert_eq!(replies2.len(), 3);
    let t3_id = replies2[2]["turn"].clone();
    let t3 = read_turn(&home, &bob, &room, &t3_id);
    assert_eq!(t3["row"]["thread"], p);
    assert_eq!(
        t3["row"]["follows"], t2,
        "second exchange must follow the thread's last turn"
    );
    assert_eq!(t3["row"]["answers"], msg_t2);
    assert_eq!(t3["row"]["addressed_to"], json!([carol.id]));
    assert_eq!(t3["end"], "Incomplete");

    let (end_out2, end_err2) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &["end", "--session", "ex2"],
        &stop_event("ex2", "tighten north post", "Braced the north post."),
        &env,
    );
    assert_eq!(end_err2, "");
    assert!(end_out2.contains(&format!("kept turn {}", text(&t3_id))));

    let t3_done = read_turn(&home, &bob, &room, &t3_id);
    assert_eq!(t3_done["end"], "Complete");
    assert_eq!(t3_done["row"]["thread"], p);
    assert_eq!(t3_done["row"]["follows"], t2);
    assert_eq!(t3_done["row"]["answers"], msg_t2);
    assert_eq!(t3_done["row"]["addressed_to"], json!([carol.id]));
    wait_after_turn(&t3_done);

    // An end with no prior opening stays in the named thread after its last turn, never on trunk.
    let (end_only_out, end_only_err) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &["end", "--session", "no-start", "--thread", text(&p)],
        &stop_event("no-start", "add bolt", "Added a galvanized bolt."),
        &[],
    );
    assert_eq!(end_only_err, "");
    let replies3 = read_thread_turns(&home, &room, &p);
    assert_eq!(replies3.len(), 4);
    let t4 = &replies3[3];
    assert!(end_only_out.contains(&format!("kept turn {}", text(&t4["turn"]))));
    assert_eq!(t4["row"]["thread"], p);
    assert_eq!(t4["row"]["follows"], t3_id);
    assert_eq!(t4["end"], "Complete");

    let (head, trunk) = trunk_turns_in(&home, &home.place, &room);
    assert_eq!(head, p);
    assert_eq!(trunk.len(), 1);
}

#[test]
fn a_hook_told_nothing_places_its_turn_as_today() {
    let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
    home.never_ask();
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    home.member(&alice);
    home.member(&bob);
    let room = home.room(&[&alice, &bob]);

    let (p, _) = post_trunk(
        &home,
        &alice,
        &home.place,
        &room,
        "Trunk status update?",
        json!([]),
    );

    let (_, start_err) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &["start", "--session", "plain-s", "--query", "status update"],
        "",
        &[],
    );
    assert_eq!(start_err, "");

    let (end_out, end_err) = run_hook(
        &home,
        &bob,
        &home.place,
        &room,
        &["end", "--session", "plain-s"],
        &stop_event("plain-s", "status update", "All clear on the trunk."),
        &[],
    );
    assert_eq!(end_err, "");

    let (head, trunk) = trunk_turns_in(&home, &home.place, &room);
    assert_eq!(trunk.len(), 2);
    let t1_id = trunk[1]["turn"].clone();
    assert_eq!(head, t1_id, "trunk head must advance as today");
    assert!(end_out.contains(&format!("kept turn {}", text(&t1_id))));

    let t1 = read_turn(&home, &bob, &room, &t1_id);
    assert!(t1["row"]["thread"].is_null());
    assert_eq!(t1["row"]["follows"], p);
    assert!(t1["row"]["answers"].is_null());
    assert_eq!(t1["row"]["addressed_to"], json!([]));
    assert_eq!(t1["end"], "Complete");
}

#[test]
fn a_thread_of_another_room_an_unreadable_thread_or_a_stranger_writes_nothing() {
    let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
    home.never_ask();
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    let stranger = home.seat("stranger");
    home.member(&alice);
    home.member(&bob);
    home.member(&stranger);

    // Room 1: Alice posts `p_unreadable` before Bob joins with `FromNow`, so Bob is a member of
    // Room 1 with full posting power on its trunk, yet cannot read `p_unreadable`.
    let room1 = home.room(&[&alice]);
    let (p_unreadable, _) = post_trunk(
        &home,
        &alice,
        &home.place,
        &room1,
        "Before Bob joined this room",
        json!([]),
    );
    home.owner_at(
        &home.place,
        "scope.add_to_room",
        json!({"room": room1, "who": bob.id, "history": "FromNow", "role": null}),
    );
    let (p1, _m1) = post_trunk_after(
        &home,
        &alice,
        &home.place,
        &room1,
        Value::Null,
        "First visible topic",
        json!([]),
    );
    let (p2, m2) = post_trunk(
        &home,
        &alice,
        &home.place,
        &room1,
        "Second visible topic",
        json!([]),
    );
    let (r1_reply, _) = post_reply(
        &home,
        &alice,
        &room1,
        &p1,
        &p1,
        "Reply inside p1",
        json!([]),
    );

    // Room 2 at a place of its own, with Alice and Bob both members.
    let place2 = world();
    home.member_at(&alice, &place2);
    home.member_at(&bob, &place2);
    let room2 = home.owner_at(&place2, "scope.make_room", Value::Null);
    for seat in [&alice, &bob] {
        home.owner_at(
            &place2,
            "scope.add_to_room",
            json!({"room": room2, "who": seat.id, "history": "Full", "role": null}),
        );
    }
    let (p_other_room, _) = post_trunk(
        &home,
        &alice,
        &place2,
        &room2,
        "Post in another room",
        json!([]),
    );

    let all_turns_count = |place: &Value, room: &Value| -> usize {
        home.owner_at(
            place,
            "talk.read.room",
            json!({"room": room, "after": null, "rows": 50}),
        )["turns"]
            .as_array()
            .unwrap()
            .len()
    };

    let assert_nothing_written = |label: &str| {
        assert_eq!(
            all_turns_count(&home.place, &room1),
            4,
            "{label}: room1 must gain no turn"
        );
        let (head1, trunk1) = trunk_turns_in(&home, &home.place, &room1);
        assert_eq!(head1, p2, "{label}: room1 trunk head must not move");
        assert_eq!(
            trunk1.len(),
            3,
            "{label}: room1 trunk count must not change"
        );
        assert_eq!(
            read_thread_turns(&home, &room1, &p1).len(),
            1,
            "{label}: p1 thread must gain no reply"
        );
        assert_eq!(
            all_turns_count(&place2, &room2),
            1,
            "{label}: room2 must gain no turn"
        );
    };

    let cases: [(&str, Vec<&str>, &str); 5] = [
        (
            "thread of another room",
            vec!["--thread", text(&p_other_room)],
            "talk.link_refused",
        ),
        (
            "unreadable thread in same room",
            vec!["--thread", text(&p_unreadable)],
            "talk.link_refused",
        ),
        (
            "message not in thread",
            vec!["--thread", text(&p1), "--answers", text(&m2)],
            "talk.link_refused",
        ),
        (
            "stranger not on roster",
            vec!["--thread", text(&p1), "--addressed", text(&stranger.id)],
            "talk.not_in_room",
        ),
        (
            "shape refused (reply as thread)",
            vec!["--thread", text(&r1_reply)],
            "talk.shape_refused",
        ),
    ];

    for (idx, (label, placing_args, expected_word)) in cases.iter().enumerate() {
        let s_start = format!("bad-start-{idx}");
        let mut start_args = vec!["start", "--session", &s_start, "--query", "refused start"];
        start_args.extend(placing_args.iter().copied());
        let (start_out, start_err) =
            run_hook(&home, &bob, &home.place, &room1, &start_args, "", &[]);
        assert!(
            start_out.is_empty(),
            "{label} start must emit nothing: {start_out:?}"
        );
        assert!(
            start_err.contains(expected_word),
            "{label} start must end with {expected_word}, got: {start_err:?}"
        );
        assert_nothing_written(&format!("{label} (start)"));

        let s_end = format!("bad-end-{idx}");
        let mut end_args = vec!["end", "--session", &s_end];
        end_args.extend(placing_args.iter().copied());
        let (end_out, end_err) = run_hook(
            &home,
            &bob,
            &home.place,
            &room1,
            &end_args,
            &stop_event(&s_end, "refused end", "must never land"),
            &[],
        );
        assert_eq!(
            end_out,
            format!("{NOT_KEPT_WHOLE}\n"),
            "{label} end must keep nothing: {end_out:?}"
        );
        assert!(
            end_err.contains(expected_word),
            "{label} end must end with {expected_word}, got: {end_err:?}"
        );
        assert_nothing_written(&format!("{label} (end)"));
    }

    // Even when an open turn already exists in thread p1, an end told a stranger writes nothing
    // onto that open turn either.
    let (_, open_err) = run_hook(
        &home,
        &bob,
        &home.place,
        &room1,
        &[
            "start",
            "--session",
            "open-keep",
            "--query",
            "keep open clean",
            "--thread",
            text(&p1),
        ],
        "",
        &[],
    );
    assert_eq!(open_err, "");
    let replies = read_thread_turns(&home, &room1, &p1);
    assert_eq!(replies.len(), 2);
    let t_open = replies[1]["turn"].clone();
    let msg_count_before = read_turn(&home, &bob, &room1, &t_open)["messages"]
        .as_array()
        .unwrap()
        .len();

    let (refused_out, refused_err) = run_hook(
        &home,
        &bob,
        &home.place,
        &room1,
        &[
            "end",
            "--session",
            "open-keep",
            "--thread",
            text(&p1),
            "--addressed",
            text(&stranger.id),
        ],
        &stop_event("open-keep", "keep open clean", "should not write"),
        &[],
    );
    assert_eq!(refused_out, format!("{NOT_KEPT_WHOLE}\n"));
    assert!(
        refused_err.contains("talk.not_in_room"),
        "expected talk.not_in_room, got: {refused_err:?}"
    );
    let after = read_turn(&home, &bob, &room1, &t_open);
    assert_eq!(after["end"], "Incomplete");
    assert_eq!(
        after["messages"].as_array().unwrap().len(),
        msg_count_before,
        "refused placing end must write nothing onto the open turn"
    );
    assert_eq!(read_thread_turns(&home, &room1, &p1).len(), 2);
    assert_eq!(trunk_turns_in(&home, &home.place, &room1).0, p2);
}

/// One hook run with this event: what it printed, and what it said on its standard error.
fn ran(mut hook: Command, event: &str) -> (String, String) {
    let out = fed(&mut hook, event.as_bytes());
    assert!(out.status.success(), "{out:?}");
    (
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

/// An exchange that names no session is ONE turn of the thread its start was told, though its end is told none: with a
/// key folder, whose mark holds the thread, and at the Owner's door, where the open turn alone does.
#[test]
fn sessionless_and_folderless_thread_end_without_flag_closes_thread_turn() {
    let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
    home.never_ask();
    let (alice, bob) = (home.seat("alice"), home.seat("bob"));
    home.member(&alice);
    home.member(&bob);
    let room = home.room(&[&alice, &bob]);
    let posted = |words| post_trunk(&home, &alice, &home.place, &room, words, json!([]));
    let (_, elsewhere) = posted("Who has the ladder?");
    let (p, _) = posted("Is the shed dry?");

    for (keyed, ask) in [(true, "sweep the shed"), (false, "air the shed")] {
        let hook = |args: &[&str], event: &str| {
            if keyed {
                return ran(home.hook(&bob, &room, args), event);
            }
            let mut hook = home.program();
            hook.arg("hook").args(args);
            hook.args(["--place", &home.place.to_string(), "--room", text(&room)]);
            ran(hook, event)
        };
        let before = read_thread_turns(&home, &room, &p).len();
        let (_, err) = hook(&["start", "--query", ask, "--thread", text(&p)], "");
        assert_eq!(err, "");
        let opened = read_thread_turns(&home, &room, &p);
        assert_eq!(opened.len(), before + 1, "{opened:?}");
        assert_eq!(opened[before]["end"], "Incomplete");

        let said = format!("Done: {ask}.");
        let event = json!({"hook_event_name": "Stop", "asked": ask, "said": said}).to_string();
        // Found in the thread, it answers no message of another one either.
        let (out, err) = hook(&["end", "--answers", text(&elsewhere)], &event);
        assert_eq!(out, format!("{NOT_KEPT_WHOLE}\n"));
        assert!(err.contains("talk.link_refused"), "{err}");
        assert_eq!(read_thread_turns(&home, &room, &p), opened);

        let (out, err) = hook(&["end"], &event);
        assert_eq!(err, "");
        let turn = &opened[before]["turn"];
        assert!(out.contains(&format!("kept turn {}", text(turn))), "{out}");
        let ended = read_thread_turns(&home, &room, &p);
        assert_eq!(ended.len(), opened.len(), "{ended:?}");
        assert_eq!(ended[before]["turn"], *turn);
        assert_eq!(ended[before]["end"], "Complete");
        assert!(joined_messages(&ended[before]).contains(&said));
        let (head, trunk) = trunk_turns_in(&home, &home.place, &room);
        assert_eq!((head, trunk.len()), (p.clone(), 2));
    }
}

/// A start with no session and no words, which no end could tell for its own, opens no turn in the thread it is told, and
/// refuses each name that a post there would be refused for.
#[test]
fn sessionless_promptless_start_with_thread_opens_no_orphan_turn() {
    let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
    home.never_ask();
    let [alice, bob, stranger] = ["alice", "bob", "stranger"].map(|label| home.seat(label));
    for seat in [&alice, &bob, &stranger] {
        home.member(seat);
    }
    let room = home.room(&[&alice, &bob]);
    let posted = |words| post_trunk(&home, &alice, &home.place, &room, words, json!([]));
    let (_, elsewhere) = posted("Who has the ladder?");
    let (p, asked) = posted("Is the well covered?");
    let (reply, _) = post_reply(&home, &alice, &room, &p, &p, "Not yet.", json!([]));
    let stands = || {
        let trunk = trunk_turns_in(&home, &home.place, &room);
        (trunk, read_thread_turns(&home, &room, &p))
    };
    let before = stands();
    let start = |query: &str, told: &[&str]| {
        let args = [&["start", "--query", query][..], told].concat();
        let said = ran(home.hook(&bob, &room, &args), "");
        assert_eq!(stands(), before, "{args:?}");
        said
    };
    let (thread, answers) = (["--thread", text(&p)], ["--answers", text(&elsewhere)]);

    let names = [
        "--answers",
        text(&asked),
        "--addressed",
        text(&alice.id),
        "--addressed",
        "@alice",
    ];
    for (query, told) in [
        ("", &thread[..]),
        (" \n", &thread),
        ("", &[&thread[..], &names].concat()),
    ] {
        let (out, err) = start(query, told);
        assert_eq!(err, "");
        assert!(out.contains("Not yet."), "{told:?}: {out}");
    }
    assert_eq!(start("", &answers).1, "");

    for (told, word) in [
        (&["--thread", text(&room)][..], "talk.link_refused"),
        (&["--thread", text(&reply)], "talk.shape_refused"),
        (&[thread, answers].concat(), "talk.link_refused"),
        (&["--answers", text(&room)], "talk.link_refused"),
        (
            &[thread, ["--addressed", text(&stranger.id)]].concat(),
            "talk.not_in_room",
        ),
        (&["--addressed", "@nobody"], "talk.not_in_room"),
    ] {
        let (out, err) = start("", told);
        assert_eq!(out, "", "{told:?}");
        assert!(err.contains(word), "{told:?}: {err}");
    }
    let place = home.place.to_string();
    for (given, missing) in [
        (["--place", &place], "no room"),
        (["--room", text(&room)], "no place"),
    ] {
        let mut hook = home.program();
        hook.args(["hook", "start", "--query", ""]);
        hook.args(thread).args(given);
        let (out, err) = ran(hook, "");
        assert_eq!(out, "");
        assert!(err.contains(missing), "{err}");
    }

    let event = json!({"hook_event_name": "Stop", "asked": "cover it", "said": "Covered."});
    let end = home.hook(&bob, &room, &["end", "--thread", text(&p)]);
    assert_eq!(ran(end, &event.to_string()).1, "");
    let (trunk, replies) = stands();
    assert_eq!((trunk, replies.len()), (before.0, before.1.len() + 1));
    assert!(
        replies.iter().all(|turn| turn["end"] == "Complete"),
        "{replies:?}"
    );
}
