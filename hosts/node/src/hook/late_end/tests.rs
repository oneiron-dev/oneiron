//! Hooks run in a child process so stdin, stdout and stderr are the harness's own.
//! The child's door moves a ManualClock to exercise each deadline deterministically.
use super::*;
use crate::hook::*;
use crate::test_door::TestDoor;
use host_door_client::ManualClock;
use proofs_host::program::{PATIENCE, wait_for};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
const AS_HOOK: &str = "ONEIRON_TEST_LATE_END_AS_HOOK";
/// Stands around what that hook prints, to tell it from the test program's own lines.
const EDGE: &str = "<<the hook's own output>>";
const TURN: &str = "asked: how do walnuts keep?\ndone and said: in nets, in the shed\n";
const END: &[&str] = &["end", "--place", "{}", "--room", "r1", "--session", "s2"];
const START: &[&str] = &["start", "--place", "{}", "--room", "r1", "--session", "s2"];
/// A start at the place alone opens no turn.
const START_ALONE: &[&str] = &["start", "--place", "{}"];
/// The deadline of an end that its door makes late, on the clock that door moves.
const MS: u64 = 1_000;
const DEADLINE: Duration = Duration::from_millis(MS);
/// The deadline of a hook that is to end in time.
const IN_TIME_MS: u64 = 1_000 * PATIENCE.as_secs();

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
enum Delay {
    RoomRead,
    ThreadRead,
    LateAck,
    NoAck,
    Notice,
}

const POST: &str = "talk.turn.post";
const READ: &str = "talk.read.room";
const THREAD: &str = "talk.read.thread";
const TURN_KEPT: &str = "kept turn ab12 in room r1\n";
type Trace = Vec<(Duration, String, Value)>;

impl Delay {
    fn reply(self, clock: &ManualClock, verb: &str, args: &Value) -> Option<Value> {
        let waited = || wait_for("the end to wait for its answer", || clock.awaited());
        match (self, verb) {
            (Self::Notice, READ) => return Some(room(Some("s2"))),
            (Self::Notice, POST) if args["end"] == "Complete" => {
                return Some(refused("talk.too_long"));
            }
            (Self::ThreadRead, THREAD)
            | (Self::RoomRead, READ)
            | (Self::Notice | Self::NoAck, POST) => {
                clock.advance(waited());
                return None;
            }
            (Self::RoomRead, "challenge") if clock.elapsed() == DEADLINE => {
                clock.advance(DEADLINE * 5 / 2)
            }
            (Self::LateAck, POST) => {
                waited();
                clock.advance(DEADLINE * 3 / 2);
            }
            _ => {}
        }
        Some(well(MS, verb, args))
    }
}

#[test]
fn runs_as_a_hook() {
    let Ok(line) = std::env::var(AS_HOOK) else {
        return;
    };
    let (words, delay): (Vec<String>, Option<Delay>) = serde_json::from_str(&line).unwrap();
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    let clock = ManualClock::default();
    let told = Arc::new(Mutex::new(Trace::new()));
    let _door = delay.map(|delay| {
        let (moved, calls) = (clock.clone(), told.clone());
        TestDoor::open(&door::found_door().unwrap(), move |verb, call| {
            let args = &call["args"];
            if call["verb"] == verb {
                calls
                    .lock()
                    .unwrap()
                    .push((moved.elapsed(), verb.to_owned(), args.clone()));
            }
            delay.reply(&moved, verb, args)
        })
    });
    let _entered = delay.map(|_| clock.enter());
    print!("{EDGE}");
    assert_eq!(main(None, words[0], &words[1..]), ExitCode::SUCCESS);
    println!("{EDGE}{}", json!([clock.elapsed(), *told.lock().unwrap()]));
}

struct Seat(tempfile::TempDir);

impl Seat {
    fn new() -> Seat {
        let seat = Seat(tempfile::tempdir().unwrap());
        OwnKey::make(&seat.folder()).unwrap();
        seat
    }

    fn folder(&self) -> PathBuf {
        self.0.path().join("seat")
    }

    fn door(&self) -> PathBuf {
        self.0.path().join("door")
    }

