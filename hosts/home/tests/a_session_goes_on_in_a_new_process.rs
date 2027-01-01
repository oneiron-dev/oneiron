use crate::kept::{Desk, Kept, Log, open_turn};
use host_mcp::START_FIELD;
use host_node::hook::{
    CUT, DIED, ENDED_WITHOUT_END_MARK, HARNESS_DIED, NOT_KEPT_WHOLE, ROOM_VAR, utc_text,
};
use proofs_host::program::{fed, note, said, script, text, with};
use proofs_host::sessions::Room;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

// Each process owns its hook and MCP server. A resume starts the server alone.
const PROCESS: &str = r#"#!/bin/sh
[ -n "$RESUMES" ] || "$@" || exit
"$1" "$2" "$3" mcp --reply-budget 0 --place "$PLACE" $RESUMES < "$CALLS"
"#;

const SSH: &str = "SSH_CONNECTION";

impl Log {
    fn line(&self, speaker: &str, words: &str) {
        self.row(speaker, json!([{"type":"text","text":words}]));
    }
}

struct Harness {
    desk: Desk,
    main: Room,
    script: PathBuf,
}

impl Harness {
    fn new() -> Self {
        let desk = Desk::new();
        let main = desk.main_room();
        let script = script(desk.home.machine.folder(), "harness", PROCESS);
        Self { desk, main, script }
    }

    fn hook(&self, at: &Room, args: &[&str], event: &Value) -> (String, String) {
        self.desk.run_at(at, None, args, &event.to_string())
    }

    fn start(&self, at: &Room, s: &str, flags: &[&str], event: &Value) -> String {
        let args = [&["start", "--session", s][..], flags].concat();
        let (shown, err) = self.hook(at, &args, event);
        assert_eq!(err, "");
        shown
    }

    fn end(&self, s: &str, asked: &str, said: &str) {
        let event = json!({"hook_event_name":"Stop","asked":asked,"said":said});
        let (_, err) = self.hook(&self.main, &["end", "--session", s], &event);
        assert_eq!(err, "");
    }

    fn process(&self, at: &Room, s: &str, flags: &[&str]) -> Command {
        let args = [&["start", "--session", s][..], flags].concat();
        let hook = self
            .desk
            .home
            .hook_at(&self.desk.seat, &at.place, &at.id, &args);
        let mut child = Command::new("/bin/sh");
        child
            .arg(&self.script)
            .arg(hook.get_program())
            .args(hook.get_args());
        child.env_clear().envs(
            hook.get_envs()
                .filter_map(|(name, value)| Some((name, value?))),
        );
        #[cfg(target_os = "macos")]
        crate::mac_session::identify(&mut child, self.desk.home.machine.folder());
        child
            .env("PLACE", at.place.to_string())
            .env(ROOM_VAR, text(&at.id));
        child
    }

    fn resumed(&self, s: &str) -> Command {
        let mut child = self.process(&self.main, s, &[]);
        child.env("RESUMES", format!("--goes-on {s}"));
        child
    }

    fn runs(&self, child: &mut Command, asked: &str) -> (String, Option<String>) {
        let words = with(
            &note("observation", asked, "It is so", &[]),
            json!({"source":"Observed"}),
        );
        let call = json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"notes_create","arguments":{"args":words}}
        });
        let calls = self.desk.home.file("calls");
        fs::write(&calls, format!("{call}\n")).unwrap();
        let prompt = json!({"prompt":asked}).to_string();
        let told = said(fed(child.env("CALLS", calls), prompt.as_bytes()));
        let reply: Value = serde_json::from_str(told.lines().last().unwrap()).unwrap();
        let answer = &reply["result"]["structuredContent"];
        let made = text(&answer["output"]["note"]);
        (
            format!("observation {made}"),
            answer[START_FIELD].as_str().map(str::to_owned),
        )
    }

    fn works(&self, at: &Room, s: &str, flags: &[&str], asked: &str) -> String {
        let (note, start) = self.runs(&mut self.process(at, s, flags), asked);
        assert_eq!(start, None);
        note
    }

    fn open(&self, s: &str) -> String {
        open_turn(&self.desk.seat, s)
    }

    fn turns(&self, at: &Room) -> Vec<String> {
        let args = json!({"room":at.id,"after":null,"rows":20});
        let page = self.desk.home.owner_at(&at.place, "talk.read.room", args);
        page["turns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| text(&t["turn"]).to_owned())
            .collect()
    }

    fn read(&self, at: &Room, turn: &str) -> Value {
        let args = json!({"room":at.id,"turn":turn});
        self.desk.home.owner_at(&at.place, "talk.read.turn", args)
    }

    fn named(&self, at: &Room, s: &str, asked: &str) -> String {
        let turn = self.read(at, &self.open(s));
        let since = utc_text(turn["turn"]["row"]["at"].as_u64().unwrap() / 1_000);
        let room = text(&at.id);
        format!(
            "- another session of yours ({s}) has its turn open in room {room} since {since}, asked: {asked}"
        )
    }
}

