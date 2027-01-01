//! A work turn that a harness runs in several processes of one session is ONE turn of its room: a start that says that its
//! session goes on takes up the turn the session has open, and the last end completes it with what all of them did. A turn
//! that a dead session left open is closed by the end of that session, which a start names; and nothing here closes the
//! turn of a fork that is at work. A harness that fires no start hook when it resumes has its server told the session
//! instead, which takes that turn only where nobody else can be in it. The harness is a stand-in: a program that runs its
//! hook and its server, or its server alone, and is gone.
use host_mcp::START_FIELD;
use host_node::hook::{
    CUT, DIED, ENDED_WITHOUT_END_MARK, HARNESS_DIED, NOT_KEPT_WHOLE, OPEN_TURNS, REPLY_VIEW_VAR,
    ROOM_VAR, WROTE, utc_text,
};
use proofs_host::program::{Home, Seat, fed, note, said, script, text, with, world};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// One process of a harness: the hook line it is given, then the seat's server for the calls. Neither is told the other's
/// session, and both are children of this process alone. One that resumes (`RESUMES`) runs no hook, and its server's
/// command line names the session.
const PROCESS: &str = r#"#!/bin/sh
[ -n "$RESUMES" ] || "$@" || exit
"$1" "$2" "$3" mcp --reply-budget 0 --place "$PLACE" $RESUMES < "$CALLS"
"#;

/// By which a process tells that it was reached by ssh, and from where.
const SSH: &str = "SSH_CONNECTION";

/// A room of the seat's, in a place of its own.
struct Room {
    place: Value,
    id: Value,
}

struct Desk {
    home: Home,
    seat: Seat,
    harness: PathBuf,
    main: Room,
}

/// A turn as its room holds it.
struct Kept {
    end: String,
    at: u64,
    words: String,
    exchange: Value,
}

impl Kept {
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
    fn row(&self, speaker: &str, words: &str) {
        let row =
            json!({"type": speaker, "message": {"content": [{"type": "text", "text": words}]}});
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0);
        writeln!(file.unwrap(), "{row}").unwrap();
    }
}

impl Desk {
    fn new() -> Desk {
        // Its starts are asked for full ids, which are held against the turns' own.
        let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
        home.never_ask();
        let seat = home.seat("seat");
        home.member(&seat);
        let main = Room {
            place: home.place.clone(),
            id: home.room(&[&seat]),
        };
        let harness = script(home.machine.folder(), "harness", PROCESS);
        Desk {
            home,
            seat,
            harness,
            main,
        }
    }

    /// Another room of the seat's.
    fn beside(&self) -> Room {
        let place = world();
        let id = self.home.owner_at(&place, "scope.make_room", Value::Null);
        let room = Room { place, id };
        self.joins(&self.seat, &room);
        room
    }

    fn joins(&self, seat: &Seat, at: &Room) {
        let join = json!({"room": at.id, "who": seat.id, "history": "Full", "role": null});
        self.home.member_at(seat, &at.place);
        self.home.owner_at(&at.place, "scope.add_to_room", join);
    }

    /// A hook of a harness that lives, the test itself: what it prints and what it complains of.
    fn hook(&self, at: &Room, args: &[&str], event: &Value) -> (String, String) {
        let mut hook = self.home.hook_at(&self.seat, &at.place, &at.id, args);
        let ended = fed(&mut hook, event.to_string().as_bytes());
        assert!(ended.status.success(), "{ended:?}");
        let [said, wrong] =
            [ended.stdout, ended.stderr].map(|bytes| String::from_utf8(bytes).unwrap());
        (said, wrong)
    }

    /// A start that goes well: what it shows.
    fn start(&self, at: &Room, session: &str, flags: &[&str], event: &Value) -> String {
        let args = [&["start", "--session", session][..], flags].concat();
        let (shown, wrong) = self.hook(at, &args, event);
        assert_eq!(wrong, "");
        shown
    }

