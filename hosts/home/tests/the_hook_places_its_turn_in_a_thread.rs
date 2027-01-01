use crate::{kept::run_hook, project::members};
use host_node::hook::{ADDRESSED_VAR, ANSWERS_VAR, NOT_KEPT_WHOLE, REPLY_VIEW_VAR, THREAD_VAR};
use proofs_host::program::{Home, Seat, now_ms, text, wait_for, world};
use proofs_host::shows;
use proofs_host::threads::passed;
use serde_json::{Value, json};
use std::process::Command;

fn roster<const N: usize>(names: [&str; N]) -> (Home, [Seat; N]) {
    let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
    home.never_ask();
    let seats = members(&home, names);
    (home, seats)
}

#[track_caller]
fn ok(mut hook: Command, event: &str) -> String {
    let (out, err) = run_hook(&mut hook, event);
    assert_eq!(err, "");
    out
}

#[track_caller]
fn denied(mut hook: Command, event: &str, word: &str) {
    let (out, err) = run_hook(&mut hook, event);
    if event.is_empty() {
        assert!(out.is_empty(), "{out}");
    } else {
        assert_eq!(out, format!("{NOT_KEPT_WHOLE}\n"));
    }
    assert!(err.contains(word), "expected {word}: {err}");
}

fn stop(session: &str, asked: &str, said: &str) -> String {
    json!({"hook_event_name":"Stop","session_id":session,"asked":asked,"said":said}).to_string()
}

fn post(home: &Home, seat: &Seat, place: &Value, args: Value) -> (Value, Value) {
    let mut reply = home.call_as(seat, place, "talk.turn.post", args);
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    let done = &mut reply["result"];
    passed(done);
    (
        done["output"]["turn"].take(),
        done["output"]["messages"][0].take(),
    )
}

fn wait_after(turn: &Value) {
    let at = turn["row"]["at"].as_u64().expect("turn timestamp");
    wait_for("clock past turn", || (now_ms() > at).then_some(()));
}

fn includes(turn: &Value, said: &str) {
    let words = proofs_host::kit::words(turn);
    assert!(words.contains(said), "{words}");
}

struct Desk<'a> {
    home: &'a Home,
    bob: &'a Seat,
    room: Value,
}

impl<'a> Desk<'a> {
    fn new(home: &'a Home, bob: &'a Seat, roster: &[&Seat]) -> Self {
        Self {
            home,
            bob,
            room: home.room(roster),
        }
    }

    fn hook(&self, args: &[&str]) -> Command {
        self.home.hook(self.bob, &self.room, args)
    }

    fn answer(&self, session: &str, prompt: &str, root: &Value, msg: &Value, to: &Seat) -> String {
        let mut start = self.hook(&["start", "--session", session, "--query", prompt]);
        start.args([
            "--thread",
            text(root),
            "--answers",
            text(msg),
            "--addressed",
            text(&to.id),
        ]);
        ok(start, "")
    }

    fn post(&self, seat: &Seat, words: &str) -> (Value, Value) {
        let args = self.home.post(&self.room, words, json!([]));
        post(self.home, seat, &self.home.place, args)
    }

    fn reply(&self, seat: &Seat, root: &Value, words: &str) -> Value {
        let mut args = self.home.post(&self.room, words, json!([]));
        args["placing"]["thread"] = root.clone();
        args["placing"]["head"] = root.clone();
        post(self.home, seat, &self.home.place, args).0
    }

    fn read(&self, turn: &Value) -> Value {
        let query = json!({"room":self.room,"turn":turn});
        self.home.by(self.bob, "talk.read.turn", query)["turn"].take()
    }

    fn replies(&self, p: &Value) -> Vec<Value> {
        let query = json!({"room":self.room,"thread":p,"after":null,"rows":50});
        let page = self.home.owner("talk.read.thread", query);
        page["turns"].as_array().unwrap().clone()
    }

    fn trunk(&self) -> (Value, Vec<Value>) {
        let mut page = self.home.turns(&self.room, 50);
        let trunk = page["turns"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|turn| turn["row"]["thread"].is_null())
            .cloned()
            .collect();
        (page["head"].take(), trunk)
    }