fn elsewhere(shown: &str) -> Vec<&str> {
    shown
        .lines()
        .filter(|line| line.contains("another session of yours"))
        .collect()
}

#[test]
fn a_resumed_process_keeps_one_turn_with_or_without_a_start_hook() {
    for (hook, remote) in [(true, false), (false, false), (false, true)] {
        let h = Harness::new();
        let run = |mut child: Command, port, asked: &str| {
            if remote {
                child.env(SSH, format!("10.0.0.7 {port} 10.0.0.1 22"));
            }
            let (note, start) = h.runs(&mut child, asked);
            assert_eq!(start, None);
            note
        };
        let next = || {
            if hook {
                h.process(&h.main, "s", &["--goes-on"])
            } else {
                h.resumed("s")
            }
        };
        let first = run(h.process(&h.main, "s", &[]), 4001, "mend the gate");
        let turn = h.open("s");
        #[cfg(target_os = "macos")]
        if !hook {
            crate::mac_session::expired(&h.desk.seat, "s");
        }
        let second = run(next(), 4002, "go on");
        #[cfg(target_os = "macos")]
        if !hook {
            crate::mac_session::expired(&h.desk.seat, "s");
        }
        let third = run(next(), 4003, "and paint it");
        assert_eq!(h.open("s"), turn);
        h.desk.turn(&turn).incomplete(&[], &[]);
        let said = "the gate is mended and painted";
        h.end("s", "and paint it", said);
        assert_eq!(h.turns(&h.main), [&*turn]);
        let kept = h.desk.turn(&turn);
        kept.complete(&[said], &[DIED, ENDED_WITHOUT_END_MARK, CUT]);
        kept.notes(&[&first, &second, &third]);
        assert!(!h.desk.mark_path("s").exists());
    }
}

