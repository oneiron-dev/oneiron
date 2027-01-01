//! A cut excludes subsequent asks, answers and notes, even across a restart.
use crate::{
    exchange_parts::agy_adapter,
    kept::{Desk, Kept, Log, open_turn, run_hook, told, words},
};
use host_node::door::DOOR_VAR;
use host_node::hook::{
    DIED, HARNESS_DIED, INTERRUPTED_TURNS, NOT_KEPT_WHOLE, OPEN_TURNS, PLACE_VAR, REPLY_VIEW_VAR,
    ROOM_VAR, TRANSCRIPT_UNREAD, UNREAD, utc_text,
};
use proofs_host::program::{program, text};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn now_rfc3339_ms() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let base = utc_text(since.as_secs());
    format!(
        "{}.{:03}Z",
        base.trim_end_matches('Z'),
        since.subsec_millis()
    )
}

// The hook and notes store millisecond timestamps. Keep notes strictly on
// opposite sides of this row, independent of process startup time.
fn boundary_time() -> String {
    thread::sleep(Duration::from_millis(2));
    let at = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(2));
    at
}

impl Log {
    fn timed(&self, ask: &str, answer: &str) {
        self.asks_at(&now_rfc3339_ms(), ask);
        self.says(answer);
    }

    fn exchange(&self, ask: &str, answer: &str) {
        self.asks(ask);
        self.says(answer);
    }
}

impl Desk {
    #[track_caller]
    fn replace_turn(&self, s: &str, prior: &str, event: Value) -> String {
        let (shown, turn) = self.start(s, event);
        assert_ne!(turn, prior);
        assert!(told(&shown, prior).is_some(), "{s}: {shown}");
        turn
    }

    fn opening(&self, s: &str, ask: &str, answer: &str) -> (Log, String) {
        let log = self.log(s);
        let (_, turn) = self.start(s, log.named(json!({"prompt": ask})));
        log.exchange(ask, answer);
        (log, turn)
    }

    fn resume(&self, s: &str, log: &Log, ask: &str, answer: &str) {
        let event = log.named(json!({"prompt": ask, "goes_on": true}));
        assert_eq!(self.hook("start", s, event).1, "");
        log.exchange(ask, answer);
    }

    fn promptless_resume(&self, s: &str, log: Option<&Log>) {
        let event = match log {
            Some(log) => log.named(session_start("resume")),
            None => json!({"goes_on":true}),
        };
        assert_eq!(self.hook("start", s, event).1, "");
    }

    fn finish(&self, s: &str, log: &Log) -> String {
        let (out, _) = self.hook("end", s, log.named(json!({})));
        turn_id_from(&out)
    }

    #[track_caller]
    fn single_copy(&self, expected: &[&str]) {
        let page = self.home.turns(&self.room, 40);
        let turns = page["turns"].as_array().unwrap();
        for &word in expected {
            let count = turns
                .iter()
                .filter(|t| t.to_string().contains(word))
                .count();
            assert_eq!(count, 1, "{word}: {turns:?}");
        }
    }

    #[track_caller]
    fn stray(&self, s: &str, open: &str, event: Value, text: &str) -> String {
        let mark = self.mark(s);
        let (out, _) = self.hook("end", s, event);
        let other = turn_id_from(&out);
        assert_ne!(other, open);
        self.turn(&other).complete(&[text], &[]);
        assert_eq!(self.mark(s), mark);
        self.turn(open).incomplete(&[], &[text]);
        other
    }

    #[track_caller]
    fn close_with(&self, s: &str, open: &str, answer: &str, rejected: &[&str]) {
        let out = self.answer(s, "paint the fence", answer);
        assert_eq!(turn_id_from(&out), open);
        self.turn(open).complete(&[answer], rejected);
        assert!(!self.mark_path(s).try_exists().unwrap());
    }
}

#[test]
fn a_cut_turn_keeps_nothing_of_a_private_ask_answered_after_it() {
    let desk = Desk::new();
    let secret = format!("sk-{}", "Ab37".repeat(12));
    let (log, turn) = desk.opening("s", "count the lamps", "five lamps so far");
    let own = desk.note("s", "Five lamps");
    let private = format!("rotate the warehouse token {secret}");
    let (out, err) = desk.hook("start", "s", log.named(json!({"prompt": private})));
    assert!(err.contains(NOT_KEPT_WHOLE), "{out} {err}");
    assert!(!out.contains(&secret) && !err.contains(&secret));
    let answer = "the warehouse token is rotated";
    log.exchange(&private, answer);
    let later = desk.note("s", "Rotated warehouse token");
    let (out, err) = desk.hook("end", "s", log.named(json!({})));
    assert!(out.contains(NOT_KEPT_WHOLE), "{out} {err}");
    assert!(!out.contains(&secret) && !err.contains(&secret));
    let (shown, _) = desk.start("s", log.named(json!({"prompt": "sweep the hall"})));
    let closed = desk.turn(&turn);
    closed.cut(
        &["five lamps so far", "a102c738c61ea0a6"],
        &[answer, &later, &secret, "warehouse"],
    );
    closed.notes(&[&own]);
    words(
        told(&shown, &turn).unwrap(),
        &["five lamps so far", &own],
        &[answer, &later],
    );

    let (log, turn) = desk.opening("t", "check the roof", "the west tiles are sound");
    let private = format!("check key {secret}");
    let (_, err) = desk.hook("start", "t", log.named(json!({"prompt": private})));
    assert!(err.contains(NOT_KEPT_WHOLE), "{err}");
    log.exchange(&private, &format!("found key {secret}"));
    desk.hook("end", "t", log.named(json!({})));
    desk.start("t", log.named(json!({"prompt": "paint the door"})));
    desk.turn(&turn)
        .cut(&["the west tiles are sound"], &[UNREAD, &secret]);

    words(
        &desk.home.turns(&desk.room, 40).to_string(),
        &[],
        &[&secret],
    );
    for folder in [OPEN_TURNS, INTERRUPTED_TURNS] {
        let path = desk.seat.folder.join(folder);
        if path.try_exists().unwrap() {
            for entry in fs::read_dir(path).unwrap() {
                let record = fs::read_to_string(entry.unwrap().path()).unwrap();
                words(&record, &[], &[&secret]);
            }
        }
    }
}

#[test]
fn a_cut_turn_keeps_nothing_of_an_ask_whose_start_was_dropped() {
    let desk = Desk::new();
    for (s, at_start, ask, answer, next, reply) in [
        (
            "s",
            true,
            "count the lamps",
            "five lamps so far",
            "mend the gate",
            "the gate is mended",
        ),
        (
            "t",
            false,
            "trim the hedge",
            "half the hedge trimmed",
            "oil the latch",
            "the latch turns freely",
        ),
    ] {
        let log = desk.log(s);
        let event = json!({"prompt": ask});
        let (_, first) = desk.start(s, if at_start { log.named(event) } else { event });
        log.exchange(ask, answer);
        log.exchange(next, reply);
        let note = desk.note(s, reply);
        let second = if at_start {
            desk.finish(s, &log)
        } else {
            let end = desk.answer(s, next, reply);
            turn_id_from(&end)
        };
        assert_ne!(second, first);
        let own = desk.turn(&second);
        own.complete(&[reply], &[]);
        own.notes(&[&note]);

        let (shown, _) = desk.start(s, log.named(json!({"prompt": "sweep the hall"})));
        let closed = desk.turn(&first);
        closed.cut(&[answer], &[reply, &note]);
        closed.notes(&[]);
        if at_start {
            words(told(&shown, &first).unwrap(), &[answer], &[reply, &note]);
        }
        desk.single_copy(&[reply, &note]);
    }
}

