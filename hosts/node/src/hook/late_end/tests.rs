//! An end's time at the door, at a stand-in door. Each hook here is a process of its own, this test
//! program run again as that hook, so what it prints, its exit and its time are what a harness
//! gets.
use super::super::*;
use super::*;
use core_base::{Id, Purpose};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

/// The variable that makes [`runs_as_a_hook`] one hook: its command line, as a JSON list.
const AS_HOOK: &str = "ONEIRON_TEST_LATE_END_AS_HOOK";
/// Stands around what that hook prints, to tell it from the test program's own lines.
const EDGE: &str = "<<the hook's own output>>";
/// The turn an end is handed here, and the ends' command line: the session `s2` in the room `r1`.
const TURN: &str = "asked: how do walnuts keep?\ndone and said: in nets, in the shed\n";
const END: [&str; 7] = ["end", "--place", "{}", "--room", "r1", "--session", "s2"];
/// A start at the place alone: it shows what the place's notes give and opens no turn.
const START: [&str; 3] = ["start", "--place", "{}"];
/// A deadline short enough to wait for, and long enough that a healthy door is well inside it.
const MS: u64 = 1_500;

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
    println!("{EDGE}{code:?}");
}

/// What a harness gets of one hook.
#[derive(Debug)]
struct Ran {
    out: String,
    err: String,
    exit: String,
    took: Duration,
}

/// A seat's key folder and the door it speaks at.
struct Seat {
    dir: tempfile::TempDir,
    /// The verbs the door was told, with their arguments.
    told: Mutex<Vec<(String, Value)>>,
}

impl Seat {
    fn new() -> Seat {
        let seat = Seat {
            dir: tempfile::tempdir().unwrap(),
            told: Mutex::default(),
        };
        OwnKey::make(&seat.folder()).unwrap();
        seat
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("seat")
    }

    fn door(&self) -> PathBuf {
        self.dir.path().join("door")
    }