#[test]
fn a_server_told_a_session_it_may_not_go_on_with_gives_its_own_start_and_says_why_in_one_line() {
    const MACHINE: &str = "ONEIRON_MACHINE_ID_PATH";
    let mut h = Harness::new();
    let beside = h.desk.beside();
    let told = |h: &Harness, session: &str, at: Option<(&str, &str)>, why: &str| {
        let (_, start) = h.runs(h.resumed(session).envs(at), "go on");
        let start = start.expect("a start of its own");
        let lines = start.lines().filter(|line| line.contains("not go on"));
        let lines: Vec<&str> = lines.collect();
        let [line] = lines[..] else { panic!("{start}") };
        assert!(line.contains(&format!("session {session} ")), "{line}");
        assert!(line.contains(why), "{line}");
    };
    told(&h, "nobody", None, "no open turn");

    h.works(&beside, "there", &[], "mend the lock");
    told(&h, "there", None, "in another room");

    let machine = |name: &str| {
        let file = h.desk.home.file(name);
        fs::write(&file, name).unwrap();
        file.to_str().unwrap().to_owned()
    };
    let (one, other) = (machine("one"), machine("other"));
    let mut process = h.process(&h.main, "here", &[]);
    h.runs(process.env(MACHINE, one), "mend the gate");
    told(&h, "here", Some((MACHINE, &*other)), "another machine");

    let mut process = h.process(&h.main, "far", &["--query", "mend the gate"]);
    process.env(SSH, "10.0.0.7 4001 10.0.0.1 22");
    said(fed(process.env("CALLS", "/dev/null"), b""));
    let from = |client| Some((SSH, client));
    let away = from("10.0.0.8 4002 10.0.0.1 22");
    told(&h, "far", away, "another machine");
    let back = from("10.0.0.7 4003 10.0.0.1 22");
    told(&h, "far", back, "is gone");

    let mut process = h.process(&h.main, "lives", &["--query", "mend the gate"]);
    process.env("CALLS", "/dev/stdin").stdin(Stdio::piped());
    let mut lives = process.stdout(Stdio::piped()).spawn().unwrap();
    let mut calls = lives.stdin.take().unwrap();
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    writeln!(calls, "{ping}").unwrap();
    let mut lines = BufReader::new(lives.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("jsonrpc")));
    let turn = h.open("lives");
    #[cfg(target_os = "macos")]
    crate::mac_session::kept(&h.desk.seat, "lives");
    told(&h, "lives", None, "is gone");

    drop(calls);
    assert!(lives.wait().unwrap().success());
    #[cfg(target_os = "macos")]
    crate::mac_session::expired(&h.desk.seat, "lives");
    let (_, start) = h.runs(&mut h.resumed("lives"), "go on");
    assert_eq!((start, h.open("lives")), (None, turn));

    let peer = h.desk.home.seat("peer");

    h.desk.home.member_at(&peer, &h.main.place);
    let join = json!({"room":h.main.id,"who":peer.id,"history":"Full","role":null});
    h.desk.home.owner("scope.add_to_room", join);
    let mark = h.desk.mark_path("lives");
    h.desk.seat = peer;
    fs::create_dir_all(h.desk.mark_path("lives").parent().unwrap()).unwrap();
    fs::copy(mark, h.desk.mark_path("lives")).unwrap();
    #[cfg(target_os = "macos")]
    crate::mac_session::expired(&h.desk.seat, "lives");
    told(&h, "lives", None, "not this person's");
}

#[test]
fn each_spelling_of_the_flag_goes_on_with_the_sessions_open_turn() {
    let h = Harness::new();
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
        (&[], begins("resume"), "whatever was asked then", true),
        (&["--query", "--goes-on"], json!({}), "--goes-on", false),
        (&[], asks(json!("true")), "go on", false),
        (&[], begins("startup"), "the next ask", false),
    ] {
        h.start(&h.main, "s", &[], &json!({"prompt": "mend the gate"}));
        let (turn, before) = (h.open("s"), h.turns(&h.main));
        h.start(&h.main, "s", flags, &event);
        assert_eq!(h.open("s") == turn, goes_on, "{flags:?} {event}");
        assert_eq!(h.turns(&h.main) == before, goes_on);
        h.end("s", asked, "the gate is mended");
        let kept = h.desk.turn(&turn);
        assert_eq!(kept.end == "Complete", goes_on, "{}", kept.words);
        assert_eq!(kept.words.contains(CUT), !goes_on, "{}", kept.words);
    }
}

#[test]
fn a_start_that_goes_on_with_no_open_turn_of_its_session_is_an_ordinary_start() {
    let h = Harness::new();

    let mut turns = Vec::new();
    let mut first = None;
    for (asked, said) in [
        ("mend the gate", "it is mended"),
        ("paint it", "it is painted"),
        ("oil the lock", "it is oiled"),
    ] {
        // A killed end can leave a stale mark for a turn that already closed.
        if turns.len() == 2 {
            fs::write(h.desk.mark_path("s"), first.take().unwrap()).unwrap();
        }
        h.start(&h.main, "s", &["--goes-on"], &json!({"prompt":asked}));
        let turn = h.open("s");
        if turns.is_empty() {
            first = Some(h.desk.mark("s"));
        }
        h.end("s", asked, said);
        h.desk.turn(&turn).complete(&[asked, said], &[]);
        turns.push(turn);
    }
    assert_eq!(h.turns(&h.main), turns);
}