    fn head(&self, head: &Value, n: usize) {
        let (actual, trunk) = self.trunk();
        assert_eq!(actual, *head);
        assert_eq!(trunk.len(), n);
    }
}

#[test]
fn a_hook_start_told_a_thread_writes_its_turn_in_that_thread_and_its_end_ends_it() {
    let (home, [alice, bob]) = roster(["alice", "bob"]);
    let d = Desk::new(&home, &bob, &[&alice, &bob]);
    let question = "Is the gate painted yet?";
    let args = home.post(&d.room, question, json!([{"Person":bob.id}]));
    let (p, msg) = post(&home, &alice, &home.place, args);
    let session = "thread-s1";
    let shown = d.answer(session, "check the gate", &p, &msg, &alice);
    assert!(shown.contains(question));
    let check = |end: &str| {
        let replies = d.replies(&p);
        assert_eq!(replies.len(), 1);
        let turn = d.read(&replies[0]["turn"]);
        shows!(turn,{"turn":replies[0]["turn"],"end":end,"row":{
            "thread":p,"follows":p,"answers":msg,"addressed_to":[alice.id]
        }});
        d.head(&p, 1);
        turn
    };
    let opened = check("Incomplete");
    let said = "Painted green on Friday.";
    let end = ok(
        d.hook(&["end", "--session", session]),
        &stop(session, "check the gate", said),
    );
    assert!(end.contains(&format!("kept turn {}", text(&opened["turn"]))));
    let closed = check("Complete");
    assert_eq!(closed["turn"], opened["turn"]);
    includes(&closed, said);
}

#[test]
fn a_second_exchange_follows_the_threads_last_turn() {
    let (home, [alice, bob, carol]) = roster(["alice", "bob", "carol"]);
    let d = Desk::new(&home, &bob, &[&alice, &bob, &carol]);
    let to_bob = || json!([{"Person":bob.id}]);
    let args = home.post(&d.room, "Check the north fence", to_bob());
    let (root, msg) = post(&home, &alice, &home.place, args);
    let thread = text(&root);
    let query = "inspect north fence";
    d.answer("ex1", query, &root, &msg, &alice);
    let end = d.hook(&["end", "--session", "ex1", "--thread", thread]);
    ok(end, &stop("ex1", query, "Two slats are warped."));
    let replies = d.replies(&root);
    assert_eq!(replies.len(), 1);
    let first = &replies[0];
    shows!(first,{"end":"Complete","row":{"follows":root}});
    wait_after(first);

    let words = "North post is loose too.";
    let mut args = home.post(&d.room, words, to_bob());
    args["placing"]["thread"] = root.clone();
    args["placing"]["head"] = first["turn"].clone();
    let (last, msg) = post(&home, &carol, &home.place, args);
    let hook = |args: &[&str]| {
        let mut hook = d.hook(args);
        hook.envs([
            (THREAD_VAR, thread),
            (ANSWERS_VAR, text(&msg)),
            (ADDRESSED_VAR, text(&carol.id)),
        ]);
        hook
    };
    let query = "tighten north post";
    let start = hook(&["start", "--session", "ex2", "--query", query]);
    assert!(ok(start, "").contains(words));
    let replies = d.replies(&root);
    assert_eq!(replies.len(), 3);
    let id = &replies[2]["turn"];
    let check = |end: &str| {
        let turn = d.read(id);
        shows!(turn,{"turn":id,"end":end,"row":{
            "thread":root,"follows":last,"answers":msg,"addressed_to":[carol.id]
        }});
        turn
    };
    check("Incomplete");
    let end = hook(&["end", "--session", "ex2"]);
    let out = ok(end, &stop("ex2", query, "Braced the north post."));
    assert!(out.contains(&format!("kept turn {}", text(id))));
    wait_after(&check("Complete"));

    let end = d.hook(&["end", "--session", "no-start", "--thread", thread]);
    let out = ok(
        end,
        &stop("no-start", "add bolt", "Added a galvanized bolt."),
    );
    let replies = d.replies(&root);
    assert_eq!(replies.len(), 4);
    let last = &replies[3];
    assert!(out.contains(&format!("kept turn {}", text(&last["turn"]))));
    shows!(last,{"end":"Complete","row":{"thread":root,"follows":id}});
    d.head(&root, 1);
}