    /// The end of an ask in the main room.
    fn end(&self, session: &str, asked: &str, said: &str) {
        let stop = json!({"hook_event_name": "Stop", "asked": asked, "said": said});
        let (_, wrong) = self.hook(&self.main, &["end", "--session", session], &stop);
        assert_eq!(wrong, "");
    }

    /// One process of a harness, not yet run: the hook line of a start, and a server that is told the room.
    fn process(&self, at: &Room, session: &str, flags: &[&str]) -> Command {
        let args = [&["start", "--session", session][..], flags].concat();
        let hook = self.home.hook_at(&self.seat, &at.place, &at.id, &args);
        let mut process = Command::new("/bin/sh");
        process.arg(&self.harness);
        process.arg(hook.get_program()).args(hook.get_args());
        process.env_clear();
        process.envs(
            hook.get_envs()
                .filter_map(|(name, value)| Some((name, value?))),
        );
        #[cfg(target_os = "macos")]
        crate::mac_session::identify(&mut process, self.home.machine.folder());
        process.env("PLACE", at.place.to_string());
        process.env(ROOM_VAR, text(&at.id));
        process
    }

    /// The same of a harness that resumes a session and fires no start hook.
    fn resumed(&self, session: &str) -> Command {
        let mut process = self.process(&self.main, session, &[]);
        process.env("RESUMES", format!("--goes-on {session}"));
        process
    }

    /// Runs a process to its end, with one note through its server: the note, as a turn names it, and the start that the
    /// server's answer carries.
    fn runs(&self, process: &mut Command, asked: &str) -> (String, Option<String>) {
        let words = with(
            &note("observation", asked, "It is so", &[]),
            json!({"source": "Observed"}),
        );
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "notes_create", "arguments": {"args": words}}});
        let calls = self.home.file("calls");
        fs::write(&calls, format!("{call}\n")).unwrap();
        let asked = json!({"prompt": asked}).to_string();
        let told = said(fed(process.env("CALLS", calls), asked.as_bytes()));
        let answer: Value = serde_json::from_str(told.lines().last().unwrap()).unwrap();
        let answer = &answer["result"]["structuredContent"];
        let start = answer[START_FIELD].as_str().map(str::to_owned);
        let made = text(&answer["output"]["note"]);
        (format!("observation {made}"), start)
    }

    /// A whole process of a harness, gone when this returns: its note.
    fn works(&self, at: &Room, session: &str, flags: &[&str], asked: &str) -> String {
        let (note, start) = self.runs(&mut self.process(at, session, flags), asked);
        assert_eq!(start, None);
        note
    }

    /// The end of the last process of the session `s`, which leaves ONE turn in the main room, complete, with every note
    /// of its processes; it says of none that it died.
    fn ends_as_one(&self, turn: &str, notes: Vec<String>) {
        assert_eq!(self.open("s"), turn);
        assert_eq!(self.turn(&self.main, turn).end, "Incomplete");
        self.end("s", "and paint it", "the gate is mended and painted");
        assert_eq!(self.turns(&self.main), [turn]);
        let kept = self.turn(&self.main, turn);
        assert_eq!(kept.end, "Complete", "{}", kept.words);
        assert!(kept.words.contains("the gate is mended and painted"));
        assert_eq!(kept.wrote(), BTreeSet::from_iter(notes));
        for broken in [DIED, ENDED_WITHOUT_END_MARK, CUT] {
            assert!(!kept.words.contains(broken), "{}", kept.words);
        }
        assert!(!self.mark("s").exists());
    }

    /// The file that says which turn a session has open.
    fn mark(&self, session: &str) -> PathBuf {
        let name: String = session.bytes().map(|byte| format!("{byte:02x}")).collect();
        self.seat.folder.join(OPEN_TURNS).join(name)
    }

    /// The turn a session has open.
    fn open(&self, session: &str) -> String {
        let mark = fs::read_to_string(self.mark(session)).unwrap();
        let turn = mark.lines().find_map(|line| line.strip_prefix("turn "));
        turn.unwrap().to_owned()
    }

    /// The turns of a room, the oldest first.
    fn turns(&self, at: &Room) -> Vec<String> {
        let read = json!({"room": at.id, "after": null, "rows": 20});
        let read = self.home.owner_at(&at.place, "talk.read.room", read);
        let turns = read["turns"].as_array().unwrap().iter();
        turns.map(|turn| text(&turn["turn"]).to_owned()).collect()
    }

    fn turn(&self, at: &Room, turn: &str) -> Kept {
        let read = json!({"room": at.id, "turn": turn});
        let mut read = self.home.owner_at(&at.place, "talk.read.turn", read);
        let turn = &read["turn"];
        let messages = turn["messages"].as_array().unwrap().iter();
        let words: Vec<_> = messages.map(|message| text(&message["text"])).collect();
        Kept {
            end: text(&turn["end"]).to_owned(),
            at: turn["row"]["at"].as_u64().unwrap(),
            words: words.join("\n"),
            exchange: read["exchange"].take(),
        }
    }

    /// The line by which a start names the turn that another session has open.
    fn named(&self, at: &Room, session: &str, asked: &str) -> String {
        let since = utc_text(self.turn(at, &self.open(session)).at / 1_000);
        let room = text(&at.id);
        format!(
            "- another session of yours ({session}) has its turn open in room {room} since {since}, asked: {asked}"
        )
    }
}