#[test]
fn without_the_flag_three_processes_of_one_session_are_as_today() {
    let h = Harness::new();
    let asks = ["mend the gate", "go on", "and paint it"];
    let notes = asks.map(|asked| h.works(&h.main, "s", &[], asked));
    h.end("s", asks[2], "the gate is mended and painted");

    let turns = h.turns(&h.main);
    assert_eq!(turns.len(), 3);
    let ends = [
        ("Incomplete", true),
        ("Incomplete", true),
        ("Complete", false),
    ];
    for ((turn, note), end) in turns.iter().zip(notes).zip(ends) {
        let kept = h.desk.turn(turn);
        assert_eq!((&*kept.end, kept.words.contains(CUT)), end);
        kept.notes(&[&note]);
    }
}

#[test]
fn an_end_after_a_start_that_went_on_keeps_what_was_said_from_the_turns_first_ask() {
    let h = Harness::new();
    let command = "<command-name>/mend</command-name>";
    let part = |words: &str| json!({"kind": "text", "payload": words});

    for (n, (told, first, later, named, asked)) in [
        (Some("mend it"), "mend it", "go on", true, "mend it"),
        (Some("go on"), "go on", "go on", false, "go on"),
        (None, "mend it", "go on", true, "mend it"),
        (Some("/mend"), command, "go on", true, "/mend"),
    ]
    .into_iter()
    .enumerate()
    {
        let session = &format!("s{n}");
        let log = h.desk.log(session);
        let event = |event: Value| match named {
            true => log.named(event),
            false => event,
        };
        log.line("user", first);
        log.line("assistant", "an older answer");
        let opens = match told {
            Some(asked) => json!({"prompt": asked}),
            None => json!({"hook_event_name": "SessionStart", "source": "startup"}),
        };
        h.start(&h.main, session, &[], &event(opens));
        let turn = h.open(session);
        log.line("user", first);
        log.line("assistant", "the hinge is bent");

        for words in [Some("a new one is in"), None] {
            let goes_on = json!({"prompt": later, "goes_on": true});
            h.start(&h.main, session, &[], &event(goes_on));
            log.line("user", later);
            if let Some(words) = words {
                log.line("assistant", words);
            }
        }
        let stop = json!({"transcript_path": log.0, "last_assistant_message": "the gate shuts"});
        let (_, wrong) = h.hook(&h.main, &["end", "--session", session], &stop);
        assert_eq!(wrong, "");
        let kept = h.desk.turn(&turn);
        assert_eq!(kept.end, "Complete", "{}", kept.words);
        let said = ["the hinge is bent", "a new one is in", "the gate shuts"].map(part);
        assert_eq!(
            h.read(&h.main, &turn)["exchange"],
            json!([
                {"role": "external", "parts": [part(asked)]},
                {"role": "lead", "parts": said},
            ])
        );
    }
}

#[test]
fn after_the_word_a_refused_start_then_other_words_do_not_complete_the_turn() {
    let h = Harness::new();
    let log = h.desk.log("s");
    let named = |event| log.named(event);
    let asks = |asked: &str| named(json!({"prompt": asked}));
    h.start(&h.main, "s", &[], &asks("mend the gate"));
    let turn = h.open("s");
    log.line("user", "mend the gate");
    let resumes = json!({"hook_event_name": "SessionStart", "source": "resume"});
    h.start(&h.main, "s", &[], &named(resumes));
    assert_eq!(h.open("s"), turn);
    log.line("assistant", "a new hinge is in");

    let private = format!("rotate the warehouse key sk-{}", "Jk83".repeat(12));
    let (_, wrong) = h.hook(&h.main, &["start", "--session", "s"], &asks(&private));
    assert!(wrong.contains(NOT_KEPT_WHOLE), "{wrong}");
    let cut = h.desk.turn(&turn).words;
    assert!(
        cut.contains(CUT) && cut.contains("a new hinge is in"),
        "{cut}"
    );
    assert!(!cut.contains("warehouse"), "{cut}");
    let stands = |after: &str| {
        let kept = h.desk.turn(&turn);
        assert_eq!((&*kept.end, &kept.words), ("Incomplete", &cut), "{after}");
    };

    log.line("user", &private);
    log.line("assistant", "the warehouse key is rotated");
    h.desk.home.note_by(
        &h.desk.seat,
        "observation",
        "The key is rotated",
        "It is so",
        &[],
    );
    h.end("s", "and paint it", "the gate is painted");
    stands("the end of another ask");

    h.start(&h.main, "s", &[], &asks("oil the lock"));
    stands("the next start");
}

