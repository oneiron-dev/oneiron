//! A start reads its parts beside each other: each part is whole or named as missing, one that is refused hides no
//! other and is not replaced by an empty one, and the turn is opened once whatever is posted meanwhile.
use host_node::{door, hook};
use proofs_host::program::{Home, Seat, note, with, word};
use proofs_host::seats::{at_a_door, id};
use serde_json::{Value, json};

struct Scene {
    home: Home,
    lead: Seat,
    other: Seat,
    room: Value,
}

fn scene() -> Scene {
    let home = Home::with(&["notes", "talk", "tasks"]);
    home.never_ask();
    let [lead, other] = ["lead", "other"].map(|label| {
        let seat = home.seat(label);
        home.member(&seat);
        seat
    });
    let room = home.room(&[&lead, &other]);
    for kind in ["plan", "decision", "result"] {
        home.owner("notes.kind.register", json!({"kind": kind, "name": kind, "level": "vault", "extraction": "allowed", "retention": "durable", "archive_after_days": null}));
    }
    Scene {
        home,
        lead,
        other,
        room,
    }
}

impl Scene {
    /// A note of the lead's own.
    fn note(&self, kind: &str, title: &str, tags: &[&str]) {
        let note = note(kind, title, &format!("the content of {title}"), tags);
        let args = with(&note, json!({"source": "Generated"}));
        self.home.by(&self.lead, "notes.create", args);
    }

    /// The openings of the lead's that stand in the room.
    fn openings(&self) -> usize {
        let turns = self.home.turns(&self.room, 64)["turns"].to_string();
        turns.matches(hook::OPENED).count()
    }
}

/// The words hold each of these parts, a `/` between two, and none of those.
#[track_caller]
fn has(words: &str, these: &str, none: &str) {
    assert!(
        these.split('/').all(|part| words.contains(part)),
        "{these}: {words}"
    );
    assert!(
        !none.split('/').any(|part| words.contains(part)),
        "{none}: {words}"
    );
}

#[test]
fn same_state_same_lists_scores_text_opening_and_every_receipt() {
    let s = scene();
    s.note("decision", "an old decision", &[]);
    s.home.briefing(&s.lead, &s.room, "earlier", "before");
    for (kind, title, tags) in [
        ("decision", "a new decision", &[][..]),
        ("result", "a new result", &[]),
        ("plan", "north", &["charter"]),
        ("observation", "tie alpha", &[]),
        ("observation", "tie bravo", &[]),
        ("observation", "unrelated noise", &[]),
    ] {
        s.note(kind, title, tags);
    }
    let words = "for my eyes alone, a tie";
    let private = note("observation", "tie private", words, &[]);
    let own = json!({"source": "Generated", "overrides": {"extraction": null, "level": "writer_only", "retention": null, "archive_after_days": null}});
    s.home.by(&s.other, "notes.create", with(&private, own));
    let shown = s.home.briefing(&s.lead, &s.room, "now", "tie");
    assert!(!shown.starts_with(hook::PARTIAL), "{shown}");
    let there = "content of north/a new decision/a new result/tie alpha/tie bravo";
    has(&shown, there, "private/unrelated noise/an old decision");
    assert_eq!(s.openings(), 2);
}

#[test]
fn roster_read_is_a_barrier_not_an_empty_turn_or_a_dropped_tail() {
    let s = scene();
    s.note("plan", "north", &[]);
    let names = ["before", "missing", "after"].map(String::from);
    let proofs = door::proofs_as(&s.home.seats, &s.lead.key(), &names).unwrap();
    let list = json!({"kind": "plan", "tag": null, "about": null, "count": 16});
    let no_room = json!({"room": id("no room"), "turn": id("no turn")});
    let asks = [
        ("notes.list", &list),
        ("talk.read.turn", &no_room),
        ("notes.list", &list),
    ];
    let call = |i: usize| {
        json!({"call": names[i], "as": proofs[i], "verb": asks[i].0, "place": s.home.place, "args": asks[i].1}).to_string()
    };
    let calls = [0, 1, 2].map(call);
    let replies = door::ask_calls(&s.home.seats, &calls).unwrap();
    assert_eq!(word(&replies[1]), "talk.not_in_room");
    for whole in [&replies[0], &replies[2]] {
        assert_eq!(whole["result"]["output"][0]["title"], "north", "{whole}");
    }
}

#[test]
fn cut_before_filter_and_failed_reads_do_not_disclose_or_replace_other_parts() {
    let s = scene();
    let (home, room) = (&s.home, &s.room);
    s.note("plan", "past the cut", &[]);
    (0..16).for_each(|i| s.note("plan", &format!("visible {i}"), &[]));
    s.note("decision", "under refusal", &[]);
    s.note("result", "still here", &[]);
    let mut raced = false;
    // The decisions come with another call's proof, and another turn is posted just before the opening.
    let between = |request: &Value| {
        let mut request = request.clone();
        for i in 0..request["params"]["calls"].as_array().map_or(0, Vec::len) {
            let calls = &mut request["params"]["calls"];
            if calls[i]["args"]["kind"] == "decision" {
                calls[i]["as"] = calls[0]["as"].clone();
            }
            if calls[i]["verb"] == "talk.turn.post" && !raced {
                raced = true;
                let post = home.post(room, "a competing turn", json!([]));
                home.owner("talk.turn.post", post);
            }
        }
        Some(home.passes_on(&request))
    };
    let start = ["start", "--session", "now", "--query", ""];
    let run = |door: &std::path::Path| {
        let mut hook = home.hook(&s.lead, room, &start);
        hook.env(door::DOOR_VAR, door).output().unwrap()
    };
    let out = at_a_door(home.machine.folder(), between, run);
    let shown = String::from_utf8(out.stdout).unwrap();
    let first = shown.lines().next().unwrap();
    assert!(first.starts_with(hook::PARTIAL), "{shown}");
    has(first, "decision", "result");
    has(
        &shown,
        "still here/visible 15",
        "past the cut/under refusal",
    );
    assert_eq!((raced, s.openings()), (true, 1));

    // A key the vault does not know is shown nothing, and told so in one line.
    let (id, folder) = (Value::Null, home.file("stranger"));
    let stranger = Seat { id, folder };
    door::OwnKey::make(&stranger.folder).unwrap();
    let out = home.hook(&stranger, room, &start).output().unwrap();
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success() && out.stdout.is_empty(), "{why}");
    assert_eq!(why.lines().count(), 1, "{why}");
    has(&why, "oneiron hook:", "still here");
    assert_eq!(s.openings(), 1);
}