    /// Every file of the key folder, by its path in it.
    fn files(&self) -> BTreeSet<PathBuf> {
        let (mut files, mut folders) = (BTreeSet::new(), vec![self.folder()]);
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                match entry.path() {
                    path if path.is_dir() => folders.push(path),
                    path => {
                        files.insert(path.strip_prefix(self.folder()).unwrap().into());
                    }
                }
            }
        }
        files
    }

    fn told(&self, verb: &str) -> Vec<Value> {
        let told = self.told.lock().unwrap();
        let of = told.iter().filter(|(v, _)| v == verb);
        of.map(|(_, args)| args.clone()).collect()
    }

    /// Runs `test` while the door gives each verb what `does` gives for it, after `lag`; `None`: it
    /// never answers. A beat and a challenge are asked of `does` too, by their methods.
    fn at_a_door(
        &self,
        lag: Duration,
        does: impl Fn(&str, &Value) -> Option<Value> + Sync,
        test: impl FnOnce(),
    ) {
        struct Over<'a>(&'a AtomicBool, PathBuf);
        impl Drop for Over<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
                let _ = UnixStream::connect(&self.1);
            }
        }
        let door = UnixListener::bind(self.door()).unwrap();
        let (over, does) = (AtomicBool::new(false), &does);
        let (over_now, door) = (&over, &door);
        thread::scope(|s| {
            // Also when the test fails: every line the door holds is let go.
            let _over = Over(over_now, self.door());
            s.spawn(move || {
                for stream in door.incoming().map_while(Result::ok) {
                    if over_now.load(Ordering::SeqCst) {
                        break;
                    }
                    s.spawn(move || self.serve(&stream, lag, does, over_now));
                }
            });
            test();
        });
        fs::remove_file(self.door()).unwrap();
    }

    fn serve(
        &self,
        mut stream: &UnixStream,
        lag: Duration,
        does: &(impl Fn(&str, &Value) -> Option<Value> + Sync),
        over: &AtomicBool,
    ) {
        let one = |call: &Value| {
            let verb = call["verb"].as_str().unwrap_or_default();
            let mut told = self.told.lock().unwrap();
            told.push((verb.to_string(), call["args"].clone()));
            drop(told);
            does(verb, &call["args"])
        };
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            let asked: Value = serde_json::from_str(&line).unwrap();
            let (method, params) = (asked["method"].as_str().unwrap(), &asked["params"]);
            let answer = match method {
                "call" => one(params),
                "calls" => params["calls"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(one)
                    .collect::<Option<Vec<Value>>>()
                    .map(|answers| json!({"result": {"answers": answers}})),
                method => does(method, params).map(|_| {
                    let machine = Id::of(Purpose::new("test.door.machine"), &[b"door"]).to_hex();
                    let nonce = [7u8; 32];
                    let challenge = json!({"challenge": {
                        "vault": null, "machine": machine, "nonce": nonce, "at": 0
                    }});
                    match params["calls"].as_array() {
                        Some(names) => {
                            json!({"result": {"challenges": vec![challenge; names.len()]}})
                        }
                        None => json!({"result": challenge}),
                    }
                }),
            };
            let Some(answer) = answer else {
                while !over.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(5));
                }
                return;
            };
            thread::sleep(lag);
            if writeln!(stream, "{answer}").is_err() {
                return;
            }
        }
    }

    /// One hook of the seat, handed `input`. A hook that holds its harness fails the test.
    fn hook(&self, words: &[&str], input: &str) -> Ran {
        self.hook_as(Some(&self.folder()), words, input)
    }

    fn hook_as(&self, folder: Option<&Path>, words: &[&str], input: &str) -> Ran {
        let mut hook = Command::new(std::env::current_exe().unwrap());
        for var in [AS_VAR, PLACE_VAR, ROOM_VAR, SESSION_VAR, TABLE_VAR] {
            hook.env_remove(var);
        }
        if let Some(folder) = folder {
            hook.env(AS_VAR, folder);
        }
        hook.env(door::DOOR_VAR, self.door())
            .env(AS_HOOK, json!(words).to_string())
            .args(["--exact", "hook::late_end::tests::runs_as_a_hook"])
            .arg("--nocapture")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let began = Instant::now();
        let mut child = hook.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        while child.try_wait().unwrap().is_none() {
            if began.elapsed() > Duration::from_secs(20) {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("the hook {words:?} held its harness");
            }
            thread::sleep(Duration::from_millis(2));
        }
        let took = began.elapsed();
        let ran = child.wait_with_output().unwrap();
        let (out, err) = [ran.stdout, ran.stderr]
            .map(|bytes| String::from_utf8(bytes).unwrap())
            .into();
        let said: Vec<&str> = out.split(EDGE).collect();
        assert_eq!(said.len(), 3, "{out}\n{err}");
        Ran {
            out: said[1].to_string(),
            exit: said[2].lines().next().unwrap().to_string(),
            err,
            took,
        }
    }

    /// An end at a door that lets it keep nothing, `ms` its deadline: it ends in the second after
    /// that with exit 0, says `line` and the start to come on the standard error, `out` on the
    /// standard output, and the ONE file it leaves is the mark. Gives the mark's line.
    fn late(&self, ms: u64, out: &str, line: &str) -> String {
        let before = self.files();
        let ran = self.hook(&END, TURN);
        let deadline = Duration::from_millis(ms);
        assert!(
            ran.took >= deadline && ran.took < deadline + Duration::from_secs(1),
            "{ran:?}"
        );
        let err = format!(
            "oneiron hook: hook.turn_not_kept_in_time: the turn was {line}; the seat's next start says so\n"
        );
        assert_eq!((ran.out.as_str(), ran.err), (out, err));
        assert_eq!(ran.exit, format!("{:?}", ExitCode::SUCCESS));
        let left: Vec<PathBuf> = self.files().difference(&before).cloned().collect();
        assert_eq!(left, [PathBuf::from(END_NOT_KEPT)]);
        let mark = fs::read_to_string(self.folder().join(END_NOT_KEPT)).unwrap();
        let mark = mark.strip_suffix('\n').unwrap().to_string();
        let words = format!("the last turn's end was {line} (session s2, at 2");
        assert!(mark.starts_with(&words) && !mark.contains('\n'), "{mark}");
        assert!(!mark.contains("walnuts") && !mark.contains("nets"));
        mark
    }

    /// The seat's next start says `mark` once, first, and takes it away; the start after it says
    /// all the rest and not that.
    fn said_once(&self, mark: &str) {
        let first = self.hook(&START, "");
        assert!(!self.files().contains(Path::new(END_NOT_KEPT)));
        let second = self.hook(&START, "");
        assert!(second.out.contains("- note n1"), "{second:?}");
        assert_eq!(first.out, format!("{mark}\n{}", second.out));
        assert_eq!((first.err.as_str(), second.err.as_str()), ("", ""));
        assert_eq!((&first.exit, &second.exit), (&second.exit, &first.exit));
    }
}

