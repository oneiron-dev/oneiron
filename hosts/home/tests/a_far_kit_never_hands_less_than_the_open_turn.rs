//! Real Claude EVENT, FAILURE and SSH adapters, with full framing and room checks.
use crate::far::{Far, Hook, ONEIRON, Ran, Service, frame};
use crate::kept::{Desk, open_turn, words};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use host_node::door::DOOR_VAR;
use host_node::hook::{NO_WORDS, PLACE_VAR, ROOM_VAR, TRANSCRIPT_UNREAD, UNREAD, WROTE};
use proofs_host::kit::words as turn_words;
use proofs_host::program::text;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::sync::Mutex;

const PIECE: usize = 512 * 1024;
const OTHER: &str = "has no open turn of its own";
const FAILURE: &str = "Claude Code reported StopFailure";
const PRIVATE: [&str; 2] = ["rate_limit_secret", "private_failure_words"];

fn exchange(s: &str, asked: &str, said: &str) -> String {
    let user = json!({"type":"user", "sessionId":s, "message":{"role":"user", "content":asked}});
    let assistant = assistant(s, said);
    format!("{user}\n{assistant}")
}

fn assistant(s: &str, said: &str) -> String {
    let message = json!({"role":"assistant","content":[{"type":"text","text":said}]});
    let row = json!({"type":"assistant","sessionId":s,"message":message});
    format!("{row}\n")
}

fn long_filler(s: &str) -> String {
    let filler = exchange(
        s,
        "fill the sacks",
        &format!("older filler reply {}", "barley ".repeat(2000)),
    );
    let prior = filler.repeat(PIECE / filler.len() + 1);
    assert!(prior.len() > PIECE);
    prior
}

// The full 512 KiB transport must fit the kit's recovery deadline even in debug
// builds. a_carried_log_is_asked_for_before_it_is_handed_again exercises live commits.
type Memory = Mutex<Service>;

fn rig() -> (Desk, Far<Memory>) {
    let desk = Desk::new();
    let imports = Mutex::new(Service::new(desk.seat.id.clone()));
    let far = Far::attach(&desk.home, desk.seat.clone(), desk.room.clone(), imports);
    fs::write(far.home_dir.path().join("record"), "").unwrap();
    (desk, far)
}

impl Far<Memory> {
    fn kept(&self, s: &str, whole: &str, turn: Option<&str>) {
        let kept = self.door.kept("claude-code", s);
        assert!(kept.bytes == whole.as_bytes(), "{s}: incomplete import");
        if let Some(id) = turn {
            assert!(
                kept.links
                    .contains(&(text(&self.room).to_owned(), id.to_owned()))
            );
        }
    }

    fn open_from(&self, s: &str, offset: Option<usize>) {
        let (_, mark) = self.kit_mark_file(s).expect("kit mark");
        assert_eq!(
            mark.get("open_from"),
            offset.map(Value::from).as_ref(),
            "{mark}"
        );
    }

    fn open(&self, s: &str, prompt: &str, prior: &str) -> String {
        if !prior.is_empty() {
            fs::write(self.log(s), prior).unwrap();
        }
        self.start(s, prompt).quiet();
        open_turn(&self.seat, s)
    }

    fn resume(&self, s: &str) {
        let event = json!({"hook_event_name":"SessionStart","source":"resume",
            "session_id":s,"transcript_path":self.log(s)});
        self.invoke(&self.carries, Hook::Start, &event).quiet();
    }

    fn stop(&self, s: &str, last: &str) -> Ran {
        let event = json!({"hook_event_name":"Stop","session_id":s,
            "last_assistant_message":last,"transcript_path":self.log(s)});
        self.invoke(&self.carries, Hook::End, &event)
    }

    fn fail(&self, script: &str, s: &str) -> Ran {
        let event = json!({"hook_event_name":"StopFailure","session_id":s,
            "error":PRIVATE[0],"last_assistant_message":PRIVATE[1],"transcript_path":self.log(s)});
        self.invoke(script, Hook::StopFailure, &event).success()
    }

