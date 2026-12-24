//! A cut turn keeps only what was said and written up to its cut: never the answer or notes of a
//! later private ask or an ask whose start was dropped, and a private ask closes the open turn by
//! its digest alone.
use host_node::door::DOOR_VAR;
use host_node::hook::{
    CUT, INTERRUPTED_TURNS, NOT_KEPT_WHOLE, OPEN_TURNS, REPLY_VIEW_VAR, SESSION_VAR, UNREAD, WROTE,
};
use proofs_host::program::{Home, Seat, fed, note, said, text, with};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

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

    fn mark_path(&self, session: &str) -> PathBuf {
        let name: String = session.bytes().map(|byte| format!("{byte:02x}")).collect();
        self.seat.folder.join(OPEN_TURNS).join(name)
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
        let mark = fs::read_to_string(self.mark_path(session)).unwrap();
        let mut lines = mark.lines();
        let turn = lines.find_map(|line| line.strip_prefix("turn ")).unwrap();
        (shown, turn.to_owned())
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

/// Normalized whole-ask FNV-1a 64-bit digest, matching the hook's `AskDigest`.
fn ask_digest(asked: &str) -> String {
    let flat = asked.split_whitespace().collect::<Vec<_>>().join(" ");
    let digest = flat.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{digest:016x}")
}

#[test]
fn a_cut_turn_keeps_nothing_of_a_private_ask_answered_after_it() {
    let desk = Desk::new();
    let secret = format!("sk-{}", "Ab37".repeat(12));

    // Case 1: A cut; B private (refused), answered with clean words and a note; then C.
    let log = desk.log("private-between");
    let (_, turn_a) = desk.start("s", log.named(json!({"prompt": "count the lamps"})));
    log.asks("count the lamps");
    log.says("five lamps so far");
    let note_a = desk.note("s", "Five lamps");

    let private_ask = format!("rotate the warehouse token {secret}");
    let digest_b = ask_digest(&private_ask);
    let (out_b, err_b) = desk.hook("start", "s", log.named(json!({"prompt": private_ask})));
    assert!(err_b.contains(NOT_KEPT_WHOLE), "{out_b} {err_b}");
    assert!(!out_b.contains(&secret) && !err_b.contains(&secret));

    log.asks(&private_ask);
    log.says("the warehouse token is rotated");
    let note_b = desk.note("s", "Rotated warehouse token");
    let (end_out, end_err) = desk.hook("end", "s", log.named(json!({})));
    assert!(end_out.contains(NOT_KEPT_WHOLE), "{end_out} {end_err}");
    assert!(!end_out.contains(&secret) && !end_err.contains(&secret));

    let (shown_c, _) = desk.start("s", log.named(json!({"prompt": "sweep the hall"})));
    let closed_a = desk.turn(&turn_a);
    assert_eq!(closed_a.end, "Incomplete", "{}", closed_a.words);
    assert!(closed_a.says(CUT), "{}", closed_a.words);
    assert!(
        closed_a.words.contains("five lamps so far"),
        "{}",
        closed_a.words
    );
    assert!(closed_a.words.contains(&digest_b), "{}", closed_a.words);
    assert_eq!(closed_a.wrote(), BTreeSet::from([note_a.clone()]));
    assert!(
        !closed_a.words.contains("the warehouse token is rotated"),
        "{}",
        closed_a.words
    );
    assert!(!closed_a.words.contains(&note_b), "{}", closed_a.words);
    assert!(
        !closed_a.words.contains(&secret) && !closed_a.words.contains("warehouse"),
        "{}",
        closed_a.words
    );
    let line = told(&shown_c, &turn_a).unwrap();
    assert!(
        line.contains("five lamps so far") && line.contains(&note_a),
        "{line}"
    );
    assert!(
        !line.contains("the warehouse token is rotated") && !line.contains(&note_b),
        "{line}"
    );

    // Sub-case: B's answer also trips the secret scan; turn A keeps its own words and is not
    // turned into `hook.turn_not_kept_whole`.
    let log2 = desk.log("private-answer");
    let (_, turn_a2) = desk.start("t", log2.named(json!({"prompt": "check the roof"})));
    log2.asks("check the roof");
    log2.says("the west tiles are sound");
    let private_ask2 = format!("check key {secret}");
    let (_, err_b2) = desk.hook("start", "t", log2.named(json!({"prompt": private_ask2})));
    assert!(err_b2.contains(NOT_KEPT_WHOLE), "{err_b2}");
    log2.asks(&private_ask2);
    log2.says(&format!("found key {secret}"));
    desk.hook("end", "t", log2.named(json!({})));
    desk.start("t", log2.named(json!({"prompt": "paint the door"})));
    let closed_a2 = desk.turn(&turn_a2);
    assert_eq!(closed_a2.end, "Incomplete", "{}", closed_a2.words);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(!closed_a2.words.contains(UNREAD), "{}", closed_a2.words);
    assert!(
        closed_a2.words.contains("the west tiles are sound"),
        "{}",
        closed_a2.words
    );
    assert!(!closed_a2.words.contains(&secret), "{}", closed_a2.words);

    // B's secret stands nowhere in the vault or seat hook state.
    let all_turns = desk.home.turns(&desk.room, 40).to_string();
    assert!(!all_turns.contains(&secret), "{all_turns}");
    for folder in [OPEN_TURNS, INTERRUPTED_TURNS] {
        if let Ok(entries) = fs::read_dir(desk.seat.folder.join(folder)) {
            for entry in entries.flatten() {
                let text = fs::read_to_string(entry.path()).unwrap_or_default();
                assert!(!text.contains(&secret), "{folder}: {text}");
            }
        }
    }
}

#[test]
fn a_cut_turn_keeps_nothing_of_an_ask_whose_start_was_dropped() {
    let desk = Desk::new();

    // Case 2 with transcript at start A, end B, and start C.
    let log = desk.log("dropped-start");
    let (_, turn_a) = desk.start("s", log.named(json!({"prompt": "count the lamps"})));
    log.asks("count the lamps");
    log.says("five lamps so far");

    // B's start is dropped: B answers and writes a note, and B's end is kept as its own turn.
    log.asks("mend the gate");
    log.says("the gate is mended");
    let note_b = desk.note("s", "Gate mended");
    let (kept_b, _) = desk.hook("end", "s", log.named(json!({})));
    let turn_b = kept_b.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_b, turn_a);
    let kept_turn_b = desk.turn(&turn_b);
    assert_eq!(kept_turn_b.end, "Complete", "{}", kept_turn_b.words);
    assert!(
        kept_turn_b.words.contains("the gate is mended"),
        "{}",
        kept_turn_b.words
    );
    assert_eq!(kept_turn_b.wrote(), BTreeSet::from([note_b.clone()]));

    let (shown_c, _) = desk.start("s", log.named(json!({"prompt": "sweep the hall"})));
    let closed_a = desk.turn(&turn_a);
    assert_eq!(closed_a.end, "Incomplete", "{}", closed_a.words);
    assert!(closed_a.says(CUT), "{}", closed_a.words);
    assert!(
        closed_a.words.contains("five lamps so far"),
        "{}",
        closed_a.words
    );
    assert!(
        !closed_a.words.contains("the gate is mended"),
        "{}",
        closed_a.words
    );
    assert!(closed_a.wrote().is_empty(), "{}", closed_a.words);

    let line = told(&shown_c, &turn_a).unwrap();
    assert!(line.contains("five lamps so far"), "{line}");
    assert!(
        !line.contains("the gate is mended") && !line.contains(&note_b),
        "{line}"
    );

    // B's answer and note stand in ONE turn across the room, never in A.
    let turns = desk.home.turns(&desk.room, 20)["turns"].take();
    let turns = turns.as_array().unwrap();
    let answer_turns = turns
        .iter()
        .filter(|turn| turn.to_string().contains("the gate is mended"))
        .count();
    let note_turns = turns
        .iter()
        .filter(|turn| turn.to_string().contains(&note_b))
        .count();
    assert_eq!(answer_turns, 1, "{turns:?}");
    assert_eq!(note_turns, 1, "{turns:?}");

    // Also when start A and end B omit `transcript_path` and only start C supplies the transcript.
    let log2 = desk.log("dropped-late");
    let (_, turn_a2) = desk.start("t", json!({"prompt": "trim the hedge"}));
    log2.asks("trim the hedge");
    log2.says("half the hedge trimmed");
    log2.asks("oil the latch");
    log2.says("the latch turns freely");
    let note_b2 = desk.note("t", "Latch oiled");
    let (kept_b2, _) = desk.hook(
        "end",
        "t",
        json!({"asked": "oil the latch", "said": "the latch turns freely"}),
    );
    let turn_b2 = kept_b2.split_whitespace().nth(2).unwrap().to_owned();
    assert_eq!(
        desk.turn(&turn_b2).wrote(),
        BTreeSet::from([note_b2.clone()])
    );
    desk.start("t", log2.named(json!({"prompt": "water the beds"})));
    let closed_a2 = desk.turn(&turn_a2);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(
        closed_a2.words.contains("half the hedge trimmed"),
        "{}",
        closed_a2.words
    );
    assert!(
        !closed_a2.words.contains("the latch turns freely"),
        "{}",
        closed_a2.words
    );
    assert!(closed_a2.wrote().is_empty(), "{}", closed_a2.words);
    let turns2 = desk.home.turns(&desk.room, 40)["turns"].take();
    let note2_turns = turns2
        .as_array()
        .unwrap()
        .iter()
        .filter(|turn| turn.to_string().contains(&note_b2))
        .count();
    assert_eq!(note2_turns, 1);
}