#[test]
fn a_hook_told_nothing_places_its_turn_as_today() {
    let (home, [alice, bob]) = roster(["alice", "bob"]);
    let d = Desk::new(&home, &bob, &[&alice, &bob]);
    let (p, _) = d.post(&alice, "Trunk status update?");
    let query = "status update";
    ok(
        d.hook(&["start", "--session", "plain-s", "--query", query]),
        "",
    );
    let end = d.hook(&["end", "--session", "plain-s"]);
    let out = ok(end, &stop("plain-s", query, "All clear on the trunk."));
    let (head, trunk) = d.trunk();
    assert_eq!(trunk.len(), 2);
    assert_eq!(head, trunk[1]["turn"]);
    assert!(out.contains(&format!("kept turn {}", text(&head))));
    shows!(d.read(&head),{"end":"Complete","row":{
        "thread":null,"follows":p,"answers":null,"addressed_to":[]
    }});
}

#[test]
fn a_thread_of_another_room_an_unreadable_thread_or_a_stranger_writes_nothing() {
    let (home, [alice, bob, stranger]) = roster(["alice", "bob", "stranger"]);
    let d = Desk::new(&home, &bob, &[&alice]);
    let (hidden, _) = d.post(&alice, "Before Bob joined this room");
    let join = json!({"room":d.room,"who":bob.id,"history":"FromNow","role":null});
    home.owner("scope.add_to_room", join);
    let mut args = home.post(&d.room, "First visible topic", json!([]));
    args["placing"]["head"] = Value::Null;
    let (p1, _) = post(&home, &alice, &home.place, args);
    let (p2, m2) = d.post(&alice, "Second visible topic");
    let reply = d.reply(&alice, &p1, "Reply inside p1");

    let other = world();
    for seat in [&alice, &bob] {
        home.member_at(seat, &other);
    }
    let room = home.room_at(&other, &[&alice, &bob]);
    let args = home.post_at(&other, &room.id, "Post in another room", json!([]));
    let (foreign, _) = post(&home, &alice, &other, args);
    let state = || {
        let query = json!({"room":room.id,"after":null,"rows":50});
        let second = home.owner_at(&other, "talk.read.room", query);
        (home.turns(&d.room, 50), d.replies(&p1), second)
    };
    let before = state();
    assert_eq!(before.0["turns"].as_array().unwrap().len(), 4);
    assert_eq!(before.1.len(), 1);
    assert_eq!(before.2["turns"].as_array().unwrap().len(), 1);
    d.head(&p2, 3);

    let wrong_reader = ["--thread", text(&p1), "--addressed", text(&stranger.id)];
    let cases = [
        (&["--thread", text(&foreign)][..], "talk.link_refused"),
        (&["--thread", text(&hidden)], "talk.link_refused"),
        (
            &["--thread", text(&p1), "--answers", text(&m2)],
            "talk.link_refused",
        ),
        (&wrong_reader, "talk.not_in_room"),
        (&["--thread", text(&reply)], "talk.shape_refused"),
    ];
    for (i, (flags, word)) in cases.into_iter().enumerate() {
        let session = format!("bad-start-{i}");
        let mut start = d.hook(&["start", "--session", &session, "--query", "refused start"]);
        start.args(flags);
        denied(start, "", word);
        assert_eq!(state(), before, "start {flags:?}");
        let session = format!("bad-end-{i}");
        let mut end = d.hook(&["end", "--session", &session]);
        end.args(flags);
        denied(end, &stop(&session, "refused end", "must never land"), word);
        assert_eq!(state(), before, "end {flags:?}");
    }
    let prompt = "keep open clean";
    let mut start = d.hook(&["start", "--session", "open-keep", "--query", prompt]);
    start.args(["--thread", text(&p1)]);
    ok(start, "");
    let replies = d.replies(&p1);
    assert_eq!(replies.len(), 2);
    let id = &replies[1]["turn"];
    let opened = d.read(id);
    let mut end = d.hook(&["end", "--session", "open-keep"]);
    end.args(wrong_reader);
    denied(
        end,
        &stop("open-keep", prompt, "should not write"),
        "talk.not_in_room",
    );
    let after = d.read(id);
    assert_eq!(after["end"], "Incomplete");
    assert_eq!(after["messages"], opened["messages"]);
    assert_eq!(d.replies(&p1), replies);
    d.head(&p2, 3);
}

