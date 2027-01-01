//! Observe real hook events through transcript files, CLI output and stored turns.
use core_gate::CallAnswer;
use host_node::door::DOOR_VAR;
use host_node::hook::{CUT, OPEN_TURNS, REPLY_VIEW_VAR, SESSION_VAR, WROTE};
use proofs_host::program::{Home, Seat, fed, note, said, text, with, world};
use proofs_host::sessions::Room;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) struct Desk {
    pub(crate) home: Home,
    pub(crate) seat: Seat,
    pub(crate) room: Value,
}

pub(crate) struct Kept {
    pub(crate) at: u64,
    pub(crate) end: String,
    pub(crate) words: String,
}

#[track_caller]
pub(crate) fn words(text: &str, expected: &[&str], forbidden: &[&str]) {
    for &word in expected {
        assert!(text.contains(word), "missing {word}: {text}");
    }
    for &word in forbidden {
        assert!(!text.contains(word), "found {word}: {text}");
    }
}

impl Kept {
    pub(crate) fn from_turn(turn: &Value) -> Self {
        let messages = turn["messages"].as_array().unwrap().iter();
        let words: Vec<_> = messages.map(|message| text(&message["text"])).collect();
        Kept {
            at: turn["row"]["at"].as_u64().unwrap(),
            end: text(&turn["end"]).to_owned(),
            words: words.join("\n"),
        }
    }

    pub(crate) fn complete(&self, expected: &[&str], forbidden: &[&str]) {
        assert_eq!(self.end, "Complete", "{}", self.words);
        words(&self.words, expected, forbidden);
    }

    pub(crate) fn incomplete(&self, expected: &[&str], forbidden: &[&str]) {
        assert_eq!(self.end, "Incomplete", "{}", self.words);
        words(&self.words, expected, forbidden);
    }

    pub(crate) fn cut(&self, expected: &[&str], forbidden: &[&str]) {
        self.incomplete(expected, forbidden);
        assert!(self.says(CUT), "{}", self.words);
    }

    pub(crate) fn notes(&self, notes: &[&str]) {
        let expected: BTreeSet<_> = notes.iter().map(|s| s.to_string()).collect();
        assert_eq!(self.wrote(), expected, "{}", self.words);
    }

    pub(crate) fn says(&self, line: &str) -> bool {
        self.words.lines().any(|said| said == line)
    }

    pub(crate) fn wrote(&self) -> BTreeSet<String> {
        let lines = self
            .words
            .lines()
            .filter_map(|line| line.strip_prefix(WROTE));
        let mut entries = BTreeSet::new();
        for (index, line) in lines.enumerate() {
            assert_eq!(index, 0, "multiple note lists: {}", self.words);
            for note in line.split(", ") {
                assert!(entries.insert(note.to_owned()), "duplicate note: {line}");
            }
        }
        entries
    }
}

pub(crate) struct Log(pub(crate) PathBuf);

impl Log {
    pub(crate) fn row(&self, speaker: &str, content: Value) {
        let row = json!({"type": speaker, "message": {"content": content}});
        self.append(row);
    }

    pub(crate) fn row_at(&self, speaker: &str, timestamp: &str, content: Value) {
        let row = json!({"type": speaker, "timestamp": timestamp, "message": {"content": content}});
        self.append(row);
    }

    fn append(&self, row: Value) {
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0);
        writeln!(file.unwrap(), "{row}").unwrap();
    }

    pub(crate) fn asks(&self, words: &str) {
        self.row("user", json!(words));
    }

    pub(crate) fn asks_at(&self, timestamp: &str, words: &str) {
        self.row_at("user", timestamp, json!(words));
    }

    pub(crate) fn says(&self, words: &str) {
        self.row("assistant", json!([{"type": "text", "text": words}]));
    }

    pub(crate) fn uses(&self, input: Value) {
        let call = json!({"type": "tool_use", "id": "one", "name": "Read", "input": input});
        self.row("assistant", json!([call]));
    }

    pub(crate) fn named(&self, event: Value) -> Value {
        with(&event, json!({"transcript_path": self.0}))
    }
}

pub(crate) fn mark_path(seat: &Seat, session: &str) -> PathBuf {
    seat.folder
        .join(OPEN_TURNS)
        .join(core_pack_api::base::hex::encode(session.as_bytes()))
}

pub(crate) fn open_turn(seat: &Seat, session: &str) -> String {
    let mark = fs::read_to_string(mark_path(seat, session)).unwrap();
    mark.lines()
        .find_map(|line| line.strip_prefix("turn "))
        .unwrap()
        .to_owned()
}

pub(crate) fn write_note(
    home: &Home,
    seat: &Seat,
    place: &Value,
    session: &str,
    note: Value,
) -> String {
    let words = with(&note, json!({"source":"Observed"})).to_string();
    let mut call = home.program();
    call.env(DOOR_VAR, &home.seats)
        .env(SESSION_VAR, session)
        .arg("--as")
        .arg(&seat.folder)
        .args(["call", "notes.create", &words, "--place"])
        .arg(place.to_string());
    let made: Value = serde_json::from_str(&said(call.output().unwrap())).unwrap();
    text(&made["output"]["note"]).to_owned()
}