/// The lines of a start that name an open turn of another session.
fn elsewhere(shown: &str) -> Vec<&str> {
    let lines = shown.lines();
    lines
        .filter(|line| line.contains("another session of yours"))
        .collect()
}

#[test]
fn three_processes_of_one_session_that_goes_on_keep_one_room_turn_complete_at_the_last_end() {
    let desk = Desk::new();
    let first = desk.works(&desk.main, "s", &[], "mend the gate");
    let turn = desk.open("s");
    let second = desk.works(&desk.main, "s", &["--goes-on"], "go on");
    let third = desk.works(&desk.main, "s", &["--goes-on"], "and paint it");
    desk.ends_as_one(&turn, vec![first, second, third]);
}

#[test]
fn a_resumed_process_with_no_start_hook_is_continued_by_the_doors_own_start_when_told_its_session()
{
    // On the vault's own machine, and from another one, whose every process is reached by an ssh of its own.
    for client in [None, Some("10.0.0.7")] {
        let desk = Desk::new();
        let mut port = 4_000;
        let mut runs = |mut process: Command, asked: &str| {
            port += 1;
            if let Some(client) = client {
                process.env(SSH, format!("{client} {port} 10.0.0.1 22"));
            }
            let (note, start) = desk.runs(&mut process, asked);
            assert_eq!(start, None);
            note
        };
        let first = runs(desk.process(&desk.main, "s", &[]), "mend the gate");
        let turn = desk.open("s");
        #[cfg(target_os = "macos")]
        {
            crate::mac_session::expired(&desk.seat, "s");
        }
        let second = runs(desk.resumed("s"), "go on");
        #[cfg(target_os = "macos")]
        {
            crate::mac_session::expired(&desk.seat, "s");
        }
        let third = runs(desk.resumed("s"), "and paint it");
        desk.ends_as_one(&turn, vec![first, second, third]);
    }
}

