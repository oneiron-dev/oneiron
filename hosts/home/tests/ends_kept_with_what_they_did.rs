//! A turn that gives no answer is kept with what it did: one that ended with no words is an end as any other, one that
//! the next ask of its session cut is closed at that ask, and one whose harness died by the end that says so.
use host_node::door::DOOR_VAR;
use host_node::hook::{
    CUT, DIED, HARNESS_DIED, NO_WORDS, NOT_KEPT_WHOLE, OPEN_TURNS, REPLY_VIEW_VAR, SESSION_VAR,
    UNREAD, WROTE,
};
use proofs_host::program::{Home, Seat, fed, note, said, text, with};
use proofs_host::shows;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

/// What a start says of a turn of which nothing is kept.
const NOWHERE: &str = "what you did and said in it is not in the vault";

struct Desk {
    home: Home,
    seat: Seat,
    room: Value,
}

/// A turn as its room holds it.
struct Kept {
    end: String,
    words: String,
}

impl Kept {
    fn says(&self, line: &str) -> bool {
        self.words.lines().any(|said| said == line)
    }

    /// What its `wrote:` line names.
    fn wrote(&self) -> BTreeSet<String> {
        let mut lines = self.words.lines();
        let line = lines.find_map(|line| line.strip_prefix(WROTE));
        let notes = line.into_iter().flat_map(|line| line.split(", "));
        notes.map(str::to_owned).collect()
    }
}

/// The transcript a harness writes of a session, a row at a time.
struct Log(PathBuf);

impl Log {
    fn row(&self, speaker: &str, content: Value) {
        let row = json!({"type": speaker, "message": {"content": content}});
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0);
        writeln!(file.unwrap(), "{row}").unwrap();
    }

    fn asks(&self, words: &str) {
        self.row("user", json!(words));
    }

    fn says(&self, words: &str) {
        self.row("assistant", json!([{"type": "text", "text": words}]));
    }

    fn uses(&self, input: Value) {
        let call = json!({"type": "tool_use", "id": "one", "name": "Read", "input": input});
        self.row("assistant", json!([call]));
    }

    /// The event of a hook that names it.
    fn named(&self, event: Value) -> Value {
        with(&event, json!({"transcript_path": self.0}))
    }
}

impl Desk {
    fn new() -> Desk {
        // Its starts are asked for full ids, which are held against the turns' own.
        let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
        home.never_ask();
        let seat = home.seat("seat");
        home.member(&seat);
        let room = home.room(&[&seat]);
        Desk { home, seat, room }
    }

    fn log(&self, name: &str) -> Log {
        Log(self.home.file(&format!("{name}.jsonl")))
    }

    /// A hook of a session, with its event: what it prints and what it complains of.
    fn hook(&self, name: &str, session: &str, event: Value) -> (String, String) {
        let event = with(&event, json!({"session_id": session})).to_string();
        let mut hook = self.home.hook(&self.seat, &self.room, &[name]);
        let ended = fed(&mut hook, event.as_bytes());
        assert!(ended.status.success(), "{ended:?}");
        let [said, wrong] =
            [ended.stdout, ended.stderr].map(|bytes| String::from_utf8(bytes).unwrap());
        (said, wrong)
    }

    /// A start that goes well: what it shows, and the turn it opens.
    fn start(&self, session: &str, event: Value) -> (String, String) {
        let (shown, wrong) = self.hook("start", session, event);
        assert_eq!(wrong, "");
        let name: String = session.bytes().map(|byte| format!("{byte:02x}")).collect();
        let mark = self.seat.folder.join(OPEN_TURNS).join(name);
        let mark = fs::read_to_string(mark).unwrap();
        let mut lines = mark.lines();
        let turn = lines.find_map(|line| line.strip_prefix("turn ")).unwrap();
        (shown, turn.to_owned())
    }

    /// The end of an ask that has its answer: what it prints.
    fn answer(&self, session: &str, asked: &str, said: &str) -> String {
        let end = json!({"asked": asked, "said": said});
        self.hook("end", session, end).0
    }

    /// The next turn of a session, which has its answer: what its start shows.
    fn next(&self, session: &str) -> String {
        let asked = "what comes next";
        let (shown, _) = self.start(session, json!({"prompt": asked}));
        self.answer(session, asked, "done");
        shown
    }

