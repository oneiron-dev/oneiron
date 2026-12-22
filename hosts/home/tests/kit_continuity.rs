//! The kit's continuity: a lead's state saved before a fresh session (Neon) or a compaction (Claude).
//! The Owner's work always comes first and is never held; a session ends only on a newer snapshot that
//! proves whole, once; a compaction only on a saved one; and a restart reads each page at its pin.
use proofs_host::kit::{Kit, Reply, cases, put, sha256};
use proofs_host::program::{Seat, text, with};
use serde_json::{Value, json};

const WORK: &str = "Read the next 頁 of the proof";
const ASK: &str = "Will the 索引 be ready by Friday?";
const TASK: &str = "Proofread the 索引";
const HANDOVER: &str = "## Done\n表\n## Open\n索引\n## Risks\nβ\n## Next\nRead the proof.\n";

struct Desk {
    kit: Kit,
    lead: Seat,
    room: Value,
}

impl Desk {
    fn page(&self, by: &Seat, name: &str, role: &str, words: &str) -> Value {
        let place = &self.kit.place;
        let page = self.kit.written(by, place, "observation", name, words, &[]);
        json!({"name":name, "note":page["note"], "pin":page["pin"], "digest":sha256(words.as_bytes()), "role":role})
    }

    /// The frame about a manifest of these pages, which is written last.
    fn published(&self, frame: &Value, generation: u64, pages: &[Value]) -> Value {
        let manifest = json!({"root":"library", "generation":generation, "entries":pages});
        let source = self
            .kit
            .filed(&self.lead, &self.kit.place, "library", &manifest);
        with(
            frame,
            json!({"source":source["note"], "revision":source["pin"]}),
        )
    }

    fn told(&self, seat: &Seat, frame: &Value, phase: &str, answers: &[&str]) -> Reply {
        let frame = put(frame, "/phase", json!(phase));
        self.kit
            .answered(seat, phase, &Value::Null, &frame, answers)
    }

    fn run(&self, frame: &Value, phase: &str) -> Reply {
        self.told(&self.lead, frame, phase, &[])
    }
}

/// The frame with these inputs put over its own.
fn told(frame: &Value, input: Value) -> Value {
    with(frame, json!({"input":with(&frame["input"], input)}))
}