    fn at_a_door(
        &self,
        gives: impl Fn(&str, &Value) -> Option<Value> + Send + Sync + 'static,
    ) -> TestDoor {
        TestDoor::open(&self.door(), move |verb, call| {
            let args = &call["args"];
            Some(gives(verb, args).unwrap_or_else(|| well(IN_TIME_MS, verb, args)))
        })
    }
    fn files(&self) -> BTreeSet<PathBuf> {
        let mut found = BTreeSet::new();
        let mut folders = vec![self.folder()];
        while let Some(folder) = folders.pop() {
            for path in fs::read_dir(folder)
                .unwrap()
                .map(|entry| entry.unwrap().path())
            {
                match path.is_dir() {
                    true => folders.push(path),
                    false => drop(found.insert(path)),
                }
            }
        }
        found
    }

    fn hook(&self, words: &[&str], input: &str) -> (String, String) {
        let (out, err, _, _) = self.run(words, input, None);
        (out, err)
    }

    fn run(
        &self,
        words: &[&str],
        input: &str,
        delay: Option<Delay>,
    ) -> (String, String, Duration, Trace) {
        let mut hook = Command::new(std::env::current_exe().unwrap());
        for var in [PLACE_VAR, ROOM_VAR, SESSION_VAR, TABLE_VAR] {
            hook.env_remove(var);
        }
        hook.env(AS_VAR, self.folder())
            .env(door::DOOR_VAR, self.door())
            .env(AS_HOOK, json!([words, delay]).to_string())
            .args([
                "--exact",
                "hook::late_end::tests::runs_as_a_hook",
                "--nocapture",
            ]);
        let ran = proofs_host::while_none_opens(|| {
            proofs_host::program::fed(&mut hook, input.as_bytes())
        });
        let out = String::from_utf8(ran.stdout).unwrap();
        let err = String::from_utf8(ran.stderr).unwrap();
        assert!(ran.status.success(), "{out}\n{err}");
        let mut parts = out.split(EDGE).skip(1);
        let said = parts.next().unwrap().to_owned();
        let trace = parts.next().unwrap().lines().next().unwrap();
        let (took, told) = serde_json::from_str(trace).unwrap();
        assert!(parts.next().is_none());
        (said, err, took, told)
    }
}
fn done(output: Value) -> Value {
    json!({"result": {"answer": "done", "output": output, "receipt": {"actor": {"id": "me"}}}})
}

fn refused(word: &str) -> Value {
    json!({"error": {"message": format!("refused ({word}): no"), "data": {"word": word}}})
}

/// The room, with the turn that a start of `session` opened in it.
fn room(session: Option<&str>) -> Value {
    let turn = |session| {
        let text = opening_text(3, &[], Some(session), "a / b", "", "how do walnuts keep?");
        json!({"turn": "0a", "end": "Incomplete", "row": {"author": "me", "at": 5}, "messages": [{"text": text}]})
    };
    let turns: Vec<Value> = session.map(turn).into_iter().collect();
    done(json!({"turns": turns, "head": null, "next_after": null}))
}

/// A door that is well: the deadline `ms`, an empty room, a post kept as the turn `ab12`.
fn well(ms: u64, verb: &str, args: &Value) -> Value {
    match verb {
        "setting.read" if *args == stream::LIMIT => done(json!({"value": {"Int": ms}})),
        "talk.read.room" => room(None),
        "talk.turn.post" => done(json!({"turn": "ab12"})),
        _ => done(json!([])),
    }
}

