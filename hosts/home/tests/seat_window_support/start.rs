use host_node::hook::stream::StartReceipt;
use proofs_host::program::{Home, Seat, fed, read, said, text};
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, path::Path, process::Command};

pub const BOARD: [&str; 4] = ["notes", "talk", "tasks", "board"];

pub struct Desk {
    pub home: Home,
    pub seat: Seat,
    pub room: Value,
}

impl Desk {
    pub fn writer(home: Home) -> Self {
        home.never_ask();
        home.plans();
        let seat = home.seat("writer");
        home.member(&seat);
        let room = home.room(&[&seat]);
        Self { home, seat, room }
    }

    pub fn number(&self, key: &str, value: u64) {
        self.home.set(key, json!({"Int": value}));
    }

    pub fn plan(&self, title: &str, words: &str, tags: &[&str]) -> String {
        text(&self.home.note_by(&self.seat, "plan", title, words, tags)["note"]).to_owned()
    }

    pub fn hook(&self, args: &[&str]) -> Command {
        self.home.hook(&self.seat, &self.room, args)
    }

    pub fn end(&self, session: Option<&str>, asked: &str) -> Value {
        let event = json!({"session_id": session, "asked": asked, "said": "done"});
        let out = self.home.hooked(&self.seat, &self.room, &["end"], event);
        let kept = out.strip_prefix("kept turn ").expect("a kept turn");
        receipt(&self.seat.folder, kept.split_whitespace().next().unwrap())
    }

    pub fn turn(&self, start: &mut Command, session: &str, asked: &str) -> (String, Value) {
        let event = json!({"session_id": session, "prompt": asked}).to_string();
        let ran = fed(start, event.as_bytes());
        assert!(ran.stderr.is_empty(), "{ran:?}");
        (said(ran), self.end(Some(session), asked))
    }

    pub fn start(&self, session: &str, asked: &str) -> (String, StartReceipt) {
        let (shown, raw) = self.turn(&mut self.hook(&["start"]), session, asked);
        let receipt: StartReceipt = read(&raw);
        assert_eq!((receipt.bytes, receipt.model_calls), (shown.len(), 0));
        (shown, receipt)
    }

    pub fn opening(&self, receipt: &StartReceipt) -> String {
        let read = json!({"room": self.room, "turn": receipt.turn});
        let turn = self.home.by(&self.seat, "talk.read.turn", read);
        text(&turn["turn"]["messages"][0]["text"]).to_owned()
    }
}

pub fn receipt(folder: &Path, turn: &str) -> Value {
    let file = folder.join("start-receipts").join(format!("{turn}.json"));
    match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap(),
        Err(e) if e.kind() == ErrorKind::NotFound => Value::Null,
        Err(e) => panic!("{}: {e}", file.display()),
    }
}