#[test]
fn a_private_ask_closes_the_open_turn_by_its_digest_alone() {
    let mut desk = Desk::new();
    let secret = format!("sk-{}", "Cd48".repeat(12));
    // Whole-prompt FNV-1a known answers on the record wire.
    for (offline, left, right, digest) in [
        (
            false,
            "orchid-passphrase",
            "lantern-word",
            "a6667854770eab43",
        ),
        (
            true,
            "cobalt-passphrase",
            "compass-word",
            "6fa2589ca3743673",
        ),
    ] {
        let (session, ask, answer) = if offline {
            ("u", "repair the fence", "two posts set")
        } else {
            ("s", "inspect the well", "water is clear")
        };
        let (log, turn) = desk.opening(session, ask, answer);
        if offline {
            desk.home.stop();
        }
        let private = format!("{left} {secret} {right}");
        let (out, err) = desk.hook("start", session, log.named(json!({"prompt": private})));
        assert!(err.contains(NOT_KEPT_WHOLE), "{out} {err}");
        assert!(!out.contains(&secret) && !err.contains(&secret));
        assert!(!desk.mark_path(session).try_exists().unwrap());

        let digest_only = |record: &str| {
            assert!(record.contains(digest), "{record}");
            for word in [left, &secret, right] {
                assert!(!record.contains(word), "{word}: {record}");
            }
        };
        if offline {
            let mut pending = fs::read_dir(desk.seat.folder.join(INTERRUPTED_TURNS)).unwrap();
            let path = pending.next().unwrap().unwrap().path();
            assert!(pending.next().is_none());
            digest_only(&fs::read_to_string(path).unwrap());
            desk.home.open();
            desk.start(session, log.named(json!({"prompt": "stack the wood"})));
        }
        let closed = desk.turn(&turn);
        closed.cut(&[answer], &[]);
        digest_only(&closed.words);
    }
}

#[test]
fn unbooked_asks_never_lend_their_notes_to_a_cut_turn() {
    use End::*;
    use Time::*;
    #[derive(Clone, Copy)]
    enum End {
        Private,
        Refused,
        Offline,
        Missing,
        Deferred,
    }
    enum Time {
        Timed,
        Untimed,
        LastAnswer,
    }

    let mut desk = Desk::new();
    let secret = format!("sk-{}", "Ef59".repeat(12));
    for (s, end, time) in [
        ("restricted", Private, Timed),
        ("restricted-no-time", Private, Untimed),
        ("refused-post", Refused, Timed),
        ("failed-end", Offline, Timed),
        ("no-end", Missing, Timed),
        ("deferred", Deferred, Timed),
        ("no-end-no-time", Missing, Untimed),
        ("last-answer", Missing, LastAnswer),
    ] {
        let log = desk.log(s);
        let ask = "count the lamps";
        let answer = "five lamps so far";
        let (_, turn) = desk.start(s, log.named(json!({"prompt": ask})));
        let note = || desk.note(s, &format!("Five lamps {s}"));
        let own = match time {
            Untimed => {
                log.exchange(ask, answer);
                None
            }
            Timed => {
                log.timed(ask, answer);
                Some(note())
            }
            LastAnswer => {
                log.asks_at(&now_rfc3339_ms(), ask);
                let own = note();
                log.row_at(
                    "assistant",
                    &boundary_time(),
                    json!([{"type":"text","text":answer}]),
                );
                Some(own)
            }
        };
        let next = match end {
            Private => format!("rotate the warehouse key {secret}"),
            _ => "oil the latch".into(),
        };
        if matches!(time, Timed) {
            log.asks_at(&boundary_time(), &next);
        } else {
            log.asks(&next);
        }
        let reply = "the second task is done";
        log.says(reply);
        let later = desk.note(s, &format!("Second task {s}"));
        let event = log.named(json!({}));
        match end {
            Private | Refused => {
                let model = [("ONEIRON_MODEL", secret.as_str())];
                let env = if matches!(end, Refused) {
                    &model[..]
                } else {
                    &[]
                };
                let (out, err) = desk.hook_with_env("end", s, event, env);
                assert!(out.contains(NOT_KEPT_WHOLE), "{s}: {out} {err}");
            }
            Offline => {
                desk.home.stop();
                let (out, err) = desk.hook("end", s, event);
                assert!(out.is_empty() && !err.is_empty(), "{out} {err}");
                desk.home.open();
            }
            Missing => assert!(!desk.mark(s).contains("cut ")),
            Deferred => {
                desk.home.stop();
                let retry = log.named(json!({"prompt":"water the beds"}));
                assert!(!desk.hook("start", s, retry).1.is_empty());
                desk.home.open();
            }
        }
        let (shown, _) = desk.start(s, log.named(json!({"prompt":"sweep the hall"})));
        let closed = desk.turn(&turn);
        closed.cut(&[answer], &[reply, &later, &secret]);
        closed.notes(own.as_deref().as_slice());
        if matches!(time, Timed) && !matches!(end, Deferred) {
            words(
                told(&shown, &turn).unwrap(),
                &[own.as_deref().unwrap()],
                &[&later],
            );
        }
    }
}

#[test]
fn a_cut_or_dead_harness_keeps_the_resumed_process_words() {
    let desk = Desk::new();
    let (log, turn) = desk.opening("cut", "mend the gate", "the hinge is bent");
    desk.resume("cut", &log, "go on", "a new hinge is in");
    log.exchange("go on", "later ask answer must stay out");
    let (shown, _) = desk.start("cut", log.named(json!({"prompt": "go on"})));
    let own = ["the hinge is bent", "a new hinge is in"];
    let later = ["later ask answer must stay out"];
    desk.turn(&turn).cut(&own, &later);
    words(told(&shown, &turn).unwrap(), &own, &later);

    let (log, turn) = desk.opening("died", "mend the lock", "the bolt is stuck");
    desk.resume("died", &log, "keep going", "the bolt turns freely now");
    let (out, err) = desk.hook("end", "died", log.named(json!({"died": "exit code 137"})));
    assert!(out.is_empty() && err.contains(HARNESS_DIED), "{out} {err}");
    desk.turn(&turn).incomplete(
        &[DIED, "the bolt is stuck", "the bolt turns freely now"],
        &[],
    );
}