#[test]
fn a_server_told_a_session_it_may_not_go_on_with_gives_its_own_start_and_says_why_in_one_line() {
    const MACHINE: &str = "ONEIRON_MACHINE_ID_PATH";
    let mut desk = Desk::new();
    let beside = desk.beside();
    let told = |desk: &Desk, session: &str, at: Option<(&str, &str)>, why: &str| {
        let (_, start) = desk.runs(desk.resumed(session).envs(at), "go on");
        let start = start.expect("a start of its own");
        let lines = start.lines().filter(|line| line.contains("not go on"));
        let lines: Vec<&str> = lines.collect();
        let [line] = lines[..] else { panic!("{start}") };
        assert!(line.contains(&format!("session {session} ")), "{line}");
        assert!(line.contains(why), "{line}");
    };
    told(&desk, "nobody", None, "no open turn");

    desk.works(&beside, "there", &[], "mend the lock");
    told(&desk, "there", None, "in another room");

    let machine = |name: &str| {
        let file = desk.home.file(name);
        fs::write(&file, name).unwrap();
        file.to_str().unwrap().to_owned()
    };
    let (one, other) = (machine("one"), machine("other"));
    let mut process = desk.process(&desk.main, "here", &[]);
    desk.runs(process.env(MACHINE, one), "mend the gate");
    told(&desk, "here", Some((MACHINE, &*other)), "another machine");

    // No server of a far harness took this turn, so nothing but the age of its mark can tell that the harness is gone.
    let mut process = desk.process(&desk.main, "far", &["--query", "mend the gate"]);
    process.env(SSH, "10.0.0.7 4001 10.0.0.1 22");
    said(fed(process.env("CALLS", "/dev/null"), b""));
    let from = |client| Some((SSH, client));
    let away = from("10.0.0.8 4002 10.0.0.1 22");
    told(&desk, "far", away, "another machine");
    let back = from("10.0.0.7 4003 10.0.0.1 22");
    told(&desk, "far", back, "is gone");

    let mut process = desk.process(&desk.main, "lives", &["--query", "mend the gate"]);
    process.env("CALLS", "/dev/stdin").stdin(Stdio::piped());
    let mut lives = process.stdout(Stdio::piped()).spawn().unwrap();
    let mut calls = lives.stdin.take().unwrap();
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    writeln!(calls, "{ping}").unwrap();
    let mut lines = BufReader::new(lives.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("jsonrpc")));
    let turn = desk.open("lives");
    #[cfg(target_os = "macos")]
    crate::mac_session::kept(&desk.seat, "lives");
    told(&desk, "lives", None, "is gone");
    // It ends, and the same words are taken.
    drop(calls);
    lives.wait().unwrap();
    #[cfg(target_os = "macos")]
    crate::mac_session::expired(&desk.seat, "lives");
    let (_, start) = desk.runs(&mut desk.resumed("lives"), "go on");
    assert_eq!((start, desk.open("lives")), (None, turn));

    // Its mark was carried into the key folder of another person of the room: the vault says whose the turn is.
    let peer = desk.home.seat("peer");
    desk.joins(&peer, &desk.main);
    let mark = desk.mark("lives");
    desk.seat = peer;
    fs::create_dir_all(desk.mark("lives").parent().unwrap()).unwrap();
    fs::copy(mark, desk.mark("lives")).unwrap();
    #[cfg(target_os = "macos")]
    crate::mac_session::expired(&desk.seat, "lives");
    told(&desk, "lives", None, "not this person's");
}

#[test]
fn each_spelling_of_the_flag_goes_on_with_the_sessions_open_turn() {
    let desk = Desk::new();
    let begins = |source: &str| json!({"hook_event_name": "SessionStart", "source": source});
    let asks = |goes_on: Value| json!({"prompt": "go on", "goes_on": goes_on});
    for (flags, event, asked, goes_on) in [
        (
            &["--goes-on"][..],
            json!({"prompt": "go on"}),
            "go on",
            true,
        ),
        (&[], asks(json!(true)), "go on", true),
        // It names no ask, so the end of any is the turn's.
        (&[], begins("resume"), "whatever was asked then", true),
        // There is no other.
        (&["--query", "--goes-on"], json!({}), "--goes-on", false),
        (&[], asks(json!("true")), "go on", false),
        (&[], begins("startup"), "the next ask", false),
    ] {
        desk.start(&desk.main, "s", &[], &json!({"prompt": "mend the gate"}));
        let (turn, before) = (desk.open("s"), desk.turns(&desk.main));
        desk.start(&desk.main, "s", flags, &event);
        assert_eq!(desk.open("s") == turn, goes_on, "{flags:?} {event}");
        assert_eq!(desk.turns(&desk.main) == before, goes_on);
        desk.end("s", asked, "the gate is mended");
        let kept = desk.turn(&desk.main, &turn);
        assert_eq!(kept.end == "Complete", goes_on, "{}", kept.words);
        assert_eq!(kept.words.contains(CUT), !goes_on, "{}", kept.words);
    }
}