#[test]
fn a_late_end_waits_for_the_post_and_reports_each_unconfirmed_turn() {
    use Delay::*;
    for (delay, elapsed, verbs) in [
        (RoomRead, DEADLINE * 7 / 2, vec![READ, POST]),
        (LateAck, DEADLINE * 3 / 2, vec![READ, POST]),
        (NoAck, DEADLINE * 2, vec![READ, POST]),
        (Notice, DEADLINE, vec![READ, "notes.list", POST, POST]),
        (ThreadRead, DEADLINE, vec![THREAD]),
    ] {
        let seat = Seat::new();
        let mut files = seat.files();
        let mut words = END.to_vec();
        if delay == ThreadRead {
            words.extend(["--thread", "0b", "--answers", "m1"]);
        }
        let (out, err, took, told) = seat.run(&words, TURN, Some(delay));
        assert_eq!(took, elapsed, "{delay:?}");
        let mut calls = told.iter();
        let mut posts = Vec::new();
        for expected in std::iter::once("setting.read").chain(verbs) {
            let (at, verb, args) = calls.next().unwrap();
            let when = if delay == RoomRead && expected == POST {
                elapsed
            } else {
                Duration::ZERO
            };
            assert_eq!((verb.as_str(), *at), (expected, when), "{delay:?}");
            if verb == POST {
                posts.push(args);
            }
        }
        assert!(calls.next().is_none(), "{told:?}");

        let timeout = format!(
            "timeout: the door did not answer in time (the deadline is {MS} ms, board.start.deadline_ms)"
        );
        let notice = |line: &str| {
            format!(
                "oneiron hook: hook.turn_not_kept_in_time: the turn was {line}; the seat's next start says so\n"
            )
        };
        match delay {
            LateAck => assert_eq!((out.as_str(), err.as_str()), (TURN_KEPT, "")),
            RoomRead => {
                assert!(out.starts_with("partial: not read: the room's turns, so no open turn of this session is gone on with (talk.read.room: "),"{out}");
                assert_eq!(
                    err,
                    "oneiron hook: hook.turn_not_kept_whole: the room was not read in time; the turn is NOT Complete\n"
                );
                assert_eq!(posts[0]["end"], "Incomplete");
                let post = posts[0].to_string();
                assert!(
                    post.contains("walnuts") && post.contains("in nets, in the shed"),
                    "{post}"
                );
            }
            NoAck => {
                assert!(out.is_empty());
                assert_eq!(
                    err,
                    notice(&format!("not kept in time: {timeout}: {UNCONFIRMED}"))
                );
                files.insert(seat.folder().join(END_NOT_KEPT));
            }
            Notice => {
                assert_eq!(
                    [&posts[0]["end"], &posts[1]["end"]],
                    ["Complete", "Incomplete"]
                );
                let line = format!(
                    "not kept: {timeout}: hook.turn_not_kept_whole: post refused; turn 0a in room r1: the line that marks its end not kept is not confirmed"
                );
                assert_eq!(out, "hook.turn_not_kept_whole\n");
                assert_eq!(err, notice(&line));
                files.insert(seat.folder().join(END_NOT_KEPT));
                let mark = marked(&seat.folder()).unwrap();
                assert!(
                    mark.starts_with(&format!("{LAST_END}{line} (session s2, at 2"))
                        && !mark.contains("walnuts"),
                    "{mark}"
                );
            }
            ThreadRead => {
                assert_eq!(out, format!("{NOT_KEPT_WHOLE}\n"));
                let late =
                    format!("oneiron hook: {NOT_KEPT_IN_TIME}: the turn was not kept: timeout: ");
                let unread = format!("{NOT_KEPT_WHOLE}: talk.read.thread: ");
                assert!(err.starts_with(&late) && err.contains(&unread), "{err}");
                files.insert(seat.folder().join(END_NOT_KEPT));
            }
        }
        assert_eq!(seat.files(), files, "{delay:?}");
    }
}
#[test]
fn an_end_in_time_is_as_it_was_and_leaves_no_mark() {
    let unread = r#"{"asked":"how do walnuts keep?","unread":"no file","session":"s2"}"#;
    let kept = TURN_KEPT;
    let (reads, posts) = (READ, POST);
    for (turn, verb, gives, out, err) in [
        (TURN, "", json!(null), kept, ""),
        (TURN, reads, room(Some("s2")), kept, ""),
        (
            TURN,
            reads,
            room(Some("s1")),
            kept,
            "the session s2 has no open turn of its own in room r1: it closes none, and the turn is kept as one of its own",
        ),
        (
            TURN,
            reads,
            refused("gate.not_available_here"),
            "partial: not read: the room's turns, so no open turn of this session is gone on with (talk.read.room refused: gate.not_available_here); every other part the vault gave is below\n",
            "hook.turn_not_kept_whole: the room read was refused; the turn is NOT Complete",
        ),
        (
            TURN,
            reads,
            json!({"error": {"message": "shut"}}),
            "",
            "talk.read.room: shut",
        ),
        (
            TURN,
            posts,
            refused("talk.too_long"),
            "hook.turn_not_kept_whole\n",
            "hook.turn_not_kept_whole: post refused; no open turn of this session in r1",
        ),
        (
            TURN,
            posts,
            json!({"result": "?"}),
            "",
            "talk.turn.post not confirmed: read the room before sending again",
        ),
        (
            unread,
            "",
            json!(null),
            "",
            "hook.transcript_unread: turn ab12 in room r1 is kept NOT Complete, its end is not known: no file; the person's next start tells it so",
        ),
        (
            " \n",
            "",
            json!(null),
            "",
            "the turn is empty: nothing kept",
        ),
        (
            TURN,
            "no door",
            json!(null),
            "",
            "talk.read.room: no host answers at the door ",
        ),
    ] {
        let seat = Seat::new();
        let before = seat.files();

        let _door = (verb != "no door")
            .then(|| seat.at_a_door(move |asked, _| (asked == verb).then(|| gives.clone())));
        let (said, warning) = seat.hook(END, turn);
        assert_eq!(said, out, "{warning}");
        if err.is_empty() {
            assert!(warning.is_empty(), "{warning}");
        } else {
            assert!(
                warning.starts_with(&format!("oneiron hook: {err}")),
                "{warning}"
            );
        }
        assert_eq!(seat.files(), before, "{err}");
    }
}
#[test]
fn a_start_that_the_door_gives_nothing_says_the_line_all_the_same() {
    let seat = Seat::new();
    let line = format!("{LAST_END}not kept: timeout: so and so");
    for refuses in [false, true] {
        assert!(keep(&seat.folder(), &line));
        let _door = refuses.then(|| seat.at_a_door(|_, _| Some(refused("gate.no_key"))));
        assert_eq!(seat.hook(START_ALONE, "").0, format!("{line}\n"));
        assert_eq!(seat.hook(START_ALONE, "").0, "");
    }
    assert!(keep(&seat.folder(), &line));
    resumed::bind_open_mark(&seat.folder(), "door-start-1", None, "r1", "0a", "");
    let (out, ..) = seat.hook(START, "");
    assert!(
        out.starts_with(&format!("{line}\n{GIVEN_AT_DOOR}door-start-1): ")),
        "{out}"
    );
    assert_eq!(marked(&seat.folder()), None);
}

