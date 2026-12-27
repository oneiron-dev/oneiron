//! What a start shows a seat with a board: its state, then what changed, then what its words recall over the Owner's
//! bar, within his bytes and his time; and what could not be read is said, never left out in silence.
use host_node::hook::stream::{StartReceipt, score_milli};
use host_node::hook::{CARRIED_SHOWN, REPLY_VIEW_VAR};
use proofs_host::between::{Between, unavailable};
use proofs_host::program::{Home, Seat, said, text};
use serde_json::{Value, json};
use std::time::Duration;

/// The seat's starts are asked for full ids, unless a test says otherwise: what one shows is held against the ids the
/// vault and the start's receipt hold.
struct Desk {
    home: Home,
    seat: Seat,
    room: Value,
}

impl Desk {
    fn new() -> Desk {
        let packs = ["notes", "talk", "tasks", "board"];
        let home = Home::with_env(&packs, &[(REPLY_VIEW_VAR, "whole")]);
        home.never_ask();
        home.plans();
        home.set("board.start.rank_ms", json!({"Int": 5000}));
        let seat = home.seat("writer");
        home.member(&seat);
        let room = home.room(&[&seat]);
        Desk { home, seat, room }
    }

    fn set(&self, key: &str, value: u64) {
        self.home.set(key, json!({ "Int": value }));
    }

    fn plan(&self, title: &str, words: &str, tags: &[&str]) -> String {
        text(&self.home.note_by(&self.seat, "plan", title, words, tags)["note"]).to_string()
    }

    fn memory(&self, title: &str, words: &str) -> String {
        text(
            &self
                .home
                .note_by(&self.seat, "observation", title, words, &[])["note"],
        )
        .to_string()
    }

    /// The end of a session's turn, and the receipt its start had left.
    fn end(&self, session: Option<&str>, asked: &str) -> StartReceipt {
        let end = json!({"session_id": session, "asked": asked, "said": "finished"});
        let kept = self.home.hooked(&self.seat, &self.room, &["end"], end);
        let turn = kept
            .strip_prefix("kept turn ")
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        let receipt = self
            .seat
            .folder
            .join("start-receipts")
            .join(format!("{turn}.json"));
        serde_json::from_slice(&std::fs::read(receipt).unwrap()).unwrap()
    }

    /// One turn of a session, from its start to its end: what was shown, and the receipt.
    fn run(&self, session: &str, asked: &str) -> (String, StartReceipt) {
        let start = json!({"session_id": session, "prompt": asked});
        let shown = self.home.hooked(&self.seat, &self.room, &["start"], start);
        let receipt = self.end(Some(session), asked);
        assert_eq!((receipt.bytes, receipt.model_calls), (shown.len(), 0));
        (shown, receipt)
    }

    /// The first words of the turn a start opened.
    fn opening(&self, receipt: &StartReceipt) -> String {
        let read = json!({"room": self.room, "turn": receipt.turn});
        let turn = self.home.by(&self.seat, "talk.read.turn", read);
        text(&turn["turn"]["messages"][0]["text"]).to_string()
    }

    fn said(&self, words: &str, to: Value) -> String {
        let post = self.home.post(&self.room, words, to);
        text(&self.home.owner("talk.turn.post", post)["turn"]).to_string()
    }
}