#[test]
fn an_image_without_spoken_text_is_an_ask_boundary() {
    let desk = Desk::new();
    let data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ";
    let uri = "data:image/png;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    let png =
        json!({"type":"image", "source":{"type":"base64","media_type":"image/png","data":data}});
    let (log, turn) = desk.opening("base64", "count the lamps", "five lamps so far");
    log.row("user", json!([png]));
    log.says("the pasted screenshot shows a cracked pipe");
    let (shown, _) = desk.start("base64", log.named(json!({"prompt":"sweep the hall"})));
    desk.turn(&turn)
        .cut(&["five lamps so far"], &["cracked pipe", data]);
    words(
        told(&shown, &turn).unwrap(),
        &["five lamps so far"],
        &["cracked pipe", data],
    );

    let (log, turn) = desk.opening("uri", "check the roof", "west tiles are sound");
    log.row(
        "user",
        json!([{"type":"image","source":{"type":"url","url":uri}}]),
    );
    log.says("the data uri image shows damp timber");
    desk.hook("end", "uri", log.named(json!({})));
    desk.turn(&turn).incomplete(&[], &[]);
    desk.start("uri", log.named(json!({"prompt":"water the beds"})));
    desk.turn(&turn).cut(
        &["west tiles are sound"],
        &["damp timber", "R0lGOD", "data:image"],
    );

    for (s, empty, ended) in [
        ("empty", "", true),
        ("space", " ", true),
        ("no-end", " \t\n", false),
    ] {
        let log = desk.log(s);
        let (_, first) = desk.start(s, log.named(json!({"prompt": "count the lamps"})));
        log.timed("count the lamps", "five lamps so far");
        let own = (!ended).then(|| desk.note(s, "Five lamps"));
        log.row_at(
            "user",
            &boundary_time(),
            json!([{"type":"text", "text":empty}, png]),
        );
        log.says("the pasted screenshot shows a cracked pipe");
        let note = desk.note(s, &format!("Cracked pipe {s}"));
        let forbidden = ["cracked pipe", &note, data];
        if ended {
            let second = desk.finish(s, &log);
            assert_ne!(second, first, "{s}");
            let kept = desk.turn(&second);
            kept.complete(&["cracked pipe"], &[data]);
            kept.notes(&[&note]);
            desk.turn(&first).incomplete(&[], &forbidden);
        }
        let (shown, _) = desk.start(s, log.named(json!({"prompt": "sweep the hall"})));
        let closed = desk.turn(&first);
        closed.cut(&["five lamps so far"], &forbidden);
        if let Some(own) = own {
            closed.notes(&[&own]);
        } else {
            closed.notes(&[]);
            words(
                told(&shown, &first).unwrap(),
                &["five lamps so far"],
                &forbidden,
            );
        }
    }
    words(
        &desk.home.turns(&desk.room, 40).to_string(),
        &[],
        &[data, "R0lGOD", "data:image"],
    );
}

#[test]
fn a_refused_start_after_resume_rejects_late_ends() {
    let mut desk = Desk::new();
    let secret = format!("sk-{}", "Gh61".repeat(12));
    for (s, offline, resume) in [
        (
            "online",
            false,
            json!({"hook_event_name":"SessionStart","source":"resume"}),
        ),
        ("offline", true, json!({"prompt":"go on", "goes_on":true})),
    ] {
        let (_, turn) = desk.start(s, json!({"prompt":"mend the gate"}));
        assert_eq!(desk.hook("start", s, resume).1, "");
        if offline {
            desk.home.stop();
        }
        let (_, err) = desk.hook("start", s, json!({"prompt":format!("rotate {secret}")}));
        assert!(err.contains(NOT_KEPT_WHOLE), "{err}");
        if offline {
            desk.home.open();
            desk.answer(s, "go on", "late goes-on answer");
            desk.answer(s, "other words", "other answer");
            desk.turn(&turn)
                .incomplete(&[], &["late goes-on answer", "other answer"]);
            desk.start(s, json!({"prompt":"sweep the hall"}));
        } else {
            desk.answer(s, "other words", "stray answer");
            desk.hook(
                "end",
                s,
                json!({"last_assistant_message":"promptless stray"}),
            );
        }
        desk.turn(&turn)
            .cut(&[], &["stray answer", "promptless stray"]);
    }
}

#[test]
fn after_the_word_a_dropped_start_then_other_words_do_not_complete_the_turn() {
    let desk = Desk::new();
    let s = "dropped";
    let (log, first) = desk.opening(s, "mend the gate", "the hinge is bent");
    desk.resume(s, &log, "go on", "a new hinge is in");
    log.exchange("paint the fence", "the fence is painted");
    assert_ne!(desk.finish(s, &log), first);
    desk.turn(&first).incomplete(&[], &[]);
    for late in [
        json!({"asked":"go on", "said":"late goes-on answer"}),
        json!({"asked":"something else", "said":"something else answer"}),
        json!({"last_assistant_message":"promptless stray"}),
    ] {
        desk.hook("end", s, late);
    }
    desk.turn(&first).incomplete(
        &[],
        &[
            "the fence is painted",
            "late goes-on answer",
            "something else answer",
            "promptless stray",
        ],
    );
    let again = log.named(json!({"prompt":"check the yard", "goes_on":true}));
    let (shown, next) = desk.start(s, again);
    assert_ne!(next, first);
    desk.turn(&first).cut(
        &["the hinge is bent", "a new hinge is in"],
        &["the fence is painted"],
    );
    assert!(told(&shown, &first).is_some(), "{shown}");
}

#[test]
fn a_recorded_cut_rejects_even_an_end_with_the_openings_own_words() {
    let desk = Desk::new();
    for s in ["repeat", "died", "no-asks", "resumed"] {
        let ask = "mend the gate";
        let (log, first) = desk.opening(s, ask, "the hinge is bent");
        if s == "resumed" {
            desk.resume(s, &log, "go on", "resumed process words");
        }
        log.exchange("paint the fence", "the fence is painted");
        let fence = desk.note(s, &format!("Fence painted {s}"));
        assert_ne!(desk.finish(s, &log), first);
        let mark = desk.mark(s);
        assert!(mark.contains("cut "), "{mark}");
        let mut omitted = vec!["the fence is painted", &fence];
        let repeated;
        match s {
            "died" => {
                let end = json!({"asked":ask, "died":"exit code 137"});
                let (out, err) = desk.hook("end", s, end);
                assert!(
                    out.is_empty() && err.contains(HARNESS_DIED) && !err.contains(&first),
                    "{out} {err}"
                );
                omitted.extend([DIED, "exit code 137"]);
            }
            "no-asks" => {
                // Legacy marks have no list of ask digests.
                assert!(mark.lines().any(|line| line.starts_with("asks ")), "{mark}");
                let stripped: String = mark
                    .lines()
                    .filter(|line| !line.starts_with("asks "))
                    .map(|line| format!("{line}\n"))
                    .collect();
                assert!(stripped.contains("cut "), "{stripped}");
                assert!(!stripped.lines().any(|line| line.starts_with("asks ")));
                fs::write(desk.mark_path(s), stripped).unwrap();
                desk.answer(s, ask, "late gate answer");
                desk.hook(
                    "end",
                    s,
                    json!({"last_assistant_message":"promptless answer"}),
                );
                omitted.extend(["late gate answer", "promptless answer"]);
            }
            _ => {
                log.exchange(ask, "repeated gate answer");
                repeated = desk.note(s, &format!("Repeated gate {s}"));
                let other = desk.finish(s, &log);
                assert_ne!(other, first);
                let kept = desk.turn(&other);
                kept.complete(&["repeated gate answer"], &[]);
                kept.notes(&[&repeated]);
                omitted.push("repeated gate answer");
                omitted.push(&repeated);
            }
        }
        desk.turn(&first).incomplete(&[], &omitted);
        assert!(desk.mark(s).contains("cut "));
        let (shown, _) = desk.start(s, log.named(json!({"prompt":"sweep the hall"})));
        let closed = desk.turn(&first);
        let mut own = vec!["the hinge is bent"];
        if s == "resumed" {
            own.push("resumed process words");
        }
        closed.cut(&own, &omitted);
        closed.notes(&[]);
        words(told(&shown, &first).unwrap(), &own, &omitted);
    }
}