impl Desk {
    pub(crate) fn new() -> Desk {
        // Compare the full IDs printed at start to the IDs returned by talk.read.turn.
        Self::in_home(Home::with_env(
            &["notes", "talk"],
            &[(REPLY_VIEW_VAR, "whole")],
        ))
    }

    pub(crate) fn for_work() -> Self {
        Self::in_home(Home::with(&["notes", "talk", "tasks"]))
    }

    pub(crate) fn main_room(&self) -> Room {
        Room {
            place: self.home.place.clone(),
            id: self.room.clone(),
        }
    }

    pub(crate) fn beside(&self) -> Room {
        let place = world();
        self.home.member_at(&self.seat, &place);
        self.home.room_at(&place, &[&self.seat])
    }

    pub(crate) fn age_mark(&self, session: &str, opened: u64, heartbeat: u64) {
        let path = self.mark_path(session);
        let now = SystemTime::now();
        let began = now - Duration::from_secs(opened);
        let mark = self.mark(session);
        let mut lines: Vec<_> = mark.lines().map(String::from).collect();
        lines[1] = began
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .to_string();
        fs::write(&path, format!("{}\n", lines.join("\n"))).unwrap();
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(now - Duration::from_secs(heartbeat))
            .unwrap();
    }

    pub(crate) fn run_at(
        &self,
        room: &Room,
        port: Option<u16>,
        args: &[&str],
        event: &str,
    ) -> (String, String) {
        let mut hook = self.home.hook_at(&self.seat, &room.place, &room.id, args);
        if let Some(port) = port {
            hook.env("SSH_CONNECTION", ssh(port));
        }
        run_hook(&mut hook, event)
    }

    pub(crate) fn in_home(home: Home) -> Self {
        home.never_ask();
        let seat = home.seat("seat");
        home.member(&seat);
        let room = home.room(&[&seat]);
        Desk { home, seat, room }
    }

    pub(crate) fn log(&self, name: &str) -> Log {
        Log(self.home.file(&format!("{name}.jsonl")))
    }

    pub(crate) fn mark_path(&self, session: &str) -> PathBuf {
        mark_path(&self.seat, session)
    }

    pub(crate) fn mark(&self, session: &str) -> String {
        fs::read_to_string(self.mark_path(session)).unwrap()
    }

    pub(crate) fn hook(&self, name: &str, session: &str, event: Value) -> (String, String) {
        self.hook_with_env(name, session, event, &[])
    }

    pub(crate) fn hook_with_env(
        &self,
        name: &str,
        session: &str,
        event: Value,
        envs: &[(&str, &str)],
    ) -> (String, String) {
        let event = with(&event, json!({"session_id": session})).to_string();
        let mut hook = self.home.hook(&self.seat, &self.room, &[name]);
        hook.envs(envs.iter().copied());
        run_hook(&mut hook, &event)
    }

    pub(crate) fn start(&self, session: &str, event: Value) -> (String, String) {
        let (shown, wrong) = self.hook("start", session, event);
        assert_eq!(wrong, "");
        (shown, open_turn(&self.seat, session))
    }

    pub(crate) fn answer(&self, session: &str, asked: &str, said: &str) -> String {
        let end = json!({"asked": asked, "said": said});
        self.hook("end", session, end).0
    }

    pub(crate) fn next(&self, session: &str) -> String {
        let asked = "what comes next";
        let (shown, _) = self.start(session, json!({"prompt": asked}));
        self.answer(session, asked, "done");
        shown
    }

    pub(crate) fn note(&self, session: &str, title: &str) -> String {
        let words = note("observation", title, "It is so", &[]);
        let id = write_note(&self.home, &self.seat, &self.home.place, session, words);
        format!("observation {id}")
    }

    pub(crate) fn turn(&self, turn: &str) -> Kept {
        let read = json!({"room": self.room, "turn": turn});
        let turn = self.home.owner("talk.read.turn", read)["turn"].take();
        Kept::from_turn(&turn)
    }
}

pub(crate) fn ssh(port: u16) -> String {
    format!("10.0.0.7 {port} 10.0.0.1 22")
}

pub(crate) fn run_hook(hook: &mut std::process::Command, event: &str) -> (String, String) {
    let ended = fed(hook, event.as_bytes());
    assert!(ended.status.success(), "{ended:?}");
    let [said, wrong] = [ended.stdout, ended.stderr].map(|bytes| String::from_utf8(bytes).unwrap());
    (said, wrong)
}

pub(crate) fn told<'s>(shown: &'s str, turn: &str) -> Option<&'s str> {
    shown
        .lines()
        .find(|line| line.starts_with("- your turn ") && line.contains(turn))
}

pub(crate) fn elsewhere(shown: &str) -> Vec<&str> {
    shown
        .lines()
        .filter(|line| line.contains("another session of yours"))
        .collect()
}

#[track_caller]
pub(crate) fn refused_with(answer: CallAnswer, word: &str) {
    assert_eq!(proofs_host::refused(answer).word.as_str(), word);
}

pub(crate) fn give_in_vault(home: &Home, seat: &Seat, powers: &[&str]) {
    let grant = json!({
        "holder": seat.holder(), "role": null, "powers": powers, "reach": "Vault",
        "kind": "Ordinary", "line_maxima": {}, "widens": null,
    });
    home.owner("grant.give", grant);
}
