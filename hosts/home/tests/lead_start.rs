//! A lead's step opened through the real start hook: all of its state the first time, then only what changed, always
//! what is still true at the moment it is read, within the bytes the Owner allows.
#[path = "../src/native/lead_start.rs"]
mod lead_start;

use lead_start::{Input, Opening, open};
use proofs_host::program::{Home, Seat, program, text};
use serde_json::{Value, json};
use std::path::PathBuf;

struct Desk {
    home: Home,
    lead: Seat,
    room: Value,
    place: String,
    program: PathBuf,
}

impl Desk {
    fn new() -> Desk {
        let home = Home::with(&["notes", "talk", "tasks", "board"]);
        home.never_ask();
        home.plans();
        let lead = home.seat("lead");
        home.member(&lead);
        let room = home.room(&[&lead]);
        Desk {
            place: home.place.to_string(),
            program: program(),
            home,
            lead,
            room,
        }
    }

    fn plan(&self, title: &str, words: &str, tags: &[&str]) -> Value {
        self.home.note_by(&self.lead, "plan", title, words, tags)["note"].take()
    }

    fn edit(&self, note: &Value, words: &str) {
        let edit = json!({"note": note, "text": words});
        self.home.by(&self.lead, "notes.edit", edit);
    }

    fn input(&self) -> Input<'_> {
        Input {
            program: &self.program,
            door: &self.home.seats,
            key: &self.lead.folder,
            person: text(&self.lead.id),
            place: &self.place,
            room: text(&self.room),
            session: "sail",
            wake: "lighthouse",
            model: "paper",
            system: "Use the evidence.",
            steps: "",
            prior: None,
            compact: false,
            window: usize::MAX,
            reserve: 7,
            measure: |system, data| system.len() + data.len(),
        }
    }

    /// One step from its opening to the end of its turn: the opening, how it was framed, and the data it gave.
    fn step(&self, input: &Input<'_>) -> (Opening, Value, String) {
        let opened = open(input).unwrap();
        let receipt = self
            .lead
            .folder
            .join("start-receipts")
            .join(format!("{}.json", opened.turn));
        let receipt: Value = serde_json::from_slice(&std::fs::read(receipt).unwrap()).unwrap();
        let (system, data) = opened.input(input).unwrap();
        assert_eq!(system, input.system);
        assert!(data.contains(&opened.fitted) && data.contains("lighthouse"));
        let end = json!({"session_id": input.session, "asked": input.wake, "said": "finished"});
        let kept = self.home.hooked(&self.lead, &self.room, &["end"], end);
        assert!(
            kept.starts_with(&format!("kept turn {}", opened.turn)),
            "{kept}"
        );
        assert!(opened.input(input).is_err(), "its turn is over");
        (opened, receipt["frame"].clone(), data)
    }
}

#[test]
fn lead_start() {
    let desk = Desk::new();
    let (home, input) = (&desk.home, desk.input());
    let charter = desk.plan("Rules", "Watch the tide each night.", &["charter"]);
    let ledger = desk.plan("carried ledger", "Find the blueprints.", &[]);
    let plan = desk.plan("Today", "Check the moorings.", &[]);
    let ask = home.post(
        &desk.room,
        "Where is the compass?",
        json!([{ "Person": desk.lead.id }]),
    );
    home.owner("talk.turn.post", ask);

    let (first, frame, data) = desk.step(&input);
    assert_eq!(frame, "keyframe");
    for words in [
        "Watch the tide each night.",
        "Check the moorings.",
        "Where is the compass?",
    ] {
        assert_eq!(data.matches(words).count(), 1, "{words}: {data}");
    }
    // A plan newer than the carried ledger: one line names the ledger, with the call that reads it whole.
    let head = format!("- note {}: \"carried ledger\" (", text(&ledger));
    let named = data.lines().find(|line| line.starts_with(&head)).unwrap();
    assert!(named.contains("memory.read_document_at ") && !data.contains("Find the blueprints."));

    // The next step of the session is told what changed, and only named what it was told before.
    desk.edit(&plan, "Replace the moorings.");
    let warm = Input {
        prior: Some(&first),
        ..desk.input()
    };
    let (second, frame, data) = desk.step(&warm);
    assert_eq!(frame, "delta");
    assert!(
        data.contains("Replace the moorings.") && !data.contains("Watch the tide each night."),
        "{data}"
    );
    let compact = Input {
        prior: Some(&second),
        compact: true,
        ..desk.input()
    };
    let (_, frame, data) = desk.step(&compact);
    assert_eq!(frame, "keyframe");
    assert!(data.contains("Watch the tide each night.") && data.contains("Replace the moorings."));

    // Another's key, a window that does not hold it, another model, and a source that changed meanwhile.
    let peer = home.seat("peer");
    assert!(
        open(&Input {
            person: text(&peer.id),
            key: &peer.folder,
            ..desk.input()
        })
        .is_err()
    );
    let opened = open(&input).unwrap();
    let (system, data) = opened.input(&input).unwrap();
    let exact = system.len() + data.len() + input.reserve;
    assert!(
        opened
            .input(&Input {
                window: exact,
                ..desk.input()
            })
            .is_ok()
    );
    assert!(
        opened
            .input(&Input {
                window: exact - 1,
                ..desk.input()
            })
            .is_err()
    );
    assert!(
        opened
            .input(&Input {
                model: "other",
                ..desk.input()
            })
            .is_err()
    );
    desk.edit(&charter, "Save the charts at once.");
    assert!(opened.input(&input).is_err());
}

/// What does not fit the Owner's bytes is named with the read that gives it, never cut into.
#[test]
fn a_part_that_does_not_fit_is_named() {
    let desk = Desk::new();
    let words = "水".repeat(240);
    let plan = desk.plan("Soundings", &words, &[]);
    let set = |bytes: usize| desk.home.set("board.start.bytes", json!({ "Int": bytes }));
    set(400);
    let (_, _, data) = desk.step(&desk.input());
    assert!(!data.contains('水'), "{data}");
    let call = data
        .split_once("memory.read_document_at ")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap();
    let read = desk.home.by(
        &desk.lead,
        "memory.read_document_at",
        serde_json::from_str(call).unwrap(),
    );
    assert_eq!(
        (&read["text"], &read["next_offset"]),
        (&json!(words), &Value::Null)
    );
    assert!(call.contains(text(&plan)));
    set(4000);
    let (_, _, data) = desk.step(&desk.input());
    assert_eq!(data.matches(&words).count(), 1);
}