#[test]
fn a_late_end_cuts_nothing_but_a_new_ask_with_the_same_words_still_cuts() {
    let desk = Desk::new();
    let s = "late";
    let (_, first) = desk.start(s, json!({"prompt":"mend the gate"}));
    let second = desk.replace_turn(s, &first, json!({"prompt":"paint the fence"}));
    desk.turn(&first).cut(&[], &[]);
    let event = json!({"asked":"mend the gate", "said":"late gate words"});
    assert_ne!(desk.stray(s, &second, event, "late gate words"), first);
    desk.turn(&first).cut(&[], &["late gate words"]);
    words(&desk.mark(s), &[], &["cut ", "mend the gate"]);
    desk.close_with(s, &second, "fence counted", &["late gate words"]);

    let (log, third) = desk.opening(s, "sweep the hall", "hall half swept");
    log.exchange("mend the gate", "new dropped gate ask");
    desk.hook("end", s, log.named(json!({})));
    assert!(desk.mark(s).contains("cut "));
    desk.answer(s, "sweep the hall", "hall not completed");
    desk.turn(&third).incomplete(&[], &["hall not completed"]);
}

#[test]
fn a_new_dropped_start_ask_repeating_a_cut_turns_words_cuts_the_open_turn() {
    let desk = Desk::new();
    let secret = format!("sk-{}", "Ef59".repeat(12));
    for (kind, repeated) in [("prompt", "mend the gate"), ("resumed", "go on")] {
        for end in ["prompt", "promptless", "died", "revive-only"] {
            let session = format!("repeat-{kind}-{end}");
            let s = session.as_str();
            let log = desk.log(s);
            let (_, first) = desk.start(s, log.named(json!({"prompt":"mend the gate"})));
            log.timed("mend the gate", "gate hinge half mended");
            if kind == "resumed" {
                let resume = log.named(json!({"prompt":"go on","goes_on":true}));
                assert_eq!(desk.hook("start", s, resume).1, "");
                log.timed("go on", "gate bolt aligned");
            }
            let open = desk.replace_turn(s, &first, log.named(json!({"prompt":"paint the fence"})));
            log.timed("paint the fence", "west fence half painted");
            let own = desk.note(s, &format!("West fence {s}"));
            log.asks_at(&boundary_time(), repeated);
            log.says(&format!("c private repeat answer {secret}"));
            let later = desk.note(s, &format!("C repeat note {s}"));
            let (out, err) = desk.hook("end", s, log.named(json!({})));
            assert!(out.contains(NOT_KEPT_WHOLE), "{s}: {out} {err}");
            assert!(!out.contains(&secret) && !err.contains(&secret));
            words(&desk.mark(s), &["cut ", "cut-log "], &[]);
            match end {
                "prompt" => {
                    desk.answer(s, "paint the fence", "late fence answer");
                }
                "promptless" => {
                    desk.hook(
                        "end",
                        s,
                        json!({"last_assistant_message":"promptless fence answer"}),
                    );
                }
                "died" => {
                    let died = json!({"asked":"paint the fence","died":"exit code 137"});
                    let (out, err) = desk.hook("end", s, died);
                    assert!(
                        out.is_empty() && err.contains(HARNESS_DIED) && !err.contains(&open),
                        "{s}: {out} {err}"
                    );
                }
                "revive-only" => {}
                _ => unreachable!(),
            }
            let forbidden = [
                "late fence answer",
                "promptless fence answer",
                DIED,
                "exit code 137",
                "c private repeat answer",
                &secret,
                &later,
            ];
            desk.turn(&open).incomplete(&[], &forbidden);
            assert!(desk.mark(s).contains("cut "), "{s}");
            let again = log.named(json!({"prompt":"continue painting","goes_on":true}));
            let (shown, next) = desk.start(s, again);
            assert_ne!(next, open, "{s}");
            let closed = desk.turn(&open);
            closed.cut(&["west fence half painted"], &forbidden);
            closed.notes(&[&own]);
            words(
                told(&shown, &open).unwrap(),
                &["west fence half painted", &own],
                &forbidden,
            );
            log.timed("continue painting", "fence finished");
            assert_eq!(desk.finish(s, &log), next, "{s}");
            desk.turn(&next).complete(&[], &[]);
            assert!(
                !desk.seat.folder.join("sessions-cut").try_exists().unwrap(),
                "{s}"
            );
        }
    }
}

#[test]
fn late_ends_before_the_open_turn_neither_cut_nor_complete_it() {
    let desk = Desk::new();
    for (s, timed, died, equal) in [
        ("timed-tail", true, false, false),
        ("timed-death", true, true, false),
        ("untimed-tail", false, false, false),
        ("equal", false, false, true),
        ("untimed-death", false, true, false),
    ] {
        let log = desk.log(s);
        let write = |ask, answer| {
            if timed {
                log.asks_at(&now_rfc3339_ms(), ask);
            } else {
                log.asks(ask);
            }
            log.says(answer);
        };
        let (before, after) = if equal {
            ("go on", "go on")
        } else {
            ("mend the gate", "paint the fence")
        };
        let (_, first) = desk.start(s, log.named(json!({"prompt":before})));
        write(before, "first partial answer");
        let open = desk.replace_turn(s, &first, log.named(json!({"prompt":after})));
        let mark = desk.mark(s);
        words(&mark, &[], &["cut ", "cut-log "]);
        let answer = "real second answer";
        let tail = "late first tail";
        if died {
            write(after, answer);
            let event = log.named(json!({"asked":before, "died":"interrupted"}));
            let (_, err) = desk.hook("end", s, event);
            assert!(err.contains(HARNESS_DIED) && !err.contains(&open), "{err}");
            assert_eq!(desk.mark(s), mark);
            desk.turn(&open).incomplete(&[], &[]);
        } else {
            let late = |expected: &[&str]| {
                let other = desk.finish(s, &log);
                assert_ne!(other, first);
                assert_ne!(other, open);
                desk.turn(&other).complete(expected, &[]);
                assert_eq!(desk.mark(s), mark);
                desk.turn(&open).incomplete(&[], &[]);
            };
            if equal {
                late(&[]);
            }
            log.says(tail);
            late(&[tail]);
            desk.turn(&first).cut(&[], &[tail]);
            write(after, answer);
        }
        assert_eq!(desk.finish(s, &log), open);
        desk.turn(&open).complete(&[answer], &[tail]);
        assert!(!desk.mark_path(s).try_exists().unwrap());
    }
}

#[test]
fn late_ends_without_a_transcript_leave_the_open_mark_untouched() {
    let desk = Desk::new();
    let s = "late-before-open";
    let log = desk.log(s);
    let (_, first) = desk.start(s, log.named(json!({"prompt":"mend the gate"})));
    log.timed("mend the gate", "gate part 1");
    let resume = log.named(json!({"prompt":"go on","goes_on":true}));
    assert_eq!(desk.hook("start", s, resume).1, "");
    log.timed("go on", "gate part 2");
    let open = desk.replace_turn(s, &first, log.named(json!({"prompt":"paint the fence"})));
    let cut = desk.seat.folder.join("sessions-cut");
    assert!(!cut.try_exists().unwrap());
    log.timed("paint the fence", "fence work");
    for (ask, answer) in [
        ("go on", "late goes-on tail"),
        ("mend the gate", "second stray gate"),
    ] {
        desk.stray(s, &open, json!({"asked":ask, "said":answer}), answer);
    }
    desk.close_with(
        s,
        &open,
        "fence finished",
        &["late goes-on tail", "second stray gate"],
    );
    assert!(!cut.try_exists().unwrap());
}