#[test]
fn a_start_that_goes_on_with_no_open_turn_of_its_session_is_an_ordinary_start() {
    let desk = Desk::new();
    let goes_on = |asked: &str| {
        let event = json!({"prompt": asked});
        desk.start(&desk.main, "s", &["--goes-on"], &event);
        desk.open("s")
    };
    // It has opened none yet.
    let first = goes_on("mend the gate");
    let mark = fs::read_to_string(desk.mark("s")).unwrap();
    desk.end("s", "mend the gate", "it is mended");
    // Its turn has ended.
    let second = goes_on("paint it");
    desk.end("s", "paint it", "it is painted");
    // Its turn has ended, and an end that was killed after its post left the mark.
    fs::write(desk.mark("s"), mark).unwrap();
    let third = goes_on("oil the lock");
    desk.end("s", "oil the lock", "it is oiled");

    let turns = [first, second, third];
    assert_eq!(desk.turns(&desk.main), turns);
    for (turn, words) in turns.iter().zip([
        ["mend the gate", "it is mended"],
        ["paint it", "it is painted"],
        ["oil the lock", "it is oiled"],
    ]) {
        let kept = desk.turn(&desk.main, turn);
        assert_eq!(kept.end, "Complete", "{}", kept.words);
        assert!(words.iter().all(|word| kept.words.contains(word)));
    }
}

#[test]
fn without_the_flag_three_processes_of_one_session_are_as_today() {
    let desk = Desk::new();
    let asks = ["mend the gate", "go on", "and paint it"];
    let notes = asks.map(|asked| desk.works(&desk.main, "s", &[], asked));
    desk.end("s", asks[2], "the gate is mended and painted");
    // Three turns: each start cuts the one before it, and the end completes the last.
    let turns = desk.turns(&desk.main);
    assert_eq!(turns.len(), 3);
    let ends = [
        ("Incomplete", true),
        ("Incomplete", true),
        ("Complete", false),
    ];
    for ((turn, note), end) in turns.iter().zip(notes).zip(ends) {
        let kept = desk.turn(&desk.main, turn);
        assert_eq!((&*kept.end, kept.words.contains(CUT)), end);
        assert_eq!(kept.wrote(), BTreeSet::from([note]));
    }
}

