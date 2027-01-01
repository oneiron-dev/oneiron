//! A newer plan replaces a carried handover with a single line and a working read command.
//! Verify what the hook shows and which documents it actually fetches.
use crate::seat_window_support::carried::{At, Desk, EVERYWHERE};
use host_node::{door, hook};
use proofs_host::{
    between::Between,
    program::{note, said, text},
};
use serde_json::json;
const TITLE: &str = "carried HANDOVER.md";
const HANDOVER: &str = "The wren ledger is folded to page nine.\nNext: bind the sparrow index.\n\n\
    Ask the binder for long thread.";
const CHARTER: &str = "Keep the lamp room dry.";
const TASK: &str = "polish the brass rail";

impl Desk {
    fn blank(at: At) -> Self {
        let desk = Desk::open(at, |home| home.person("Writer"));
        for kind in ["plan", "memory"] {
            desk.home.owner(
                "notes.kind.register",
                json!({
                    "kind":kind,"name":kind,"level":"writer_only","extraction":"allowed",
                    "retention":"durable","archive_after_days":null
                }),
            );
        }
        desk
    }

    fn new(at: At) -> Self {
        let desk = Self::blank(at);
        desk.write("plan", "charter", CHARTER, &["charter"]);
        desk.write("memory", "carried memory/tides.md", "Tides turn late.", &[]);
        desk.write("memory", "carried memory/knots.md", "Knots hold wet.", &[]);
        let ask = "ASK-FROM-THE-BINDERY-20261203.md, an ask to you from the bindery, \
            dated 2026-12-03, carried in at the move:\n\nSend the gilt.";

        let args = desk.home.post(&desk.room, ask, json!([]));
        desk.call("talk.turn.post", args);
        desk
    }

    fn write(&self, kind: &str, title: &str, words: &str, tags: &[&str]) -> (String, String) {
        self.home.machine.later(1);
        let note = self.call("notes.create", note(kind, title, words, tags));
        (text(&note["note"]).into(), text(&note["pin"]).into())
    }