#[test]
fn a_new_ask_of_a_cut_turns_words_whose_start_was_dropped_is_its_own_turn_and_loses_no_word() {
    let desk = Desk::new();
    for (s, before, after, reply) in [
        (
            "different",
            "mend the gate",
            "paint the fence",
            "gate latch finished cleanly",
        ),
        ("equal", "go on", "go on", "third go-on answer"),
    ] {
        let log = desk.log(s);
        let (_, first) = desk.start(s, log.named(json!({"prompt":before})));
        log.timed(before, "first partial");
        let note = |name| (before != after).then(|| desk.note(s, name));
        let own = note("Gate half mended");
        let open = desk.replace_turn(s, &first, log.named(json!({"prompt":after})));
        log.timed(after, "second partial");
        let second = note("Fence half painted");
        log.asks_at(&boundary_time(), before);
        log.says(reply);
        let later = note("Gate latch finished");
        let (out, err) = desk.hook("end", s, log.named(json!({})));
        assert!(err.contains("it closes none"), "{err}");
        let third = turn_id_from(&out);
        assert_ne!(third, first);
        assert_ne!(third, open);
        let done = desk.turn(&third);
        done.complete(&[reply], &[]);
        done.notes(later.as_deref().as_slice());
        let cut = desk.turn(&first);
        cut.cut(&[], &[reply]);
        cut.notes(own.as_deref().as_slice());
        desk.turn(&open).incomplete(&[], &[reply]);
        assert!(desk.mark(s).contains("cut "));
        desk.replace_turn(s, &open, log.named(json!({"prompt":"finish up"})));
        let cut = desk.turn(&open);
        cut.cut(&["second partial"], &["first partial", reply]);
        cut.notes(second.as_deref().as_slice());
        if let Some(later) = later {
            words(&cut.words, &[], &[&later]);
        }
        desk.single_copy(&[reply]);
    }
    let s = "already-cut";
    let (log, first) = desk.opening(s, "mend the gate", "gate started");
    log.exchange("paint the fence", "fence painted");
    let second = desk.finish(s, &log);
    assert_ne!(second, first);
    assert!(desk.mark(s).contains("cut "));
    log.exchange("mend the gate", "repeated gate complete");
    let third = desk.finish(s, &log);
    assert_ne!(third, first);
    assert_ne!(third, second);
    desk.turn(&third).complete(&["repeated gate complete"], &[]);
    desk.turn(&first)
        .incomplete(&[], &["repeated gate complete"]);
}

#[test]
fn two_asks_of_equal_words_with_both_starts_kept_each_end_completes_its_own() {
    let desk = Desk::new();
    for s in ["sequential", "resumed", "cut"] {
        let (log, first) = desk.opening(s, "go on", "first answer");
        let mut own = vec!["first answer"];
        if s == "resumed" {
            desk.resume(s, &log, "go on", "resumed answer");
            own.push("resumed answer");
        }
        let note = |title| (s == "sequential").then(|| desk.note(s, title));
        let first_note = note("First go-on");
        if s != "cut" {
            desk.completed(s, &log, &first);
        }
        let (shown, second) = desk.start(s, log.named(json!({"prompt":"go on"})));
        assert_ne!(second, first);
        log.exchange("go on", "second answer");
        let second_note = note("Second go-on");
        let b = desk.completed(s, &log, &second);
        let a = desk.turn(&first);
        if s == "cut" {
            assert!(told(&shown, &first).is_some(), "{shown}");
            a.cut(&own, &["second answer"]);
        } else {
            a.complete(&own, &["second answer"]);
        }
        b.complete(&["second answer"], &own);
        if let (Some(one), Some(two)) = (first_note, second_note) {
            a.notes(&[&one]);
            b.notes(&[&two]);
        }
    }
}

fn turn_id_from(text: &str) -> String {
    for line in text.lines() {
        for prefix in ["kept turn ", ": turn "] {
            if let Some((_, rest)) = line.split_once(prefix)
                && let Some(id) = rest.split_whitespace().next()
                && id.len() == 66
                && id.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return id.to_owned();
            }
        }
    }
    panic!("expected 66-hex turn id in: {text:?}");
}

impl Desk {
    fn warned(&self, s: &str, event: Value, marker: &str) -> String {
        let (out, err) = self.hook("end", s, event);
        assert!(out.is_empty() && err.contains(marker), "{s}: {out} {err}");
        turn_id_from(&err)
    }

    fn completed(&self, s: &str, log: &Log, turn: &str) -> Kept {
        let (out, err) = self.hook("end", s, log.named(json!({})));
        assert_eq!(err, "", "{s}: {out}");
        assert_eq!(turn_id_from(&out), turn);
        assert!(!self.mark_path(s).try_exists().unwrap());
        let kept = self.turn(turn);
        assert_eq!(kept.end, "Complete", "{s}: {}", kept.words);
        kept
    }
}

#[test]
fn an_end_without_a_matching_transcript_cannot_steal_the_open_mark() {
    let desk = Desk::new();
    for (s, placed) in [("unplaced", false), ("placed", true)] {
        let log = desk.log(s);
        let event = json!({"prompt":"paint the fence"});
        let (_, open) = desk.start(s, if placed { log.named(event) } else { event });
        let stray = format!("stray words {s}");
        desk.stray(
            s,
            &open,
            json!({"asked":"something else","said":stray}),
            &stray,
        );
        desk.close_with(s, &open, &format!("own finish {s}"), &[&stray]);
    }
    let s = "cut";
    let (log, open) = desk.opening(s, "mend the gate", "gate half mended");
    log.exchange("other ask", "other answer");
    desk.hook("end", s, log.named(json!({})));
    let mark = desk.mark(s);
    assert!(mark.contains("cut "), "{mark}");
    for (event, answer) in [
        (
            json!({"asked":"mend the gate","said":"late own words"}),
            "late own words",
        ),
        (
            json!({"last_assistant_message":"promptless no log"}),
            "promptless no log",
        ),
    ] {
        desk.stray(s, &open, event, answer);
    }

    let s = "no-place";
    let main = desk.log(s);
    main.exchange("earlier turn", "earlier answer");
    let prior = fs::read(&main.0).unwrap();
    let (_, open) = desk.start(s, main.named(json!({"prompt":"paint the fence"})));
    let mark = desk.mark(s);
    let unrelated = |log: &Log| {
        assert_ne!(desk.finish(s, log), open);
        assert_eq!(desk.mark(s), mark);
    };
    let other = desk.log("other");
    other.exchange("other words", "other transcript answer");
    unrelated(&other);
    fs::write(&main.0, "").unwrap();
    main.exchange("short", "short answer");
    assert!(fs::metadata(&main.0).unwrap().len() < prior.len() as u64);
    unrelated(&main);
    fs::write(&main.0, prior).unwrap();
    main.exchange("wrong words at place", "rule b answer");
    unrelated(&main);
    desk.close_with(s, &open, "fence finally done", &[]);
}

