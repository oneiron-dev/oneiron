//! Row start-omits-carried-handover-under-plan. A session's first `hook start` shows the handover carried for the person
//! whole, until the person has written a plan of its own since: from then on ONE line names it, with the call that reads
//! it. The installed program runs against a fresh vault wherever a first start is made: with a Board, with none, and at
//! the door of the vault's holder, who has no key folder.
use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_node::{
    door::{self, OwnKey},
    hook,
};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const TITLE: &str = "carried HANDOVER.md";
const HANDOVER: &str = "The wren ledger is folded to page nine.\nNext: bind the sparrow index.\n\n\
    Ask the binder for long thread.";
const CHARTER: &str = "Keep the lamp room dry.";
const TASK: &str = "polish the brass rail";

/// Where a first start is made.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Board,
    NoBoard,
    /// No Board and no key folder: the door lends the holder its key, and the carried block is read after the post.
    Holder,
}
const EVERYWHERE: [At; 3] = [At::Board, At::NoBoard, At::Holder];

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
}

struct Seat {
    at: At,
    machine: Machine,
    place: Place,
    folder: PathBuf,
    socket: PathBuf,
    room: Value,
    me: String,
}

struct Stop<'a>(&'a Path);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}

/// A seat in a vault of its own, with what every case has: a charter, two carried memory notes, and a turn the move
/// carried from outside the vault (it is the person's last kept turn too). No plan and no handover.
fn seated(at: At, test: impl FnOnce(&Seat)) {
    let place = Place::whole_world(Id::of(Purpose::new("handover.test"), &[b"quay"]));
    let mut v = Vault::open(build());
    v.install(&pack_notes::declaration());
    v.install(&pack_talk::declaration());
    if at == At::Board {
        v.install(&pack_context_board::declaration());
    }
    v.never_ask_for_reversible_work();
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: "Writer".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let person = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    v.give(
        Holder::person(person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    let folder = v.machine.folder().join("seat");
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(&folder).unwrap().enrol_args(vault, person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    v.close();
    let socket = v.machine.folder().join("door");
    let mut seat = Seat {
        at,
        machine: v.machine,
        place,
        folder,
        socket,
        room: Value::Null,
        me: String::new(),
    };
    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = seat.machine.opening();
            let b = build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![
                pack_notes::forms,
                pack_talk::forms,
                pack_context_board::forms,
            ];
            proofs_host::open(opening).serve(&seat.socket).unwrap();
        });
        let since = Instant::now();
        while UnixStream::connect(&seat.socket).is_err() {
            assert!(!server.is_finished() && since.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(&seat.socket);
        for kind in ["plan", "memory"] {
            seat.holder(
                "notes.kind.register",
                json!({"kind":kind,"name":kind,"level":"writer_only",
                "extraction":"allowed","retention":"durable","archive_after_days":null}),
            );
        }
        if at == At::Board {
            // No recall here is to stop at its limit, however loaded this machine is.
            seat.holder(
                "setting.set",
                json!({"key":"board.start.rank_ms","place":"Vault","value":{"Int":5000}}),
            );
        }
        seat.room = seat.holder("scope.make_room", Value::Null)["output"].clone();
        seat.holder(
            "scope.add_to_room",
            json!({"room":seat.room,"who":person,"history":"Full","role":null}),
        );
        let charter = seat.told(
            "notes.create",
            note("plan", "charter", CHARTER, &["charter"]),
        );
        seat.me = charter["receipt"]["actor"]["id"].as_str().unwrap().into();
        seat.write("memory", "carried memory/tides.md", "Tides turn late.", &[]);
        seat.write("memory", "carried memory/knots.md", "Knots hold wet.", &[]);
        let page = seat.call(
            "talk.read.room",
            json!({"room":seat.room,"after":null,"rows":1}),
        );
        let ask = "ASK-FROM-THE-BINDERY-20261203.md, an ask to you from the bindery, \
            dated 2026-12-03, carried in at the move:\n\nSend the gilt.";
        seat.call(
            "talk.turn.post",
            json!({"placing":{"room":seat.room,"thread":null,"head":page["head"],"answers":null,
            "addressed":[],"once_for":null,"continues":null,"regenerates":null,"started_session":null},
            "parts":[{"text":ask,"quote":null}],"end":"Complete"}),
        );
        test(&seat);
    });
}

fn note(kind: &str, title: &str, text: &str, tags: &[&str]) -> Value {
    json!({"kind":kind,"title":title,"text":text,"tags":tags,"about":[],
        "source":"UserStated","written_from":[],"origin":null,
        "overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null}})
}

impl Seat {
    fn holder(&self, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let reply = door::ask(&self.socket, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].clone()
    }

    /// A call of the seat's, with its receipt.
    fn told(&self, verb: &str, args: Value) -> Value {
        if self.at == At::Holder {
            return self.holder(verb, args);
        }
        let key = OwnKey::open(&self.folder).unwrap();
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let (reply, _) = door::call_as(&self.socket, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"].clone()
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        self.told(verb, args)["output"].clone()
    }

    /// A note of the seat's own, newer than every one before it: its id and its pin.
    fn write(&self, kind: &str, title: &str, text: &str, tags: &[&str]) -> (String, String) {
        self.machine.later(1);
        let made = self.call("notes.create", note(kind, title, text, tags));
        let text = |field: &str| made[field].as_str().unwrap().to_owned();
        (text("note"), text("pin"))
    }

    fn program(&self, door: &Path, args: &[&str]) -> Command {
        let mut program = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        program
            .args(args)
            .env(door::DOOR_VAR, door)
            .env(hook::PLACE_VAR, json!(self.place).to_string())
            .env(hook::ROOM_VAR, self.room.as_str().unwrap())
            .env_remove(hook::AS_VAR)
            .env_remove(hook::TABLE_VAR)
            .env_remove(hook::SESSION_VAR);
        if self.at != At::Holder {
            program.env(hook::AS_VAR, &self.folder);
        }
        program
    }

    /// What a start of `session` prints when it is asked for full ids, which are held against the notes' own, and every
    /// line it says to the door.
    fn start(&self, session: &str) -> (String, String) {
        self.machine.later(1);
        let path = self.machine.folder().join("between");
        let between = UnixListener::bind(&path).unwrap();
        let (result, said) = thread::scope(|s| {
            let said = s.spawn(|| {
                let mut said = String::new();
                for conn in between.incoming() {
                    let mut conn = conn.unwrap();
                    let (mut line, mut answer) = (String::new(), String::new());
                    if BufReader::new(&conn).read_line(&mut line).unwrap() == 0 {
                        break;
                    }
                    let mut door = UnixStream::connect(&self.socket).unwrap();
                    door.write_all(line.as_bytes()).unwrap();
                    BufReader::new(door).read_line(&mut answer).unwrap();
                    // A start may have left by now: a read that took too long, or its beat once it has its answer.
                    let _ = conn.write_all(answer.as_bytes());
                    said.push_str(&line);
                }
                said
            });
            let args = ["hook", "start", "--query", TASK, "--session", session];
            let result = self
                .program(&path, &args)
                // A far harness, so the status of an unclaimed turn never depends on the test runner's ancestry.
                .env("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22")
                .env(hook::REPLY_VIEW_VAR, "whole")
                .output();
            drop(UnixStream::connect(&path).unwrap());
            (result.unwrap(), said.join().unwrap())
        });
        std::fs::remove_file(path).unwrap();
        let errors = String::from_utf8(result.stderr).unwrap();
        assert!(result.status.success() && errors.is_empty(), "{errors}");
        (String::from_utf8(result.stdout).unwrap(), said)
    }

    /// The message the newest start opened its turn with.
    fn opening(&self) -> String {
        let args = json!({"room":self.room,"after":null,"rows":1,"order":"NewestFirst"});
        let page = self.call("talk.read.room", args);
        let text = page["turns"][0]["messages"][0]["text"].as_str().unwrap();
        assert!(text.starts_with(hook::OPENED), "{text}");
        text.to_owned()
    }

    /// A first start with no newer plan of the person's own: the handover's block as every start before this row
    /// printed it, byte for byte, and its count in the opening.
    fn shows_whole(&self, session: &str, handover: &(String, String)) -> String {
        let (out, said) = self.start(session);
        let (id, pin) = handover;
        let (head, named) = match self.at {
            At::Board => (
                format!(
                    "- note {id}: {TITLE} (the handover carried for you, at its version {pin}):"
                ),
                format!("the handover {TITLE} (note {id}, 4 lines)"),
            ),
            _ => (
                format!(
                    "- note {id}: \"{TITLE}\" (the handover carried for you, at its version {pin}, 4 lines; a note of kind plan, written by {}):",
                    self.me
                ),
                format!("the handover \"{TITLE}\" (note {id}, 4 lines)"),
            ),
        };
        let block = HANDOVER
            .lines()
            .fold(head + "\n", |b, l| b + "  | " + l + "\n");
        assert_eq!(out.matches(&block).count(), 1, "{:?}: {out}", self.at);
        assert!(said.contains(&reads(id)), "{said}");
        let opening = self.opening();
        assert_eq!(opening.contains(&named), self.at != At::Holder, "{opening}");
        out
    }

    /// A first start under a newer plan of the person's own: no word of the handover's text is asked for, printed or
    /// kept; ONE line names it, and the call that line prints, run as it stands, reads it whole.
    fn names_in_one_line(&self, session: &str, handover: &(String, String)) -> String {
        let (out, said) = self.start(session);
        let (id, _) = handover;
        let opening = self.opening();
        for line in HANDOVER.lines().filter(|l| !l.is_empty()) {
            assert!(
                !out.contains(line) && !opening.contains(line),
                "{out}{opening}"
            );
        }
        assert!(!said.contains(&reads(id)), "{said}");
        let lines: Vec<&str> = out.lines().filter(|l| l.contains(id.as_str())).collect();
        let [line] = lines[..] else {
            panic!("{:?}: not ONE line of {id}: {out}", self.at);
        };
        let read = format!(
            "memory.read_document_at {{\"document\":{{\"entity\":\"{id}\",\"fork\":null}},\"at\":null}}"
        );
        assert!(
            line.starts_with(&format!("- note {id}: \"{TITLE}\" (")),
            "{line}"
        );
        assert!(line.ends_with(&format!(": {read}")), "{line}");
        let (verb, args) = read.split_once(' ').unwrap();
        assert_eq!(
            self.call(verb, serde_json::from_str(args).unwrap())["text"],
            HANDOVER
        );
        let place = json!(self.place).to_string();
        let mut words = vec!["call", verb, "--place", &place, args];
        if self.at != At::Holder {
            words.splice(0..0, ["--as", self.folder.to_str().unwrap()]);
        }
        let ran = self.program(&self.socket, &words).output().unwrap();
        let ran = String::from_utf8(ran.stdout).unwrap();
        assert!(ran.contains(&json!(HANDOVER).to_string()), "{ran}");
        // The opening names the line it gave, never lines of the text.
        assert!(
            !opening.contains(&format!("(note {id}, 4 lines)")),
            "{opening}"
        );
        let named = format!("the handover \"{TITLE}\" (note {id}, one line ");
        for words in [hook::CARRIED_SHOWN, &named] {
            assert_eq!(opening.contains(words), self.at != At::Holder, "{opening}");
        }
        out
    }
}

/// How a read of a document's text begins, as the hook tells it to the door.
fn reads(id: &str) -> String {
    format!("\"args\":{{\"document\":{{\"entity\":\"{id}\"")
}

/// A start's lines but those this row speaks of: the newest plan's, the handover's (its line or its block), and the
/// recall's own count of its lines. Normalize the starting session's name, leaving notices of other sessions intact.
fn rest(out: &str, handover: &str, session: &str) -> Vec<String> {
    let mut block = false;
    out.lines()
        .filter(|l| {
            block = l.contains(handover) || (block && l.starts_with("  | "));
            !block
                && !l.contains("; your newest plan, ")
                && !l.starts_with("the vault recalls for ")
        })
        .map(|l| l.replace(session, "SESSION"))
        .collect()
}

#[test]
fn with_no_newer_plan_the_handover_is_shown_whole_as_before() {
    for at in EVERYWHERE {
        seated(at, |seat| {
            let handover = seat.write("plan", TITLE, HANDOVER, &[]);
            let out = seat.shows_whole("morning", &handover);
            assert!(out.contains(CHARTER), "{out}");
            assert!(out.contains("ASK-FROM-THE-BINDERY-20261203.md"), "{out}");
            for title in ["carried memory/tides.md", "carried memory/knots.md"] {
                assert_eq!(out.contains(title), at != At::Board, "{title}: {out}");
            }
        });
    }
}

#[test]
fn a_newer_plan_leaves_the_handover_one_line_and_the_rest_as_it_was() {
    for at in EVERYWHERE {
        seated(at, |seat| {
            let handover = seat.write("plan", TITLE, HANDOVER, &[]);
            // Leave morning open: ending it would add a kept turn and mark the carried memories as seen.
            let whole = seat.shows_whole("morning", &handover);
            let since = hook::utc_text(seat.machine.now() / 1_000);
            let (plan, pin) = seat.write("plan", "Today", "Splice the heron rope.", &[]);
            let named = seat.names_in_one_line("noon", &handover);
            assert!(
                named.contains(&format!(
                    "- note {plan}: \"Today\" (a note of kind plan, written by {}; your newest plan, at its version {pin}): Splice the heron rope.\n",
                    seat.me
                )),
                "{named}"
            );
            let mut left = rest(&whole, &handover.0, "morning");
            assert!(left.iter().any(|l| l.contains(CHARTER)), "{whole}");
            let right = rest(&named, &handover.0, "noon");
            // With a key folder, noon must name morning's open turn exactly once. Only its age uses wall time.
            if at != At::Holder {
                let room = seat.room.as_str().unwrap();
                let prefix = format!(
                    "- another session of yours (morning) has its turn open in room {room} since {since} ("
                );
                let suffix = format!(" s old, no server took it), asked: {TASK}");
                let (i, age) = right
                    .iter()
                    .enumerate()
                    .find_map(|(i, line)| {
                        let age = line.strip_prefix(&prefix)?.strip_suffix(&suffix)?;
                        Some((i, age.parse::<u64>().ok()?))
                    })
                    .unwrap_or_else(|| panic!("{at:?}: {named}"));
                left.insert(i, format!("{prefix}{age}{suffix}"));
            }
            assert_eq!(left, right, "{at:?}");
        });
    }
}

#[test]
fn an_older_plan_and_a_wake_leave_the_handover_whole() {
    for at in EVERYWHERE {
        seated(at, |seat| {
            seat.write("plan", "Yesterday", "Tar the heron rope.", &[]);
            let handover = seat.write("plan", TITLE, HANDOVER, &[]);
            seat.shows_whole("morning", &handover);
            seat.write("plan", "wake not before 1", "the tide", &["wake"]);
            seat.shows_whole("noon", &handover);
            seat.write(
                "plan",
                "wake on a turn",
                "a word",
                &["wake", "wake-entry:gull"],
            );
            seat.shows_whole("dusk", &handover);
            // A plan among the wakes is one all the same, and a handover carried after it is the newest again.
            seat.write("plan", "Today", "Splice the heron rope.", &[]);
            seat.write("plan", "wake not before 2", "the moon", &["wake"]);
            seat.names_in_one_line("night", &handover);
            let again = seat.write("plan", TITLE, HANDOVER, &[]);
            seat.shows_whole("dawn", &again);
        });
    }
}

#[test]
fn a_session_shown_the_handover_is_not_told_of_it_again() {
    seated(At::Board, |seat| {
        let handover = seat.write("plan", TITLE, HANDOVER, &[]);
        seat.shows_whole("morning", &handover);
        seat.write("plan", "Today", "Splice the heron rope.", &[]);
        let (later, _) = seat.start("morning");
        assert!(later.contains("Splice the heron rope."), "{later}");
        assert!(!later.contains(&handover.0), "{later}");
        // The line is for a session that was shown neither, and once: a fresh one, and this one after a compaction.
        seat.names_in_one_line("noon", &handover);
        assert!(!seat.start("noon").0.contains(&handover.0));
        let compact = seat
            .program(&seat.socket, &["hook", "compact", "--session", "morning"])
            .output();
        assert!(compact.unwrap().status.success());
        seat.names_in_one_line("morning", &handover);
    });
}