    fn direct(&self, verb: &str, event: Value) -> Ran {
        let mut cmd = Command::new(ONEIRON);
        cmd.arg("--as")
            .arg(&self.seat.folder)
            .args(["hook", verb])
            .current_dir(self.home_dir.path().join("vault-cwd"))
            .env_clear()
            .env("HOME", "/")
            .env("PATH", "/usr/bin:/bin")
            .env(DOOR_VAR, &self.door.at)
            .env(PLACE_VAR, self.place.to_string())
            .env(ROOM_VAR, text(&self.room))
            .env("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22");
        Ran::run(&mut cmd, frame(&event.to_string()).as_bytes()).success()
    }

    fn crossed(&self, forbidden: &[&str]) -> Vec<Value> {
        let root = self.home_dir.path();
        let raw = fs::read_to_string(root.join("crossed_raw")).unwrap();
        let path = root.to_str().unwrap();
        raw.lines()
            .map(|line| {
                let (argv, framed): (Vec<String>, String) = serde_json::from_str(line).unwrap();
                let (_, rest) = framed.split_once('\n').expect("frame head");
                let body = rest
                    .strip_suffix("\n[/oneiron.carried/1]\n")
                    .expect("frame tail");
                assert!(frame(body) == framed, "invalid length or digest");
                assert!(!framed.contains(path), "remote path on the wire");
                let args = argv[1..].concat();
                words(&args, &[], &[path]);
                words(&args, &[], forbidden);
                serde_json::from_str(body).unwrap()
            })
            .collect()
    }
}

fn stretch(event: &Value, s: &str, whole: &str, offset: usize) {
    assert_eq!(event["session_log_name"], format!("{s}.jsonl"));
    assert_eq!(event["session_log_bytes"], whole.len());
    assert_eq!(event["session_exchange_offset"], offset);
    let carried = STANDARD.decode(text(&event["session_exchange"])).unwrap();
    assert_eq!(carried, whole.as_bytes()[offset..]);
}

fn no_place(event: &Value) {
    for key in [
        "session_exchange_offset",
        "session_log_name",
        "session_log_bytes",
    ] {
        assert!(event.get(key).is_none(), "{key}: {event}");
    }
}

fn cut_mark(mark: &str) {
    assert!(mark.lines().any(|line| line.starts_with("cut ")), "{mark}");
    assert!(
        !mark.lines().any(|line| line.starts_with("cut-log ")),
        "{mark}"
    );
}