/// A start's page under a Board policy is one frame with a byte limit and a digest of its own: the line is in it, and only
/// a start that shows it takes the mark away.
#[test]
fn a_framed_start_counts_the_line_and_keeps_a_mark_it_has_no_room_for() {
    let seat = Seat::new();
    let wide = Arc::new(AtomicBool::new(false));
    let is_wide = wide.clone();
    let _door = seat.at_a_door(move |verb, args| match verb {
        "pack.list_catalogue" => Some(done(
            json!({"packs": [{"name": "board", "state": "Active"}]}),
        )),
        "setting.read" if *args == "board.start.bytes" => {
            let bytes = if is_wide.load(Ordering::SeqCst) {
                9_000
            } else {
                40
            };
            Some(done(json!({"value": {"Int": bytes}})))
        }
        _ => None,
    });
    let line = format!("{LAST_END}not kept: timeout: so and so");
    assert!(keep(&seat.folder(), &line));
    assert!(!seat.hook(START, "").0.contains(LAST_END));
    assert_eq!(marked(&seat.folder()).as_ref(), Some(&line));
    wide.store(true, Ordering::SeqCst);
    let (out, ..) = seat.hook(START, "");
    assert_eq!(
        (out.matches(&line).count(), marked(&seat.folder())),
        (1, None),
        "{out}"
    );
    let receipt = fs::read(seat.folder().join("start-receipts/ab12.json")).unwrap();
    let receipt: Value = serde_json::from_slice(&receipt).unwrap();
    assert_eq!(
        (&receipt["bytes"], &receipt["blake3"]),
        (&json!(out.len()), &json!(frame::digest(out.as_bytes())))
    );
}

/// One start of many takes the mark, and never the mark of an end since.
#[test]
fn one_start_takes_the_mark_and_never_that_of_an_end_since() {
    let seat = Seat::new();
    let folder = seat.folder();
    assert!(marked(&folder).is_none() && !clear(&folder, ""));
    assert!(keep(&folder, "one") && keep(&folder, "two") && !clear(&folder, "one"));
    assert_eq!(marked(&folder).as_deref(), Some("two"));
    let ready = std::sync::Barrier::new(8);
    let took = std::thread::scope(|scope| {
        let starts = [0; 8].map(|_| {
            scope.spawn(|| {
                ready.wait();
                clear(&folder, "two")
            })
        });
        starts.map(|start| start.join().unwrap())
    });
    assert_eq!(took.iter().filter(|took| **took).count(), 1);
    assert!(marked(&folder).is_none() && !keep(&folder.join("no such folder"), "one"));
}