fn lines(reply: &Reply) -> Vec<&str> {
    reply
        .refs
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

fn field(reply: &Reply, key: &str) -> Value {
    let mut refs = reply.refs.as_array().unwrap().iter();
    refs.find_map(|each| each.as_object()?.get(key).cloned())
        .unwrap_or(Value::Null)
}

#[test]
fn kit_piece() {
    let kit = Kit::new("continuity", &["notes", "tasks", "talk"]);
    let lead = kit.member_seat("lead");
    let room = kit.room(&[&lead]);
    let mut desk = Desk { kit, lead, room };
    let task = desk.kit.task(&desk.lead, TASK);
    desk.kit.by(&desk.lead, "tasks.take", json!({"task":task}));
    let page = |name, role, words: &str| desk.page(&desk.lead, name, role, words);
    let state = |generation: u8| {
        format!(
            "# State {generation}\r\n{}\n  fin \n",
            "頁 e\u{301} \n".repeat(600)
        )
    };
    let mut pages = [
        page("STATE.md", "state", &state(1)),
        page("HANDOVER.md", "handover", HANDOVER),
        page(
            "memory/MEMORY.md",
            "index",
            "# Memory\n[暮](hub-books.md)\n",
        ),
        page(
            "memory/hub-books.md",
            "hub",
            "---\ntype: hub\nname: Books\ndescription: Shelf\n---\n[[proof]]\n",
        ),
        page(
            "memory/proof.md",
            "spoke",
            "---\ntype: project\nname: Proof\ndescription: Index\n---\n校正\n",
        ),
    ];
    let settings = json!({"memory":{"index_bytes":512, "page_bytes":512, "link_bytes":100, "board_bytes":512},
        "save":{"save_at_prompt_tokens":1000, "save_on_owner_turn_at":800, "save_at_turns_without_store":10,
            "claude_pct":62.5, "quiet_minutes":2, "input_cache_tokens":500, "spacing_minutes":3, "enabled":true}});
    let input = json!({"kit":"neon", "session":"first", "turn":"one", "work":WORK, "context_tokens":800, "turns":10,
        "owner_turn":true, "started_ms":1000, "now_ms":2000, "summary":"A lossy summary",
        "board":[{"status":"running", "line":"Typeset it", "who":desk.lead.id, "next":"read page two"}],
        "answers":["Page read", "Saved"], "clean_end":true, "state_ms":1200, "mark_ms":1300, "end_ms":1400, "confirmed_ms":1500,
        "guard":false, "lease_until_ms":0, "live":false, "pending":false, "last_compact_ms":0, "input_cache_tokens":500});
    let frame = desk.kit.frame(
        &desk.lead,
        &desk.room,
        "before",
        &json!({}),
        settings,
        input,
    );
    let frame = desk.published(&frame, 1, &pages);

    // Neon at its threshold: the work first, then the ask to save, with one nonce a turn. Its session ends
    // once, on a clean end with that nonce and a newer snapshot.
    let start = desk.run(&frame, "before").is("done");
    assert!(lines(&start)[0] == WORK && lines(&start).contains(&"SAVE NOW"));
    let marked = told(&frame, json!({"mark":field(&start, "nonce")}));
    desk.run(&marked, "after").because("refused", "stale state");
    pages[0] = page("STATE.md", "state", &state(2));
    let saved = desk.published(&marked, 2, &pages);
    for [change, why] in cases(
        json!([[{"answers":["Page read"]}, "missing second answer"], [{"clean_end":false}, "failed end"],
        [{"state_ms":999}, "failed end: timestamps out of order"], [{"session":"parallel"}, "wrong nonce"]]),
    ) {
        desk.run(&told(&saved, change), "after")
            .because("refused", text(&why));
    }
    desk.told(&desk.lead, &saved, "after", &["stop"])
        .because("refused", "stopped");
    assert_eq!(field(&desk.run(&saved, "after").is("done"), "fresh"), true);
    desk.run(&saved, "after").because("refused", "replay");
    let calm = told(
        &saved,
        json!({"turn":"two", "owner_turn":false, "context_tokens":999}),
    );
    assert!(!lines(&desk.run(&calm, "before").is("done")).contains(&"SAVE NOW"));
    // An unsafe snapshot shows its fault beside the work, and holds the fresh session.
    let faulty = desk.published(&told(&saved, json!({"turn":"three"})), 3, &pages[..4]);
    let start = desk.run(&faulty, "before").is("done");
    assert!(
        lines(&start)[0] == WORK
            && lines(&start)
                .iter()
                .any(|line| line.contains("hub-books.md"))
    );
    let held = desk
        .run(
            &told(&faulty, json!({"mark":field(&start, "nonce")})),
            "after",
        )
        .is("refused");
    assert!(
        held.reason.starts_with("unsafe snapshot: "),
        "{}",
        held.reason
    );

    // Claude is asked for no save; it compacts only what it has saved, guarded, quiet and spaced.
    let claude = told(
        &saved,
        json!({"kit":"claude", "session":"third", "turn":"five", "mark":"third"}),
    );
    assert!(!lines(&desk.run(&claude, "before").is("done")).contains(&"SAVE NOW"));
    pages[0] = page("STATE.md", "state", &state(5));
    let claude = desk.published(&claude, 5, &pages);
    let clock = told(
        &claude,
        json!({"guard":true, "now_ms":361_000, "last_compact_ms":181_000,
        "started_ms":241_000, "lease_until_ms":361_001, "context_tokens":625}),
    );
    desk.run(&clock, "tick")
        .because("waiting", "this snapshot is not saved in this session");
    desk.run(&claude, "after").is("done");
    for [early] in cases(
        json!([[{"last_compact_ms":181_001}], [{"started_ms":241_001}], [{"context_tokens":624}],
        [{"input_cache_tokens":499}], [{"lease_until_ms":361_000}], [{"guard":false}], [{"live":true}], [{"pending":[ASK]}]]),
    ) {
        desk.run(&told(&clock, early), "tick").is("waiting");
    }
    assert_eq!(
        desk.run(&clock, "tick").is("done").refs,
        json!([{"compact":true}])
    );

    // After a restart the lead reads its pages whole at their pins, with its open task and the ask once each.
    let ask = desk
        .kit
        .post(&desk.room, ASK, json!([{"Person":desk.lead.id}]));
    desk.kit.owner("talk.turn.post", ask);
    desk.kit.home.restart();
    desk.kit
        .replace(&desk.lead, &pages[1]["note"], "## Moved on\n");
    let read = desk.run(&claude, "read").is("done");
    assert_eq!(lines(&read)[..2], [&state(5), HANDOVER]);
    let whole = read.refs.to_string();
    assert!(
        [ASK, TASK, "Typeset it"]
            .iter()
            .all(|once| whole.matches(once).count() == 1)
    );
    assert!(!whole.contains("lossy") && !whole.contains("Moved on"));
    // Every page is the lead's own, at its pin, with its digest; no other seat reads them.
    let peer = desk.kit.member_seat("peer");
    desk.told(&peer, &claude, "read", &[])
        .because("refused", "another seat: not the lead's seat");
    for (bad, why) in [
        (
            desk.page(&peer, "STATE.md", "state", &state(5)),
            "wrong writer: STATE.md",
        ),
        (
            put(&pages[0], "/digest", pages[1]["digest"].clone()),
            "bad digest: STATE.md",
        ),
        (
            put(&pages[0], "/pin", pages[1]["pin"].clone()),
            "wrong pin: STATE.md",
        ),
    ] {
        let mut changed = pages.clone();
        changed[0] = bad;
        desk.run(&desk.published(&claude, 8, &changed), "read")
            .because("refused", why);
    }
    // A damaged record is never read as an empty seat.
    std::fs::write(desk.lead.folder.join("continuity.sqlite3"), b"interrupted").unwrap();
    desk.run(&claude, "read")
        .because("refused", "the seat's continuity record is unreadable");
}