#[test]
fn the_place_a_start_writes_points_at_its_own_ask_for_each_harness() {
    let desk = Desk::new();
    for (s, start, previous, current) in [
        (
            "prompt",
            json!({"hook_event_name":"UserPromptSubmit","prompt":"go on"}),
            "go on",
            "go on",
        ),
        (
            "session",
            json!({"hook_event_name":"SessionStart","source":"startup"}),
            "prior ask",
            "session start ask",
        ),
    ] {
        let log = desk.log(s);
        log.exchange(previous, "earlier turn answer");
        let len = fs::metadata(&log.0).unwrap().len();
        assert!(len > 0);
        let path = std::path::absolute(&log.0).unwrap();
        let (_, open) = desk.start(s, log.named(start));
        let mark = desk.mark(s);
        let expected = format!("log {len} {}", path.display());
        assert!(
            mark.lines().any(|line| line == expected),
            "{expected:?} in {mark}"
        );
        let stop = || {
            let (out, _) = desk.hook("end", s, log.named(json!({"hook_event_name":"Stop"})));
            turn_id_from(&out)
        };
        if previous == current {
            assert_ne!(stop(), open);
            assert_eq!(desk.mark(s), mark);
            desk.turn(&open).incomplete(&[], &[]);
        }
        log.exchange(current, "current turn answer");
        assert_eq!(stop(), open);
        desk.turn(&open)
            .complete(&["current turn answer"], &["earlier turn answer"]);
    }
}

#[test]
fn antigravity_matches_the_prompt_without_a_transcript_offset() {
    let desk = Desk::new();
    let s = "agy-pin-conv";
    let log = desk.home.file("pin-agy-transcript.jsonl");
    let run = |event: &str, ask: &str| {
        let mut cmd = Command::new("python3");
        let mut payload = json!({
            "conversationId":s, "rootConversationId":s, "transcriptPath":log,
            "lastUserInput":ask, "hookEventName":event,
        });
        let kind = if event == "PreInvocation" {
            payload["invocationNum"] = json!(0);
            "start"
        } else {
            "end"
        };
        cmd.args(["-I", "-c", agy_adapter(), kind])
            .arg(program())
            .arg("--as")
            .arg(&desk.seat.folder)
            .env(DOOR_VAR, &desk.home.seats)
            .env(PLACE_VAR, desk.home.place.to_string())
            .env(ROOM_VAR, text(&desk.room))
            .env(REPLY_VIEW_VAR, "whole");
        run_hook(&mut cmd, &payload.to_string()).1
    };
    run("PreInvocation", "mend the gate");
    let mark = desk.mark(s);
    assert!(!mark.lines().any(|line| line.starts_with("log ")), "{mark}");
    let turn = &open_turn(&desk.seat, s);
    let stop = |ask: &str, answer: &str| {
        let user =
            json!({"step_index":0,"type":"USER_INPUT","source":"USER_EXPLICIT","content":ask});
        let model =
            json!({"step_index":1,"type":"PLANNER_RESPONSE","source":"MODEL","content":answer});
        fs::write(&log, format!("{user}\n{model}\n")).unwrap();
        run("Stop", ask)
    };
    let err = stop("other ask", "other agy answer");
    assert!(!err.contains(turn.as_str()), "{err}");
    assert_eq!(desk.mark(s), mark);
    desk.turn(turn).incomplete(&[], &[]);
    let err = stop("mend the gate", "agy gate mended");
    assert!(err.contains(turn.as_str()), "{err}");
    desk.turn(turn).complete(&["agy gate mended"], &[]);
    assert!(!desk.mark_path(s).try_exists().unwrap());
}

#[test]
fn session_end_and_stop_failure_bind_by_place_even_without_spoken_text() {
    let desk = Desk::new();
    for (kind, ask, next) in [
        ("SessionEnd", "go on", "go on"),
        ("StopFailure", "mend the gate", "paint the fence"),
    ] {
        let end = |s: &str, log: &Log, error: &str| {
            let event = if kind == "SessionEnd" {
                json!({"hook_event_name":kind,"reason":"interrupted"})
            } else {
                json!({"hook_event_name":kind,"error":error})
            };
            desk.warned(s, log.named(event), TRANSCRIPT_UNREAD)
        };
        let tool = |log: &Log, id: &str, file: &str| {
            log.row(
                "assistant",
                json!([{"type":"tool_use","id":id,"name":"read","input":{"file":file}}]),
            );
        };
        let s = &format!("{kind}-before");
        let log = desk.log(s);
        let (_, first) = desk.start(s, log.named(json!({"prompt":ask})));
        log.asks(ask);
        if kind == "SessionEnd" {
            tool(&log, "call-1", "gate.md");
        } else {
            log.says("gate started");
        }
        let (_, open) = desk.start(s, log.named(json!({"prompt":next})));
        let mark = desk.mark(s);
        let late = end(s, &log, "rate_limit");
        assert_ne!(late, first);
        assert_ne!(late, open);
        assert_eq!(desk.mark(s), mark);
        desk.turn(&open).incomplete(&[], &[UNREAD]);
        log.exchange(next, "second answer finished cleanly");
        let done = desk.completed(s, &log, &open);
        words(&done.words, &["second answer finished cleanly"], &[]);

        let s = &format!("{kind}-after");
        let log = desk.log(s);
        let (_, open) = desk.start(s, log.named(json!({"prompt":ask})));
        log.timed(ask, "first work");
        let own = desk.note(s, &format!("First {kind}"));
        log.asks_at(&boundary_time(), next);
        if kind == "SessionEnd" {
            tool(&log, "call-2", "lock.md");
        }
        let other = desk.note(s, &format!("Dropped {kind}"));
        let late = end(s, &log, "overloaded");
        assert_ne!(late, open);
        if kind == "SessionEnd" {
            desk.turn(&late).notes(&[&other]);
        }
        words(&desk.mark(s), &["cut ", "cut-log "], &[]);
        desk.turn(&open).incomplete(&[], &[UNREAD]);
        desk.replace_turn(s, &open, log.named(json!({"prompt":"finish up"})));
        let closed = desk.turn(&open);
        closed.cut(&["first work"], &[&other, UNREAD]);
        closed.notes(&[&own]);

        let s = &format!("{kind}-own");
        let log = desk.log(s);
        let (_, open) = desk.start(s, log.named(json!({"prompt":ask})));
        log.asks(ask);
        assert_eq!(end(s, &log, "rate_limit"), open);
        assert!(!desk.mark_path(s).try_exists().unwrap());
        desk.turn(&open).incomplete(&[UNREAD, kind], &[]);
    }
}

fn session_start(source: &str) -> Value {
    json!({"hook_event_name":"SessionStart", "source": source})
}