/// A verb done, `output` its answer to the person `me`.
fn done(output: Value) -> Value {
    json!({"result": {"answer": "done", "output": output, "receipt": {"actor": {"id": "me"}}}})
}

/// A verb refused with `word`.
fn refused(word: &str) -> Value {
    json!({"error": {"message": format!("refused ({word}): no"), "data": {"word": word}}})
}

/// The room with the one turn `turn` in it, or none.
fn room(turn: Option<Value>) -> Value {
    let turns: Vec<Value> = turn.into_iter().collect();
    done(json!({"turns": turns, "head": null, "next_after": null}))
}

/// The turn a start of `session` opened.
fn opened(session: &str) -> Value {
    let text = opening_text(3, &[], Some(session), "a / b", "", "how do walnuts keep?");
    json!({"turn": "0a", "end": "Incomplete", "row": {"author": "me", "at": 5},
        "messages": [{"text": text}]})
}

/// What a door that is well gives for a verb: the deadline `ms`, an empty room, a post kept as the
/// turn `ab12`, one decision among the notes.
fn well(ms: u64, verb: &str, args: &Value) -> Value {
    match verb {
        "setting.read" if *args == stream::LIMIT => done(json!({"value": {"Int": ms}})),
        "talk.read.room" => room(None),
        "talk.turn.post" => done(json!({"turn": "ab12"})),
        "notes.list" if args["kind"] == "decision" => done(json!([
            {"note": "n1", "title": "walnuts", "kind": "decision", "writer": "me", "tags": []}
        ])),
        _ => done(json!([])),
    }
}

/// A late end's words, from its deadline and the call it was cut at.
fn timeout(kept: &str, ms: u64, line: &str) -> String {
    format!(
        "{kept}: timeout: the door did not answer in time \
         (the deadline is {ms} ms, board.start.deadline_ms): {line}"
    )
}

const AT_ONCE: Duration = Duration::ZERO;

#[test]
fn an_end_at_a_hung_door_gives_up_in_time_and_the_next_start_says_so_once() {
    let seat = Seat::new();
    let hung = AtomicBool::new(true);
    let does = |verb: &str, args: &Value| {
        let held = verb == "talk.read.room" && hung.load(Ordering::SeqCst);
        (!held).then(|| well(MS, verb, args))
    };
    seat.at_a_door(AT_ONCE, does, || {
        let line = "not kept: timeout: the door did not answer in time (the deadline is 1500 ms, \
                    board.start.deadline_ms): talk.read.room: door request deadline exceeded";
        let first = seat.late(MS, "", line);
        // One mark, whatever the ends before a start: the last end's.
        fs::write(seat.folder().join(END_NOT_KEPT), "an end before\n").unwrap();
        let ran = seat.hook(&END, TURN);
        assert_eq!(ran.out, "", "{ran:?}");
        let mark = fs::read_to_string(seat.folder().join(END_NOT_KEPT)).unwrap();
        let until_when = first.rfind(" at 2").unwrap();
        assert_eq!(mark[..until_when], first[..until_when]);
        hung.store(false, Ordering::SeqCst);
        seat.said_once(mark.trim_end());
    });
    assert!(seat.told("talk.turn.post").is_empty());
}