    fn start(&self, session: &str) -> (String, Vec<String>) {
        self.home.machine.later(1);
        let between = Between::new(&self.home.door, |_| None);
        let result = self
            .program(&["hook", "start", "--query", TASK, "--session", session])
            .env(door::DOOR_VAR, &between.door)
            .env("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22")
            .env(hook::REPLY_VIEW_VAR, "whole")
            .output()
            .unwrap();
        assert!(result.stderr.is_empty(), "{result:?}");
        let mut reads = Vec::new();
        for request in between.asked() {
            let args = &request["params"];
            let calls = args["calls"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            for call in std::iter::once(args).chain(calls) {
                if let Some(id) = call["args"]["document"]["entity"].as_str() {
                    reads.push(id.to_owned());
                }
            }
        }
        (said(result), reads)
    }
    fn shows_whole(&self, session: &str, title: &str, handover: &(String, String)) -> String {
        let (out, reads) = self.start(session);
        let (id, pin) = handover;
        let (head, named) = match self.at {
            At::Board => (
                format!(
                    "- note {id}: {title} (the handover carried for you, at its version {pin}):"
                ),
                format!("the handover {title} (note {id}, 4 lines)"),
            ),
            _ => (
                format!(
                    "- note {id}: \"{title}\" (the handover carried for you, at its version {pin}, 4 lines; a note of kind plan, written by {}):",
                    self.me()
                ),
                format!("the handover \"{title}\" (note {id}, 4 lines)"),
            ),
        };
        let block = HANDOVER
            .lines()
            .fold(head + "\n", |b, l| b + "  | " + l + "\n");
        assert_eq!(out.matches(&block).count(), 1, "{:?}: {out}", self.at);
        assert!(reads.contains(id), "{reads:?}");
        let opening = self.opening();
        assert_eq!(opening.contains(&named), self.at != At::Holder, "{opening}");
        out
    }

    fn names_in_one_line(&self, session: &str, handover: &(String, String)) -> String {
        let (out, reads) = self.start(session);
        let (id, _) = handover;
        let opening = self.opening();
        for line in HANDOVER.lines().filter(|l| !l.is_empty()) {
            assert!(
                !out.contains(line) && !opening.contains(line),
                "{out}{opening}"
            );
        }
        assert!(!reads.contains(id), "{reads:?}");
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
        let place = self.home.place.to_string();
        let mut words = vec!["call", verb, "--place", &place, args];
        if self.at != At::Holder {
            words.splice(0..0, ["--as", self.writer.folder.to_str().unwrap()]);
        }
        let ran = self.program(&words).output().unwrap();
        let ran = said(ran);
        assert!(ran.contains(&json!(HANDOVER).to_string()), "{ran}");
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
fn neither_an_empty_plan_list_nor_a_plan_and_wake_offer_a_handover() {
    let seat = Desk::blank(At::Board);
    let absent = |session| {
        let (shown, _) = seat.start(session);
        assert!(!shown.contains("the handover carried for you"), "{shown}");
        assert!(!seat.opening().contains("the handover "));
        shown
    };
    absent("empty");
    seat.write(
        "plan",
        "wake not before 1",
        "the tide",
        &["wake", "wake-entry:gull"],
    );
    seat.write("plan", "Today", "Tar the heron rope.", &[]);
    assert!(absent("midday").contains("Tar the heron rope."));
}

#[test]
fn with_no_newer_plan_the_handover_is_shown_whole_as_before() {
    for at in EVERYWHERE {
        let seat = Desk::new(at);
        let handover = seat.write("plan", TITLE, HANDOVER, &[]);
        let out = seat.shows_whole("morning", TITLE, &handover);
        assert!(out.contains(CHARTER), "{out}");
        assert!(out.contains("ASK-FROM-THE-BINDERY-20261203.md"), "{out}");
        for title in ["carried memory/tides.md", "carried memory/knots.md"] {
            assert_eq!(out.contains(title), at != At::Board, "{title}: {out}");
        }
    }
}

#[test]
fn a_newer_plan_leaves_the_handover_one_line_and_the_rest_as_it_was() {
    for at in EVERYWHERE {
        let seat = Desk::new(at);
        let handover = seat.write("plan", TITLE, HANDOVER, &[]);
        let whole = seat.shows_whole("morning", TITLE, &handover);
        let since = hook::utc_text(seat.home.machine.now() / 1_000);
        let (plan, pin) = seat.write("plan", "Today", "Splice the heron rope.", &[]);
        let named = seat.names_in_one_line("noon", &handover);
        assert!(
                named.contains(&format!(
                    "- note {plan}: \"Today\" (a note of kind plan, written by {}; your newest plan, at its version {pin}): Splice the heron rope.\n",
                    seat.me()
                )),
                "{named}"
            );
        let mut left = rest(&whole, &handover.0, "morning");
        assert!(left.iter().any(|l| l.contains(CHARTER)), "{whole}");
        let right = rest(&named, &handover.0, "noon");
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
    }
}

#[test]
fn an_older_plan_and_a_wake_leave_the_handover_whole() {
    for at in EVERYWHERE {
        let seat = Desk::new(at);
        seat.write("plan", "Yesterday", "Tar the heron rope.", &[]);
        let handover = seat.write("plan", TITLE, HANDOVER, &[]);
        seat.shows_whole("morning", TITLE, &handover);
        seat.write("plan", "wake not before 1", "the tide", &["wake"]);
        seat.shows_whole("noon", TITLE, &handover);
        seat.write(
            "plan",
            "wake on a turn",
            "a word",
            &["wake", "wake-entry:gull"],
        );
        seat.shows_whole("dusk", TITLE, &handover);
        seat.write("plan", "Today", "Splice the heron rope.", &[]);
        seat.write("plan", "wake not before 2", "the moon", &["wake"]);
        seat.names_in_one_line("night", &handover);
        let title = if at == At::Board {
            "carried STATE.md"
        } else {
            TITLE
        };
        let again = seat.write("plan", title, HANDOVER, &[]);
        seat.shows_whole("dawn", title, &again);
    }
}

#[test]
fn a_session_shown_the_handover_is_not_told_of_it_again() {
    let seat = Desk::new(At::Board);
    let handover = seat.write("plan", TITLE, HANDOVER, &[]);
    seat.shows_whole("morning", TITLE, &handover);
    seat.write("plan", "Today", "Splice the heron rope.", &[]);
    let (later, _) = seat.start("morning");
    assert!(later.contains("Splice the heron rope."), "{later}");
    assert!(!later.contains(&handover.0), "{later}");
    seat.names_in_one_line("noon", &handover);
    assert!(!seat.start("noon").0.contains(&handover.0));
    let compact = seat
        .program(&["hook", "compact", "--session", "morning"])
        .output();
    assert!(compact.unwrap().status.success());
    seat.names_in_one_line("morning", &handover);
}