fn posted(desk: &Desk, exclude: Option<&str>, needle: &str) -> Value {
    let args = json!({"room":desk.room,"after":null,"rows":200,"order":"OldestFirst"});
    let page = desk.home.owner("talk.read.room", args);
    page["turns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["turn"].as_str() != exclude && turn_words(t).contains(needle))
        .unwrap_or_else(|| panic!("missing turn {needle}"))
        .clone()
}

#[test]
fn a_long_far_log_that_went_on_holds_every_word_since_the_first_asks_place() {
    for (s, ask, one, again, two, last) in [
        (
            "timber",
            "carry the timber",
            "first beam lifted",
            "keep going",
            "second beam set",
            "the last words alone",
        ),
        (
            "mast",
            "raise the mast",
            "mast stepped into keel",
            "tie the stays",
            "stays lashed tight",
            "stays lashed tight",
        ),
    ] {
        let (desk, far) = rig();
        let prior = long_filler(s);
        let turn = far.open(s, ask, &prior);
        let frames = far.crossed(&["timber", "barley"]);
        assert_eq!(frames.len(), 1);
        let start = &frames[0];
        assert_eq!(start["session_log"], json!([]));
        assert_eq!(start["session_log_name"], format!("{s}.jsonl"));
        assert_eq!(start["session_log_bytes"], prior.len());
        assert!(start.get("session_exchange").is_none());
        far.open_from(s, Some(prior.len()));

        let mid = format!("{prior}{}", exchange(s, ask, one));
        fs::write(far.log(s), &mid).unwrap();
        far.resume(s);
        let resumed = format!("went on log far {} {s}.jsonl", mid.len());
        assert!(desk.mark(s).lines().any(|l| l == resumed));
        far.open_from(s, Some(prior.len()));

        let whole = mid + &exchange(s, again, two);
        fs::write(far.log(s), &whole).unwrap();
        far.stop(s, last).quiet();
        let frames = far.crossed(&[
            "barley",
            "first beam",
            "second beam",
            "mast stepped",
            "stays lashed",
        ]);
        assert!(frames.len() >= 2);
        let end = &frames[0];
        assert_eq!(end["session_log"], json!({"deferred":true}));
        assert_eq!(end["last_assistant_message"], last);
        stretch(end, s, &whole, prior.len());
        desk.turn(&turn)
            .complete(&[one, two], &["older filler reply"]);
        assert!(!desk.mark_path(s).try_exists().unwrap());
        far.open_from(s, None);
        far.kept(s, &whole, Some(&turn));
    }
}

#[test]
fn a_far_turn_cut_by_a_later_ask_keeps_its_words() {
    let (desk, far) = rig();
    let s = "far-cut-keeps-words";
    let name = format!("{s}.jsonl");
    let canary = exchange(s, "cut the oak", "VAULT_PLANTED_CANARY_NEVER_READ");
    for path in [
        far.home_dir.path().join("vault-cwd"),
        desk.seat.folder.clone(),
    ] {
        fs::write(path.join(&name), &canary).unwrap();
    }
    let older = exchange(s, "older before cut", "older reply");
    let first = far.open(s, "cut the oak", &older);
    far.open_from(s, Some(older.len()));
    let after = format!(
        "{older}{}",
        exchange(s, "cut the oak", "sawed halfway through")
    );
    let second = far.open(s, "plane the pine", &after);
    let frames = far.crossed(&["sawed", "older reply"]);
    assert_eq!(frames[0]["session_log"], json!([]));
    stretch(&frames[0], s, &after, older.len());
    desk.turn(&first).cut(
        &["sawed halfway through"],
        &["older reply", "VAULT_PLANTED_CANARY"],
    );
    far.open_from(s, Some(older.len()));

    let after = after + &exchange(s, "plane the pine", "shavings curled");
    let third = far.open(s, "oil the bench", &after);
    desk.turn(&second).cut(
        &["shavings curled"],
        &["sawed halfway through", "VAULT_PLANTED_CANARY"],
    );
    fs::write(
        far.log(s),
        after + &exchange(s, "oil the bench", "bench oiled"),
    )
    .unwrap();
    far.stop(s, "the last words alone").quiet();
    desk.turn(&third).complete(&["bench oiled"], &[]);
    far.open_from(s, None);
}

#[test]
fn a_stretch_over_one_piece_at_a_far_start_ends_as_today() {
    let (desk, far) = rig();
    let s = "far-over-piece-start";
    let turn = far.open(s, "haul the stone", "");
    far.open_from(s, Some(0));
    let big = exchange(s, "haul the stone", &"granite ".repeat(70_000));
    assert!(big.len() > PIECE);
    fs::write(far.log(s), &big).unwrap();
    far.start(s, "stack the stone").quiet();
    let frames = far.crossed(&["granite"]);
    let start = &frames[0];
    assert_eq!(start["session_log"], json!([]));
    assert_eq!(start["session_log_name"], format!("{s}.jsonl"));
    assert_eq!(start["session_log_bytes"], big.len());
    assert!(start.get("session_exchange").is_none());
    assert!(start.get("session_exchange_offset").is_none());
    assert!(!start.to_string().contains("granite"));
    desk.turn(&turn).cut(&[], &["granite"]);
    far.open_from(s, Some(0));
    far.kept(s, &big, Some(&turn));
}

#[test]
fn only_a_complete_stretch_at_the_mark_can_cut_the_open_turn() {
    let (desk, far) = rig();
    let place = 400;
    for (s, offset, extra) in [
        ("after", 500, 0),
        ("at", place, 0),
        ("wrong-total", place, 7),
        ("start", 500, 0),
    ] {
        let name = format!("{s}.jsonl");
        far.direct(
            "start",
            json!({
                "hook_event_name":"UserPromptSubmit","session_id":s,"prompt":"first ask",
                "session_log":[],"session_log_name":name,"session_log_bytes":place,
            }),
        )
        .quiet();
        let mark = desk.mark(s);
        let turn = mark
            .lines()
            .find_map(|line| line.strip_prefix("turn "))
            .unwrap();
        let reply = format!("other {s}");
        let (verb, mut event, segment) = if s == "start" {
            let start = json!({"hook_event_name":"UserPromptSubmit","prompt":"second ask","session_log":[]});
            (
                "start",
                start,
                exchange(s, "first ask", "MUST_NOT_BE_GUESSED_AFTER_PLACE"),
            )
        } else {
            let stop = json!({"hook_event_name":"Stop","session_log":{"deferred":true}});
            let data = exchange(s, "first ask", "partial") + &exchange(s, "other ask", &reply);
            ("end", stop, data)
        };
        event["session_id"] = json!(s);
        event["session_log_name"] = json!(name);
        event["session_log_bytes"] = json!(offset + segment.len() + extra);
        event["session_exchange"] = json!(STANDARD.encode(&segment));
        event["session_exchange_offset"] = json!(offset);
        let ran = far.direct(verb, event);
        if s == "start" {
            ran.quiet();
            desk.turn(turn)
                .cut(&[], &["MUST_NOT_BE_GUESSED_AFTER_PLACE"]);
            continue;
        }
        assert!(ran.err.contains(OTHER), "{ran:?}");
        if s == "at" {
            cut_mark(&desk.mark(s));
        } else {
            assert_eq!(desk.mark(s), mark);
        }
        if s == "after" {
            desk.turn(turn).incomplete(&[], &[]);
            posted(&desk, Some(turn), &reply);
        }
    }
}

#[test]
fn the_far_tail_searches_for_the_last_prompt_only_where_no_number_is_known() {
    let (desk, far) = rig();
    for (s, ask, answer) in [
        ("unknown", "last ask", "last words only"),
        ("beyond", "final ask", "final words beyond"),
    ] {
        let whole = long_filler(s) + &exchange(s, ask, answer);
        let open =
            (s == "beyond").then(|| far.open(s, ask, &format!("{whole}{}", "x".repeat(4096))));
        fs::write(far.log(s), &whole).unwrap();
        let event = json!({"hook_event_name":"Stop","session_id":s,"transcript_path":far.log(s)});
        far.invoke(&far.carries, Hook::End, &event).quiet();
        let frames = far.crossed(&[]);
        let event = &frames[0];
        assert_eq!(event["session_log"], json!({"deferred":true}));
        no_place(event);
        let tail = STANDARD.decode(text(&event["session_exchange"])).unwrap();
        words(
            std::str::from_utf8(&tail).unwrap(),
            &[ask],
            &["older filler reply"],
        );
        if let Some(turn) = open {
            desk.turn(&turn).complete(&[answer], &[]);
        } else {
            posted(&desk, None, answer);
        }
    }

    let s = "known";
    let prior = long_filler(s);
    far.open(s, "first ask", &prior);
    let whole = format!(
        "{prior}{}{}",
        exchange(s, "first ask", "first words"),
        exchange(s, "second ask", "second words")
    );
    fs::write(far.log(s), &whole).unwrap();
    let event = json!({"hook_event_name":"Stop","session_id":s,"last_assistant_message":"second words","transcript_path":far.log(s)});
    let ran = far
        .invoke(&forbid_tail_scan(&far), Hook::End, &event)
        .success();
    assert!(!ran.err.contains("AssertionError"), "{ran:?}");
    stretch(&far.crossed(&[])[0], s, &whole, prior.len());
}

fn forbid_tail_scan(far: &Far<Memory>) -> String {
    let script = far.carries.replace(
        "def exchange_tail(data):\n",
        "def exchange_tail(data):\n raise AssertionError('unexpected exchange_tail')\n",
    );
    assert_ne!(script, far.carries);
    script
}

#[test]
fn a_dropped_start_with_the_same_words_cannot_finish_an_open_turn() {
    let (desk, far) = rig();
    let s = "dropped";
    let prior = long_filler(s);
    let first = far.open(s, "mend the gate", &prior);
    let whole = prior
        + &exchange(s, "mend the gate", "hinge oiled")
        + &exchange(s, "mend the gate", "dropped start reply");
    fs::write(far.log(s), whole).unwrap();
    let ran = far.stop(s, "dropped start reply").success();
    assert!(ran.err.contains(OTHER), "{ran:?}");
    desk.turn(&first).incomplete(&[], &["dropped start reply"]);
    cut_mark(&desk.mark(s));
}

#[test]
fn a_stop_failure_on_a_long_far_log_hands_the_stretch_and_ties_by_place() {
    let (desk, far) = rig();
    let s = "failure-late";
    let prior = long_filler(s);
    let turn = far.open(s, "check the sluice", &prior);
    let note = desk.note(s, "Sluice note");
    let mark = desk.mark(s);
    let ran = far.fail(&far.carries, s);
    words(&ran.err, &[TRANSCRIPT_UNREAD, OTHER], &[]);
    let frames = far.crossed(&["barley", PRIVATE[0]]);
    let event = &frames[0];
    assert_eq!(event["session_log"], json!({"deferred":true}));
    assert_eq!(event["unread"], FAILURE);
    stretch(event, s, &prior, prior.len());
    words(&event.to_string(), &[], &PRIVATE);
    desk.turn(&turn).incomplete(&[], &[]);
    assert_eq!(desk.mark(s), mark);
    let late = posted(&desk, Some(&turn), FAILURE);
    words(&turn_words(&late), &[], &[&note, WROTE]);

    for (s, raw) in [("cut", false), ("raw", true)] {
        let prior = long_filler(s);
        let turn = far.open(s, "check the sluice", &prior);
        let whole = prior
            + &exchange(s, "check the sluice", "sluice half checked")
            + &exchange(s, "check the mill", "mill starting");
        fs::write(far.log(s), whole).unwrap();
        let ran = if raw {
            let event = json!({"hook_event_name":"StopFailure","session_id":s,
                "error":"overloaded","unread":"StopFailure: overloaded","transcript_path":far.log(s)});
            far.invoke(&far.carries, Hook::End, &event).success()
        } else {
            far.fail(&far.carries, s)
        };
        words(&ran.err, &[TRANSCRIPT_UNREAD, OTHER], &[]);
        desk.turn(&turn).incomplete(&[], &[]);
        cut_mark(&desk.mark(s));
    }

    let s = "failure-own";
    let prior = long_filler(s);
    let turn = far.open(s, "check the dam", &prior);
    let whole = prior
        + &exchange(s, "check the dam", "dam half checked")
        + r#"{"type":"assistant","message":"#;
    fs::write(far.log(s), &whole).unwrap();
    let ran = far.fail(&far.carries, s);
    assert!(ran.err.contains(TRANSCRIPT_UNREAD), "{ran:?}");
    desk.turn(&turn).incomplete(&[UNREAD, FAILURE], &PRIVATE);
    assert!(!desk.mark_path(s).try_exists().unwrap());
    far.open_from(s, None);
    far.kept(s, &whole, None);
}

#[test]
fn explicit_words_without_a_valid_offset_do_not_trigger_a_tail_scan() {
    let (desk, far) = rig();
    let script = forbid_tail_scan(&far);
    for (s, ask, reply, summary) in [
        (
            "unknown",
            "sweep the yard",
            "yard swept clean",
            "only the summary words",
        ),
        ("failure", "lock the shed", "partial", FAILURE),
        (
            "beyond",
            "latch the barn",
            "barn latched",
            "barn latched summary",
        ),
        (
            "parts",
            "count the crates",
            "from transcript",
            "twelve crates counted",
        ),
    ] {
        let prior = long_filler(s);
        let whole = format!("{prior}{}", exchange(s, ask, reply));
        let turn = match s {
            "parts" => Some(far.open(s, ask, &prior)),
            "beyond" => Some(far.open(s, ask, &format!("{whole}{}", "z".repeat(4096)))),
            _ => None,
        };
        fs::write(far.log(s), &whole).unwrap();
        if s == "failure" {
            let ran = far.fail(&script, s);
            words(&ran.err, &[TRANSCRIPT_UNREAD], &["AssertionError"]);
        } else {
            let mut event =
                json!({"hook_event_name":"Stop","session_id":s,"transcript_path":far.log(s)});
            if s == "parts" {
                event["exchange_parts"] = json!([{"type":"text","text":summary}]);
            } else {
                event["last_assistant_message"] = json!(summary);
            }
            far.invoke(&script, Hook::End, &event).quiet();
        }
        let frames = far.crossed(&[]);
        let event = &frames[0];
        assert_eq!(event["session_log"], json!({"deferred":true}));
        no_place(event);
        assert!(event.get("session_exchange").is_none());
        if let Some(turn) = turn {
            desk.turn(&turn).complete(&[summary], &[]);
        } else {
            far.kept(s, &whole, None);
            if s == "failure" {
                assert_eq!(event["unread"], FAILURE);
            } else {
                assert_eq!(event["last_assistant_message"], summary);
                assert_eq!(posted(&desk, None, summary)["end"], "Complete");
            }
        }
    }
}

#[test]
fn a_carried_stretch_with_asks_only_before_its_start_is_judged_as_its_whole_log() {
    let (desk, far) = rig();
    for (s, ask, tail) in [
        ("long", "fill the sacks", "trailing from earlier turn"),
        ("whole", "fill the sacks", "trailing whole control"),
        ("no-words", "weigh the grain", NO_WORDS),
    ] {
        let prior = if s == "whole" {
            exchange(s, ask, "earlier whole reply")
        } else {
            long_filler(s)
        };
        let turn = far.open(s, ask, &prior);
        let note = desk.note(s, &format!("Open turn note {s}"));
        let mark = desk.mark(s);
        let mut whole = prior.clone();
        let ran = if tail == NO_WORDS {
            let event = json!({"hook_event_name":"Stop","session_id":s,"no_words":true,"transcript_path":far.log(s)});
            far.invoke(&far.carries,Hook::End,&event)
        } else {
            whole.push_str(&assistant(s,tail));
            fs::write(far.log(s),&whole).unwrap();
            far.stop(s,tail)
        }.success();
        assert!(ran.err.contains(OTHER), "{ran:?}");
        if s != "whole" {
            let frames = far.crossed(&[]);
            stretch(&frames[0], s, &whole, prior.len());
            if tail == NO_WORDS {
                assert_eq!(frames[0]["session_exchange"], "");
            }
        }
        desk.turn(&turn).incomplete(&[], &[tail]);
        assert_eq!(desk.mark(s), mark);
        let late = posted(&desk, Some(&turn), tail);
        words(&turn_words(&late), &[], &[&note, WROTE]);
    }
}

#[test]
fn an_end_the_vault_did_not_take_keeps_the_earliest_starts_place() {
    let (desk, far) = rig();
    let fault = far.home_dir.path().join("ssh_fail");
    for (s, ask, reply, large) in [
        ("long", "haul the timber", "first log hauled", true),
        ("small", "trim the hedge", "hedge trimmed", false),
    ] {
        let prior = if large {
            long_filler(s)
        } else {
            exchange(s, "older small ask", "older small reply")
        };
        let turn = far.open(s, ask, &prior);
        let mut whole = format!("{prior}{}", exchange(s, ask, reply));
        let last = if large {
            fs::write(far.log(s), &whole).unwrap();
            far.resume(s);
            whole.push_str(&exchange(s, "go on", "second log hauled"));
            "second log hauled"
        } else {
            reply
        };
        fs::write(far.log(s), &whole).unwrap();
        let spec = if large {
            "fail_first".to_owned()
        } else {
            format!("drop_after_kept:{s}")
        };
        fs::write(&fault, spec).unwrap();
        let ran = far.stop(s, last);
        fs::remove_file(&fault).unwrap();
        assert!(!ran.ok, "{ran:?}");
        desk.turn(&turn).incomplete(&[], &[]);
        assert!(desk.mark_path(s).try_exists().unwrap());
        if large {
            far.kept(s, &whole, None);
        }
        far.open_from(s, Some(prior.len()));

        far.stop(s, last).quiet();
        if large {
            stretch(&far.crossed(&[])[0], s, &whole, prior.len());
        }
        desk.turn(&turn).complete(&[reply, last], &[]);
        assert!(!desk.mark_path(s).try_exists().unwrap());
        far.open_from(s, None);
    }
}