/// What the asked words recall is shown over the bar alone, named in the turn, and is never another writer's note.
#[test]
fn production_bar_receipt_and_opening_use_the_same_hits() {
    for (score, best) in [(0., 1.), (1., f64::NAN), (f64::NAN, 1.)] {
        assert_eq!(score_milli(score, best), 0);
    }
    let desk = Desk::new();
    let kind = json!({"kind": "memory", "name": "Memory", "level": "writer_only", "extraction": "allowed", "retention": "durable", "archive_after_days": null});
    desk.home.owner("notes.kind.register", kind);
    let theirs = desk
        .home
        .note("memory", "carried silo", "amber chandelier", &[])["note"]
        .take();
    let mine = desk.memory("carried logbook", "an amber lighthouse");
    // The seat's own: a word of the Owner's stands first in its start whatever the bar is.
    let post = desk
        .home
        .post(&desk.room, "the amber lighthouse again", json!([]));
    let turn = desk.home.by(&desk.seat, "talk.turn.post", post)["turn"].take();
    let turn = text(&turn).to_string();
    for (bar, over) in [(1000, false), (1, true)] {
        desk.set("board.recall.push_floor", bar);
        let (shown, receipt) = desk.run("pier", "amber");
        let opening = desk.opening(&receipt);
        for hit in [&mine, &turn] {
            assert_eq!(
                [
                    shown.contains(hit),
                    opening.contains(hit),
                    receipt.recall.iter().any(|kept| kept.id == *hit)
                ],
                [over; 3],
                "{shown}"
            );
        }
        assert!(!shown.contains(text(&theirs)));
    }
}

/// A session is told its state once and then what changed; its state is told anew when its record of that is broken.
#[test]
fn zero_count_preserves_state_and_a_delta_tracks_edits_removals_and_compaction() {
    let desk = Desk::new();
    desk.set("board.start.count", 0);
    let recalled = desk.memory("carried amber", "an amber chandelier");
    let plan = desk.plan("day", "inspect the quay today", &[]);
    let carried = desk.said(
        "inlet.md, an ask to you from Robin, dated 2026-03-04, carried in at the move",
        json!([]),
    );
    let (shown, receipt) = desk.run("jetty", "amber");
    assert!(
        receipt.frame == "keyframe"
            && shown.contains("inspect the quay")
            && !shown.contains(&recalled),
        "{shown}"
    );
    assert!(
        shown.contains("inlet.md")
            && desk.opening(&receipt).contains(CARRIED_SHOWN)
            && desk.opening(&receipt).contains(&carried)
    );
    let (shown, receipt) = desk.run("jetty", "amber");
    assert!(
        receipt.frame == "delta" && !shown.contains(&plan) && !shown.contains("inlet.md"),
        "{shown}"
    );
    let next = desk.plan("new day", "continue the repairs", &[]);
    let (shown, _) = desk.run("jetty", "amber");
    assert!(
        shown.contains(&format!("removed plan {plan}")) && shown.contains(&next),
        "{shown}"
    );
    let cursors = std::fs::read_dir(desk.seat.folder.join("start-cursors")).unwrap();
    cursors.for_each(|cursor| std::fs::write(cursor.unwrap().path(), "{").unwrap());
    let (shown, receipt) = desk.run("jetty", "amber");
    assert!(receipt.frame == "keyframe" && shown.contains(&next));
}

/// A part that does not fit is not shown, and not taken for shown: it comes whole once there is room.
#[test]
fn charter_survives_board_clipping_and_is_not_stamped_by_a_tiny_fit() {
    let desk = Desk::new();
    let trees = "木".repeat(12_000);
    let rules = format!("Mind the tide.\n{trees}");
    let charter = desk.plan("constitution", &rules, &["charter"]);
    let answer = format!(
        "answer to ask {} (ask): seaward {}",
        "ab".repeat(32),
        "水".repeat(500)
    );
    desk.said(&answer, json!([{ "Person": desk.seat.id }]));
    for bytes in [1, 9, 100] {
        desk.set("board.start.bytes", bytes);
        let (shown, receipt) = desk.run("small", "quay");
        assert!(
            shown.len() as u64 <= bytes
                && !shown.contains("Mind the tide")
                && !shown.contains("seaward"),
            "{shown}"
        );
        assert!(receipt.recall.is_empty());
    }
    desk.set("board.start.bytes", 327_680);
    let (shown, _) = desk.run("small", "quay");
    assert!(
        shown.contains(&trees) && shown.contains("seaward"),
        "{}",
        shown.len()
    );
    assert!(
        shown
            .lines()
            .next()
            .unwrap()
            .contains(&format!("{} characters in all", shown.chars().count()))
    );
    let has_charter_read = |map: &str| {
        map.lines()
            .any(|line| line.contains(&charter) && line.contains("memory.read_document_at"))
    };
    if !has_charter_read(&shown) {
        let head = shown.lines().next().unwrap();
        assert!(head.ends_with("; read it again: start_map {}"), "{head}");
        let reply = desk.home.mcp(&desk.seat, &[]).call("start_map", json!({}));
        let map = text(&reply["content"][0]["text"]);
        assert!(has_charter_read(map), "{map}");
    }
    let (again, _) = desk.run("small", "quay");
    assert!(
        again.contains("memory.read_document_at")
            && !again.contains("Mind the tide")
            && !again.contains("seaward")
    );
}

