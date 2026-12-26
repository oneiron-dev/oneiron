//! Whole hooks as a harness runs them, each a process of its own at a stand-in door: what they print, how they end, and the
//! mark a late end leaves for the seat's next start. An end that its door makes late shares its process with that door, and
//! both go by one clock that the door alone moves ([`LateEnd`]).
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

/// The variable that makes a test's process one hook ([`runs_as_a_hook`]): its command line, as a JSON list.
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

/// The hook a test here runs ([`Seat::hook`]). On its own it has nothing to do.
#[test]
fn runs_as_a_hook() {
    let Ok(line) = std::env::var(AS_HOOK) else {
        return;
    };
    let words: Vec<String> = serde_json::from_str(&line).unwrap();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    print!("{EDGE}");
    let code = main(None, words[0], &words[1..]);
    println!("{EDGE}{}", code == ExitCode::SUCCESS);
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

    /// A door that is well but for the verbs `gives` answers, for hooks that are to end in time.
    fn at_a_door(&self, gives: impl Fn(&str, &Value) -> Gives + Send + Sync + 'static) -> TestDoor {
        TestDoor::open(&self.door(), move |verb, call| {
            gives(verb, &call["args"]).answer(IN_TIME_MS, verb, &call["args"])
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

    /// One hook of the seat, handed `input`, which ends with success: its output and its errors.
    fn hook(&self, words: &[&str], input: &str) -> (String, String) {
        let (out, err, _) = self.process("runs_as_a_hook", words, input);
        (out, err)
    }

    /// The same, in a process that is `test` run again; and what that process prints once the hook has ended.
    fn process(&self, test: &str, words: &[&str], input: &str) -> (String, String, String) {
        let handed = self.0.path().join("handed");
        fs::write(&handed, input).unwrap();
        let mut hook = Command::new(std::env::current_exe().unwrap());
        for var in [PLACE_VAR, ROOM_VAR, SESSION_VAR, TABLE_VAR] {
            hook.env_remove(var);
        }
        hook.env(AS_VAR, self.folder())
            .env(door::DOOR_VAR, self.door())
            .env(AS_HOOK, json!(words).to_string());
        hook.args([
            "--exact",
            &format!("hook::late_end::tests::{test}"),
            "--nocapture",
        ]);
        let ran = hook
            .stdin(fs::File::open(handed).unwrap())
            .output()
            .unwrap();
        let (out, err) = (
            String::from_utf8(ran.stdout).unwrap(),
            String::from_utf8(ran.stderr).unwrap(),
        );
        let said: Vec<&str> = out.split(EDGE).collect();
        assert!(
            said.len() == 3 && said[2].starts_with("true\n"),
            "{out}\n{err}"
        );
        let after = said[2]["true\n".len()..].to_owned();
        (said[1].to_owned(), err, after)
    }
}

/// What a door does with a verb.
enum Gives {
    Well,
    This(Value),
    Nothing,
}
use Gives::{Nothing, This, Well};

impl Gives {
    /// The door's answer to `verb`, `ms` the deadline that a well door names.
    fn answer(self, ms: u64, verb: &str, args: &Value) -> Option<Value> {
        match self {
            This(answer) => Some(answer),
            Nothing => None,
            Well => Some(well(ms, verb, args)),
        }
    }
}

/// The end of [`TURN`] at a door that makes it late. Both ran in one process on one [`ManualClock`]: however slow the machine
/// was, no time passed for the end but what the door let pass.
struct LateEnd {
    seat: Seat,
    /// The seat's files before it.
    before: BTreeSet<PathBuf>,
    out: String,
    err: String,
    /// How much had passed on the clock when it was over.
    took: Duration,
    /// Each call its door was told, and how much had passed by then.
    told: Vec<(Duration, Value)>,
}

impl LateEnd {
    /// The end that the command line `words` runs, at a door that is well but for the verbs `gives` answers; `gives` moves the
    /// clock. What a hook prints is heard only from outside its process, so `test`, the test that calls this, is run again as
    /// the process of the two; there this gives none.
    fn at(
        test: &str,
        words: &[&str],
        gives: impl Fn(&ManualClock, &str, &Value) -> Gives + Send + Sync + 'static,
    ) -> Option<LateEnd> {
        if std::env::var_os(AS_HOOK).is_some() {
            let clock = ManualClock::default();
            let told = Arc::new(Mutex::new(Vec::new()));
            let (moved, hears) = (clock.clone(), told.clone());
            let _door = TestDoor::open(&door::found_door().unwrap(), move |verb, call| {
                // Not the challenges and the beats, which are no calls.
                if call["verb"] == verb {
                    let now = (moved.elapsed(), call.clone());
                    hears.lock().unwrap().push(now);
                }
                gives(&moved, verb, &call["args"]).answer(MS, verb, &call["args"])
            });
            let _entered = clock.enter();
            runs_as_a_hook();
            println!("{}", json!([clock.elapsed(), *told.lock().unwrap()]));
            return None;
        }
        let seat = Seat::new();
        let before = seat.files();
        let (out, err, after) = seat.process(test, words, TURN);
        let (took, told) = serde_json::from_str(after.lines().next().unwrap()).unwrap();
        Some(LateEnd {
            seat,
            before,
            out,
            err,
            took,
            told,
        })
    }

    /// The verb of each call its door was told, and how much had passed by then.
    fn calls(&self) -> Vec<(&str, Duration)> {
        let told = self.told.iter();
        told.map(|(at, call)| (call["verb"].as_str().unwrap(), *at))
            .collect()
    }

    /// The posts its door was told.
    fn posts(&self) -> Vec<&Value> {
        let told = self.told.iter().map(|(_, call)| call);
        told.filter(|call| call["verb"] == "talk.turn.post")
            .collect()
    }
}

/// How long the end still waits for the answer to the call its door holds, once it waits.
fn awaited(clock: &ManualClock) -> Duration {
    wait_for("the end to wait for its answer", || clock.awaited())
}

/// The door never answers, and all the time the end waits for it passes.
fn never(clock: &ManualClock) -> Gives {
    clock.advance(awaited(clock));
    Nothing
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

/// A door that lets the end keep nothing: the end is over at its deadline, says so, and leaves one file, the mark, which
/// names no word of the turn.
#[test]
fn an_end_cut_at_the_notice_of_a_refused_reply_keeps_both_reasons() {
    let Some(end) = LateEnd::at(
        "an_end_cut_at_the_notice_of_a_refused_reply_keeps_both_reasons",
        END,
        |clock, verb, args| match verb {
            "talk.read.room" => This(room(Some("s2"))),
            "talk.turn.post" if args["end"] == "Complete" => This(refused("talk.too_long")),
            "talk.turn.post" => never(clock),
            _ => Well,
        },
    ) else {
        return;
    };
    let calls = [
        "setting.read",
        "talk.read.room",
        "notes.list",
        "talk.turn.post",
        "talk.turn.post",
    ];
    assert_eq!(end.calls(), calls.map(|verb| (verb, Duration::ZERO)));
    let posts = end.posts();
    let ends: Vec<&Value> = posts.iter().map(|post| &post["args"]["end"]).collect();
    assert_eq!(ends, ["Complete", "Incomplete"]);
    assert_eq!(end.took, DEADLINE);
    let line = format!(
        "not kept: timeout: the door did not answer in time (the deadline is {MS} ms, board.start.deadline_ms): \
         hook.turn_not_kept_whole: post refused; turn 0a in room r1: the line that marks its end not kept is not confirmed"
    );
    assert_eq!(end.out, "hook.turn_not_kept_whole\n");
    assert_eq!(
        end.err,
        format!(
            "oneiron hook: hook.turn_not_kept_in_time: the turn was {line}; the seat's next start says so\n"
        )
    );
    let left: Vec<PathBuf> = end.seat.files().difference(&end.before).cloned().collect();
    assert_eq!(left, [end.seat.folder().join(END_NOT_KEPT)]);
    let mark = marked(&end.seat.folder()).unwrap();
    assert!(
        mark.starts_with(&format!("{LAST_END}{line} (session s2, at 2"))
            && !mark.contains("walnuts"),
        "{mark}"
    );
}

/// The room's turns never come: the end goes on without them, and the turn is kept whole as one of its own, however long
/// the door then takes to let it be told.
#[test]
fn a_turn_is_kept_when_the_rooms_turns_come_too_late() {
    let slow = DEADLINE * 5 / 2;
    let Some(end) = LateEnd::at(
        "a_turn_is_kept_when_the_rooms_turns_come_too_late",
        END,
        move |clock, verb, _| match verb {
            "talk.read.room" => never(clock),
            // The post's own proof, for the end has just given up the room.
            "challenge" if clock.elapsed() == DEADLINE => {
                clock.advance(slow);
                Well
            }
            _ => Well,
        },
    ) else {
        return;
    };
    assert_eq!(
        end.calls(),
        [
            ("setting.read", Duration::ZERO),
            ("talk.read.room", Duration::ZERO),
            ("talk.turn.post", DEADLINE + slow),
        ]
    );
    assert_eq!(end.took, DEADLINE + slow);
    assert!(
        end.out.starts_with("partial: not read: the room's turns, so no open turn of this session is gone on with (talk.read.room: "),
        "{}",
        end.out
    );
    assert_eq!(
        end.err,
        "oneiron hook: hook.turn_not_kept_whole: the room was not read in time; the turn is NOT Complete\n"
    );
    let posts = end.posts();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert_eq!(posts[0]["args"]["end"], "Incomplete");
    let post = posts[0].to_string();
    assert!(
        post.contains("walnuts") && post.contains("in nets, in the shed"),
        "{post}"
    );
    assert_eq!(end.seat.files(), end.before);
}

/// The post that keeps the turn is still at work at the deadline: it is waited for, not cut.
#[test]
fn a_turn_the_door_keeps_past_the_deadline_is_kept() {
    let slow = DEADLINE * 3 / 2;
    let Some(end) = LateEnd::at(
        "a_turn_the_door_keeps_past_the_deadline_is_kept",
        END,
        move |clock, verb, _| {
            if verb == "talk.turn.post" {
                awaited(clock);
                clock.advance(slow);
            }
            Well
        },
    ) else {
        return;
    };
    let calls = ["setting.read", "talk.read.room", "talk.turn.post"];
    assert_eq!(end.calls(), calls.map(|verb| (verb, Duration::ZERO)));
    assert_eq!(end.took, slow);
    assert_eq!(
        (end.out.as_str(), end.err.as_str()),
        ("kept turn ab12 in room r1\n", "")
    );
    assert_eq!(end.posts().len(), 1);
    assert_eq!(end.seat.files(), end.before);
}

/// An answer to the post that never comes is waited for as long again, and no longer. The turn may stand: it is told
/// once, and the next start is told of it.
#[test]
fn an_answer_that_never_comes_ends_the_wait_and_not_the_post() {
    let Some(end) = LateEnd::at(
        "an_answer_that_never_comes_ends_the_wait_and_not_the_post",
        END,
        |clock, verb, _| match verb {
            "talk.turn.post" => never(clock),
            _ => Well,
        },
    ) else {
        return;
    };
    let calls = ["setting.read", "talk.read.room", "talk.turn.post"];
    assert_eq!(end.calls(), calls.map(|verb| (verb, Duration::ZERO)));
    assert_eq!(end.took, DEADLINE * 2);
    assert_eq!(
        (end.out.clone(), end.err.clone()),
        (
            String::new(),
            format!(
                "oneiron hook: hook.turn_not_kept_in_time: the turn was not kept in time: \
                 timeout: the door did not answer in time (the deadline is {MS} ms, \
                 board.start.deadline_ms): {UNCONFIRMED}; the seat's next start says so\n"
            )
        )
    );
    assert_eq!(end.posts().len(), 1);
    let left: Vec<PathBuf> = end.seat.files().difference(&end.before).cloned().collect();
    assert_eq!(left, [end.seat.folder().join(END_NOT_KEPT)]);
}

/// An end that ends in time says what became of the turn, and leaves no mark.
#[test]
fn an_end_in_time_is_as_it_was_and_leaves_no_mark() {
    let unread = r#"{"asked":"how do walnuts keep?","unread":"no file","session":"s2"}"#;
    let kept = "kept turn ab12 in room r1\n";
    let (reads, posts) = ("talk.read.room", "talk.turn.post");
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
        let _door = (verb != "no door").then(|| {
            seat.at_a_door(move |asked, _| {
                if asked == verb {
                    This(gives.clone())
                } else {
                    Well
                }
            })
        });
        let ran = seat.hook(END, turn);
        assert_eq!(
            (ran.0.as_str(), ran.1.is_empty()),
            (out, err.is_empty()),
            "{err}: {}",
            ran.1
        );
        assert!(
            err.is_empty() || ran.1.starts_with(&format!("oneiron hook: {err}")),
            "{}",
            ran.1
        );
        assert_eq!(seat.files(), before, "{err}");
    }
}

/// The line about the last end needs no door, and is shown once: at a start the door gives nothing, at one it refuses
/// every read, and at one that joins the start the seat's server gave at the door.
#[test]
fn a_start_that_the_door_gives_nothing_says_the_line_all_the_same() {
    let seat = Seat::new();
    let line = format!("{LAST_END}not kept: timeout: so and so");
    for refuses in [false, true] {
        assert!(keep(&seat.folder(), &line));
        let _door = refuses.then(|| seat.at_a_door(|_, _| This(refused("gate.no_key"))));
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
        "pack.list_catalogue" => This(done(
            json!({"packs": [{"name": "board", "state": "Active"}]}),
        )),
        "setting.read" if *args == "board.start.bytes" => {
            let bytes = if is_wide.load(Ordering::SeqCst) {
                9_000
            } else {
                40
            };
            This(done(json!({"value": {"Int": bytes}})))
        }
        _ => Well,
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
    let took = std::thread::scope(|scope| {
        let starts = [0; 8].map(|_| scope.spawn(|| clear(&folder, "two")));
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

/// What was not read of a thread is not guessed: a start opens no turn whose place in it is not known, and neither a
/// start nor an end, told the thread or found in it, answers a message that it did not see there.
#[test]
fn thread_read_failure_and_unreadable_anchor_fail_closed() {
    // The thread's replies never come: the end gives them up at its deadline.
    let Some(end) = LateEnd::at(
        "thread_read_failure_and_unreadable_anchor_fail_closed",
        &[END, &["--thread", "0b", "--answers", "m1"]].concat(),
        |clock, verb, _| match verb {
            "talk.read.thread" => never(clock),
            _ => Well,
        },
    ) else {
        return;
    };
    let calls = ["setting.read", "talk.read.thread"];
    assert_eq!(end.calls(), calls.map(|verb| (verb, Duration::ZERO)));
    assert_eq!(end.took, DEADLINE);
    assert_eq!(end.out, format!("{NOT_KEPT_WHOLE}\n"));
    let late = format!("oneiron hook: {NOT_KEPT_IN_TIME}: the turn was not kept: timeout: ");
    let unread = format!("{NOT_KEPT_WHOLE}: talk.read.thread: ");
    assert!(
        end.err.starts_with(&late) && end.err.contains(&unread),
        "{}",
        end.err
    );
    assert!(end.posts().is_empty());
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
                        This(refused("gate.not_available_here"))
                    }
                    _ if verb == fails => This(refused("gate.not_available_here")),
                    "talk.read.thread" if later => This(done(json!({"turns": []}))),
                    "talk.read.thread" => This(done(json!({
                        "turns": [{"turn": "0c", "row": {"thread": "0b"}, "messages": [{"message": "m1"}]}],
                        "next_after": "0c",
                    }))),
                    "talk.read.turn" => This(done(json!({"turn": {"turn": "0b", "messages": []}}))),
                    "talk.read.room" if found => This(room_of_a_thread()),
                    _ => Well,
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
            "talk.read.room" => This(room_of_a_thread()),
            "talk.turn.post" if !replied.swap(true, Ordering::SeqCst) => This(refused(word)),
            _ => Well,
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