#[test]
fn a_promptless_opening_or_resume_keeps_its_words_and_notes_before_an_equal_ask() {
    let desk = Desk::new();
    for (s, resumed) in [
        ("dropped", None),
        ("start", None),
        ("placed-resume", Some(true)),
        ("door", Some(false)),
    ] {
        let log = desk.log(s);
        let mut answers = Vec::new();
        let mut notes = Vec::new();
        let turn = if let Some(placed) = resumed {
            let (_, turn) = desk.start(s, log.named(json!({"prompt":"mend the gate"})));
            log.timed("mend the gate", "opening process words");
            answers.push("opening process words");
            notes.push(desk.note(s, &format!("Opening note {s}")));
            desk.promptless_resume(s, placed.then_some(&log));
            assert_eq!(desk.mark(s).contains("went on log "), placed, "{s}");
            turn
        } else {
            desk.start(s, log.named(session_start("startup"))).1
        };
        log.timed("go on", "promptless work");
        answers.push("promptless work");
        notes.push(desk.note(s, &format!("Promptless note {s}")));
        let later = "cutting equal-words answer";
        let shown = if s == "start" {
            thread::sleep(Duration::from_millis(4));
            let (shown, next) = desk.start(s, log.named(json!({"prompt":"go on"})));
            assert_ne!(next, turn);
            shown
        } else {
            log.asks_at(&boundary_time(), "go on");
            log.says(later);
            let note = desk.note(s, &format!("Dropped note {s}"));
            let next = desk.finish(s, &log);
            assert_ne!(next, turn);
            let kept = desk.turn(&next);
            kept.complete(&[later], &[]);
            kept.notes(&[&note]);
            desk.start(s, log.named(json!({"prompt":"finish up"}))).0
        };
        assert!(told(&shown, &turn).is_some(), "{s}: {shown}");
        let closed = desk.turn(&turn);
        closed.cut(&answers, &[later]);
        assert_eq!(closed.wrote(), notes.into_iter().collect::<BTreeSet<_>>());
    }
}

#[test]
fn a_turn_that_went_on_whose_first_ask_contradicts_its_opening_is_not_completed() {
    let desk = Desk::new();
    for (s, event, next) in [
        ("promptless", session_start("resume"), "sweep the hall"),
        ("named", json!({"prompt":"go on", "goes_on":true}), "go on"),
    ] {
        let log = desk.log(s);
        let (_, first) = desk.start(s, log.named(json!({"prompt":"mend the gate"})));
        log.exchange("paint the fence", "wrong opening answer");
        assert_eq!(desk.hook("start", s, log.named(event)).1, "");
        log.exchange(next, "second unrelated answer");
        let mark = desk.mark(s);
        let other = desk.finish(s, &log);
        assert_ne!(other, first);
        assert_eq!(desk.mark(s), mark);
        desk.turn(&first)
            .incomplete(&[], &["wrong opening answer", "second unrelated answer"]);
        desk.turn(&other).complete(&[], &[]);
    }
}

// Known whole-ask digests on the persistent mark wire.
const MEND_GATE: &str = "51e0920f414b1f19";
const PAINT_FENCE: &str = "b370d5ece35372f1";

#[test]
fn late_end_before_or_after_a_third_ask_cannot_claim_its_notes() {
    let desk = Desk::new();
    for (s, early) in [("ended", true), ("pending", false)] {
        let log = desk.log(s);
        let (_, first) = desk.start(s, log.named(json!({"prompt":"mend the gate"})));
        log.timed("mend the gate", "gate half mended");
        let note = desk.note(s, &format!("Gate {s}"));
        let open = desk.replace_turn(s, &first, log.named(json!({"prompt":"paint the fence"})));
        desk.turn(&first).notes(&[&note]);
        log.timed("paint the fence", "fence half painted");
        let own = desk.note(s, &format!("Fence {s}"));
        log.asks_at(&boundary_time(), "sweep the hall");
        log.says("hall swept cleanly");
        let hall = desk.note(s, &format!("Hall {s}"));
        let finish_hall = || {
            let third = desk.finish(s, &log);
            assert_ne!(third, open);
            let done = desk.turn(&third);
            done.complete(&["hall swept cleanly"], &[]);
            done.notes(&[&hall]);
        };
        let before = early.then(|| {
            finish_hall();
            desk.mark(s)
        });
        let event = log.named(json!({"asked":"mend the gate", "died":"interrupted"}));
        let late = desk.warned(s, event, HARNESS_DIED);
        assert_ne!(late, first);
        assert_ne!(late, open);
        desk.turn(&late).notes(&[]);
        desk.turn(&open).incomplete(&[], &[]);
        let mark = desk.mark(s);
        words(&mark, &["cut ", "cut-log "], &[MEND_GATE]);
        if let Some(before) = before {
            assert_eq!(mark, before);
        } else {
            finish_hall();
        }
        desk.replace_turn(s, &open, log.named(json!({"prompt":"water the beds"})));
        let closed = desk.turn(&open);
        closed.cut(
            &["fence half painted"],
            &["hall swept cleanly", MEND_GATE, &hall],
        );
        closed.notes(&[&own]);
    }
}

#[test]
fn only_known_command_wrappers_match_a_plain_ask() {
    let desk = Desk::new();
    for (s, typed, wrapped) in [
        ("bare", "/mend", "<command-name>/mend</command-name>"),
        (
            "arguments",
            "/mend the gate",
            "<command-message>mend</command-message>\n<command-name>/mend</command-name>\n<command-args>the gate</command-args>",
        ),
        ("unknown", "/mend", "<other-wrapper>/mend</other-wrapper>"),
    ] {
        let log = desk.log(s);
        let (_, open) = desk.start(s, log.named(json!({"prompt":typed})));
        let mark = desk.mark(s);
        log.exchange(wrapped, "the gate is mended");
        if s == "unknown" {
            assert_ne!(desk.finish(s, &log), open);
            assert_eq!(desk.mark(s), mark);
            desk.turn(&open).incomplete(&[], &[]);
        } else {
            let kept = desk.completed(s, &log, &open);
            words(&kept.words, &["the gate is mended"], &["<command-name>"]);
        }
    }
}

#[test]
fn host_injected_user_rows_do_not_cut_a_turn_or_drop_its_words() {
    let desk = Desk::new();
    for (s, row) in [
        (
            "notification",
            "<task-notification><task-id>t-1</task-id><status>completed</status></task-notification>",
        ),
        ("interrupt", "[Request interrupted by user for tool use]"),
    ] {
        let (log, turn) = desk.opening(s, "mend the gate", "before injected row");
        log.exchange(row, "after injected row");
        let done = desk.completed(s, &log, &turn);
        words(
            &done.words,
            &["before injected row", "after injected row"],
            &[],
        );
    }
}

#[test]
fn failure_after_resume_keeps_the_current_ask_regardless_of_prior_transcript_length() {
    let desk = Desk::new();
    for (mode, placed, named) in [
        ("placed", true, true),
        ("unplaced", false, true),
        ("no-ask", true, false),
    ] {
        for earlier in 0..=3 {
            let s = &format!("{mode}-{earlier}");
            let log = desk.log(s);
            for i in 0..earlier {
                log.exchange(&format!("prior {i}"), &format!("prior reply {i}"));
            }
            let event = json!({"prompt":"mend the gate"});
            let (_, turn) = desk.start(s, if placed { log.named(event) } else { event });
            log.exchange("mend the gate", "gate opening work");
            let (resume, end) = if named {
                (
                    json!({"prompt":"go on","goes_on":true}),
                    json!({"hook_event_name":"StopFailure","error":"rate_limit","asked":"go on"}),
                )
            } else {
                (
                    session_start("resume"),
                    json!({"hook_event_name":"StopFailure","error":"overloaded"}),
                )
            };
            assert_eq!(desk.hook("start", s, log.named(resume)).1, "", "{s}");
            log.asks("go on");
            assert_eq!(
                desk.warned(s, log.named(end), TRANSCRIPT_UNREAD),
                turn,
                "{s}"
            );
            assert!(!desk.mark_path(s).try_exists().unwrap());
            if named {
                desk.turn(&turn)
                    .incomplete(&[UNREAD, "StopFailure", "asked: go on"], &[]);
            }
        }
    }
}