/// A read that is refused or too late costs its own part, said in the first line; the start asks the door three times
/// at most. So does one with nothing set, which shows the vault's short numbers and reads names beside them.
#[test]
fn a_refused_note_count_discards_the_whole_pool_but_not_the_plan_or_charter() {
    let desk = Desk::new();
    desk.plan("rules", "Mind the tide at the pier.", &["charter"]);
    desk.plan("today", "inspect the new moorings", &[]);
    let lamp = json!(desk.memory("carried lamp", "an amber lighthouse"));
    let all = json!({"kind": null, "tag": null, "about": null, "count": 64});
    let number = desk.home.number(&desk.seat, &lamp, "notes.list", all);
    refused_or_late(&desk, Some("whole"), text(&lamp));
    refused_or_late(&desk, None, &number);
}

/// The same in one view, which shows the note of the lamp by `lamp`.
fn refused_or_late(desk: &Desk, view: Option<&str>, lamp: &str) {
    let named = format!("- note {lamp}: \"carried lamp\" (");
    let start = |instead: fn(&Value) -> Option<Value>| {
        let between = Between::new(&desk.home.seats, instead);
        let mut hook = desk
            .home
            .hook(&desk.seat, &desk.room, &["start", "--query", "amber"]);
        hook.env_remove(REPLY_VIEW_VAR)
            .envs(view.map(|view| (REPLY_VIEW_VAR, view)));
        let shown = said(hook.env("ONEIRON_DOOR", &between.door).output().unwrap());
        let calls = between
            .asked()
            .iter()
            .filter(|asked| asked["method"] != "beat")
            .count();
        assert!(calls <= 3, "{calls}: {shown}");
        (shown, desk.end(None, "amber"))
    };
    let (shown, receipt) = start(|_| None);
    assert!(
        shown.contains(&named) && !shown.contains("partial:") && receipt.rank == "ranked",
        "{shown}"
    );

    desk.set("board.start.rank_ms", 50);
    let late = start(|call| {
        (call["verb"] == "notes.find").then(|| std::thread::sleep(Duration::from_millis(500)));
        None
    });
    desk.set("board.start.rank_ms", 5000);
    let refused = start(|call| (call["verb"] == "notes.find").then(unavailable));
    for ((shown, receipt), why) in [(late, "timeout"), (refused, "failed")] {
        assert!(
            shown.starts_with("partial:") && !shown.contains(lamp) && !shown.contains("lamp"),
            "{shown}"
        );
        assert!(
            shown.contains("inspect the new moorings") && shown.contains("Mind the tide"),
            "{shown}"
        );
        assert!(
            receipt.rank.contains(why) && receipt.recall.is_empty(),
            "{}",
            receipt.rank
        );
    }
    let (shown, receipt) =
        start(|call| (call["verb"] == "memory.read_document_at").then(unavailable));
    assert!(
        shown.starts_with("partial:")
            && shown
                .lines()
                .next()
                .unwrap()
                .contains("memory.read_document_at refused"),
        "{shown}"
    );
    assert_eq!(receipt.outcome, "partial");
}