    /// A note the seat writes in a session, as a turn names it.
    fn note(&self, session: &str, title: &str) -> String {
        let words = note("observation", title, "It is so", &[]);
        let words = with(&words, json!({"source": "Observed"})).to_string();
        let mut write = self.home.program();
        write
            .env(DOOR_VAR, &self.home.seats)
            .env(SESSION_VAR, session);
        write.arg("--as").arg(&self.seat.folder);
        write.args(["call", "notes.create", &words, "--place"]);
        write.arg(self.home.place.to_string());
        let made: Value = serde_json::from_str(&said(write.output().unwrap())).unwrap();
        format!("observation {}", text(&made["output"]["note"]))
    }

    fn turn(&self, turn: &str) -> Kept {
        let read = json!({"room": self.room, "turn": turn});
        let turn = self.home.owner("talk.read.turn", read)["turn"].take();
        let messages = turn["messages"].as_array().unwrap().iter();
        let words: Vec<_> = messages.map(|message| text(&message["text"])).collect();
        Kept {
            end: text(&turn["end"]).to_owned(),
            words: words.join("\n"),
        }
    }
}

/// The line by which a start tells the seat of a turn of its own that did not finish.
fn told<'s>(shown: &'s str, turn: &str) -> Option<&'s str> {
    let mut lines = shown.lines();
    lines.find(|line| line.starts_with("- your turn ") && line.contains(turn))
}

#[test]
fn an_end_with_no_words_is_complete_with_its_wrote_line_and_no_loss_at_the_next_start() {
    let desk = Desk::new();
    let log = desk.log("session");
    log.asks("water the beans");
    log.uses(json!({"file_path": "beans.md"}));
    for end in [
        json!({"asked": "water the beans", "no_words": true}),
        log.named(json!({"no_words": true})),
        json!({"hook_event_name": "Stop", "last_assistant_message": "", "no_words": true}),
    ] {
        let (_, turn) = desk.start("s", json!({"prompt": "water the beans"}));
        let note = desk.note("s", "The beans are watered");
        let (kept, wrong) = desk.hook("end", "s", end);
        assert!(kept.contains(&turn) && wrong.is_empty(), "{kept} {wrong}");
        let ended = desk.turn(&turn);
        assert_eq!(ended.end, "Complete", "{}", ended.words);
        assert!(ended.says(NO_WORDS), "{}", ended.words);
        assert_eq!(ended.wrote(), BTreeSet::from([note]));
        let shown = desk.next("s");
        assert!(!shown.contains("NOT Complete"), "{shown}");
    }
}

#[test]
fn a_turn_cut_by_the_next_ask_is_closed_at_that_ask_with_its_notes_and_a_later_end_completes_the_second_only()
 {
    // The same words asked again cut a turn as other words do, and so does the first ask after an opening that asked
    // nothing but in which something was written.
    for (first, second) in [
        ("count the lamps", "mend the gate"),
        ("go on", "go on"),
        ("", "sweep the hall"),
    ] {
        let desk = Desk::new();
        let (_, cut) = desk.start("s", json!({"prompt": first}));
        let notes = ["one", "two"].map(|title| desk.note("s", title));
        let (shown, open) = desk.start("s", json!({"prompt": second}));
        let closed = desk.turn(&cut);
        assert_eq!(closed.end, "Incomplete");
        assert!(closed.says(CUT), "{}", closed.words);
        assert_eq!(closed.wrote(), BTreeSet::from(notes.clone()));
        let line = told(&shown, &cut).unwrap();
        assert!(line.contains("kept NOT Complete"), "{line}");
        assert!(notes.iter().all(|note| line.contains(note)), "{line}");

        shows!(desk.home.turns(&desk.room, 20)["turns"], [
            {"turn": cut, "end": "Incomplete"},
            {"turn": open, "end": "Incomplete"},
        ]);
        desk.answer("s", second, "it is done");
        let ended = desk.turn(&open);
        assert_eq!(ended.end, "Complete");
        assert!(ended.words.contains("it is done") && ended.wrote().is_empty());
        assert_eq!(desk.turn(&cut).words, closed.words);
    }
}