#[test]
fn an_end_at_a_door_slow_in_every_answer_gives_up_in_time() {
    let seat = Seat::new();
    let does = |verb: &str, args: &Value| Some(well(MS, verb, args));
    // The setting is two answers, the room is two more: the second of them comes too late.
    seat.at_a_door(Duration::from_millis(450), does, || {
        let line = "talk.read.room: door request deadline exceeded";
        seat.late(MS, "", &timeout("not kept", MS, line));
    });
    assert!(seat.told("talk.turn.post").is_empty());
}

/// The initial limit: with not even the setting read, the default deadline is the end's.
#[test]
fn an_end_at_a_door_that_answers_nothing_gives_up_at_the_default_deadline() {
    let seat = Seat::new();
    seat.at_a_door(
        AT_ONCE,
        |_, _| None,
        || {
            let door = seat.door();
            let line = format!(
                "talk.read.room: no host answers at the door {}: door request deadline exceeded",
                door.display()
            );
            let ms = stream::DEFAULT_MS;
            seat.late(ms, "", &timeout("not kept", ms, &line));
        },
    );
}

/// A door that answers and then goes silent ends an end whose deadline is longer than the path's
/// own bound ([`door::SILENT_AFTER`]) at that bound: it is as late, and says so.
#[test]
fn an_end_whose_path_goes_silent_under_a_longer_deadline_says_so_too() {
    let seat = Seat::new();
    let read = AtomicBool::new(false);
    let does = |verb: &str, args: &Value| {
        let silent = read.load(Ordering::SeqCst);
        read.fetch_or(verb == "setting.read", Ordering::SeqCst);
        (!silent).then(|| well(60_000, verb, args))
    };
    seat.at_a_door(AT_ONCE, does, || {
        let ran = seat.hook(&END, TURN);
        let told = timeout("not kept", 60_000, "talk.read.room: door.path_silent: ");
        assert!(ran.took < door::SILENT_AFTER + Duration::from_secs(3));
        assert!(ran.err.contains(&told), "{ran:?}");
        assert!(ran.err.ends_with("; the seat's next start says so\n"));
        assert!(marked(&seat.folder()).unwrap().contains(&told));
    });
}

#[test]
fn an_end_cut_before_its_post_says_that_none_was_sent() {
    let seat = Seat::new();
    let does = |verb: &str, args: &Value| match verb {
        "talk.read.room" => Some(room(Some(opened("s2")))),
        "notes.list" => None,
        _ => Some(well(MS, verb, args)),
    };
    seat.at_a_door(AT_ONCE, does, || {
        seat.late(MS, "", &timeout("not kept", MS, "talk.turn.post not sent"));
    });
    assert!(seat.told("talk.turn.post").is_empty());
}

/// A post that left and was not answered may stand: neither the end nor the next start says that
/// the turn is lost, and it is told once.
#[test]
fn an_end_cut_at_its_post_says_that_it_is_not_confirmed() {
    let seat = Seat::new();
    let does = |verb: &str, args: &Value| (verb != "talk.turn.post").then(|| well(MS, verb, args));
    seat.at_a_door(AT_ONCE, does, || {
        let line = "talk.turn.post not confirmed: read the room before sending again";
        seat.late(MS, "", &timeout("not kept in time", MS, line));
    });
    assert_eq!(seat.told("talk.turn.post").len(), 1);
}