#[test]
fn an_unplaced_resume_cannot_claim_foreign_input_at_or_after_a_placed_resume() {
    let desk = Desk::new();
    for (s, reached) in [("at", false), ("after", true)] {
        let log = desk.log(s);
        let (_, open) = desk.start(s, log.named(json!({"prompt":"mend the gate"})));
        if reached {
            log.asks_at(&now_rfc3339_ms(), "mend the gate");
        } else {
            log.asks("mend the gate");
        }
        log.says("gate opening work");
        let own = reached.then(|| desk.note(s, "Gate note"));
        desk.promptless_resume(s, None);
        let again = log.named(json!({"prompt":"go on","goes_on":true}));
        assert_eq!(desk.hook("start", s, again).1, "");
        let resumed = if reached {
            log.timed("go on", "gate resumed work");
            let note = desk.note(s, "Gate resumed note");
            log.asks_at(&boundary_time(), "paint the fence");
            Some(note)
        } else {
            log.asks("paint the fence");
            None
        };
        log.says("foreign fence work");
        let foreign = reached.then(|| desk.note(s, "Foreign fence note"));
        let next = desk.finish(s, &log);
        assert_ne!(next, open);
        words(&desk.mark(s), &["cut ", "cut-log ", PAINT_FENCE], &[]);
        desk.turn(&open).incomplete(&[], &["foreign fence work"]);
        let done = desk.turn(&next);
        done.complete(&["foreign fence work"], &[]);
        done.notes(foreign.as_deref().as_slice());
        desk.replace_turn(s, &open, log.named(json!({"prompt":"finish"})));
        let closed = desk.turn(&open);
        closed.cut(&["gate opening work"], &["foreign fence work"]);
        if let (Some(own), Some(resumed)) = (own, resumed) {
            words(&closed.words, &["gate resumed work"], &[]);
            closed.notes(&[&own, &resumed]);
        }
    }
}

#[test]
fn two_placed_resumes_after_an_unplaced_one_end_together() {
    let desk = Desk::new();
    for (s, dropped) in [("normal", false), ("dropped", true)] {
        let (log, open) = desk.opening(s, "mend the gate", "opening words");
        desk.promptless_resume(s, None);
        for (ask, reply) in [
            ("first resume", "resumed words 1"),
            ("second resume", "resumed words 2"),
        ] {
            desk.promptless_resume(s, Some(&log));
            log.exchange(ask, reply);
        }
        let expected = ["opening words", "resumed words 1", "resumed words 2"];
        if dropped {
            log.exchange("paint the fence", "dropped start answer");
            assert_ne!(desk.finish(s, &log), open);
            desk.replace_turn(s, &open, log.named(json!({"prompt":"finish"})));
            desk.turn(&open).cut(&expected, &["dropped start answer"]);
        } else {
            let done = desk.completed(s, &log, &open);
            words(&done.words, &expected, &[]);
        }
    }
}

#[test]
fn a_goes_on_placed_before_the_first_input_of_a_turn_with_no_opening_place_loses_no_word() {
    let desk = Desk::new();
    for (s, earlier) in [("at-first", false), ("before-first", true)] {
        let log = desk.log(s);
        let (_, open) = desk.start(s, json!({"prompt":"mend the gate"}));
        let resume = || desk.promptless_resume(s, Some(&log));
        resume();
        if earlier {
            log.exchange("older ask", "older reply");
        }
        log.exchange("mend the gate", "opening part words");
        resume();
        log.exchange("go on", "resumed part words");
        let (shown, next) = desk.start(s, log.named(json!({"prompt":"paint the fence"})));
        assert_ne!(next, open);
        assert!(told(&shown, &open).is_some(), "{shown}");
        desk.turn(&open).cut(
            &["opening part words", "resumed part words"],
            &["older reply"],
        );
    }
}

#[test]
fn late_failure_ends_cannot_claim_another_turns_inputs_or_notes() {
    let desk = Desk::new();
    for (s, resume) in [
        ("promptless", None),
        ("unreached", Some(true)),
        ("door", Some(false)),
        ("reached", Some(true)),
    ] {
        let (log, first) = desk.opening(s, "mend the gate", "gate half mended");
        let event = if resume.is_none() {
            session_start("startup")
        } else {
            json!({"prompt":"paint the fence"})
        };
        let open = desk.replace_turn(s, &first, log.named(event));
        log.exchange("paint the fence", "fence work part 1");
        if let Some(placed) = resume {
            desk.promptless_resume(s, placed.then_some(&log));
            if s == "reached" {
                log.exchange("go on", "fence work part 2");
            }
        }
        let own = desk.note(s, &format!("Fence note {s}"));
        let mark = desk.mark(s);
        for (event, marker) in [
            (
                json!({"asked":"mend the gate","died":"interrupted"}),
                HARNESS_DIED,
            ),
            (
                json!({"asked":"mend the gate","hook_event_name":"StopFailure","error":"rate_limit"}),
                TRANSCRIPT_UNREAD,
            ),
        ] {
            let late = desk.warned(s, log.named(event), marker);
            assert_ne!(late, first);
            assert_ne!(late, open);
            let other = desk.turn(&late);
            other.notes(&[]);
            words(&other.words, &[], &["fence work part 1"]);
            assert_eq!(desk.mark(s), mark);
            desk.turn(&open).incomplete(&[], &[DIED, UNREAD]);
        }
        let done = desk.completed(s, &log, &open);
        words(&done.words, &["fence work part 1"], &[]);
        done.notes(&[&own]);
    }
}

#[test]
fn promptless_image_and_wrapped_command_keep_their_own_turn_on_late_failure() {
    let desk = Desk::new();
    let mend = "<command-name>/mend</command-name>";
    let paint = "<command-name>/paint</command-name>";
    for (s, prompt, opening, late) in [
        (
            "image",
            "mend the gate",
            "mend the gate",
            &["mend the gate"][..],
        ),
        ("wrapped", "/mend", mend, &["/mend", mend]),
    ] {
        let log = desk.log(s);
        let (_, first) = desk.start(s, log.named(json!({"prompt":prompt})));
        log.exchange(opening, "mend started");
        let open = desk.replace_turn(s, &first, log.named(session_start("startup")));
        if s == "image" {
            let source = json!({"type":"url","url":"https://example.invalid/b.png"});
            log.row("user", json!([{"type":"image","source":source}]));
            log.says("described the photo");
        } else {
            log.exchange(paint, "paint started");
        }
        let mark = desk.mark(s);
        for asked in late {
            let died = log.named(json!({"asked":asked,"died":"interrupted"}));
            assert_ne!(desk.warned(s, died, HARNESS_DIED), open);
            assert_eq!(desk.mark(s), mark);
            desk.turn(&open).incomplete(&[], &[]);
        }
        if s == "wrapped" {
            let own = log
                .named(json!({"hook_event_name":"StopFailure","error":"rate_limit","asked":paint}));
            assert_eq!(turn_id_from(&desk.hook("end", s, own).1), open);
            assert!(!desk.mark_path(s).try_exists().unwrap());
        }
    }
}