#[test]
fn an_end_after_a_start_that_went_on_keeps_what_was_said_from_the_turns_first_ask() {
    let desk = Desk::new();
    let command = "<command-name>/mend</command-name>";
    let part = |words: &str| json!({"kind": "text", "payload": words});
    // What the first start is told and what the harness writes of it, what each later one asks, whether the starts name
    // the transcript, and what the turn holds as asked.
    for (n, (told, first, later, named, asked)) in [
        (Some("mend it"), "mend it", "go on", true, "mend it"),
        // The same words each time: only the marks tell how many of the rows are this turn's.
        (Some("go on"), "go on", "go on", false, "go on"),
        // Nothing was asked when the turn was opened: it began with the first ask since.
        (None, "mend it", "go on", true, "mend it"),
        // The harness writes the ask in words of its own.
        (Some("/mend"), command, "go on", true, "/mend"),
    ]
    .into_iter()
    .enumerate()
    {
        let session = &*format!("s{n}");
        let log = Log(desk.home.file(&format!("{session}.jsonl")));
        let event = |event: Value| match named {
            true => with(&event, json!({"transcript_path": log.0})),
            false => event,
        };
        log.row("user", first);
        log.row("assistant", "an older answer");
        let opens = match told {
            Some(asked) => json!({"prompt": asked}),
            None => json!({"hook_event_name": "SessionStart", "source": "startup"}),
        };
        desk.start(&desk.main, session, &[], &event(opens));
        let turn = desk.open(session);
        log.row("user", first);
        log.row("assistant", "the hinge is bent");
        // The transcript does not hold the last words yet when the end comes, which gives them itself.
        for words in [Some("a new one is in"), None] {
            let goes_on = json!({"prompt": later, "goes_on": true});
            desk.start(&desk.main, session, &[], &event(goes_on));
            log.row("user", later);
            words
                .into_iter()
                .for_each(|words| log.row("assistant", words));
        }
        let stop = json!({"transcript_path": log.0, "last_assistant_message": "the gate shuts"});
        let (_, wrong) = desk.hook(&desk.main, &["end", "--session", session], &stop);
        assert_eq!(wrong, "");
        let kept = desk.turn(&desk.main, &turn);
        assert_eq!(kept.end, "Complete", "{}", kept.words);
        let said = ["the hinge is bent", "a new one is in", "the gate shuts"].map(part);
        assert_eq!(
            kept.exchange,
            json!([
                {"role": "external", "parts": [part(asked)]},
                {"role": "lead", "parts": said},
            ])
        );
    }
}

/// As the test of this name in `a_cut_turn_keeps_only_its_own_words.rs`, but the refused ask is answered, and leaves a note,
/// before the end of another ask comes. The start that went on named no ask, so the end of any would be the turn's: the
/// cut alone keeps that end out, and with it the refused ask's answer and note.
#[test]
fn after_the_word_a_refused_start_then_other_words_do_not_complete_the_turn() {
    let desk = Desk::new();
    let log = Log(desk.home.file("s.jsonl"));
    let named = |event: Value| with(&event, json!({"transcript_path": log.0}));
    let asks = |asked: &str| named(json!({"prompt": asked}));
    desk.start(&desk.main, "s", &[], &asks("mend the gate"));
    let turn = desk.open("s");
    log.row("user", "mend the gate");
    let resumes = json!({"hook_event_name": "SessionStart", "source": "resume"});
    desk.start(&desk.main, "s", &[], &named(resumes));
    assert_eq!(desk.open("s"), turn);
    log.row("assistant", "a new hinge is in");

    let private = format!("rotate the warehouse key sk-{}", "Jk83".repeat(12));
    let (_, wrong) = desk.hook(&desk.main, &["start", "--session", "s"], &asks(&private));
    assert!(wrong.contains(NOT_KEPT_WHOLE), "{wrong}");
    let cut = desk.turn(&desk.main, &turn).words;
    assert!(
        cut.contains(CUT) && cut.contains("a new hinge is in"),
        "{cut}"
    );
    assert!(!cut.contains("warehouse"), "{cut}");
    let stands = |after: &str| {
        let kept = desk.turn(&desk.main, &turn);
        assert_eq!((&*kept.end, &kept.words), ("Incomplete", &cut), "{after}");
    };

    log.row("user", &private);
    log.row("assistant", "the warehouse key is rotated");
    desk.home.note_by(
        &desk.seat,
        "observation",
        "The key is rotated",
        "It is so",
        &[],
    );
    desk.end("s", "and paint it", "the gate is painted");
    stands("the end of another ask");
    // It names the log, which holds the refused ask and its answer by now.
    desk.start(&desk.main, "s", &[], &asks("oil the lock"));
    stands("the next start");
}