/// The reply is refused in time and the room's line about it is not kept: the mark takes its place.
#[test]
fn an_end_cut_at_the_notice_of_a_refused_reply_keeps_both_reasons() {
    let seat = Seat::new();
    let does = |verb: &str, args: &Value| match verb {
        "talk.read.room" => Some(room(Some(opened("s2")))),
        "talk.turn.post" if args["end"] == "Complete" => Some(refused("talk.too_long")),
        "talk.turn.post" => None,
        _ => Some(well(MS, verb, args)),
    };
    seat.at_a_door(AT_ONCE, does, || {
        let line = "hook.turn_not_kept_whole: post refused; turn 0a in room r1: \
                    the line that marks its end not kept is not confirmed";
        let out = "hook.turn_not_kept_whole\n";
        seat.late(MS, out, &timeout("not kept", MS, line));
    });
}

/// An end that ends in time says, byte for byte, what it said before it had a deadline, and leaves
/// no mark: these lines were checked against the hook of before.
#[test]
fn an_end_in_time_is_as_it_was_and_leaves_no_mark() {
    type Gives = fn(&str) -> Option<Value>;
    let kept = "kept turn ab12 in room r1\n";
    let whole = "hook.turn_not_kept_whole\n";
    let unread = json!({"asked": "how do walnuts keep?", "unread": "no file", "session": "s2"});
    let unread = unread.to_string();
    let cases: [(&str, Gives, &str, &str); 9] = [
        // a turn of its own
        (TURN, |_| None, kept, ""),
        // the turn its own start opened
        (
            TURN,
            |verb| (verb == "talk.read.room").then(|| room(Some(opened("s2")))),
            kept,
            "",
        ),
        // another session's turn stands open
        (
            TURN,
            |verb| (verb == "talk.read.room").then(|| room(Some(opened("s1")))),
            kept,
            "oneiron hook: the session s2 has no open turn of its own in room r1: it closes none, \
             and the turn is kept as one of its own\n",
        ),
        (
            TURN,
            |verb| (verb == "talk.read.room").then(|| refused("gate.not_available_here")),
            "partial: not read: the room's turns, so no open turn of this session is gone on with \
             (talk.read.room refused: gate.not_available_here); every other part the vault gave is \
             below\n",
            "oneiron hook: hook.turn_not_kept_whole: the room read was refused; the turn is NOT \
             Complete\n",
        ),
        (
            TURN,
            |verb| (verb == "talk.read.room").then(|| json!({"error": {"message": "shut"}})),
            "",
            "oneiron hook: talk.read.room: shut\n",
        ),
        (
            TURN,
            |verb| (verb == "talk.turn.post").then(|| refused("talk.too_long")),
            whole,
            "oneiron hook: hook.turn_not_kept_whole: post refused; no open turn of this session in \
             r1\n",
        ),
        (
            TURN,
            |verb| (verb == "talk.turn.post").then(|| json!({"result": "?"})),
            "",
            "oneiron hook: talk.turn.post not confirmed: read the room before sending again\n",
        ),
        (
            &unread,
            |_| None,
            "",
            "oneiron hook: hook.transcript_unread: turn ab12 in room r1 is kept NOT Complete, its \
             end is not known: no file; the person's next start tells it so\n",
        ),
        (
            " \n",
            |_| None,
            "",
            "oneiron hook: the turn is empty: nothing kept\n",
        ),
    ];
    for (turn, gives, out, err) in cases {
        let seat = Seat::new();
        let before = seat.files();
        let does = |verb: &str, args: &Value| {
            Some(gives(verb).unwrap_or_else(|| well(stream::DEFAULT_MS, verb, args)))
        };
        seat.at_a_door(AT_ONCE, does, || {
            let ran = seat.hook(&END, turn);
            assert_eq!((ran.out.as_str(), ran.err.as_str()), (out, err));
            assert_eq!(ran.exit, format!("{:?}", ExitCode::SUCCESS));
        });
        assert_eq!(seat.files(), before, "{err}");
    }
    // No door at all is known at once: that end is in time too.
    let seat = Seat::new();
    let before = seat.files();
    let ran = seat.hook(&END, TURN);
    let err = format!(
        "oneiron hook: talk.read.room: no host answers at the door {}: No such file or directory \
         (os error 2)\n",
        seat.door().display()
    );
    assert_eq!((ran.out.as_str(), ran.err), ("", err));
    assert_eq!(seat.files(), before);
}