#[test]
fn a_private_ask_closes_the_open_turn_by_its_digest_alone() {
    let mut desk = Desk::new();
    let secret = format!("sk-{}", "Cd48".repeat(12));

    // Online: the closing record in the room holds B's digest and no word of B's ask.
    let log = desk.log("digest-online");
    let (_, turn_a) = desk.start("s", log.named(json!({"prompt": "inspect the well"})));
    log.asks("inspect the well");
    log.says("water is clear");
    let private_ask = format!("orchid-passphrase {secret} lantern-word");
    let digest = ask_digest(&private_ask);
    let (out, err) = desk.hook("start", "s", log.named(json!({"prompt": private_ask})));
    assert!(err.contains(NOT_KEPT_WHOLE), "{out} {err}");
    assert!(!out.contains(&secret) && !err.contains(&secret));
    assert!(!desk.mark_path("s").exists());

    let closed = desk.turn(&turn_a);
    assert_eq!(closed.end, "Incomplete", "{}", closed.words);
    assert!(closed.says(CUT), "{}", closed.words);
    assert!(closed.words.contains(&digest), "{}", closed.words);
    assert!(closed.words.contains("water is clear"), "{}", closed.words);
    for forbidden in [&secret, "orchid-passphrase", "lantern-word"] {
        assert!(
            !closed.words.contains(forbidden),
            "{forbidden}: {}",
            closed.words
        );
    }

    // Offline: the persisted closing record holds B's digest and no word of B's ask, and later
    // reconciles into the room with B's digest alone.
    let log_off = desk.log("digest-offline");
    let (_, turn_off) = desk.start("u", log_off.named(json!({"prompt": "repair the fence"})));
    log_off.asks("repair the fence");
    log_off.says("two posts set");
    desk.home.stop();
    let private_off = format!("cobalt-passphrase {secret} compass-word");
    let digest_off = ask_digest(&private_off);
    let (out_off, err_off) = desk.hook("start", "u", log_off.named(json!({"prompt": private_off})));
    assert!(err_off.contains(NOT_KEPT_WHOLE), "{out_off} {err_off}");
    assert!(!out_off.contains(&secret) && !err_off.contains(&secret));
    assert!(!desk.mark_path("u").exists());

    let interrupted: Vec<_> = fs::read_dir(desk.seat.folder.join(INTERRUPTED_TURNS))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(interrupted.len(), 1);
    let persisted = fs::read_to_string(interrupted[0].path()).unwrap();
    assert!(persisted.contains(&digest_off), "{persisted}");
    for forbidden in [&secret, "cobalt-passphrase", "compass-word"] {
        assert!(!persisted.contains(forbidden), "{forbidden}: {persisted}");
    }

    desk.home.open();
    desk.start("u", log_off.named(json!({"prompt": "stack the wood"})));
    let closed_off = desk.turn(&turn_off);
    assert_eq!(closed_off.end, "Incomplete", "{}", closed_off.words);
    assert!(closed_off.says(CUT), "{}", closed_off.words);
    assert!(
        closed_off.words.contains(&digest_off),
        "{}",
        closed_off.words
    );
    assert!(
        closed_off.words.contains("two posts set"),
        "{}",
        closed_off.words
    );
    for forbidden in [&secret, "cobalt-passphrase", "compass-word"] {
        assert!(
            !closed_off.words.contains(forbidden),
            "{forbidden}: {}",
            closed_off.words
        );
    }
}