#[test]
fn sessionless_and_folderless_thread_end_without_flag_closes_thread_turn() {
    let (home, [alice, bob]) = roster(["alice", "bob"]);
    let d = Desk::new(&home, &bob, &[&alice, &bob]);
    let (_, elsewhere) = d.post(&alice, "Who has the ladder?");
    let (p, _) = d.post(&alice, "Is the shed dry?");
    for (keyed, ask) in [(true, "sweep the shed"), (false, "air the shed")] {
        let hook = |args: &[&str]| {
            if keyed {
                return d.hook(args);
            }
            let mut hook = home.program();
            hook.arg("hook").args(args);
            hook.args(["--place", &home.place.to_string(), "--room", text(&d.room)]);
            hook
        };
        let before = d.replies(&p).len();
        ok(hook(&["start", "--query", ask, "--thread", text(&p)]), "");
        let opened = d.replies(&p);
        assert_eq!(opened.len(), before + 1);
        assert_eq!(opened[before]["end"], "Incomplete");
        let said = format!("Done: {ask}.");
        let event = json!({"hook_event_name":"Stop","asked":ask,"said":said}).to_string();
        denied(
            hook(&["end", "--answers", text(&elsewhere)]),
            &event,
            "talk.link_refused",
        );
        assert_eq!(d.replies(&p), opened);
        let out = ok(hook(&["end"]), &event);
        let id = &opened[before]["turn"];
        assert!(out.contains(&format!("kept turn {}", text(id))), "{out}");
        let ended = d.replies(&p);
        assert_eq!(ended.len(), opened.len());
        shows!(ended[before],{"turn":id,"end":"Complete"});
        includes(&ended[before], &said);
        d.head(&p, 2);
    }
}

#[test]
fn sessionless_promptless_start_with_thread_opens_no_orphan_turn() {
    let (home, [alice, bob, stranger]) = roster(["alice", "bob", "stranger"]);
    let d = Desk::new(&home, &bob, &[&alice, &bob]);
    let (_, elsewhere) = d.post(&alice, "Who has the ladder?");
    let (p, asked) = d.post(&alice, "Is the well covered?");
    let reply = d.reply(&alice, &p, "Not yet.");
    let stands = || (d.trunk(), d.replies(&p));
    let before = stands();
    let start = |query: &str, told: &[&str]| {
        let args = [&["start", "--query", query][..], told].concat();
        let said = run_hook(&mut d.hook(&args), "");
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
        (&["--thread", text(&d.room)][..], "talk.link_refused"),
        (&["--thread", text(&reply)], "talk.shape_refused"),
        (&[thread, answers].concat(), "talk.link_refused"),
        (&["--answers", text(&d.room)], "talk.link_refused"),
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
        (["--room", text(&d.room)], "no place"),
    ] {
        let mut hook = home.program();
        hook.args(["hook", "start", "--query", ""]);
        hook.args(thread).args(given);
        let (out, err) = run_hook(&mut hook, "");
        assert_eq!(out, "");
        assert!(err.contains(missing), "{err}");
    }

    let event = json!({"hook_event_name": "Stop", "asked": "cover it", "said": "Covered."});
    let mut end = d.hook(&["end", "--thread", text(&p)]);
    assert_eq!(run_hook(&mut end, &event.to_string()).1, "");
    let (trunk, replies) = stands();
    assert_eq!((trunk, replies.len()), (before.0, before.1.len() + 1));
    assert!(
        replies.iter().all(|turn| turn["end"] == "Complete"),
        "{replies:?}"
    );
}