/// A start's page under a Board policy is one frame with a byte limit and a digest of its own: the
/// line is in it, and only a start that shows it takes the mark away.
#[test]
fn a_framed_start_counts_the_line_and_keeps_a_mark_it_has_no_room_for() {
    let seat = Seat::new();
    let narrow = AtomicBool::new(true);
    let does = |verb: &str, args: &Value| {
        Some(match verb {
            "pack.list_catalogue" => done(json!({"packs": [{"name": "board", "state": "Active"}]})),
            "setting.read" if *args == "board.start.bytes" => {
                let bytes = if narrow.load(Ordering::SeqCst) {
                    40
                } else {
                    9_000
                };
                done(json!({"value": {"Int": bytes}}))
            }
            _ => well(stream::DEFAULT_MS, verb, args),
        })
    };
    let start = ["start", "--place", "{}", "--room", "r1", "--session", "s2"];
    let line = format!("{LAST_END}not kept: timeout: so and so");
    assert!(keep(&seat.folder(), &line));
    seat.at_a_door(AT_ONCE, does, || {
        let ran = seat.hook(&start, "");
        assert!(!ran.out.contains(LAST_END), "{ran:?}");
        assert_eq!(marked(&seat.folder()).as_ref(), Some(&line));
        narrow.store(false, Ordering::SeqCst);
        let ran = seat.hook(&start, "");
        assert_eq!(ran.out.lines().filter(|l| *l == line).count(), 1, "{ran:?}");
        assert_eq!(marked(&seat.folder()), None);
        let receipt = fs::read(seat.folder().join("start-receipts/ab12.json")).unwrap();
        let receipt: Value = serde_json::from_slice(&receipt).unwrap();
        assert_eq!(receipt["bytes"], ran.out.len());
        assert_eq!(receipt["blake3"], frame::digest(ran.out.as_bytes()));
        let ran = seat.hook(&start, "");
        assert!(!ran.out.contains(LAST_END), "{ran:?}");
    });
}

/// The door that failed the end may fail the next start too: the line needs no door.
#[test]
fn a_start_that_the_door_gives_nothing_says_the_line_all_the_same() {
    let seat = Seat::new();
    let line = format!("{LAST_END}not kept: timeout: so and so");
    assert!(keep(&seat.folder(), &line));
    let first = seat.hook(&START, "");
    let second = seat.hook(&START, "");
    assert_eq!(first.out, format!("{line}\n"));
    assert_eq!(second.out, "");
    assert_eq!(first.err, second.err);
    assert!(first.err.starts_with("oneiron hook: "), "{first:?}");
    // The same of a door that refuses every read.
    assert!(keep(&seat.folder(), &line));
    let refuses = |_: &str, _: &Value| Some(refused("gate.no_key"));
    seat.at_a_door(AT_ONCE, refuses, || {
        assert_eq!(seat.hook(&START, "").out, format!("{line}\n"));
        assert_eq!(seat.hook(&START, "").out, "");
    });
    // And of a start that joins the one the seat's server gave at the door.
    assert!(keep(&seat.folder(), &line));
    resumed::bind_open_mark(&seat.folder(), "door-start-1", None, "r1", "0a", "");
    let start = ["start", "--place", "{}", "--room", "r1", "--session", "s2"];
    let ran = seat.hook(&start, "");
    let given = format!("{line}\n{GIVEN_AT_DOOR}door-start-1): ");
    assert!(ran.out.starts_with(&given), "{ran:?}");
    assert_eq!(marked(&seat.folder()), None);
}