#[test]
fn a_start_names_the_session_of_another_open_turn_and_its_died_end_closes_that_turn_alone() {
    let h = Harness::new();
    let beside = h.desk.beside();

    for told in [&beside, &h.main] {
        let note = h.works(&beside, "lost", &[], "mend the lock");
        let left = h.open("lost");
        #[cfg(target_os = "macos")]
        crate::mac_session::kept(&h.desk.seat, "lost");
        let shown = h.start(&h.main, "new", &[], &json!({"prompt": "what is open?"}));
        assert_eq!(
            elsewhere(&shown),
            [h.named(&beside, "lost", "mend the lock")]
        );
        let (own, before) = (h.open("new"), h.turns(&h.main));

        let died = json!({"died": "the box was killed"});
        let (kept, wrong) = h.hook(told, &["end", "--session", "lost"], &died);
        assert!(kept.is_empty() && wrong.contains(HARNESS_DIED), "{wrong}");
        let closed = Kept::from_turn(&h.read(&beside, &left)["turn"]);
        assert_eq!(closed.end, "Incomplete");
        assert!(closed.words.contains(&format!("{DIED}the box was killed")));
        closed.notes(&[&note]);
        assert!(!h.desk.mark_path("lost").exists());

        assert_eq!(h.turns(&h.main), before);
        assert_eq!(h.open("new"), own);
        assert_eq!(h.desk.turn(&own).end, "Incomplete");
        h.end("new", "what is open?", "nothing any more");
        assert_eq!(h.desk.turn(&own).end, "Complete");
        let shown = h.start(&h.main, "new", &[], &json!({"prompt": "and now?"}));
        assert_eq!(elsewhere(&shown), [""; 0]);
        h.end("new", "and now?", "nothing");
    }
}

#[test]
fn a_forks_open_turn_is_closed_by_none_of_these_starts_and_ends() {
    let h = Harness::new();
    let beside = h.desk.beside();
    h.start(&beside, "fork", &[], &json!({"prompt": "trim the lamp"}));
    let fork = h.open("fork");
    #[cfg(target_os = "macos")]
    crate::mac_session::kept(&h.desk.seat, "fork");
    let opened = Kept::from_turn(&h.read(&beside, &fork)["turn"]).words;
    let stands = |after: &str| {
        let turn = Kept::from_turn(&h.read(&beside, &fork)["turn"]);
        assert_eq!(
            (&*turn.end, &turn.words),
            ("Incomplete", &opened),
            "{after}"
        );
        assert_eq!(h.open("fork"), fork, "{after}");
    };
    for flags in [&["--goes-on"][..], &[]] {
        h.works(&h.main, "s", &[], "mend the gate");
        stands("the first start of another session");
        for asked in ["go on", "and paint it"] {
            h.works(&h.main, "s", flags, asked);
            stands("a start of its next process");
        }
        h.end("s", "and paint it", "it is painted");
        stands("its end");
    }

    h.works(&beside, "lost", &[], "mend the lock");
    let lost = h.open("lost");
    #[cfg(target_os = "macos")]
    crate::mac_session::kept(&h.desk.seat, "lost");
    let shown = h.start(&h.main, "new", &[], &json!({"prompt": "what is open?"}));
    stands("the start that names both");
    let named = [("fork", "trim the lamp"), ("lost", "mend the lock")];
    let named = named.map(|(session, asked)| h.named(&beside, session, asked));
    assert_eq!(elsewhere(&shown), named);
    let died = json!({"died": 137});
    h.hook(&h.main, &["end", "--session", "lost"], &died);
    stands("the end of the dead one");
    h.end("new", "what is open?", "the fork's alone");
    stands("the end of the start that named both");
    assert_eq!(h.turns(&beside), [&*fork, &*lost]);

    let stop = json!({"asked": "trim the lamp", "said": "it burns"});
    h.hook(&beside, &["end", "--session", "fork"], &stop);
    assert_eq!(
        Kept::from_turn(&h.read(&beside, &fork)["turn"]).end,
        "Complete"
    );
}