#[test]
fn a_start_names_the_session_of_another_open_turn_and_its_died_end_closes_that_turn_alone() {
    let desk = Desk::new();
    let beside = desk.beside();
    // Whoever ends the dead session is told that session's room, or knows no other than its own.
    for told in [&beside, &desk.main] {
        let note = desk.works(&beside, "lost", &[], "mend the lock");
        let left = desk.open("lost");
        #[cfg(target_os = "macos")]
        crate::mac_session::kept(&desk.seat, "lost");
        let shown = desk.start(&desk.main, "new", &[], &json!({"prompt": "what is open?"}));
        assert_eq!(
            elsewhere(&shown),
            [desk.named(&beside, "lost", "mend the lock")]
        );
        let (own, before) = (desk.open("new"), desk.turns(&desk.main));

        let died = json!({"died": "the box was killed"});
        let (kept, wrong) = desk.hook(told, &["end", "--session", "lost"], &died);
        assert!(kept.is_empty() && wrong.contains(HARNESS_DIED), "{wrong}");
        let closed = desk.turn(&beside, &left);
        assert_eq!(closed.end, "Incomplete");
        assert!(closed.words.contains(&format!("{DIED}the box was killed")));
        assert_eq!(closed.wrote(), BTreeSet::from([note]));
        assert!(!desk.mark("lost").exists());

        assert_eq!(desk.turns(&desk.main), before);
        assert_eq!(desk.open("new"), own);
        assert_eq!(desk.turn(&desk.main, &own).end, "Incomplete");
        desk.end("new", "what is open?", "nothing any more");
        assert_eq!(desk.turn(&desk.main, &own).end, "Complete");
        let shown = desk.start(&desk.main, "new", &[], &json!({"prompt": "and now?"}));
        assert_eq!(elsewhere(&shown), [""; 0]);
        desk.end("new", "and now?", "nothing");
    }
}

#[test]
fn a_forks_open_turn_is_closed_by_none_of_these_starts_and_ends() {
    let desk = Desk::new();
    let beside = desk.beside();
    desk.start(&beside, "fork", &[], &json!({"prompt": "trim the lamp"}));
    let fork = desk.open("fork");
    #[cfg(target_os = "macos")]
    crate::mac_session::kept(&desk.seat, "fork");
    let opened = desk.turn(&beside, &fork).words;
    let stands = |after: &str| {
        let turn = desk.turn(&beside, &fork);
        assert_eq!(
            (&*turn.end, &turn.words),
            ("Incomplete", &opened),
            "{after}"
        );
        assert_eq!(desk.open("fork"), fork, "{after}");
    };
    for flags in [&["--goes-on"][..], &[]] {
        desk.works(&desk.main, "s", &[], "mend the gate");
        stands("the first start of another session");
        for asked in ["go on", "and paint it"] {
            desk.works(&desk.main, "s", flags, asked);
            stands("a start of its next process");
        }
        desk.end("s", "and paint it", "it is painted");
        stands("its end");
    }
    // A session that died in the fork's own room.
    desk.works(&beside, "lost", &[], "mend the lock");
    let lost = desk.open("lost");
    #[cfg(target_os = "macos")]
    crate::mac_session::kept(&desk.seat, "lost");
    let shown = desk.start(&desk.main, "new", &[], &json!({"prompt": "what is open?"}));
    stands("the start that names both");
    let named = [("fork", "trim the lamp"), ("lost", "mend the lock")];
    let named = named.map(|(session, asked)| desk.named(&beside, session, asked));
    assert_eq!(elsewhere(&shown), named);
    let died = json!({"died": 137});
    desk.hook(&desk.main, &["end", "--session", "lost"], &died);
    stands("the end of the dead one");
    desk.end("new", "what is open?", "the fork's alone");
    stands("the end of the start that named both");
    assert_eq!(desk.turns(&beside), [&*fork, &*lost]);

    let stop = json!({"asked": "trim the lamp", "said": "it burns"});
    desk.hook(&beside, &["end", "--session", "fork"], &stop);
    assert_eq!(desk.turn(&beside, &fork).end, "Complete");
}