/// A start that closes a killed session says itself that it could not, and tries again: that end is
/// not the seat's last turn. An end with no key folder has nowhere to leave a mark. Both still give
/// up in time and say why, and promise nothing of the next start.
#[test]
fn an_end_with_no_next_start_to_tell_says_only_why() {
    let seat = Seat::new();
    let before = seat.files();
    let does = |verb: &str, args: &Value| (verb != "talk.read.room").then(|| well(MS, verb, args));
    let closing = format!("asked: a start\ndone and said: {ENDED_WITHOUT_END_MARK}it is gone\n");
    let line = timeout(
        "not kept",
        MS,
        "talk.read.room: door request deadline exceeded",
    );
    let err = format!("oneiron hook: {NOT_KEPT_IN_TIME}: the turn was {line}\n");
    seat.at_a_door(AT_ONCE, does, || {
        assert_eq!(seat.hook(&END, &closing).err, err);
        assert_eq!(seat.hook_as(None, &END, TURN).err, err);
    });
    assert_eq!(seat.files(), before);
}

/// The deadline is the start's own setting, read once for the end; what is no number of
/// milliseconds above 0, or is not read, leaves the default. It ends with the end.
#[test]
fn the_deadline_is_the_starts_setting_or_its_default() {
    let answers = [
        (done(json!({"value": {"Int": 700}})), 700),
        (done(json!({"value": {"Int": 0}})), stream::DEFAULT_MS),
        (done(json!({"value": {"Text": "x"}})), stream::DEFAULT_MS),
        (done(Value::Null), stream::DEFAULT_MS),
        (refused("setting.unknown"), stream::DEFAULT_MS),
    ];
    for (answer, ms) in answers {
        let seat = Seat::new();
        seat.at_a_door(
            AT_ONCE,
            |_, _| Some(answer.clone()),
            || {
                let hook = Hook {
                    started: Instant::now(),
                    count_set: false,
                    initial_limit: Default::default(),
                    notice: Default::default(),
                    silent: Default::default(),
                    door: seat.door(),
                    key: Some(OwnKey::open(&seat.folder()).unwrap()),
                    folder: Some(seat.folder()),
                    place: Some("{}".into()),
                    room: Some("r1".into()),
                    table: None,
                    handoff: Handoff::default(),
                };
                let limit = EndLimit::enter(&hook, &Handed::of(TURN), None);
                let left = Deadline::remaining().unwrap();
                assert_eq!(limit.ms, ms);
                assert!(!limit.passed() && left <= Duration::from_millis(ms));
                assert!(left + Duration::from_millis(600) > Duration::from_millis(ms));
                drop(limit);
                assert_eq!(Deadline::remaining(), None);
            },
        );
        assert_eq!(
            seat.told("setting.read"),
            [json!("board.start.deadline_ms")]
        );
    }
}

#[test]
fn one_start_takes_the_mark_and_never_that_of_an_end_since() {
    let seat = Seat::new();
    let folder = seat.folder();
    assert!(marked(&folder).is_none() && !clear(&folder, ""));
    assert!(keep(&folder, "one") && keep(&folder, "two"));
    assert!(!clear(&folder, "one"));
    assert_eq!(marked(&folder).as_deref(), Some("two"));
    let took = thread::scope(|s| {
        let starts = [0; 8].map(|_| s.spawn(|| clear(&folder, "two")));
        starts.map(|start| start.join().unwrap())
    });
    assert_eq!(took.iter().filter(|took| **took).count(), 1);
    assert!(marked(&folder).is_none());
    // A folder that cannot be written promises no mark.
    assert!(!keep(&folder.join("no such folder"), "one"));
}