/// The room, its trunk's head past the open turn of the session s2, which stands in the thread of `0b`.
fn room_of_a_thread() -> Value {
    let mut page = room(Some("s2"));
    let output = &mut page["result"]["output"];
    output["head"] = json!("0e");
    output["turns"][0]["row"]["thread"] = json!("0b");
    page
}
#[test]
fn thread_read_failure_and_unreadable_anchor_fail_closed() {
    let no = "refused (gate.not_available_here): no";
    let no_replies = format!("talk.read.thread: {no}");
    let no_anchor = format!("talk.read.turn: {no}");
    let outside =
        "talk.turn.post: refused (talk.link_refused): answers names no message in this thread";
    for (fails, answers, why) in [
        ("talk.read.thread", "m1", no_replies.as_str()),
        ("its second page", "m1", &no_replies),
        ("talk.read.turn", "m9", &no_anchor),
        ("talk.read.turn", "m1", ""),
        ("", "m9", outside),
    ] {
        let thread = &["--thread", "0b"][..];
        for (hook, told) in [(START, thread), (END, thread), (END, &[])] {
            let seat = Seat::new();
            let found = told.is_empty();
            let door = seat.at_a_door(move |verb, args| {
                let later = !args["after"].is_null();
                match verb {
                    "talk.read.thread" if later && fails == "its second page" => {
                        Some(refused("gate.not_available_here"))
                    }
                    _ if verb == fails => Some(refused("gate.not_available_here")),
                    "talk.read.thread" if later => Some(done(json!({"turns": []}))),
                    "talk.read.thread" => Some(done(json!({
                        "turns": [{"turn": "0c", "row": {"thread": "0b"}, "messages": [{"message": "m1"}]}],
                        "next_after": "0c",
                    }))),
                    "talk.read.turn" => Some(done(json!({"turn": {"turn": "0b", "messages": []}}))),
                    "talk.read.room" if found => Some(room_of_a_thread()),
                    _ => None,
                }
            });
            let words = [hook, told, &["--answers", answers]].concat();
            let (out, err) = seat.hook(&words, if hook == END { TURN } else { "" });
            let posts = door.told("talk.turn.post");
            let case = format!("{words:?}, {fails:?} refused: {out}{err}");
            if why.is_empty() {
                let last = if found { "0a" } else { "0c" };
                let placing = &posts[0]["args"]["placing"];
                let place = json!([placing["thread"], placing["head"], placing["answers"]]);
                assert_eq!(
                    (posts.len(), place),
                    (1, json!(["0b", last, "m1"])),
                    "{case}"
                );
                continue;
            }
            let says = match hook == END {
                true => (
                    format!("{NOT_KEPT_WHOLE}\n"),
                    format!("{NOT_KEPT_WHOLE}: {why}"),
                ),
                false => (String::new(), why.to_owned()),
            };
            assert_eq!(
                (out, err),
                (says.0, format!("oneiron hook: {}\n", says.1)),
                "{case}"
            );
            assert!(posts.is_empty(), "{case}");
        }
    }
}

/// An end that is told no thread, and has no mark of one, stays in the thread of its open turn whatever the door says to
/// its reply: with the turn told beside one that was lost, and with the line that marks one as not kept.
#[test]
fn an_end_stays_in_the_thread_of_its_open_turn() {
    for (word, out) in [
        ("talk.link_refused", "kept turn ab12 in room r1"),
        ("talk.too_long", NOT_KEPT_WHOLE),
    ] {
        let seat = Seat::new();
        let replied = AtomicBool::new(false);
        let door = seat.at_a_door(move |verb, _| match verb {
            "talk.read.room" => Some(room_of_a_thread()),
            "talk.turn.post" if !replied.swap(true, Ordering::SeqCst) => Some(refused(word)),
            _ => None,
        });
        assert_eq!(seat.hook(END, TURN).0, format!("{out}\n"));
        let posts = door.told("talk.turn.post");
        let place = |post: &Value| {
            let placing = &post["args"]["placing"];
            json!([placing["thread"], placing["head"]])
        };
        let places: Vec<Value> = posts.iter().map(place).collect();
        assert_eq!(places, vec![json!(["0b", "0a"]); 2], "{word}");
    }
}