#[test]
fn a_cut_turn_keeps_what_was_said_until_the_cut_from_a_transcript_the_start_may_read() {
    let mut desk = Desk::new();
    // Named at both starts: what stands in it since the first is the turn, though an older one asked the same words.
    let log = desk.log("same words");
    log.asks("go on");
    log.says("an older answer");
    let (_, cut) = desk.start("s", log.named(json!({"prompt": "go on"})));
    log.asks("go on");
    log.says("I looked at the gate");
    log.uses(json!({"file_path": "gate.md"}));
    log.says("its lock is broken");
    let note = desk.note("s", "The lock");
    let (shown, _) = desk.start("s", log.named(json!({"prompt": "go on"})));
    let closed = desk.turn(&cut);
    assert!(
        closed
            .words
            .contains("I looked at the gate\nits lock is broken")
    );
    assert!(closed.says(CUT) && !closed.words.contains("an older answer"));
    assert_eq!(closed.wrote(), BTreeSet::from([note]));
    let line = told(&shown, &cut).unwrap();
    assert!(
        line.contains("I looked at the gate its lock is broken"),
        "{line}"
    );

    // Named at the second start alone, when that one's ask stands in it already. A start shows the beginning of a long
    // text, and how the rest is read.
    let (log, long) = (desk.log("late"), "One more lamp. ".repeat(40));
    let (_, cut) = desk.start("t", json!({"prompt": "count the lamps"}));
    log.asks("count the lamps");
    log.says(&long);
    log.asks("stop");
    log.says("I stop");
    let (shown, _) = desk.start("t", log.named(json!({"prompt": "stop"})));
    let closed = desk.turn(&cut);
    assert!(closed.words.contains(&long) && !closed.words.contains("I stop"));
    let line = told(&shown, &cut).unwrap();
    assert!(
        line.contains("One more lamp.") && line.contains("talk.read.turn"),
        "{line}"
    );

    // The vault is away at the cut: it is told later what was written and said until then, and nothing of what came
    // after, which is in the turn that came after.
    let log = desk.log("away");
    let (_, cut) = desk.start("u", log.named(json!({"prompt": "sweep the hall"})));
    log.asks("sweep the hall");
    log.says("half of it is swept");
    let before = desk.note("u", "Half the hall");
    desk.home.stop();
    let (_, wrong) = desk.hook("start", "u", log.named(json!({"prompt": "meanwhile"})));
    assert!(!wrong.is_empty());
    log.asks("meanwhile");
    log.says("another turn");
    desk.home.open();
    let after = desk.note("u", "The stairs");
    let kept = desk.answer("u", "meanwhile", "another turn");
    let own = kept.split_whitespace().nth(2).unwrap();
    assert_eq!(desk.turn(own).wrote(), BTreeSet::from([after]));
    desk.start("u", json!({"prompt": "and now"}));
    let closed = desk.turn(&cut);
    assert!(closed.says(CUT) && closed.words.contains("half of it is swept"));
    assert!(!closed.words.contains("another turn"), "{}", closed.words);
    assert_eq!(closed.wrote(), BTreeSet::from([before]));
}

#[test]
fn an_end_of_a_died_harness_is_kept_not_complete_and_the_next_start_names_its_reason() {
    let desk = Desk::new();
    let log = desk.log("session");
    let refusal = "the provider refused: overloaded";
    for (end, why) in [
        (log.named(json!({"died": refusal})), refusal),
        (json!({"died": 137, "said": "half done"}), "exit code 137"),
    ] {
        let (_, turn) = desk.start("s", log.named(json!({"prompt": "mend the gate"})));
        log.asks("mend the gate");
        log.says("half done");
        let note = desk.note("s", "The hinge");
        let (kept, wrong) = desk.hook("end", "s", with(&end, json!({"asked": "mend the gate"})));
        assert!(
            kept.is_empty() && wrong.contains(HARNESS_DIED),
            "{kept} {wrong}"
        );
        let shown = desk.next("s");
        let line = told(&shown, &turn).unwrap();
        for held in [why, &note, "half done"] {
            assert!(line.contains(held), "{held}: {line}");
        }
        // An end that comes later is a turn of its own.
        desk.answer("s", "mend the gate", "late words");
        let closed = desk.turn(&turn);
        assert_eq!(closed.end, "Incomplete");
        assert!(closed.says(&format!("{DIED}{why}")), "{}", closed.words);
        assert_eq!(closed.words.matches("half done").count(), 1);
        assert!(!closed.words.contains("late words"));
        assert_eq!(closed.wrote(), BTreeSet::from([note]));
    }
}

#[test]
fn a_cut_in_one_session_closes_nothing_of_another_session_of_the_same_key() {
    let desk = Desk::new();
    let (_, beside) = desk.start("t", json!({"prompt": "sweep the hall"}));
    let hall = desk.note("t", "The hall");
    let (_, cut) = desk.start("s", json!({"prompt": "count the lamps"}));
    let (lamps, stairs) = (desk.note("s", "The lamps"), desk.note("t", "The stairs"));
    let (shown, _) = desk.start("s", json!({"prompt": "mend the gate"}));
    assert_eq!(desk.turn(&cut).wrote(), BTreeSet::from([lamps]));
    let open = desk.turn(&beside);
    assert!(open.end == "Incomplete" && !open.says(CUT) && told(&shown, &beside).is_none());
    desk.answer("t", "sweep the hall", "swept");
    let ended = desk.turn(&beside);
    assert_eq!(ended.end, "Complete");
    assert_eq!(ended.wrote(), BTreeSet::from([hall, stairs]));
}

#[test]
fn the_three_fixed_lines_differ_and_not_in_the_vault_is_said_only_where_nothing_is_kept() {
    let desk = Desk::new();
    let fixed = [NO_WORDS, CUT, DIED, UNREAD];
    let mut hows = BTreeSet::new();
    for (end, line) in [
        (json!({"no_words": true}), NO_WORDS),
        (Value::Null, CUT),
        (json!({"died": "it was stopped"}), DIED),
        (json!({"unread": "it was stopped"}), UNREAD),
    ] {
        for writes in [false, true] {
            let (_, turn) = desk.start("s", json!({"prompt": "count the lamps"}));
            let note = writes.then(|| desk.note("s", "The lamps"));
            if end.is_object() {
                desk.hook("end", "s", end.clone());
            }
            let shown = desk.next("s");
            let words = desk.turn(&turn).words;
            assert_eq!(
                fixed.map(|other| words.contains(other)),
                fixed.map(|other| other == line)
            );
            let said = told(&shown, &turn);
            assert_eq!(said.is_none(), line == NO_WORDS, "{shown}");
            let Some(said) = said else { continue };
            assert_eq!(said.contains(NOWHERE), note.is_none(), "{said}");
            assert!(note.is_none_or(|note| said.contains(&note)), "{said}");
            let how = said.split_once("NOT Complete: ").unwrap().1;
            hows.insert(how.split_once(';').unwrap().0.to_owned());
        }
    }
    assert_eq!(hows.len(), 3, "{hows:?}");

    // An opening that asked nothing, and in which nothing was done, is no turn that was lost.
    let (_, passed) = desk.start("t", json!({}));
    assert!(told(&desk.next("t"), &passed).is_none());
}

#[test]
fn a_private_part_of_such_an_end_is_refused_as_for_any_end() {
    let desk = Desk::new();
    let log = desk.log("session");
    let secret = format!("sk-{}", "Ab37".repeat(12));
    // It stands in the reason, or in what was said until the harness died, the turn ended or the next ask cut it.
    for end in [
        json!({"died": format!("refused {secret}")}),
        log.named(json!({"died": 1})),
        log.named(json!({"no_words": true})),
        Value::Null,
    ] {
        let (_, turn) = desk.start("s", log.named(json!({"prompt": "read the key"})));
        log.asks("read the key");
        log.says(&secret);
        let mut shown = String::new();
        if end.is_object() {
            let (said, wrong) = desk.hook("end", "s", end);
            shown = said + &wrong;
        }
        let next = "what comes next";
        shown += &desk.start("s", log.named(json!({"prompt": next}))).0;
        let closed = desk.turn(&turn);
        assert_eq!(closed.end, "Incomplete");
        assert!(
            closed.says(&format!("{UNREAD}{NOT_KEPT_WHOLE}")),
            "{}",
            closed.words
        );
        let line = told(&shown, &turn).unwrap();
        assert!(
            line.contains(NOT_KEPT_WHOLE) && line.contains(NOWHERE),
            "{line}"
        );
        shown += &desk.home.turns(&desk.room, 20).to_string();
        assert!(!shown.contains(&secret), "{shown}");
        desk.answer("s", next, "done");
    }
}
