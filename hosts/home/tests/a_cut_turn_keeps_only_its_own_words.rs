//! A cut turn keeps only what was said and written up to its cut: never the answer or notes of a
//! later private ask or an ask whose start was dropped, and a private ask closes the open turn by
//! its digest alone.
use host_node::door::DOOR_VAR;
use host_node::hook::{
    CUT, DIED, HARNESS_DIED, INTERRUPTED_TURNS, NOT_KEPT_WHOLE, OPEN_TURNS, PLACE_VAR,
    REPLY_VIEW_VAR, ROOM_VAR, SESSION_VAR, TRANSCRIPT_UNREAD, UNREAD, WROTE, utc_text,
};
use proofs_host::program::{Home, Seat, fed, note, program, said, text, with};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

    fn row_at(&self, speaker: &str, timestamp: &str, content: Value) {
        let row = json!({"type": speaker, "timestamp": timestamp, "message": {"content": content}});
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0);
        writeln!(file.unwrap(), "{row}").unwrap();
    }

    fn asks(&self, words: &str) {
        self.row("user", json!(words));
    }

    fn asks_at(&self, timestamp: &str, words: &str) {
        self.row_at("user", timestamp, json!(words));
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
        self.hook_with_env(name, session, event, &[])
    }

    /// Like [`Self::hook`], with extra environment variables on the hook process.
    fn hook_with_env(
        &self,
        name: &str,
        session: &str,
        event: Value,
        envs: &[(&str, &str)],
    ) -> (String, String) {
        let event = with(&event, json!({"session_id": session})).to_string();
        let mut hook = self.home.hook(&self.seat, &self.room, &[name]);
        for (k, v) in envs {
            hook.env(k, v);
        }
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

fn now_rfc3339_ms() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let base = utc_text(since.as_secs());
    format!(
        "{}.{:03}Z",
        base.trim_end_matches('Z'),
        since.subsec_millis()
    )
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

#[test]
fn a_dropped_start_whose_end_books_nothing_leaves_no_note_of_it_in_the_cut_turn() {
    let mut desk = Desk::new();
    let secret = format!("sk-{}", "Ef59".repeat(12));

    // Road 1: B's end trips `handed.restricted()` (books nothing).
    let log_r = desk.log("dropped-restricted");
    let (_, turn_r) = desk.start("s-res", log_r.named(json!({"prompt": "count the lamps"})));
    log_r.asks_at(&now_rfc3339_ms(), "count the lamps");
    log_r.says("five lamps so far");
    let note_a_r = desk.note("s-res", "Five lamps");
    thread::sleep(Duration::from_millis(2));
    let b_at_r = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(2));
    let private_ask = format!("rotate the warehouse key {secret}");
    log_r.asks_at(&b_at_r, &private_ask);
    log_r.says("the warehouse key is rotated");
    let note_b_r = desk.note("s-res", "Rotated warehouse key");
    let (end_out, end_err) = desk.hook("end", "s-res", log_r.named(json!({})));
    assert!(end_out.contains(NOT_KEPT_WHOLE), "{end_out} {end_err}");
    let (shown_r, _) = desk.start("s-res", log_r.named(json!({"prompt": "sweep the hall"})));
    let closed_r = desk.turn(&turn_r);
    assert_eq!(closed_r.end, "Incomplete", "{}", closed_r.words);
    assert!(closed_r.says(CUT), "{}", closed_r.words);
    assert!(
        closed_r.words.contains("five lamps so far"),
        "{}",
        closed_r.words
    );
    assert_eq!(closed_r.wrote(), BTreeSet::from([note_a_r.clone()]));
    assert!(
        !closed_r.words.contains(&note_b_r)
            && !closed_r.words.contains("the warehouse key is rotated")
            && !closed_r.words.contains(&secret),
        "{}",
        closed_r.words
    );
    let line_r = told(&shown_r, &turn_r).unwrap();
    assert!(
        line_r.contains(&note_a_r) && !line_r.contains(&note_b_r),
        "{line_r}"
    );

    // Untimestamped transcript on the same road: fails closed and never leaks B's note into A.
    let log_nt = desk.log("dropped-restricted-notime");
    let (_, turn_nt) = desk.start("s-nt", log_nt.named(json!({"prompt": "trim the ivy"})));
    log_nt.asks("trim the ivy");
    log_nt.says("east wall trimmed");
    log_nt.asks(&private_ask);
    log_nt.says("secret work done");
    let note_b_nt = desk.note("s-nt", "Untimestamped private note");
    let (nt_out, nt_err) = desk.hook("end", "s-nt", log_nt.named(json!({})));
    assert!(nt_out.contains(NOT_KEPT_WHOLE), "{nt_out} {nt_err}");
    desk.start("s-nt", log_nt.named(json!({"prompt": "lock the shed"})));
    let closed_nt = desk.turn(&turn_nt);
    assert!(closed_nt.says(CUT), "{}", closed_nt.words);
    assert!(
        closed_nt.words.contains("east wall trimmed"),
        "{}",
        closed_nt.words
    );
    assert!(closed_nt.wrote().is_empty(), "{}", closed_nt.words);
    assert!(!closed_nt.words.contains(&note_b_nt), "{}", closed_nt.words);

    // Road 2: vault refuses B's post (`EndPost::Refused`, books nothing).
    let log_p = desk.log("dropped-refused-post");
    let (_, turn_p) = desk.start("s-post", log_p.named(json!({"prompt": "check the roof"})));
    log_p.asks_at(&now_rfc3339_ms(), "check the roof");
    log_p.says("west tiles are sound");
    let note_a_p = desk.note("s-post", "West tiles");
    thread::sleep(Duration::from_millis(2));
    let b_at_p = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(2));
    log_p.asks_at(&b_at_p, "paint the shed");
    log_p.says("the shed is painted");
    let note_b_p = desk.note("s-post", "Shed painted");
    let (post_out, post_err) = desk.hook_with_env(
        "end",
        "s-post",
        log_p.named(json!({})),
        &[("ONEIRON_MODEL", &secret)],
    );
    assert!(post_out.contains(NOT_KEPT_WHOLE), "{post_out} {post_err}");
    let (shown_p, _) = desk.start("s-post", log_p.named(json!({"prompt": "water the beds"})));
    let closed_p = desk.turn(&turn_p);
    assert_eq!(closed_p.end, "Incomplete", "{}", closed_p.words);
    assert!(closed_p.says(CUT), "{}", closed_p.words);
    assert!(
        closed_p.words.contains("west tiles are sound"),
        "{}",
        closed_p.words
    );
    assert_eq!(closed_p.wrote(), BTreeSet::from([note_a_p.clone()]));
    assert!(
        !closed_p.words.contains(&note_b_p) && !closed_p.words.contains("the shed is painted"),
        "{}",
        closed_p.words
    );
    let line_p = told(&shown_p, &turn_p).unwrap();
    assert!(
        line_p.contains(&note_a_p) && !line_p.contains(&note_b_p),
        "{line_p}"
    );

    // Road 3: B's end fails because the vault is unreachable (books nothing).
    let log_f = desk.log("dropped-failed-end");
    let (_, turn_f) = desk.start("s-fail", log_f.named(json!({"prompt": "sweep the hall"})));
    log_f.asks_at(&now_rfc3339_ms(), "sweep the hall");
    log_f.says("half the hall is swept");
    let note_a_f = desk.note("s-fail", "Half the hall");
    thread::sleep(Duration::from_millis(2));
    let b_at_f = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(2));
    log_f.asks_at(&b_at_f, "oil the latch");
    log_f.says("the latch is oiled");
    let note_b_f = desk.note("s-fail", "Latch oiled");
    desk.home.stop();
    let (fail_out, fail_err) = desk.hook("end", "s-fail", log_f.named(json!({})));
    assert!(
        fail_out.is_empty() && !fail_err.is_empty(),
        "{fail_out} {fail_err}"
    );
    desk.home.open();
    let (shown_f, _) = desk.start(
        "s-fail",
        log_f.named(json!({"prompt": "close the shutters"})),
    );
    let closed_f = desk.turn(&turn_f);
    assert_eq!(closed_f.end, "Incomplete", "{}", closed_f.words);
    assert!(closed_f.says(CUT), "{}", closed_f.words);
    assert!(
        closed_f.words.contains("half the hall is swept"),
        "{}",
        closed_f.words
    );
    assert_eq!(closed_f.wrote(), BTreeSet::from([note_a_f.clone()]));
    assert!(
        !closed_f.words.contains(&note_b_f) && !closed_f.words.contains("the latch is oiled"),
        "{}",
        closed_f.words
    );
    let line_f = told(&shown_f, &turn_f).unwrap();
    assert!(
        line_f.contains(&note_a_f) && !line_f.contains(&note_b_f),
        "{line_f}"
    );
}

#[test]
fn a_turn_that_went_on_keeps_what_its_resumed_process_said_when_it_is_cut_or_its_harness_dies() {
    let desk = Desk::new();

    // Case 1: cut after a `--goes-on` continuation; keeps both processes' words up to the real cut
    // (including when the real cut repeats the continuation's own words without `--goes-on`).
    let log = desk.log("went-on-cut");
    let (_, turn_cut) = desk.start("s-cut", log.named(json!({"prompt": "mend the gate"})));
    log.asks("mend the gate");
    log.says("the hinge is bent");
    let (_, wrong) = desk.hook(
        "start",
        "s-cut",
        log.named(json!({"prompt": "go on", "goes_on": true})),
    );
    assert_eq!(wrong, "");
    log.asks("go on");
    log.says("a new hinge is in");
    log.asks("go on");
    log.says("later ask answer must stay out");

    let (shown, _) = desk.start("s-cut", log.named(json!({"prompt": "go on"})));
    let closed = desk.turn(&turn_cut);
    assert_eq!(closed.end, "Incomplete", "{}", closed.words);
    assert!(closed.says(CUT), "{}", closed.words);
    assert!(
        closed.words.contains("the hinge is bent") && closed.words.contains("a new hinge is in"),
        "{}",
        closed.words
    );
    assert!(
        !closed.words.contains("later ask answer must stay out"),
        "{}",
        closed.words
    );
    let line = told(&shown, &turn_cut).unwrap();
    assert!(
        line.contains("the hinge is bent")
            && line.contains("a new hinge is in")
            && !line.contains("later ask answer must stay out"),
        "{line}"
    );

    // Case 2: harness dies after a `--goes-on` continuation; keeps both processes' words.
    let log2 = desk.log("went-on-died");
    let (_, turn_died) = desk.start("s-died", log2.named(json!({"prompt": "mend the lock"})));
    log2.asks("mend the lock");
    log2.says("the bolt is stuck");
    let (_, wrong) = desk.hook(
        "start",
        "s-died",
        log2.named(json!({"prompt": "keep going", "goes_on": true})),
    );
    assert_eq!(wrong, "");
    log2.asks("keep going");
    log2.says("the bolt turns freely now");
    let (out, err) = desk.hook(
        "end",
        "s-died",
        log2.named(json!({"died": "exit code 137"})),
    );
    assert!(out.is_empty() && err.contains(HARNESS_DIED), "{out} {err}");
    let closed_died = desk.turn(&turn_died);
    assert_eq!(closed_died.end, "Incomplete", "{}", closed_died.words);
    assert!(closed_died.words.contains(DIED), "{}", closed_died.words);
    assert!(
        closed_died.words.contains("the bolt is stuck")
            && closed_died.words.contains("the bolt turns freely now"),
        "{}",
        closed_died.words
    );
}

#[test]
fn an_inline_image_only_prompt_is_an_ask_boundary_and_its_answer_stays_out_of_the_cut_turn() {
    let desk = Desk::new();

    // Case 1: inline base64 image block (pasted screenshot) with no text.
    let b64_payload = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ";
    let log = desk.log("image-base64");
    let (_, turn_b64) = desk.start("s-b64", log.named(json!({"prompt": "count the lamps"})));
    log.asks("count the lamps");
    log.says("five lamps so far");
    log.row(
        "user",
        json!([{
            "type": "image",
            "source": {"type": "base64", "media_type": "image/png", "data": b64_payload}
        }]),
    );
    log.says("the pasted screenshot shows a cracked pipe");

    let (shown_b64, _) = desk.start("s-b64", log.named(json!({"prompt": "sweep the hall"})));
    let closed_b64 = desk.turn(&turn_b64);
    assert_eq!(closed_b64.end, "Incomplete", "{}", closed_b64.words);
    assert!(closed_b64.says(CUT), "{}", closed_b64.words);
    assert!(
        closed_b64.words.contains("five lamps so far"),
        "{}",
        closed_b64.words
    );
    assert!(
        !closed_b64.words.contains("cracked pipe") && !closed_b64.words.contains(b64_payload),
        "{}",
        closed_b64.words
    );
    let line_b64 = told(&shown_b64, &turn_b64).unwrap();
    assert!(
        line_b64.contains("five lamps so far")
            && !line_b64.contains("cracked pipe")
            && !line_b64.contains(b64_payload),
        "{line_b64}"
    );

    // Case 2: inline `data:` URI image block with no text, including its dropped-start end.
    let data_uri = "data:image/png;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    let log2 = desk.log("image-data-uri");
    let (_, turn_uri) = desk.start("s-uri", log2.named(json!({"prompt": "check the roof"})));
    log2.asks("check the roof");
    log2.says("west tiles are sound");
    log2.row(
        "user",
        json!([{
            "type": "image",
            "source": {"type": "url", "url": data_uri}
        }]),
    );
    log2.says("the data uri image shows damp timber");
    desk.hook("end", "s-uri", log2.named(json!({})));
    assert_eq!(desk.turn(&turn_uri).end, "Incomplete");

    desk.start("s-uri", log2.named(json!({"prompt": "water the beds"})));
    let closed_uri = desk.turn(&turn_uri);
    assert_eq!(closed_uri.end, "Incomplete", "{}", closed_uri.words);
    assert!(closed_uri.says(CUT), "{}", closed_uri.words);
    assert!(
        closed_uri.words.contains("west tiles are sound"),
        "{}",
        closed_uri.words
    );
    assert!(
        !closed_uri.words.contains("damp timber")
            && !closed_uri.words.contains("R0lGOD")
            && !closed_uri.words.contains("data:image"),
        "{}",
        closed_uri.words
    );

    let all_turns = desk.home.turns(&desk.room, 40).to_string();
    assert!(
        !all_turns.contains(b64_payload)
            && !all_turns.contains("R0lGOD")
            && !all_turns.contains("data:image"),
        "{all_turns}"
    );
}

#[test]
fn after_the_word_a_refused_start_then_other_words_do_not_complete_the_turn() {
    let mut desk = Desk::new();
    let secret = format!("sk-{}", "Gh61".repeat(12));

    // Online refused start after a goes-on word.
    let (_, turn_on) = desk.start("s-ref-on", json!({"prompt": "mend the gate"}));
    let (_, wrong) = desk.hook(
        "start",
        "s-ref-on",
        json!({"hook_event_name": "SessionStart", "source": "resume"}),
    );
    assert_eq!(wrong, "");
    let (_, err) = desk.hook(
        "start",
        "s-ref-on",
        json!({"prompt": format!("rotate {secret}")}),
    );
    assert!(err.contains(NOT_KEPT_WHOLE), "{err}");
    desk.hook(
        "end",
        "s-ref-on",
        json!({"asked": "other words", "said": "stray answer"}),
    );
    desk.hook(
        "end",
        "s-ref-on",
        json!({"last_assistant_message": "promptless stray"}),
    );
    let closed_on = desk.turn(&turn_on);
    assert_eq!(closed_on.end, "Incomplete", "{}", closed_on.words);
    assert!(closed_on.says(CUT), "{}", closed_on.words);
    assert!(
        !closed_on.words.contains("stray answer") && !closed_on.words.contains("promptless stray"),
        "{}",
        closed_on.words
    );

    // Offline refused start after a goes-on word (persisted to `sessions-interrupted`).
    let (_, turn_off) = desk.start("s-ref-off", json!({"prompt": "check the lock"}));
    let (_, wrong) = desk.hook(
        "start",
        "s-ref-off",
        json!({"prompt": "go on", "goes_on": true}),
    );
    assert_eq!(wrong, "");
    desk.home.stop();
    let (_, err) = desk.hook(
        "start",
        "s-ref-off",
        json!({"prompt": format!("rotate {secret}")}),
    );
    assert!(err.contains(NOT_KEPT_WHOLE), "{err}");
    desk.home.open();
    desk.hook(
        "end",
        "s-ref-off",
        json!({"asked": "go on", "said": "late goes-on answer"}),
    );
    desk.hook(
        "end",
        "s-ref-off",
        json!({"asked": "other words", "said": "other answer"}),
    );
    let still_open = desk.turn(&turn_off);
    assert_eq!(still_open.end, "Incomplete", "{}", still_open.words);
    assert!(
        !still_open.words.contains("late goes-on answer")
            && !still_open.words.contains("other answer"),
        "{}",
        still_open.words
    );
    desk.start("s-ref-off", json!({"prompt": "sweep the hall"}));
    let closed_off = desk.turn(&turn_off);
    assert_eq!(closed_off.end, "Incomplete", "{}", closed_off.words);
    assert!(closed_off.says(CUT), "{}", closed_off.words);
}

#[test]
fn after_the_word_a_dropped_start_then_other_words_do_not_complete_the_turn() {
    let desk = Desk::new();

    let log = desk.log("goes-on-dropped");
    let (_, turn_a) = desk.start("s-drop", log.named(json!({"prompt": "mend the gate"})));
    log.asks("mend the gate");
    log.says("the hinge is bent");
    let (_, wrong) = desk.hook(
        "start",
        "s-drop",
        log.named(json!({"prompt": "go on", "goes_on": true})),
    );
    assert_eq!(wrong, "");
    log.asks("go on");
    log.says("a new hinge is in");

    // Dropped start of another ask records a cut on the open mark and posts as its own turn.
    log.asks("paint the fence");
    log.says("the fence is painted");
    let (kept_b, _) = desk.hook("end", "s-drop", log.named(json!({})));
    let turn_b = kept_b.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_b, turn_a);
    assert_eq!(desk.turn(&turn_a).end, "Incomplete");

    // After the recorded cut, neither the goes-on words, nor other words, nor a promptless end
    // may complete the cut turn.
    desk.hook(
        "end",
        "s-drop",
        json!({"asked": "go on", "said": "late goes-on answer"}),
    );
    desk.hook(
        "end",
        "s-drop",
        json!({"asked": "something else", "said": "something else answer"}),
    );
    desk.hook(
        "end",
        "s-drop",
        json!({"last_assistant_message": "promptless stray"}),
    );
    let still_uncut_in_room = desk.turn(&turn_a);
    assert_eq!(
        still_uncut_in_room.end, "Incomplete",
        "{}",
        still_uncut_in_room.words
    );
    for forbidden in [
        "the fence is painted",
        "late goes-on answer",
        "something else answer",
        "promptless stray",
    ] {
        assert!(
            !still_uncut_in_room.words.contains(forbidden),
            "{forbidden}: {}",
            still_uncut_in_room.words
        );
    }

    // A later `--goes-on` does not revive the cut mark: it closes the cut turn and opens a new one.
    let (shown, next_turn) = desk.start(
        "s-drop",
        log.named(json!({"prompt": "check the yard", "goes_on": true})),
    );
    assert_ne!(next_turn, turn_a);
    let closed_a = desk.turn(&turn_a);
    assert_eq!(closed_a.end, "Incomplete", "{}", closed_a.words);
    assert!(closed_a.says(CUT), "{}", closed_a.words);
    assert!(
        closed_a.words.contains("the hinge is bent")
            && closed_a.words.contains("a new hinge is in"),
        "{}",
        closed_a.words
    );
    assert!(
        !closed_a.words.contains("the fence is painted"),
        "{}",
        closed_a.words
    );
    assert!(told(&shown, &turn_a).is_some(), "{shown}");
}

#[test]
fn after_a_recorded_cut_an_end_with_the_openings_own_words_does_not_complete_the_turn() {
    let desk = Desk::new();

    // Case 1: a later dropped-start ask repeating A's prompt does not complete cut turn A.
    let log1 = desk.log("cut-own-repeat");
    let (_, turn_a1) = desk.start(
        "s-own-repeat",
        log1.named(json!({"prompt": "mend the gate"})),
    );
    log1.asks("mend the gate");
    log1.says("the hinge is bent");
    log1.asks("paint the fence");
    log1.says("the fence is painted");
    let note_b1 = desk.note("s-own-repeat", "Fence painted");
    let (kept_b1, _) = desk.hook("end", "s-own-repeat", log1.named(json!({})));
    let turn_b1 = kept_b1.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_b1, turn_a1);
    assert!(
        fs::read_to_string(desk.mark_path("s-own-repeat"))
            .unwrap()
            .contains("cut ")
    );

    log1.asks("mend the gate");
    log1.says("repeated gate answer");
    let note_c1 = desk.note("s-own-repeat", "Repeated gate");
    let (kept_c1, _) = desk.hook("end", "s-own-repeat", log1.named(json!({})));
    let turn_c1 = kept_c1.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_c1, turn_a1);
    assert_eq!(desk.turn(&turn_c1).end, "Complete");
    assert_eq!(
        desk.turn(&turn_c1).wrote(),
        BTreeSet::from([note_c1.clone()])
    );
    let still_open_1 = desk.turn(&turn_a1);
    assert_eq!(still_open_1.end, "Incomplete", "{}", still_open_1.words);
    assert!(
        !still_open_1.words.contains("repeated gate answer")
            && !still_open_1.words.contains(&note_c1),
        "{}",
        still_open_1.words
    );
    assert!(
        fs::read_to_string(desk.mark_path("s-own-repeat"))
            .unwrap()
            .contains("cut ")
    );

    let (shown_d1, _) = desk.start(
        "s-own-repeat",
        log1.named(json!({"prompt": "sweep the hall"})),
    );
    let closed_a1 = desk.turn(&turn_a1);
    assert_eq!(closed_a1.end, "Incomplete", "{}", closed_a1.words);
    assert!(closed_a1.says(CUT), "{}", closed_a1.words);
    assert!(
        closed_a1.words.contains("the hinge is bent"),
        "{}",
        closed_a1.words
    );
    assert!(closed_a1.wrote().is_empty(), "{}", closed_a1.words);
    for forbidden in [
        "the fence is painted",
        "repeated gate answer",
        &note_b1,
        &note_c1,
    ] {
        assert!(
            !closed_a1.words.contains(forbidden),
            "{forbidden}: {}",
            closed_a1.words
        );
    }
    assert!(told(&shown_d1, &turn_a1).is_some(), "{shown_d1}");

    // Case 2: a `died` end carrying A's ask does not complete cut turn A or erase its mark/cut.
    let log2 = desk.log("cut-own-died");
    let (_, turn_a2) = desk.start(
        "s-own-died",
        log2.named(json!({"prompt": "check the roof"})),
    );
    log2.asks("check the roof");
    log2.says("west tiles are sound");
    log2.asks("trim the hedge");
    log2.says("hedge trimmed");
    desk.hook("end", "s-own-died", log2.named(json!({})));
    assert!(
        fs::read_to_string(desk.mark_path("s-own-died"))
            .unwrap()
            .contains("cut ")
    );

    let (out_d, err_d) = desk.hook(
        "end",
        "s-own-died",
        json!({"asked": "check the roof", "died": "exit code 137"}),
    );
    assert!(
        out_d.is_empty() && err_d.contains(HARNESS_DIED) && !err_d.contains(&turn_a2),
        "{out_d} {err_d}"
    );
    let still_open_2 = desk.turn(&turn_a2);
    assert_eq!(still_open_2.end, "Incomplete", "{}", still_open_2.words);
    assert!(
        !still_open_2.words.contains(DIED) && !still_open_2.words.contains("exit code 137"),
        "{}",
        still_open_2.words
    );
    assert!(
        fs::read_to_string(desk.mark_path("s-own-died"))
            .unwrap()
            .contains("cut ")
    );

    desk.start("s-own-died", log2.named(json!({"prompt": "lock the shed"})));
    let closed_a2 = desk.turn(&turn_a2);
    assert_eq!(closed_a2.end, "Incomplete", "{}", closed_a2.words);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(!closed_a2.words.contains(DIED), "{}", closed_a2.words);
    assert!(
        closed_a2.words.contains("west tiles are sound")
            && !closed_a2.words.contains("hedge trimmed"),
        "{}",
        closed_a2.words
    );

    // Case 3: a mark with no asks (`self.asks.is_none()`) and a recorded cut rejects ends too.
    let log3 = desk.log("cut-no-asks");
    let (_, turn_a3) = desk.start("s-no-asks", log3.named(json!({"prompt": "oil the latch"})));
    log3.asks("oil the latch");
    log3.says("latch oiled half way");
    log3.asks("sweep the steps");
    log3.says("steps swept");
    desk.hook("end", "s-no-asks", log3.named(json!({})));
    let mark_path_3 = desk.mark_path("s-no-asks");
    let stripped: String = fs::read_to_string(&mark_path_3)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("asks "))
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(stripped.contains("cut "), "{stripped}");
    fs::write(&mark_path_3, stripped).unwrap();

    desk.hook(
        "end",
        "s-no-asks",
        json!({"asked": "oil the latch", "said": "late latch answer"}),
    );
    desk.hook(
        "end",
        "s-no-asks",
        json!({"last_assistant_message": "promptless latch answer"}),
    );
    let still_open_3 = desk.turn(&turn_a3);
    assert_eq!(still_open_3.end, "Incomplete", "{}", still_open_3.words);
    assert!(
        !still_open_3.words.contains("late latch answer")
            && !still_open_3.words.contains("promptless latch answer"),
        "{}",
        still_open_3.words
    );
    assert!(fs::read_to_string(&mark_path_3).unwrap().contains("cut "));

    desk.start(
        "s-no-asks",
        log3.named(json!({"prompt": "close the shutters"})),
    );
    let closed_a3 = desk.turn(&turn_a3);
    assert_eq!(closed_a3.end, "Incomplete", "{}", closed_a3.words);
    assert!(closed_a3.says(CUT), "{}", closed_a3.words);
    assert!(
        closed_a3.words.contains("latch oiled half way")
            && !closed_a3.words.contains("steps swept")
            && !closed_a3.words.contains("late latch answer")
            && !closed_a3.words.contains("promptless latch answer"),
        "{}",
        closed_a3.words
    );

    // Case 4: A having gone on (`--goes-on`) keeps its earlier words when an end with A's opening
    // ask arrives after a recorded cut.
    let log4 = desk.log("cut-went-on-own");
    let (_, turn_a4) = desk.start(
        "s-went-on-own",
        log4.named(json!({"prompt": "mend the gate"})),
    );
    log4.asks("mend the gate");
    log4.says("first process words");
    let (_, wrong) = desk.hook(
        "start",
        "s-went-on-own",
        log4.named(json!({"prompt": "go on", "goes_on": true})),
    );
    assert_eq!(wrong, "");
    log4.asks("go on");
    log4.says("resumed process words");

    log4.asks("paint the fence");
    log4.says("fence painted");
    desk.hook("end", "s-went-on-own", log4.named(json!({})));
    assert!(
        fs::read_to_string(desk.mark_path("s-went-on-own"))
            .unwrap()
            .contains("cut ")
    );

    log4.asks("mend the gate");
    log4.says("stray repeat answer");
    let (kept_c4, _) = desk.hook("end", "s-went-on-own", log4.named(json!({})));
    let turn_c4 = kept_c4.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_c4, turn_a4);
    assert_eq!(desk.turn(&turn_a4).end, "Incomplete");
    assert!(
        fs::read_to_string(desk.mark_path("s-went-on-own"))
            .unwrap()
            .contains("cut ")
    );

    let (shown_d4, _) = desk.start(
        "s-went-on-own",
        log4.named(json!({"prompt": "water the beds"})),
    );
    let closed_a4 = desk.turn(&turn_a4);
    assert_eq!(closed_a4.end, "Incomplete", "{}", closed_a4.words);
    assert!(closed_a4.says(CUT), "{}", closed_a4.words);
    assert!(
        closed_a4.words.contains("first process words")
            && closed_a4.words.contains("resumed process words"),
        "{}",
        closed_a4.words
    );
    assert!(
        !closed_a4.words.contains("fence painted")
            && !closed_a4.words.contains("stray repeat answer"),
        "{}",
        closed_a4.words
    );
    let line_4 = told(&shown_d4, &turn_a4).unwrap();
    assert!(
        line_4.contains("first process words")
            && line_4.contains("resumed process words")
            && !line_4.contains("stray repeat answer"),
        "{line_4}"
    );

    // Case 5: the late end of an earlier cut turn cuts nothing on the open turn's mark, so the
    // open turn still completes by its own end; once it does, a later dropped-start ask carrying
    // those same words is a new ask and still cuts.
    let (_, turn_a5) = desk.start("s-late-cut", json!({"prompt": "mend the gate"}));
    let (shown_b5, turn_b5) = desk.start("s-late-cut", json!({"prompt": "paint the fence"}));
    assert!(told(&shown_b5, &turn_a5).is_some(), "{shown_b5}");
    let cut_a5 = desk.turn(&turn_a5);
    assert_eq!(cut_a5.end, "Incomplete", "{}", cut_a5.words);
    assert!(cut_a5.says(CUT), "{}", cut_a5.words);

    let (kept_late_5, _) = desk.hook(
        "end",
        "s-late-cut",
        json!({"asked": "mend the gate", "said": "late gate words"}),
    );
    let late_turn_5 = kept_late_5.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(late_turn_5, turn_a5);
    assert_ne!(late_turn_5, turn_b5);
    assert_eq!(desk.turn(&late_turn_5).end, "Complete");
    let still_cut_a5 = desk.turn(&turn_a5);
    assert_eq!(still_cut_a5.end, "Incomplete", "{}", still_cut_a5.words);
    assert!(
        still_cut_a5.says(CUT) && !still_cut_a5.words.contains("late gate words"),
        "{}",
        still_cut_a5.words
    );
    let mark_b5 = fs::read_to_string(desk.mark_path("s-late-cut")).unwrap();
    assert!(
        !mark_b5.contains("cut ") && !mark_b5.contains("mend the gate"),
        "{mark_b5}"
    );

    let (kept_b5, _) = desk.hook(
        "end",
        "s-late-cut",
        json!({"asked": "paint the fence", "said": "fence counted"}),
    );
    assert_eq!(kept_b5.split_whitespace().nth(2).unwrap(), turn_b5);
    let done_b5 = desk.turn(&turn_b5);
    assert_eq!(done_b5.end, "Complete", "{}", done_b5.words);
    assert!(
        done_b5.words.contains("fence counted") && !done_b5.words.contains("late gate words"),
        "{}",
        done_b5.words
    );
    assert!(!desk.mark_path("s-late-cut").exists());

    // With a transcript, a dropped-start ask repeating "mend the gate" after C's place cuts C.
    let log5 = desk.log("late-cut-c5");
    let (_, turn_c5) = desk.start(
        "s-late-cut",
        log5.named(json!({"prompt": "sweep the hall"})),
    );
    log5.asks("sweep the hall");
    log5.says("hall half swept");
    log5.asks("mend the gate");
    log5.says("new dropped gate ask");
    desk.hook("end", "s-late-cut", log5.named(json!({})));
    assert!(
        fs::read_to_string(desk.mark_path("s-late-cut"))
            .unwrap()
            .contains("cut ")
    );
    desk.hook(
        "end",
        "s-late-cut",
        json!({"asked": "sweep the hall", "said": "hall not completed"}),
    );
    let still_cut_c5 = desk.turn(&turn_c5);
    assert_eq!(still_cut_c5.end, "Incomplete", "{}", still_cut_c5.words);
    assert!(
        !still_cut_c5.words.contains("hall not completed"),
        "{}",
        still_cut_c5.words
    );
}

#[test]
fn a_dropped_start_whose_end_never_ran_cuts_the_turn_where_it_began() {
    let mut desk = Desk::new();

    // Case 1: timed boundary row (online); B's end never runs so `old_mark.cut` is None.
    let log1 = desk.log("no-end-timed");
    let (_, turn_a1) = desk.start("s-timed", log1.named(json!({"prompt": "count the lamps"})));
    log1.asks_at(&now_rfc3339_ms(), "count the lamps");
    log1.says("five lamps so far");
    let note_a1 = desk.note("s-timed", "Five lamps");
    thread::sleep(Duration::from_millis(2));
    let b_at1 = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(2));
    log1.asks_at(&b_at1, "mend the gate");
    log1.says("gate mended without end");
    let note_b1 = desk.note("s-timed", "Gate mended");
    assert!(
        !fs::read_to_string(desk.mark_path("s-timed"))
            .unwrap()
            .contains("cut ")
    );

    let (shown_c1, _) = desk.start("s-timed", log1.named(json!({"prompt": "sweep the hall"})));
    let closed_a1 = desk.turn(&turn_a1);
    assert_eq!(closed_a1.end, "Incomplete", "{}", closed_a1.words);
    assert!(closed_a1.says(CUT), "{}", closed_a1.words);
    assert!(
        closed_a1.words.contains("five lamps so far")
            && !closed_a1.words.contains("gate mended without end"),
        "{}",
        closed_a1.words
    );
    assert_eq!(closed_a1.wrote(), BTreeSet::from([note_a1.clone()]));
    assert!(!closed_a1.words.contains(&note_b1), "{}", closed_a1.words);
    let line_1 = told(&shown_c1, &turn_a1).unwrap();
    assert!(
        line_1.contains(&note_a1) && !line_1.contains(&note_b1),
        "{line_1}"
    );

    // Case 2: timed boundary row (offline/deferred); persisted record keeps B's start time.
    let log2 = desk.log("no-end-timed-offline");
    let (_, turn_a2) = desk.start(
        "s-timed-off",
        log2.named(json!({"prompt": "check the roof"})),
    );
    log2.asks_at(&now_rfc3339_ms(), "check the roof");
    log2.says("west tiles are sound");
    let note_a2 = desk.note("s-timed-off", "West tiles");
    thread::sleep(Duration::from_millis(2));
    let b_at2 = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(2));
    log2.asks_at(&b_at2, "paint the shed");
    log2.says("shed painted without end");
    let note_b2 = desk.note("s-timed-off", "Shed painted");

    desk.home.stop();
    let (_, err_off) = desk.hook(
        "start",
        "s-timed-off",
        log2.named(json!({"prompt": "water the beds"})),
    );
    assert!(!err_off.is_empty());
    desk.home.open();
    desk.start(
        "s-timed-off",
        log2.named(json!({"prompt": "lock the shed"})),
    );
    let closed_a2 = desk.turn(&turn_a2);
    assert_eq!(closed_a2.end, "Incomplete", "{}", closed_a2.words);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(
        closed_a2.words.contains("west tiles are sound")
            && !closed_a2.words.contains("shed painted without end"),
        "{}",
        closed_a2.words
    );
    assert_eq!(closed_a2.wrote(), BTreeSet::from([note_a2]));
    assert!(!closed_a2.words.contains(&note_b2), "{}", closed_a2.words);

    // Case 3: untimed boundary row with no timed rows of A fails closed (never u64::MAX).
    let log3 = desk.log("no-end-untimed");
    let (_, turn_a3) = desk.start("s-untimed", log3.named(json!({"prompt": "trim the ivy"})));
    log3.asks("trim the ivy");
    log3.says("east wall trimmed");
    log3.asks("oil the latch");
    log3.says("latch oiled without end");
    let note_b3 = desk.note("s-untimed", "Untimed B note");

    desk.start(
        "s-untimed",
        log3.named(json!({"prompt": "close the shutters"})),
    );
    let closed_a3 = desk.turn(&turn_a3);
    assert_eq!(closed_a3.end, "Incomplete", "{}", closed_a3.words);
    assert!(closed_a3.says(CUT), "{}", closed_a3.words);
    assert!(
        closed_a3.words.contains("east wall trimmed")
            && !closed_a3.words.contains("latch oiled without end"),
        "{}",
        closed_a3.words
    );
    assert!(closed_a3.wrote().is_empty(), "{}", closed_a3.words);
    assert!(!closed_a3.words.contains(&note_b3), "{}", closed_a3.words);

    // Case 4: untimed boundary row after a timed row of A books nothing after A's last timed row.
    let log4 = desk.log("no-end-untimed-after-a");
    let (_, turn_a4) = desk.start(
        "s-untimed-a",
        log4.named(json!({"prompt": "inspect the well"})),
    );
    log4.asks_at(&now_rfc3339_ms(), "inspect the well");
    let note_a4 = desk.note("s-untimed-a", "Well checked");
    thread::sleep(Duration::from_millis(2));
    log4.row_at(
        "assistant",
        &now_rfc3339_ms(),
        json!([{"type": "text", "text": "water is clear"}]),
    );
    thread::sleep(Duration::from_millis(2));
    log4.asks("repair the pump");
    log4.says("pump repaired without end");
    let note_b4 = desk.note("s-untimed-a", "Pump repaired");

    desk.start(
        "s-untimed-a",
        log4.named(json!({"prompt": "stack the wood"})),
    );
    let closed_a4 = desk.turn(&turn_a4);
    assert_eq!(closed_a4.end, "Incomplete", "{}", closed_a4.words);
    assert!(closed_a4.says(CUT), "{}", closed_a4.words);
    assert!(
        closed_a4.words.contains("water is clear")
            && !closed_a4.words.contains("pump repaired without end"),
        "{}",
        closed_a4.words
    );
    assert_eq!(closed_a4.wrote(), BTreeSet::from([note_a4]));
    assert!(!closed_a4.words.contains(&note_b4), "{}", closed_a4.words);
}

#[test]
fn an_image_prompt_with_only_empty_text_is_an_ask_boundary_and_completes_no_open_turn() {
    let desk = Desk::new();
    let b64_payload = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ";

    // Cases 1 & 2: `""` and `" "` text block beside a base64 image; dropped-start end never
    // completes open turn A, and records a cut instead.
    for (session, log_name, empty_text) in [
        ("s-img-empty", "image-empty-text", ""),
        ("s-img-space", "image-space-text", " "),
    ] {
        let log = desk.log(log_name);
        let (_, turn_a) = desk.start(session, log.named(json!({"prompt": "count the lamps"})));
        log.asks_at(&now_rfc3339_ms(), "count the lamps");
        log.says("five lamps so far");
        thread::sleep(Duration::from_millis(2));
        let b_at = now_rfc3339_ms();
        thread::sleep(Duration::from_millis(2));
        log.row_at(
            "user",
            &b_at,
            json!([
                {"type": "text", "text": empty_text},
                {
                    "type": "image",
                    "source": {"type": "base64", "media_type": "image/png", "data": b64_payload}
                }
            ]),
        );
        log.says("the pasted screenshot shows a cracked pipe");
        let note_b = desk.note(session, &format!("Cracked pipe {session}"));

        let (kept_b, _) = desk.hook("end", session, log.named(json!({})));
        let turn_b = kept_b.split_whitespace().nth(2).unwrap().to_owned();
        assert_ne!(turn_b, turn_a, "{session}");
        let kept_turn_b = desk.turn(&turn_b);
        assert_eq!(kept_turn_b.end, "Complete", "{}", kept_turn_b.words);
        assert!(
            kept_turn_b.words.contains("cracked pipe") && !kept_turn_b.words.contains(b64_payload),
            "{}",
            kept_turn_b.words
        );
        assert_eq!(kept_turn_b.wrote(), BTreeSet::from([note_b.clone()]));
        let still_open = desk.turn(&turn_a);
        assert_eq!(still_open.end, "Incomplete", "{}", still_open.words);
        assert!(
            !still_open.words.contains("cracked pipe") && !still_open.words.contains(&note_b),
            "{}",
            still_open.words
        );

        let (shown_c, _) = desk.start(session, log.named(json!({"prompt": "sweep the hall"})));
        let closed_a = desk.turn(&turn_a);
        assert_eq!(closed_a.end, "Incomplete", "{}", closed_a.words);
        assert!(closed_a.says(CUT), "{}", closed_a.words);
        assert!(
            closed_a.words.contains("five lamps so far"),
            "{}",
            closed_a.words
        );
        assert!(closed_a.wrote().is_empty(), "{}", closed_a.words);
        assert!(
            !closed_a.words.contains("cracked pipe")
                && !closed_a.words.contains(&note_b)
                && !closed_a.words.contains(b64_payload),
            "{}",
            closed_a.words
        );
        let line = told(&shown_c, &turn_a).unwrap();
        assert!(
            line.contains("five lamps so far")
                && !line.contains("cracked pipe")
                && !line.contains(&note_b)
                && !line.contains(b64_payload),
            "{line}"
        );
    }

    // Case 3: whitespace-only text beside a base64 image is also a boundary when B's end never runs.
    let log3 = desk.log("image-ws-no-end");
    let (_, turn_a3) = desk.start("s-img-ws", log3.named(json!({"prompt": "check the roof"})));
    log3.asks_at(&now_rfc3339_ms(), "check the roof");
    log3.says("west tiles are sound");
    let note_a3 = desk.note("s-img-ws", "West tiles");
    thread::sleep(Duration::from_millis(2));
    let b_at3 = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(2));
    log3.row_at(
        "user",
        &b_at3,
        json!([
            {"type": "text", "text": " \t\n"},
            {
                "type": "image",
                "source": {"type": "base64", "media_type": "image/png", "data": b64_payload}
            }
        ]),
    );
    log3.says("untold screenshot answer");
    let note_b3 = desk.note("s-img-ws", "Untold screenshot note");

    desk.start("s-img-ws", log3.named(json!({"prompt": "water the beds"})));
    let closed_a3 = desk.turn(&turn_a3);
    assert_eq!(closed_a3.end, "Incomplete", "{}", closed_a3.words);
    assert!(closed_a3.says(CUT), "{}", closed_a3.words);
    assert!(
        closed_a3.words.contains("west tiles are sound"),
        "{}",
        closed_a3.words
    );
    assert_eq!(closed_a3.wrote(), BTreeSet::from([note_a3]));
    assert!(
        !closed_a3.words.contains("untold screenshot answer")
            && !closed_a3.words.contains(&note_b3)
            && !closed_a3.words.contains(b64_payload),
        "{}",
        closed_a3.words
    );

    let all_turns = desk.home.turns(&desk.room, 40).to_string();
    assert!(!all_turns.contains(b64_payload), "{all_turns}");
}

#[test]
fn a_new_dropped_start_ask_repeating_a_cut_turns_words_cuts_the_open_turn() {
    let desk = Desk::new();
    let secret = format!("sk-{}", "Ef59".repeat(12));

    for (kind, with_goes_on, repeated_ask) in [
        ("prompt", false, "mend the gate"),
        ("goes-on", true, "go on"),
    ] {
        for end_kind in ["b-prompt", "promptless", "died", "revive-only"] {
            let session = format!("s-repeat-{kind}-{end_kind}");
            let log = desk.log(&format!("repeat-{kind}-{end_kind}"));

            let (_, turn_a) = desk.start(&session, log.named(json!({"prompt": "mend the gate"})));
            log.asks_at(&now_rfc3339_ms(), "mend the gate");
            log.says("gate hinge half mended");
            if with_goes_on {
                let (_, wrong) = desk.hook(
                    "start",
                    &session,
                    log.named(json!({"prompt": "go on", "goes_on": true})),
                );
                assert_eq!(wrong, "");
                log.asks_at(&now_rfc3339_ms(), "go on");
                log.says("gate bolt aligned");
            }

            // B's start cuts A cleanly (no late end of A ever runs).
            let (shown_b, turn_b) =
                desk.start(&session, log.named(json!({"prompt": "paint the fence"})));
            assert!(told(&shown_b, &turn_a).is_some(), "{session}: {shown_b}");

            log.asks_at(&now_rfc3339_ms(), "paint the fence");
            log.says("west fence half painted");
            let note_b = desk.note(&session, &format!("West fence {session}"));
            thread::sleep(Duration::from_millis(5));
            let c_at = now_rfc3339_ms();
            thread::sleep(Duration::from_millis(5));

            // New dropped-start ask C repeats A's prompt (or A's `--goes-on` word "go on") after
            // B's opening, writes a note, and books nothing because its answer is restricted.
            log.asks_at(&c_at, repeated_ask);
            log.says(&format!("c private repeat answer {secret}"));
            let note_c = desk.note(&session, &format!("C repeat note {session}"));
            let (c_out, c_err) = desk.hook("end", &session, log.named(json!({})));
            assert!(c_out.contains(NOT_KEPT_WHOLE), "{session}: {c_out} {c_err}");
            assert!(!c_out.contains(&secret) && !c_err.contains(&secret));

            let mark_after_c = fs::read_to_string(desk.mark_path(&session)).unwrap();
            assert!(
                mark_after_c.contains("cut ") && mark_after_c.contains("cut-log "),
                "{session}: {mark_after_c}"
            );

            match end_kind {
                "b-prompt" => {
                    desk.hook(
                        "end",
                        &session,
                        json!({"asked": "paint the fence", "said": "late fence answer"}),
                    );
                }
                "promptless" => {
                    desk.hook(
                        "end",
                        &session,
                        json!({"last_assistant_message": "promptless fence answer"}),
                    );
                }
                "died" => {
                    let (out_d, err_d) = desk.hook(
                        "end",
                        &session,
                        json!({"asked": "paint the fence", "died": "exit code 137"}),
                    );
                    assert!(
                        out_d.is_empty()
                            && err_d.contains(HARNESS_DIED)
                            && !err_d.contains(&turn_b),
                        "{session}: {out_d} {err_d}"
                    );
                }
                "revive-only" => {}
                _ => unreachable!(),
            }

            let still_open_b = desk.turn(&turn_b);
            assert_eq!(
                still_open_b.end, "Incomplete",
                "{session}: {}",
                still_open_b.words
            );
            for forbidden in [
                "late fence answer",
                "promptless fence answer",
                DIED,
                "exit code 137",
                "c private repeat answer",
                &secret,
                &note_c,
            ] {
                assert!(
                    !still_open_b.words.contains(forbidden),
                    "{session} ({forbidden}): {}",
                    still_open_b.words
                );
            }
            assert!(
                fs::read_to_string(desk.mark_path(&session))
                    .unwrap()
                    .contains("cut "),
                "{session}"
            );

            // A subsequent `--goes-on` start must not revive B; it closes B as CUT with only B's
            // own words and note, and opens a fresh turn D.
            let (shown_d, turn_d) = desk.start(
                &session,
                log.named(json!({"prompt": "continue painting", "goes_on": true})),
            );
            assert_ne!(turn_d, turn_b, "{session}");
            let closed_b = desk.turn(&turn_b);
            assert_eq!(closed_b.end, "Incomplete", "{session}: {}", closed_b.words);
            assert!(closed_b.says(CUT), "{session}: {}", closed_b.words);
            assert!(
                closed_b.words.contains("west fence half painted"),
                "{session}: {}",
                closed_b.words
            );
            assert_eq!(
                closed_b.wrote(),
                BTreeSet::from([note_b.clone()]),
                "{session}: {}",
                closed_b.words
            );
            for forbidden in [
                "late fence answer",
                "promptless fence answer",
                DIED,
                "exit code 137",
                "c private repeat answer",
                &secret,
                &note_c,
            ] {
                assert!(
                    !closed_b.words.contains(forbidden),
                    "{session} ({forbidden}): {}",
                    closed_b.words
                );
            }
            let line_b = told(&shown_d, &turn_b).unwrap();
            assert!(
                line_b.contains("west fence half painted")
                    && line_b.contains(&note_b)
                    && !line_b.contains(&note_c)
                    && !line_b.contains("c private repeat answer")
                    && !line_b.contains(&secret),
                "{session}: {line_b}"
            );

            // The next turn completes cleanly, with no `sessions-cut` folder created.
            log.asks_at(&now_rfc3339_ms(), "continue painting");
            log.says("fence finished");
            let (kept_d, _) = desk.hook("end", &session, log.named(json!({})));
            assert_eq!(
                kept_d.split_whitespace().nth(2).unwrap(),
                turn_d,
                "{session}: {kept_d}"
            );
            assert_eq!(desk.turn(&turn_d).end, "Complete", "{session}");
            assert!(!desk.seat.folder.join("sessions-cut").exists(), "{session}");
        }
    }
}

#[test]
fn a_late_end_of_a_cut_turn_still_cuts_nothing_when_its_row_stands_before_the_open_turn() {
    let desk = Desk::new();

    // Case 1: A's row stands before B's opening in the transcript handed to A's late end.
    let log1 = desk.log("late-before-open");
    let (_, turn_a1) = desk.start("s-late-log", log1.named(json!({"prompt": "mend the gate"})));
    log1.asks_at(&now_rfc3339_ms(), "mend the gate");
    log1.says("gate hinge half mended");

    let (shown_b1, turn_b1) = desk.start(
        "s-late-log",
        log1.named(json!({"prompt": "paint the fence"})),
    );
    assert!(told(&shown_b1, &turn_a1).is_some(), "{shown_b1}");

    // A's late process appends only its tail; no user ask row stands after B's opening.
    log1.says("late gate tail");
    let (kept_late1, _) = desk.hook("end", "s-late-log", log1.named(json!({})));
    let turn_late1 = kept_late1.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_late1, turn_a1);
    assert_ne!(turn_late1, turn_b1);
    assert_eq!(desk.turn(&turn_late1).end, "Complete");
    let mark_b1 = fs::read_to_string(desk.mark_path("s-late-log")).unwrap();
    assert!(
        !mark_b1.contains("cut ") && !mark_b1.contains("cut-log "),
        "{mark_b1}"
    );
    let closed_a1 = desk.turn(&turn_a1);
    assert_eq!(closed_a1.end, "Incomplete", "{}", closed_a1.words);
    assert!(
        closed_a1.says(CUT) && !closed_a1.words.contains("late gate tail"),
        "{}",
        closed_a1.words
    );

    log1.asks_at(&now_rfc3339_ms(), "paint the fence");
    log1.says("fence painted");
    let (kept_b1, _) = desk.hook("end", "s-late-log", log1.named(json!({})));
    assert_eq!(kept_b1.split_whitespace().nth(2).unwrap(), turn_b1);
    let done_b1 = desk.turn(&turn_b1);
    assert_eq!(done_b1.end, "Complete", "{}", done_b1.words);
    assert!(
        done_b1.words.contains("fence painted") && !done_b1.words.contains("late gate tail"),
        "{}",
        done_b1.words
    );
    assert!(!desk.mark_path("s-late-log").exists());

    // Case 2: B has already written its own row to the transcript; A's late `died` end handing
    // that transcript sees A's row before B's opening and no later ask after B, so B is uncut.
    let log2 = desk.log("late-before-open-b-written");
    let (_, turn_a2) = desk.start(
        "s-late-died",
        log2.named(json!({"prompt": "mend the gate"})),
    );
    log2.asks_at(&now_rfc3339_ms(), "mend the gate");
    log2.says("gate half mended");

    let (shown_b2, turn_b2) = desk.start(
        "s-late-died",
        log2.named(json!({"prompt": "paint the fence"})),
    );
    assert!(told(&shown_b2, &turn_a2).is_some(), "{shown_b2}");
    log2.asks_at(&now_rfc3339_ms(), "paint the fence");
    log2.says("fence painted");

    desk.hook(
        "end",
        "s-late-died",
        log2.named(json!({"asked": "mend the gate", "died": "interrupted"})),
    );
    let mark_b2 = fs::read_to_string(desk.mark_path("s-late-died")).unwrap();
    assert!(
        !mark_b2.contains("cut ") && !mark_b2.contains("cut-log "),
        "{mark_b2}"
    );

    let (kept_b2, _) = desk.hook("end", "s-late-died", log2.named(json!({})));
    assert_eq!(kept_b2.split_whitespace().nth(2).unwrap(), turn_b2);
    assert_eq!(desk.turn(&turn_b2).end, "Complete");
    assert!(!desk.mark_path("s-late-died").exists());

    // Case 3 (Rule C, without a transcript): no digest ties or consumes anything; neither
    // contradicting end without a transcript cuts B, both are turns of their own, and B completes
    // on its own end later.
    let log3 = desk.log("late-before-open-once");
    let (_, turn_a3) = desk.start(
        "s-late-once",
        log3.named(json!({"prompt": "mend the gate"})),
    );
    log3.asks_at(&now_rfc3339_ms(), "mend the gate");
    log3.says("gate part 1");
    let (_, wrong) = desk.hook(
        "start",
        "s-late-once",
        log3.named(json!({"prompt": "go on", "goes_on": true})),
    );
    assert_eq!(wrong, "");
    log3.asks_at(&now_rfc3339_ms(), "go on");
    log3.says("gate part 2");

    let (shown_b3, turn_b3) = desk.start(
        "s-late-once",
        log3.named(json!({"prompt": "paint the fence"})),
    );
    assert!(told(&shown_b3, &turn_a3).is_some(), "{shown_b3}");
    assert!(!desk.seat.folder.join("sessions-cut").exists());
    log3.asks_at(&now_rfc3339_ms(), "paint the fence");
    log3.says("fence work");
    let mark_before_3 = fs::read_to_string(desk.mark_path("s-late-once")).unwrap();

    for (asked, said) in [
        ("go on", "late goes-on tail"),
        ("mend the gate", "second stray gate"),
    ] {
        let (kept_stray, _) =
            desk.hook("end", "s-late-once", json!({"asked": asked, "said": said}));
        let stray_turn = kept_stray.split_whitespace().nth(2).unwrap().to_owned();
        assert_ne!(stray_turn, turn_b3);
        assert_eq!(desk.turn(&stray_turn).end, "Complete");
        assert_eq!(
            fs::read_to_string(desk.mark_path("s-late-once")).unwrap(),
            mark_before_3,
            "without a transcript, contradicting ends must leave the open mark untouched"
        );
    }

    let (kept_b3, _) = desk.hook(
        "end",
        "s-late-once",
        json!({"asked": "paint the fence", "said": "fence finished"}),
    );
    assert_eq!(kept_b3.split_whitespace().nth(2).unwrap(), turn_b3);
    let done_b3 = desk.turn(&turn_b3);
    assert_eq!(done_b3.end, "Complete", "{}", done_b3.words);
    assert!(
        done_b3.words.contains("fence finished"),
        "{}",
        done_b3.words
    );
    assert!(!desk.mark_path("s-late-once").exists());
    assert!(!desk.seat.folder.join("sessions-cut").exists());
}

#[test]
fn a_new_ask_of_a_cut_turns_words_whose_start_was_dropped_is_its_own_turn_and_loses_no_word() {
    let desk = Desk::new();

    // Subcase 1 (23:37 hole): turn A cut by start B, then a new ask C repeating A's exact words
    // whose start was dropped. By transcript order (Rule A), C is its own Complete turn losing no
    // word (I1), A stays cut/uncompleted (I2), and B is cut where C began (I2).
    let log1 = desk.log("hole-2337-other-open");
    let (_, turn_a1) = desk.start("s-hole-1", log1.named(json!({"prompt": "mend the gate"})));
    log1.asks_at(&now_rfc3339_ms(), "mend the gate");
    log1.says("gate hinge half mended");
    let note_a1 = desk.note("s-hole-1", "Gate half mended");

    let (shown_b1, turn_b1) =
        desk.start("s-hole-1", log1.named(json!({"prompt": "paint the fence"})));
    assert!(told(&shown_b1, &turn_a1).is_some(), "{shown_b1}");
    log1.asks_at(&now_rfc3339_ms(), "paint the fence");
    log1.says("west fence half painted");
    let note_b1 = desk.note("s-hole-1", "Fence half painted");
    thread::sleep(Duration::from_millis(4));
    let c_at1 = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(4));

    log1.asks_at(&c_at1, "mend the gate");
    log1.says("gate latch finished cleanly");
    let note_c1 = desk.note("s-hole-1", "Gate latch finished");
    let (kept_c1, err_c1) = desk.hook("end", "s-hole-1", log1.named(json!({})));
    assert!(err_c1.contains("it closes none"), "{err_c1}");
    let turn_c1 = kept_c1.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_c1, turn_a1);
    assert_ne!(turn_c1, turn_b1);
    let done_c1 = desk.turn(&turn_c1);
    assert_eq!(done_c1.end, "Complete", "{}", done_c1.words);
    assert!(
        done_c1.words.contains("gate latch finished cleanly"),
        "{}",
        done_c1.words
    );
    assert_eq!(done_c1.wrote(), BTreeSet::from([note_c1.clone()]));

    let cut_a1 = desk.turn(&turn_a1);
    assert_eq!(cut_a1.end, "Incomplete", "{}", cut_a1.words);
    assert!(cut_a1.says(CUT), "{}", cut_a1.words);
    assert_eq!(cut_a1.wrote(), BTreeSet::from([note_a1]));
    assert!(!cut_a1.words.contains("gate latch finished cleanly"));

    assert!(
        fs::read_to_string(desk.mark_path("s-hole-1"))
            .unwrap()
            .contains("cut ")
    );
    let (shown_d1, _) = desk.start("s-hole-1", log1.named(json!({"prompt": "sweep the hall"})));
    assert!(told(&shown_d1, &turn_b1).is_some(), "{shown_d1}");
    let cut_b1 = desk.turn(&turn_b1);
    assert_eq!(cut_b1.end, "Incomplete", "{}", cut_b1.words);
    assert!(cut_b1.says(CUT), "{}", cut_b1.words);
    assert!(cut_b1.words.contains("west fence half painted"));
    assert_eq!(cut_b1.wrote(), BTreeSet::from([note_b1]));
    assert!(
        !cut_b1.words.contains("gate latch finished cleanly") && !cut_b1.words.contains(&note_c1),
        "{}",
        cut_b1.words
    );

    // I1: C's words stand in exactly one kept turn across the room.
    let turns = desk.home.turns(&desk.room, 40)["turns"].take();
    let c_hits = turns
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t.to_string().contains("gate latch finished cleanly"))
        .count();
    assert_eq!(c_hits, 1, "{turns}");

    // Subcase 2: equal words ("go on") across A (cut), B (open), and dropped-start C.
    let log2 = desk.log("hole-2337-equal-open");
    let (_, turn_a2) = desk.start("s-hole-2", log2.named(json!({"prompt": "go on"})));
    log2.asks_at(&now_rfc3339_ms(), "go on");
    log2.says("first go-on partial");

    let (shown_b2, turn_b2) = desk.start("s-hole-2", log2.named(json!({"prompt": "go on"})));
    assert!(told(&shown_b2, &turn_a2).is_some(), "{shown_b2}");
    log2.asks_at(&now_rfc3339_ms(), "go on");
    log2.says("second go-on partial");
    thread::sleep(Duration::from_millis(4));
    let c_at2 = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(4));

    log2.asks_at(&c_at2, "go on");
    log2.says("third go-on answer");
    let (kept_c2, err_c2) = desk.hook("end", "s-hole-2", log2.named(json!({})));
    assert!(err_c2.contains("it closes none"), "{err_c2}");
    let turn_c2 = kept_c2.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_c2, turn_a2);
    assert_ne!(turn_c2, turn_b2);
    assert_eq!(desk.turn(&turn_c2).end, "Complete");
    assert!(desk.turn(&turn_c2).words.contains("third go-on answer"));
    assert_eq!(desk.turn(&turn_b2).end, "Incomplete");
    assert!(!desk.turn(&turn_b2).words.contains("third go-on answer"));
    assert!(
        fs::read_to_string(desk.mark_path("s-hole-2"))
            .unwrap()
            .contains("cut ")
    );

    let (shown_d2, _) = desk.start("s-hole-2", log2.named(json!({"prompt": "finish up"})));
    assert!(told(&shown_d2, &turn_b2).is_some(), "{shown_d2}");
    let cut_b2 = desk.turn(&turn_b2);
    assert_eq!(cut_b2.end, "Incomplete", "{}", cut_b2.words);
    assert!(cut_b2.says(CUT), "{}", cut_b2.words);
    assert!(
        cut_b2.words.contains("second go-on partial")
            && !cut_b2.words.contains("first go-on partial")
            && !cut_b2.words.contains("third go-on answer"),
        "{}",
        cut_b2.words
    );

    // Subcase 3: A cut on its mark by dropped-start B, then dropped-start C of A's same words.
    let log3 = desk.log("hole-2337-mark-cut");
    let (_, turn_a3) = desk.start("s-hole-3", log3.named(json!({"prompt": "mend the gate"})));
    log3.asks("mend the gate");
    log3.says("gate started");
    log3.asks("paint the fence");
    log3.says("fence painted");
    let (kept_b3, _) = desk.hook("end", "s-hole-3", log3.named(json!({})));
    let turn_b3 = kept_b3.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_b3, turn_a3);
    assert!(
        fs::read_to_string(desk.mark_path("s-hole-3"))
            .unwrap()
            .contains("cut ")
    );

    log3.asks("mend the gate");
    log3.says("repeated gate complete");
    let (kept_c3, _) = desk.hook("end", "s-hole-3", log3.named(json!({})));
    let turn_c3 = kept_c3.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(turn_c3, turn_a3);
    assert_ne!(turn_c3, turn_b3);
    let done_c3 = desk.turn(&turn_c3);
    assert_eq!(done_c3.end, "Complete", "{}", done_c3.words);
    assert!(done_c3.words.contains("repeated gate complete"));
    let still_a3 = desk.turn(&turn_a3);
    assert_eq!(still_a3.end, "Incomplete", "{}", still_a3.words);
    assert!(!still_a3.words.contains("repeated gate complete"));
}

#[test]
fn two_asks_of_equal_words_with_both_starts_kept_each_end_completes_its_own() {
    let desk = Desk::new();

    // Case 1: two sequential turns with identical words ("go on"), both starts kept.
    let log1 = desk.log("equal-sequential");
    let (_, turn_1) = desk.start("s-eq-1", log1.named(json!({"prompt": "go on"})));
    log1.asks("go on");
    log1.says("first go-on answer");
    let note_1 = desk.note("s-eq-1", "First go-on");
    let (kept_1, err_1) = desk.hook("end", "s-eq-1", log1.named(json!({})));
    assert_eq!(err_1, "");
    assert_eq!(kept_1.split_whitespace().nth(2).unwrap(), turn_1);
    assert!(!desk.mark_path("s-eq-1").exists());

    let (_, turn_2) = desk.start("s-eq-1", log1.named(json!({"prompt": "go on"})));
    assert_ne!(turn_2, turn_1);
    log1.asks("go on");
    log1.says("second go-on answer");
    let note_2 = desk.note("s-eq-1", "Second go-on");
    let (kept_2, err_2) = desk.hook("end", "s-eq-1", log1.named(json!({})));
    assert_eq!(err_2, "");
    assert_eq!(kept_2.split_whitespace().nth(2).unwrap(), turn_2);
    assert!(!desk.mark_path("s-eq-1").exists());

    let done_1 = desk.turn(&turn_1);
    let done_2 = desk.turn(&turn_2);
    assert_eq!(done_1.end, "Complete", "{}", done_1.words);
    assert_eq!(done_2.end, "Complete", "{}", done_2.words);
    assert!(
        done_1.words.contains("first go-on answer")
            && !done_1.words.contains("second go-on answer"),
        "{}",
        done_1.words
    );
    assert!(
        done_2.words.contains("second go-on answer")
            && !done_2.words.contains("first go-on answer"),
        "{}",
        done_2.words
    );
    assert_eq!(done_1.wrote(), BTreeSet::from([note_1]));
    assert_eq!(done_2.wrote(), BTreeSet::from([note_2]));

    // Case 2: turn 1 goes on with the same words ("go on"), completes, then turn 2 asks "go on".
    let log2 = desk.log("equal-went-on-then-second");
    let (_, turn_g1) = desk.start("s-eq-2", log2.named(json!({"prompt": "go on"})));
    log2.asks("go on");
    log2.says("turn one part one");
    let (_, wrong) = desk.hook(
        "start",
        "s-eq-2",
        log2.named(json!({"prompt": "go on", "goes_on": true})),
    );
    assert_eq!(wrong, "");
    log2.asks("go on");
    log2.says("turn one part two");
    let (kept_g1, _) = desk.hook("end", "s-eq-2", log2.named(json!({})));
    assert_eq!(kept_g1.split_whitespace().nth(2).unwrap(), turn_g1);
    let done_g1 = desk.turn(&turn_g1);
    assert_eq!(done_g1.end, "Complete", "{}", done_g1.words);
    assert!(
        done_g1.words.contains("turn one part one") && done_g1.words.contains("turn one part two"),
        "{}",
        done_g1.words
    );

    let (_, turn_g2) = desk.start("s-eq-2", log2.named(json!({"prompt": "go on"})));
    assert_ne!(turn_g2, turn_g1);
    log2.asks("go on");
    log2.says("turn two only");
    let (kept_g2, _) = desk.hook("end", "s-eq-2", log2.named(json!({})));
    assert_eq!(kept_g2.split_whitespace().nth(2).unwrap(), turn_g2);
    let done_g2 = desk.turn(&turn_g2);
    assert_eq!(done_g2.end, "Complete", "{}", done_g2.words);
    assert!(
        done_g2.words.contains("turn two only")
            && !done_g2.words.contains("turn one part one")
            && !done_g2.words.contains("turn one part two"),
        "{}",
        done_g2.words
    );

    // Case 3: turn 1 cut by turn 2 of equal words; turn 2's end completes turn 2 alone.
    let log3 = desk.log("equal-cut-then-second");
    let (_, turn_c1) = desk.start("s-eq-3", log3.named(json!({"prompt": "go on"})));
    log3.asks("go on");
    log3.says("cut first part");
    let (shown_c2, turn_c2) = desk.start("s-eq-3", log3.named(json!({"prompt": "go on"})));
    assert!(told(&shown_c2, &turn_c1).is_some(), "{shown_c2}");
    log3.asks("go on");
    log3.says("finished second part");
    let (kept_c2, _) = desk.hook("end", "s-eq-3", log3.named(json!({})));
    assert_eq!(kept_c2.split_whitespace().nth(2).unwrap(), turn_c2);
    let cut_c1 = desk.turn(&turn_c1);
    let done_c2 = desk.turn(&turn_c2);
    assert_eq!(cut_c1.end, "Incomplete", "{}", cut_c1.words);
    assert!(cut_c1.says(CUT) && cut_c1.words.contains("cut first part"));
    assert_eq!(done_c2.end, "Complete", "{}", done_c2.words);
    assert!(
        done_c2.words.contains("finished second part") && !done_c2.words.contains("cut first part"),
        "{}",
        done_c2.words
    );
}

#[test]
fn a_late_end_of_a_cut_turn_while_a_newer_turn_is_open_neither_cuts_nor_completes_it() {
    let desk = Desk::new();

    // Case 1 (with transcript, different words): A's ask stands before B's place.
    let log1 = desk.log("late-diff-words");
    let (_, turn_a1) = desk.start("s-late-1", log1.named(json!({"prompt": "mend the gate"})));
    log1.asks("mend the gate");
    log1.says("gate half mended");
    let (shown_b1, turn_b1) =
        desk.start("s-late-1", log1.named(json!({"prompt": "paint the fence"})));
    assert!(told(&shown_b1, &turn_a1).is_some(), "{shown_b1}");
    let mark_b1_before = fs::read_to_string(desk.mark_path("s-late-1")).unwrap();

    log1.says("late gate tail");
    let (kept_late1, _) = desk.hook("end", "s-late-1", log1.named(json!({})));
    let late_turn1 = kept_late1.split_whitespace().nth(2).unwrap().to_owned();
    assert_ne!(late_turn1, turn_a1);
    assert_ne!(late_turn1, turn_b1);
    assert_eq!(desk.turn(&late_turn1).end, "Complete");
    assert!(desk.turn(&late_turn1).words.contains("late gate tail"));
    // I3: B's open mark is untouched byte-for-byte; I2: B stays Incomplete.
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-late-1")).unwrap(),
        mark_b1_before
    );
    assert_eq!(desk.turn(&turn_b1).end, "Incomplete");

    log1.asks("paint the fence");
    log1.says("fence painted cleanly");
    let (kept_b1, _) = desk.hook("end", "s-late-1", log1.named(json!({})));
    assert_eq!(kept_b1.split_whitespace().nth(2).unwrap(), turn_b1);
    let done_b1 = desk.turn(&turn_b1);
    assert_eq!(done_b1.end, "Complete", "{}", done_b1.words);
    assert!(
        done_b1.words.contains("fence painted cleanly")
            && !done_b1.words.contains("late gate tail"),
        "{}",
        done_b1.words
    );

    // Case 2 (with transcript, EQUAL words "go on"): even with identical words, A's ask stands
    // before B's place, so A's late end neither cuts nor completes B (equal words never tie).
    let log2 = desk.log("late-equal-words");
    let (_, turn_a2) = desk.start("s-late-2", log2.named(json!({"prompt": "go on"})));
    log2.asks("go on");
    log2.says("first go-on work");
    let (shown_b2, turn_b2) = desk.start("s-late-2", log2.named(json!({"prompt": "go on"})));
    assert!(told(&shown_b2, &turn_a2).is_some(), "{shown_b2}");
    let mark_b2_before = fs::read_to_string(desk.mark_path("s-late-2")).unwrap();

    // First with unchanged transcript length (end_bytes == mark.log.bytes), then with a late tail.
    for tail in [None, Some("late first go-on tail")] {
        if let Some(words) = tail {
            log2.says(words);
        }
        let (kept_late2, _) = desk.hook("end", "s-late-2", log2.named(json!({})));
        let late_turn2 = kept_late2.split_whitespace().nth(2).unwrap().to_owned();
        assert_ne!(late_turn2, turn_a2);
        assert_ne!(late_turn2, turn_b2);
        assert_eq!(desk.turn(&late_turn2).end, "Complete");
        assert_eq!(
            fs::read_to_string(desk.mark_path("s-late-2")).unwrap(),
            mark_b2_before,
            "late end standing before B's place must not touch B's mark"
        );
        assert_eq!(desk.turn(&turn_b2).end, "Incomplete");
    }

    log2.asks("go on");
    log2.says("real second go-on answer");
    let (kept_b2, _) = desk.hook("end", "s-late-2", log2.named(json!({})));
    assert_eq!(kept_b2.split_whitespace().nth(2).unwrap(), turn_b2);
    let done_b2 = desk.turn(&turn_b2);
    assert_eq!(done_b2.end, "Complete", "{}", done_b2.words);
    assert!(
        done_b2.words.contains("real second go-on answer")
            && !done_b2.words.contains("late first go-on tail"),
        "{}",
        done_b2.words
    );

    // Case 3 (late `died` end after B wrote its ask, Rule B refusal): words contradict B's opening,
    // so B is neither cut nor completed and completes cleanly on its own end.
    let log3 = desk.log("late-died-after-b");
    let (_, turn_a3) = desk.start("s-late-3", log3.named(json!({"prompt": "mend the gate"})));
    log3.asks("mend the gate");
    log3.says("gate started");
    let (shown_b3, turn_b3) =
        desk.start("s-late-3", log3.named(json!({"prompt": "paint the fence"})));
    assert!(told(&shown_b3, &turn_a3).is_some(), "{shown_b3}");
    let mark_b3_before = fs::read_to_string(desk.mark_path("s-late-3")).unwrap();
    log3.asks("paint the fence");
    log3.says("fence complete");

    let (_, err_d3) = desk.hook(
        "end",
        "s-late-3",
        log3.named(json!({"asked": "mend the gate", "died": "interrupted"})),
    );
    assert!(
        err_d3.contains(HARNESS_DIED) && !err_d3.contains(&turn_b3),
        "{err_d3}"
    );
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-late-3")).unwrap(),
        mark_b3_before
    );
    assert_eq!(desk.turn(&turn_b3).end, "Incomplete");
    let (kept_b3, _) = desk.hook("end", "s-late-3", log3.named(json!({})));
    assert_eq!(kept_b3.split_whitespace().nth(2).unwrap(), turn_b3);
    assert_eq!(desk.turn(&turn_b3).end, "Complete");
}

#[test]
fn with_no_transcript_an_end_that_meets_a_cut_mark_or_other_words_is_a_turn_of_its_own_and_the_open_turn_ends_later()
 {
    let desk = Desk::new();

    // Arm 1: no transcript handed, contradicting words meet an open mark (both when start had no
    // transcript and when start had one): the end is its own Complete turn, the open mark is
    // untouched byte-for-byte, and the open turn's own end completes it later.
    for (session, start_with_log) in [("s-no-log-1", false), ("s-no-log-2", true)] {
        let log = desk.log(session);
        let open_ev = if start_with_log {
            log.named(json!({"prompt": "paint the fence"}))
        } else {
            json!({"prompt": "paint the fence"})
        };
        let (_, turn_open) = desk.start(session, open_ev);
        let mark_before = fs::read_to_string(desk.mark_path(session)).unwrap();

        let (kept_other, _) = desk.hook(
            "end",
            session,
            json!({"asked": "something else", "said": format!("stray words {session}")}),
        );
        let turn_other = kept_other.split_whitespace().nth(2).unwrap().to_owned();
        assert_ne!(turn_other, turn_open, "{session}");
        let done_other = desk.turn(&turn_other);
        assert_eq!(
            done_other.end, "Complete",
            "{session}: {}",
            done_other.words
        );
        assert!(done_other.words.contains(&format!("stray words {session}")));
        assert_eq!(
            fs::read_to_string(desk.mark_path(session)).unwrap(),
            mark_before,
            "{session}: Rule C must leave open mark untouched"
        );
        assert_eq!(desk.turn(&turn_open).end, "Incomplete", "{session}");

        let (kept_own, _) = desk.hook(
            "end",
            session,
            json!({"asked": "paint the fence", "said": format!("own finish {session}")}),
        );
        assert_eq!(
            kept_own.split_whitespace().nth(2).unwrap(),
            turn_open,
            "{session}"
        );
        let done_open = desk.turn(&turn_open);
        assert_eq!(done_open.end, "Complete", "{session}: {}", done_open.words);
        assert!(
            done_open.words.contains(&format!("own finish {session}"))
                && !done_open.words.contains(&format!("stray words {session}")),
            "{session}: {}",
            done_open.words
        );
        assert!(!desk.mark_path(session).exists(), "{session}");
    }

    // Arm 2: no transcript handed, ends meeting an already-cut mark (carrying the opening's own
    // words or promptless) become turns of their own and never complete the cut turn.
    let log_cut = desk.log("no-log-meets-cut");
    let (_, turn_cut) = desk.start(
        "s-no-log-cut",
        log_cut.named(json!({"prompt": "mend the gate"})),
    );
    log_cut.asks("mend the gate");
    log_cut.says("gate half mended");
    log_cut.asks("other ask");
    log_cut.says("other answer");
    desk.hook("end", "s-no-log-cut", log_cut.named(json!({})));
    let cut_mark = fs::read_to_string(desk.mark_path("s-no-log-cut")).unwrap();
    assert!(cut_mark.contains("cut "), "{cut_mark}");

    for (ev, words) in [
        (
            json!({"asked": "mend the gate", "said": "late own words no log"}),
            "late own words no log",
        ),
        (
            json!({"last_assistant_message": "promptless no log"}),
            "promptless no log",
        ),
    ] {
        let (kept, _) = desk.hook("end", "s-no-log-cut", ev);
        let own = kept.split_whitespace().nth(2).unwrap().to_owned();
        assert_ne!(own, turn_cut);
        assert_eq!(desk.turn(&own).end, "Complete");
        assert!(desk.turn(&own).words.contains(words));
        assert_eq!(desk.turn(&turn_cut).end, "Incomplete");
        assert!(!desk.turn(&turn_cut).words.contains(words));
        assert_eq!(
            fs::read_to_string(desk.mark_path("s-no-log-cut")).unwrap(),
            cut_mark
        );
    }

    // Arm 3: Rule C via another transcript, a transcript shorter than the place, and Rule B
    // (first input at the place contradicts mark.asks): none cuts the open mark, and the open
    // turn completes later on its own end.
    let log_main = desk.log("no-place-main");
    log_main.asks("earlier turn");
    log_main.says("earlier answer");
    let main_before_b = fs::read(&log_main.0).unwrap();
    let (_, turn_c3) = desk.start(
        "s-no-place",
        log_main.named(json!({"prompt": "paint the fence"})),
    );
    let mark_c3 = fs::read_to_string(desk.mark_path("s-no-place")).unwrap();

    // Another transcript:
    let log_other = desk.log("no-place-other");
    log_other.asks("other words");
    log_other.says("other transcript answer");
    let (kept_o, _) = desk.hook("end", "s-no-place", log_other.named(json!({})));
    assert_ne!(kept_o.split_whitespace().nth(2).unwrap(), turn_c3);
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-no-place")).unwrap(),
        mark_c3
    );

    // Shorter transcript than mark.log.bytes:
    fs::write(&log_main.0, "").unwrap();
    log_main.asks("short");
    log_main.says("short answer");
    assert!((fs::metadata(&log_main.0).unwrap().len() as usize) < main_before_b.len());
    let (kept_s, _) = desk.hook("end", "s-no-place", log_main.named(json!({})));
    assert_ne!(kept_s.split_whitespace().nth(2).unwrap(), turn_c3);
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-no-place")).unwrap(),
        mark_c3
    );

    // Rule B: restore log_main and put a contradicting ask at the turn's place (first == last).
    fs::write(&log_main.0, &main_before_b).unwrap();
    log_main.asks("wrong words at place");
    log_main.says("rule b answer");
    let (kept_b, _) = desk.hook("end", "s-no-place", log_main.named(json!({})));
    assert_ne!(kept_b.split_whitespace().nth(2).unwrap(), turn_c3);
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-no-place")).unwrap(),
        mark_c3,
        "Rule B refusal falls back to C and must not cut the open mark"
    );

    // Open turn still completes on its own plain-case end later.
    let (kept_end, _) = desk.hook(
        "end",
        "s-no-place",
        json!({"asked": "paint the fence", "said": "fence finally done"}),
    );
    assert_eq!(kept_end.split_whitespace().nth(2).unwrap(), turn_c3);
    assert_eq!(desk.turn(&turn_c3).end, "Complete");
    assert!(desk.turn(&turn_c3).words.contains("fence finally done"));
}

#[test]
fn the_place_a_start_writes_points_at_its_own_ask_for_each_harness() {
    let desk = Desk::new();

    // 1. Claude Code (`UserPromptSubmit` + `Stop`): `UserPromptSubmit` runs BEFORE the new user
    //    prompt row is appended to `transcript_path`, so `log <bytes> <path>` points at the FIRST
    //    user ask input at or after `<bytes>` (never an earlier ask before `<bytes>`).
    let claude_log = desk.log("pin-claude-prompt");
    claude_log.asks("go on");
    claude_log.says("earlier turn answer");
    let prior_len = fs::metadata(&claude_log.0).unwrap().len();
    assert!(prior_len > 0);
    let abs_claude = std::path::absolute(&claude_log.0)
        .unwrap()
        .into_os_string()
        .into_string()
        .unwrap();

    let (_, claude_turn) = desk.start(
        "s-pin-claude",
        claude_log.named(json!({
            "hook_event_name": "UserPromptSubmit",
            "prompt": "go on"
        })),
    );
    let mark = fs::read_to_string(desk.mark_path("s-pin-claude")).unwrap();
    let expected_log_line = format!("log {prior_len} {abs_claude}");
    assert!(
        mark.lines().any(|line| line == expected_log_line),
        "expected {expected_log_line:?} in:\n{mark}"
    );

    // Before Claude appends the new ask row, `Stop` sees only the prior ask at row 0 < prior_len:
    // the place does NOT point at the input before it, so it neither completes nor cuts the turn.
    let (kept_before, _) = desk.hook(
        "end",
        "s-pin-claude",
        claude_log.named(json!({"hook_event_name": "Stop"})),
    );
    assert_ne!(kept_before.split_whitespace().nth(2).unwrap(), claude_turn);
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-pin-claude")).unwrap(),
        mark
    );
    assert_eq!(desk.turn(&claude_turn).end, "Incomplete");

    // Once Claude appends the turn's ask at byte offset == prior_len, `Stop` points at that ask
    // (the first input at or after `prior_len`) and completes `claude_turn`.
    claude_log.asks("go on");
    claude_log.says("current turn answer");
    let (kept_cur, _) = desk.hook(
        "end",
        "s-pin-claude",
        claude_log.named(json!({"hook_event_name": "Stop"})),
    );
    assert_eq!(kept_cur.split_whitespace().nth(2).unwrap(), claude_turn);
    let done_claude = desk.turn(&claude_turn);
    assert_eq!(done_claude.end, "Complete", "{}", done_claude.words);
    assert!(
        done_claude.words.contains("current turn answer")
            && !done_claude.words.contains("earlier turn answer"),
        "{}",
        done_claude.words
    );

    // 2. Claude Code promptless `SessionStart` + `Stop`: same rule — `log <prior_len> <path>`
    //    points at the first input at or after `prior_len`.
    let ss_log = desk.log("pin-claude-session-start");
    ss_log.asks("prior ask");
    ss_log.says("prior reply");
    let ss_prior_len = fs::metadata(&ss_log.0).unwrap().len();
    let abs_ss = std::path::absolute(&ss_log.0)
        .unwrap()
        .into_os_string()
        .into_string()
        .unwrap();
    let (_, ss_turn) = desk.start(
        "s-pin-ss",
        ss_log.named(json!({
            "hook_event_name": "SessionStart",
            "source": "startup"
        })),
    );
    let ss_mark = fs::read_to_string(desk.mark_path("s-pin-ss")).unwrap();
    assert!(
        ss_mark
            .lines()
            .any(|line| line == format!("log {ss_prior_len} {abs_ss}")),
        "{ss_mark}"
    );
    ss_log.asks("session start ask");
    ss_log.says("session start reply");
    let (kept_ss, _) = desk.hook(
        "end",
        "s-pin-ss",
        ss_log.named(json!({"hook_event_name": "Stop"})),
    );
    assert_eq!(kept_ss.split_whitespace().nth(2).unwrap(), ss_turn);
    let done_ss = desk.turn(&ss_turn);
    assert_eq!(done_ss.end, "Complete", "{}", done_ss.words);
    assert!(
        done_ss.words.contains("session start reply") && !done_ss.words.contains("prior reply"),
        "{}",
        done_ss.words
    );

    // 3. Antigravity (`M2_ANTIGRAVITY_HOOK` from `tools/m2/attach.sh`): its `PreInvocation` and
    //    `Stop` hook events hand no `step_index` and pass `transcriptPath` (for live import) rather
    //    than Claude's `transcript_path`, so the open mark records no `log ` line and agy operates
    //    under Rule C (contradicting ends leave the open mark untouched; plain case completes it).
    let printer = include_str!("../../../tools/m2/attach.sh");
    let (_, rest) = printer.split_once("M2_ANTIGRAVITY_HOOK='").unwrap();
    let agy_adapter = rest.split_once("'\n").unwrap().0;
    let agy_log = desk.home.file("pin-agy-transcript.jsonl");
    let run_agy = |event_kind: &str, payload: Value| -> (String, String) {
        let mut cmd = Command::new("python3");
        cmd.args(["-I", "-c", agy_adapter, event_kind])
            .arg(program())
            .arg("--as")
            .arg(&desk.seat.folder)
            .env(DOOR_VAR, &desk.home.seats)
            .env(PLACE_VAR, desk.home.place.to_string())
            .env(ROOM_VAR, text(&desk.room))
            .env(REPLY_VIEW_VAR, "whole");
        let out = fed(&mut cmd, payload.to_string().as_bytes());
        assert!(out.status.success(), "{out:?}");
        (
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let agy_session = "agy-pin-conv";
    run_agy(
        "start",
        json!({
            "hookEventName": "PreInvocation",
            "conversationId": agy_session,
            "rootConversationId": agy_session,
            "transcriptPath": agy_log,
            "lastUserInput": "mend the gate",
            "invocationNum": 0
        }),
    );
    let agy_mark = fs::read_to_string(desk.mark_path(agy_session)).unwrap();
    assert!(
        !agy_mark.lines().any(|line| line.starts_with("log ")),
        "agy hook hands no step_index / transcript_path place, so no log line is written:\n{agy_mark}"
    );
    let agy_turn = agy_mark
        .lines()
        .find_map(|line| line.strip_prefix("turn "))
        .unwrap()
        .to_owned();

    // Contradicting Stop through agy adapter: Rule C leaves open mark untouched.
    fs::write(
        &agy_log,
        format!(
            "{}\n{}\n",
            json!({"step_index": 0, "type": "USER_INPUT", "source": "USER_EXPLICIT", "content": "other ask"}),
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "source": "MODEL", "content": "other agy answer"}),
        ),
    )
    .unwrap();
    let (_, agy_other_err) = run_agy(
        "end",
        json!({
            "hookEventName": "Stop",
            "conversationId": agy_session,
            "rootConversationId": agy_session,
            "transcriptPath": agy_log,
            "lastUserInput": "other ask"
        }),
    );
    assert!(!agy_other_err.contains(&agy_turn), "{agy_other_err}");
    assert_eq!(
        fs::read_to_string(desk.mark_path(agy_session)).unwrap(),
        agy_mark
    );
    assert_eq!(desk.turn(&agy_turn).end, "Incomplete");

    // Plain-case Stop through agy adapter completes `agy_turn`.
    fs::write(
        &agy_log,
        format!(
            "{}\n{}\n",
            json!({"step_index": 0, "type": "USER_INPUT", "source": "USER_EXPLICIT", "content": "mend the gate"}),
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "source": "MODEL", "content": "agy gate mended"}),
        ),
    )
    .unwrap();
    let (_, agy_own_err) = run_agy(
        "end",
        json!({
            "hookEventName": "Stop",
            "conversationId": agy_session,
            "rootConversationId": agy_session,
            "transcriptPath": agy_log,
            "lastUserInput": "mend the gate"
        }),
    );
    assert!(agy_own_err.contains(&agy_turn), "{agy_own_err}");
    let done_agy = desk.turn(&agy_turn);
    assert_eq!(done_agy.end, "Complete", "{}", done_agy.words);
    assert!(
        done_agy.words.contains("agy gate mended"),
        "{}",
        done_agy.words
    );
    assert!(!desk.mark_path(agy_session).exists());
}

fn turn_id_from(text: &str) -> String {
    for line in text.lines() {
        for prefix in ["kept turn ", ": turn "] {
            if let Some((_, rest)) = line.split_once(prefix)
                && let Some(id) = rest.split_whitespace().next()
                && id.len() == 66
                && id.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return id.to_owned();
            }
        }
    }
    panic!("expected 66-hex turn id in: {text:?}");
}

/// Finding 1a & 1b: a `SessionEnd` with a readable transcript and no spoken text (`unread` set for
/// the closing line) is still tied by its transcript place — never bypassed onto `words_allow_plain`.
#[test]
fn an_end_with_no_spoken_text_is_tied_by_its_place_when_its_log_is_read() {
    let desk = Desk::new();

    // 1a: late `SessionEnd` of an earlier cut turn standing strictly before the open turn's place,
    // carrying equal words ("go on") and no spoken text: neither completes nor cuts the open turn.
    let log_a = desk.log("session-end-before");
    let (_, turn_a1) = desk.start("s-se-1a", log_a.named(json!({"prompt": "go on"})));
    log_a.asks("go on");
    log_a.row(
        "assistant",
        json!([{"type": "tool_use", "id": "call-1", "name": "read", "input": {"file": "gate.md"}}]),
    );
    let (_, turn_b1) = desk.start("s-se-1a", log_a.named(json!({"prompt": "go on"})));
    let mark_b1 = fs::read_to_string(desk.mark_path("s-se-1a")).unwrap();

    let (out_se1, err_se1) = desk.hook(
        "end",
        "s-se-1a",
        log_a.named(json!({"hook_event_name": "SessionEnd", "reason": "interrupted"})),
    );
    assert!(
        out_se1.is_empty() && err_se1.contains(TRANSCRIPT_UNREAD),
        "{out_se1} {err_se1}"
    );
    let se_turn1 = turn_id_from(&err_se1);
    assert_ne!(se_turn1, turn_a1);
    assert_ne!(se_turn1, turn_b1);
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-se-1a")).unwrap(),
        mark_b1,
        "late SessionEnd before B's place must leave B's open mark untouched"
    );
    let still_b1 = desk.turn(&turn_b1);
    assert_eq!(still_b1.end, "Incomplete", "{}", still_b1.words);
    assert!(!still_b1.words.contains(UNREAD), "{}", still_b1.words);

    log_a.asks("go on");
    log_a.says("second go-on finished cleanly");
    let (kept_b1, err_b1) = desk.hook("end", "s-se-1a", log_a.named(json!({})));
    assert_eq!(err_b1, "");
    assert_eq!(turn_id_from(&kept_b1), turn_b1);
    let done_b1 = desk.turn(&turn_b1);
    assert_eq!(done_b1.end, "Complete", "{}", done_b1.words);
    assert!(done_b1.words.contains("second go-on finished cleanly"));

    // 1b: dropped-start `SessionEnd` standing AFTER the open turn's place, carrying equal words
    // ("go on") and no spoken text: cuts the open turn and posts as its own UNREAD turn.
    let log_b = desk.log("session-end-after");
    let (_, turn_a2) = desk.start("s-se-1b", log_b.named(json!({"prompt": "go on"})));
    log_b.asks_at(&now_rfc3339_ms(), "go on");
    log_b.says("first go-on work");
    let note_a2 = desk.note("s-se-1b", "First go-on note");
    thread::sleep(Duration::from_millis(4));
    let b_at = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(4));
    log_b.asks_at(&b_at, "go on");
    log_b.row(
        "assistant",
        json!([{"type": "tool_use", "id": "call-2", "name": "read", "input": {"file": "lock.md"}}]),
    );
    let note_b2 = desk.note("s-se-1b", "Dropped SessionEnd note");

    let (out_se2, err_se2) = desk.hook(
        "end",
        "s-se-1b",
        log_b.named(json!({"hook_event_name": "SessionEnd", "reason": "interrupted"})),
    );
    assert!(
        out_se2.is_empty() && err_se2.contains(TRANSCRIPT_UNREAD),
        "{out_se2} {err_se2}"
    );
    let se_turn2 = turn_id_from(&err_se2);
    assert_ne!(se_turn2, turn_a2);
    assert_eq!(
        desk.turn(&se_turn2).wrote(),
        BTreeSet::from([note_b2.clone()])
    );
    let mark_a2 = fs::read_to_string(desk.mark_path("s-se-1b")).unwrap();
    assert!(
        mark_a2.contains("cut ") && mark_a2.contains("cut-log "),
        "{mark_a2}"
    );
    let open_a2 = desk.turn(&turn_a2);
    assert_eq!(open_a2.end, "Incomplete", "{}", open_a2.words);
    assert!(!open_a2.words.contains(UNREAD), "{}", open_a2.words);

    let (shown_c2, _) = desk.start("s-se-1b", log_b.named(json!({"prompt": "finish up"})));
    assert!(told(&shown_c2, &turn_a2).is_some(), "{shown_c2}");
    let closed_a2 = desk.turn(&turn_a2);
    assert_eq!(closed_a2.end, "Incomplete", "{}", closed_a2.words);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(closed_a2.words.contains("first go-on work"));
    assert_eq!(closed_a2.wrote(), BTreeSet::from([note_a2]));
    assert!(!closed_a2.words.contains(&note_b2) && !closed_a2.words.contains(UNREAD));

    // Own `SessionEnd` at the open turn's place still closes that turn as UNREAD.
    let log_c = desk.log("session-end-own");
    let (_, turn_a3) = desk.start("s-se-own", log_c.named(json!({"prompt": "go on"})));
    log_c.asks("go on");
    let (out_se3, err_se3) = desk.hook(
        "end",
        "s-se-own",
        log_c.named(json!({"hook_event_name": "SessionEnd", "reason": "interrupted"})),
    );
    assert!(
        out_se3.is_empty() && err_se3.contains(TRANSCRIPT_UNREAD),
        "{out_se3} {err_se3}"
    );
    assert_eq!(turn_id_from(&err_se3), turn_a3);
    assert!(!desk.mark_path("s-se-own").exists());
    let unread_a3 = desk.turn(&turn_a3);
    assert_eq!(unread_a3.end, "Incomplete", "{}", unread_a3.words);
    assert!(unread_a3.words.contains(UNREAD) && unread_a3.words.contains("SessionEnd"));
}

/// Finding 1 (failure end): a failure event (`StopFailure`) carrying `transcript_path` is tied by
/// its transcript place rather than skipping transcript scanning and closing the open turn as UNREAD.
#[test]
fn a_failure_end_with_a_log_is_tied_by_its_place() {
    let desk = Desk::new();

    // Arm 1: late `StopFailure` before the open turn's place neither completes nor cuts it.
    let log1 = desk.log("stop-failure-before");
    let (_, turn_a1) = desk.start("s-sf-1", log1.named(json!({"prompt": "mend the gate"})));
    log1.asks("mend the gate");
    log1.says("gate started");
    let (_, turn_b1) = desk.start("s-sf-1", log1.named(json!({"prompt": "paint the fence"})));
    let mark_b1 = fs::read_to_string(desk.mark_path("s-sf-1")).unwrap();

    let (out_sf1, err_sf1) = desk.hook(
        "end",
        "s-sf-1",
        log1.named(json!({"hook_event_name": "StopFailure", "error": "rate_limit"})),
    );
    assert!(
        out_sf1.is_empty() && err_sf1.contains(TRANSCRIPT_UNREAD),
        "{out_sf1} {err_sf1}"
    );
    let sf_turn1 = turn_id_from(&err_sf1);
    assert_ne!(sf_turn1, turn_a1);
    assert_ne!(sf_turn1, turn_b1);
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-sf-1")).unwrap(),
        mark_b1
    );
    assert!(!desk.turn(&turn_b1).words.contains(UNREAD));

    log1.asks("paint the fence");
    log1.says("fence painted cleanly");
    let (kept_b1, _) = desk.hook("end", "s-sf-1", log1.named(json!({})));
    assert_eq!(turn_id_from(&kept_b1), turn_b1);
    assert_eq!(desk.turn(&turn_b1).end, "Complete");

    // Arm 2: dropped-start `StopFailure` after the open turn's place cuts the open turn and posts
    // as its own UNREAD turn (leaving the open turn's words and notes intact).
    let log2 = desk.log("stop-failure-after");
    let (_, turn_a2) = desk.start("s-sf-2", log2.named(json!({"prompt": "mend the gate"})));
    log2.asks_at(&now_rfc3339_ms(), "mend the gate");
    log2.says("gate half mended");
    let note_a2 = desk.note("s-sf-2", "Gate half mended");
    thread::sleep(Duration::from_millis(4));
    let b_at = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(4));
    log2.asks_at(&b_at, "paint the fence");
    let note_b2 = desk.note("s-sf-2", "Failed fence note");

    let (out_sf2, err_sf2) = desk.hook(
        "end",
        "s-sf-2",
        log2.named(json!({"hook_event_name": "StopFailure", "error": "overloaded"})),
    );
    assert!(
        out_sf2.is_empty() && err_sf2.contains(TRANSCRIPT_UNREAD),
        "{out_sf2} {err_sf2}"
    );
    let sf_turn2 = turn_id_from(&err_sf2);
    assert_ne!(sf_turn2, turn_a2);
    let mark_a2 = fs::read_to_string(desk.mark_path("s-sf-2")).unwrap();
    assert!(
        mark_a2.contains("cut ") && mark_a2.contains("cut-log "),
        "{mark_a2}"
    );
    assert!(!desk.turn(&turn_a2).words.contains(UNREAD));

    let (shown_c2, _) = desk.start("s-sf-2", log2.named(json!({"prompt": "sweep the hall"})));
    assert!(told(&shown_c2, &turn_a2).is_some(), "{shown_c2}");
    let closed_a2 = desk.turn(&turn_a2);
    assert_eq!(closed_a2.end, "Incomplete", "{}", closed_a2.words);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(closed_a2.words.contains("gate half mended"));
    assert_eq!(closed_a2.wrote(), BTreeSet::from([note_a2]));
    assert!(!closed_a2.words.contains(&note_b2) && !closed_a2.words.contains(UNREAD));

    // Arm 3: own `StopFailure` at the open turn's place closes that turn as UNREAD.
    let log3 = desk.log("stop-failure-own");
    let (_, turn_a3) = desk.start("s-sf-3", log3.named(json!({"prompt": "mend the gate"})));
    log3.asks("mend the gate");
    let (out_sf3, err_sf3) = desk.hook(
        "end",
        "s-sf-3",
        log3.named(json!({"hook_event_name": "StopFailure", "error": "rate_limit"})),
    );
    assert!(
        out_sf3.is_empty() && err_sf3.contains(TRANSCRIPT_UNREAD),
        "{out_sf3} {err_sf3}"
    );
    assert_eq!(turn_id_from(&err_sf3), turn_a3);
    assert!(!desk.mark_path("s-sf-3").exists());
    let unread_a3 = desk.turn(&turn_a3);
    assert_eq!(unread_a3.end, "Incomplete", "{}", unread_a3.words);
    assert!(unread_a3.words.contains(UNREAD) && unread_a3.words.contains("StopFailure"));
}

/// Finding 2 (promptless opening): a promptless `SessionStart` opening cut by a later ask of equal
/// words ("go on") — via either a dropped-start end or a normal start — keeps its own words and
/// notes and never lets the cutting turn steal them.
#[test]
fn a_promptless_opening_cut_by_an_ask_of_equal_words_keeps_its_words_and_its_notes() {
    let desk = Desk::new();

    // Arm 1: cut by a dropped-start ask of equal words ("go on").
    let log1 = desk.log("promptless-open-dropped");
    let (_, turn_a1) = desk.start(
        "s-po-drop",
        log1.named(json!({"hook_event_name": "SessionStart", "source": "startup"})),
    );
    log1.asks_at(&now_rfc3339_ms(), "go on");
    log1.says("promptless first work");
    let note_a1 = desk.note("s-po-drop", "Promptless first note");
    thread::sleep(Duration::from_millis(4));
    let b_at = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(4));
    log1.asks_at(&b_at, "go on");
    log1.says("dropped equal-words answer");
    let note_b1 = desk.note("s-po-drop", "Dropped equal-words note");

    let (kept_b1, _) = desk.hook("end", "s-po-drop", log1.named(json!({})));
    let turn_b1 = turn_id_from(&kept_b1);
    assert_ne!(turn_b1, turn_a1);
    let done_b1 = desk.turn(&turn_b1);
    assert_eq!(done_b1.end, "Complete", "{}", done_b1.words);
    assert!(done_b1.words.contains("dropped equal-words answer"));
    assert_eq!(
        done_b1.wrote(),
        BTreeSet::from([note_b1.clone()]),
        "cutting turn must not steal note_a1: {}",
        done_b1.words
    );

    let (shown_c1, _) = desk.start("s-po-drop", log1.named(json!({"prompt": "finish up"})));
    assert!(told(&shown_c1, &turn_a1).is_some(), "{shown_c1}");
    let closed_a1 = desk.turn(&turn_a1);
    assert_eq!(closed_a1.end, "Incomplete", "{}", closed_a1.words);
    assert!(closed_a1.says(CUT), "{}", closed_a1.words);
    assert!(
        closed_a1.words.contains("promptless first work")
            && !closed_a1.words.contains("dropped equal-words answer"),
        "{}",
        closed_a1.words
    );
    assert_eq!(closed_a1.wrote(), BTreeSet::from([note_a1]));

    // Arm 2: cut by a normal start carrying equal words ("go on").
    let log2 = desk.log("promptless-open-start");
    let (_, turn_a2) = desk.start(
        "s-po-start",
        log2.named(json!({"hook_event_name": "SessionStart", "source": "startup"})),
    );
    log2.asks_at(&now_rfc3339_ms(), "go on");
    log2.says("promptless start-cut work");
    let note_a2 = desk.note("s-po-start", "Promptless start-cut note");
    thread::sleep(Duration::from_millis(4));
    let (shown_b2, turn_b2) = desk.start("s-po-start", log2.named(json!({"prompt": "go on"})));
    assert_ne!(turn_b2, turn_a2);
    assert!(told(&shown_b2, &turn_a2).is_some(), "{shown_b2}");
    let closed_a2 = desk.turn(&turn_a2);
    assert_eq!(closed_a2.end, "Incomplete", "{}", closed_a2.words);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(
        closed_a2.words.contains("promptless start-cut work"),
        "{}",
        closed_a2.words
    );
    assert_eq!(closed_a2.wrote(), BTreeSet::from([note_a2]));
}

/// Finding 2 (promptless goes-on): a turn with a promptless `--goes-on` continuation (both placed
/// `SessionStart source=resume` recording `went on log ` and unplaced `--goes-on` like the door's)
/// cut by a later ask repeating the resumed ask's exact words keeps all of its words and notes.
#[test]
fn a_promptless_goes_on_cut_by_an_ask_of_equal_words_keeps_its_words_and_its_notes() {
    let desk = Desk::new();

    for (kind, with_resume_log) in [("placed-resume", true), ("unplaced-door-shape", false)] {
        let session = format!("s-pgo-{kind}");
        let log = desk.log(&format!("pgo-{kind}"));
        let (_, turn_a) = desk.start(&session, log.named(json!({"prompt": "mend the gate"})));
        log.asks_at(&now_rfc3339_ms(), "mend the gate");
        log.says("opening process words");
        let note_1 = desk.note(&session, &format!("Opening note {kind}"));

        let resume_event = if with_resume_log {
            log.named(json!({"hook_event_name": "SessionStart", "source": "resume"}))
        } else {
            json!({"goes_on": true})
        };
        let (_, wrong) = desk.hook("start", &session, resume_event);
        assert_eq!(wrong, "", "{kind}");
        let mark_after_resume = fs::read_to_string(desk.mark_path(&session)).unwrap();
        assert_eq!(
            mark_after_resume.contains("went on log "),
            with_resume_log,
            "{kind}:\n{mark_after_resume}"
        );

        log.asks_at(&now_rfc3339_ms(), "go on");
        log.says("resumed process words");
        let note_2 = desk.note(&session, &format!("Resumed note {kind}"));

        thread::sleep(Duration::from_millis(4));
        let cut_at = now_rfc3339_ms();
        thread::sleep(Duration::from_millis(4));
        log.asks_at(&cut_at, "go on");
        log.says("cutting equal-words answer");
        let note_3 = desk.note(&session, &format!("Cutting note {kind}"));

        let (kept_b, _) = desk.hook("end", &session, log.named(json!({})));
        let turn_b = turn_id_from(&kept_b);
        assert_ne!(turn_b, turn_a, "{kind}");
        let done_b = desk.turn(&turn_b);
        assert_eq!(done_b.end, "Complete", "{kind}: {}", done_b.words);
        assert!(done_b.words.contains("cutting equal-words answer"));
        assert_eq!(
            done_b.wrote(),
            BTreeSet::from([note_3.clone()]),
            "{kind}: cutting turn must not steal resumed note_2: {}",
            done_b.words
        );

        let (shown_c, _) = desk.start(&session, log.named(json!({"prompt": "finish up"})));
        assert!(told(&shown_c, &turn_a).is_some(), "{kind}: {shown_c}");
        let closed_a = desk.turn(&turn_a);
        assert_eq!(closed_a.end, "Incomplete", "{kind}: {}", closed_a.words);
        assert!(closed_a.says(CUT), "{kind}: {}", closed_a.words);
        assert!(
            closed_a.words.contains("opening process words")
                && closed_a.words.contains("resumed process words"),
            "{kind}: {}",
            closed_a.words
        );
        assert!(
            !closed_a.words.contains("cutting equal-words answer"),
            "{kind}: {}",
            closed_a.words
        );
        assert_eq!(
            closed_a.wrote(),
            BTreeSet::from([note_1, note_2]),
            "{kind}: {}",
            closed_a.words
        );
    }
}

/// Finding 3: Rule B holds for went-on turns too — when the first input at the opening's place
/// contradicts the opening ask, the turn is NOT completed (for both promptless and named goes-on).
#[test]
fn a_turn_that_went_on_whose_first_ask_contradicts_its_opening_is_not_completed() {
    let desk = Desk::new();

    for (kind, goes_on_event, second_ask) in [
        (
            "promptless-resume",
            json!({"hook_event_name": "SessionStart", "source": "resume"}),
            "sweep the hall",
        ),
        (
            "named-goes-on",
            json!({"prompt": "go on", "goes_on": true}),
            "go on",
        ),
    ] {
        let session = format!("s-f3-{kind}");
        let log = desk.log(&format!("f3-{kind}"));
        let (_, turn_a) = desk.start(&session, log.named(json!({"prompt": "mend the gate"})));
        // First ask at `begins` contradicts "mend the gate".
        log.asks("paint the fence");
        log.says("wrong opening answer");
        let (_, wrong) = desk.hook("start", &session, log.named(goes_on_event));
        assert_eq!(wrong, "", "{kind}");
        log.asks(second_ask);
        log.says("second unrelated answer");

        let mark_before = fs::read_to_string(desk.mark_path(&session)).unwrap();
        let (kept_own, _) = desk.hook("end", &session, log.named(json!({})));
        let own_turn = turn_id_from(&kept_own);
        assert_ne!(
            own_turn, turn_a,
            "{kind}: contradicting went-on must not complete open turn"
        );
        assert_eq!(
            fs::read_to_string(desk.mark_path(&session)).unwrap(),
            mark_before,
            "{kind}: Rule B refusal leaves the open mark untouched"
        );
        let still_a = desk.turn(&turn_a);
        assert_eq!(still_a.end, "Incomplete", "{kind}: {}", still_a.words);
        assert!(
            !still_a.words.contains("wrong opening answer")
                && !still_a.words.contains("second unrelated answer"),
            "{kind}: {}",
            still_a.words
        );
        assert_eq!(desk.turn(&own_turn).end, "Complete", "{kind}");
    }
}

/// Fix-hold-4's case (Design 00:58, 61y): turn A cut by start B, then dropped-start ask X stands
/// in the log after B's place; A's late end carrying the log cuts B at X (or leaves B's existing
/// cut untouched when X's end already ran) and names no notes (steals neither B's nor X's notes).
#[test]
fn a_late_end_of_a_cut_turn_with_another_ask_after_the_open_turns_place_cuts_and_names_nothing() {
    let desk = Desk::new();

    for x_end_ran_first in [true, false] {
        let label = if x_end_ran_first {
            "x-ran"
        } else {
            "x-not-ran"
        };
        let session = format!("s-61y-{label}");
        let log = desk.log(&format!("61y-{label}"));

        let (_, turn_a) = desk.start(&session, log.named(json!({"prompt": "mend the gate"})));
        log.asks_at(&now_rfc3339_ms(), "mend the gate");
        log.says("gate half mended");
        let note_a = desk.note(&session, &format!("Gate A {label}"));

        let (shown_b, turn_b) =
            desk.start(&session, log.named(json!({"prompt": "paint the fence"})));
        assert!(told(&shown_b, &turn_a).is_some(), "{label}: {shown_b}");
        assert_eq!(desk.turn(&turn_a).wrote(), BTreeSet::from([note_a]));

        log.asks_at(&now_rfc3339_ms(), "paint the fence");
        log.says("fence half painted");
        let note_b = desk.note(&session, &format!("Fence B {label}"));
        thread::sleep(Duration::from_millis(4));
        let x_at = now_rfc3339_ms();
        thread::sleep(Duration::from_millis(4));

        // Dropped-start ask X stands after B's place.
        log.asks_at(&x_at, "sweep the hall");
        log.says("hall swept cleanly");
        let note_x = desk.note(&session, &format!("Hall X {label}"));

        let turn_x_early = if x_end_ran_first {
            let (kept_x, _) = desk.hook("end", &session, log.named(json!({})));
            let tx = turn_id_from(&kept_x);
            assert_ne!(tx, turn_b, "{label}");
            assert_eq!(desk.turn(&tx).wrote(), BTreeSet::from([note_x.clone()]));
            Some((tx, fs::read_to_string(desk.mark_path(&session)).unwrap()))
        } else {
            None
        };

        // A's late end arrives carrying the log.
        let (out_late, err_late) = desk.hook(
            "end",
            &session,
            log.named(json!({"asked": "mend the gate", "died": "interrupted"})),
        );
        assert!(
            out_late.is_empty() && err_late.contains(HARNESS_DIED),
            "{label}: {out_late} {err_late}"
        );
        let late_turn = turn_id_from(&err_late);
        assert_ne!(late_turn, turn_a, "{label}");
        assert_ne!(late_turn, turn_b, "{label}");
        assert!(
            desk.turn(&late_turn).wrote().is_empty(),
            "{label}: A's late end must name no notes: {}",
            desk.turn(&late_turn).words
        );
        assert_eq!(desk.turn(&turn_b).end, "Incomplete", "{label}");

        let mark_after_late = fs::read_to_string(desk.mark_path(&session)).unwrap();
        assert!(
            mark_after_late.contains("cut ") && mark_after_late.contains("cut-log "),
            "{label}: {mark_after_late}"
        );
        assert!(
            !mark_after_late.contains(&ask_digest("mend the gate")),
            "{label}: B's cut must not name A's ask digest:\n{mark_after_late}"
        );
        if let Some((_, mark_after_x)) = &turn_x_early {
            assert_eq!(
                &mark_after_late, mark_after_x,
                "{label}: when X already cut B, A's late end leaves B's mark untouched"
            );
        }

        // In arm 2, X's own end runs after A's late end and still keeps X's words and note_x.
        if !x_end_ran_first {
            let (kept_x, _) = desk.hook("end", &session, log.named(json!({})));
            let tx = turn_id_from(&kept_x);
            assert_ne!(tx, turn_b, "{label}");
            let done_x = desk.turn(&tx);
            assert_eq!(done_x.end, "Complete", "{label}: {}", done_x.words);
            assert!(done_x.words.contains("hall swept cleanly"));
            assert_eq!(
                done_x.wrote(),
                BTreeSet::from([note_x.clone()]),
                "{label}: X must still keep note_x: {}",
                done_x.words
            );
        }

        // Start C reconciles B as CUT with B's own words and note_b alone.
        let (shown_c, _) = desk.start(&session, log.named(json!({"prompt": "water the beds"})));
        assert!(told(&shown_c, &turn_b).is_some(), "{label}: {shown_c}");
        let closed_b = desk.turn(&turn_b);
        assert_eq!(closed_b.end, "Incomplete", "{label}: {}", closed_b.words);
        assert!(closed_b.says(CUT), "{label}: {}", closed_b.words);
        assert!(
            closed_b.words.contains("fence half painted")
                && !closed_b.words.contains("hall swept cleanly")
                && !closed_b.words.contains(&ask_digest("mend the gate")),
            "{label}: {}",
            closed_b.words
        );
        assert_eq!(
            closed_b.wrote(),
            BTreeSet::from([note_b]),
            "{label}: {}",
            closed_b.words
        );
        assert!(
            !closed_b.words.contains(&note_x),
            "{label}: {}",
            closed_b.words
        );
    }
}

/// Design 02:51 1d: a PLAIN (non-went-on) turn whose ask Claude Code wrapped with `<command-name>`
/// (with or without `<command-args>`) completes its open turn; a wrapper NOT on the closed list
/// refuses and stays a turn of its own.
#[test]
fn a_plain_turn_whose_ask_the_harness_wrapped_completes() {
    let desk = Desk::new();

    for (name, typed, wrapped, answer) in [
        (
            "bare-command",
            "/mend",
            "<command-name>/mend</command-name>",
            "the gate is mended",
        ),
        (
            "command-with-args",
            "/mend the gate",
            "<command-message>mend</command-message>\n<command-name>/mend</command-name>\n<command-args>the gate</command-args>",
            "the gate hinge is mended",
        ),
    ] {
        let session = format!("s-wrap-{name}");
        let log = desk.log(&format!("wrap-{name}"));
        let (_, turn) = desk.start(&session, log.named(json!({"prompt": typed})));
        log.asks(wrapped);
        log.says(answer);
        let (kept, wrong) = desk.hook("end", &session, log.named(json!({})));
        assert_eq!(wrong, "", "{name}: {kept}");
        assert_eq!(turn_id_from(&kept), turn, "{name}: {kept}");
        assert!(!desk.mark_path(&session).exists(), "{name}");
        let done = desk.turn(&turn);
        assert_eq!(done.end, "Complete", "{name}: {}", done.words);
        assert!(done.words.contains(answer), "{name}: {}", done.words);
        assert!(
            !done.words.contains("<command-name>"),
            "{name}: kept turn should hold typed words, not wrapper tags: {}",
            done.words
        );
    }

    // Closed list: an unknown wrapper is read as its literal words and refuses under Rule B.
    let log_unk = desk.log("wrap-unknown");
    let (_, turn_unk) = desk.start("s-wrap-unk", log_unk.named(json!({"prompt": "/mend"})));
    let mark_before = fs::read_to_string(desk.mark_path("s-wrap-unk")).unwrap();
    log_unk.asks("<other-wrapper>/mend</other-wrapper>");
    log_unk.says("refused wrapper reply");
    let (kept_unk, _) = desk.hook("end", "s-wrap-unk", log_unk.named(json!({})));
    assert_ne!(turn_id_from(&kept_unk), turn_unk);
    assert_eq!(
        fs::read_to_string(desk.mark_path("s-wrap-unk")).unwrap(),
        mark_before
    );
    assert_eq!(desk.turn(&turn_unk).end, "Incomplete");
}

/// Design 02:51 K2: host-injected user rows (`<task-notification>`, `[Request interrupted by user`)
/// from the import's closed list are left out of transcript inputs so they neither cut an open
/// turn nor drop assistant words said before them.
#[test]
fn host_injected_user_rows_do_not_cut_a_turn_or_drop_its_words() {
    let desk = Desk::new();

    for (name, injected) in [
        (
            "task-notification",
            "<task-notification><task-id>t-1</task-id><status>completed</status></task-notification>",
        ),
        (
            "interruption-marker",
            "[Request interrupted by user for tool use]",
        ),
    ] {
        let session = format!("s-k2-{name}");
        let log = desk.log(&format!("k2-{name}"));
        let (_, turn) = desk.start(&session, log.named(json!({"prompt": "mend the gate"})));
        log.asks("mend the gate");
        log.says("before injected row");
        log.asks(injected);
        log.says("after injected row");
        let (kept, wrong) = desk.hook("end", &session, log.named(json!({})));
        assert_eq!(wrong, "", "{name}: {kept}");
        assert_eq!(turn_id_from(&kept), turn, "{name}: {kept}");
        assert!(!desk.mark_path(&session).exists(), "{name}");
        let done = desk.turn(&turn);
        assert_eq!(done.end, "Complete", "{name}: {}", done.words);
        assert!(
            done.words.contains("before injected row") && done.words.contains("after injected row"),
            "{name}: {}",
            done.words
        );
    }
}

/// Finding 1 (`said_since_its_first_ask`): a failure event (`StopFailure`) carrying `transcript_path`
/// for a turn that went on (`!open.went_on.is_empty()`) never indexes `Handed::before` with a
/// `scan.inputs` offset — with 0, 1, and 2+ earlier user asks (both placed opening and no opening
/// place), it neither panics nor drops `self.asked`, and closes the open turn cleanly as UNREAD.
#[test]
fn a_failure_end_with_a_log_for_a_turn_that_went_on_neither_panics_nor_drops_its_ask() {
    let desk = Desk::new();

    for (placed_opening, mode) in [(true, "placed"), (false, "unplaced")] {
        for earlier_asks in [0usize, 1, 2, 3] {
            let session = format!("s-f1-{mode}-{earlier_asks}");
            let log = desk.log(&format!("f1-{mode}-{earlier_asks}"));
            for k in 0..earlier_asks {
                log.asks(&format!("earlier ask {k}"));
                log.says(&format!("earlier answer {k}"));
            }

            let open_event = if placed_opening {
                log.named(json!({"prompt": "mend the gate"}))
            } else {
                json!({"prompt": "mend the gate"})
            };
            let (_, turn_a) = desk.start(&session, open_event);
            log.asks("mend the gate");
            log.says("gate opening work");

            let (_, wrong) = desk.hook(
                "start",
                &session,
                log.named(json!({"prompt": "go on", "goes_on": true})),
            );
            assert_eq!(wrong, "", "{mode} {earlier_asks}");
            log.asks("go on");

            let (out, err) = desk.hook(
                "end",
                &session,
                log.named(json!({
                    "hook_event_name": "StopFailure",
                    "error": "rate_limit",
                    "asked": "go on",
                })),
            );
            assert!(
                out.is_empty() && err.contains(TRANSCRIPT_UNREAD),
                "{mode} {earlier_asks}: {out} {err}"
            );
            assert_eq!(turn_id_from(&err), turn_a, "{mode} {earlier_asks}: {err}");
            assert!(
                !desk.mark_path(&session).exists(),
                "{mode} {earlier_asks}: open mark must be closed"
            );
            let closed = desk.turn(&turn_a);
            assert_eq!(
                closed.end, "Incomplete",
                "{mode} {earlier_asks}: {}",
                closed.words
            );
            assert!(
                closed.words.contains(UNREAD) && closed.words.contains("StopFailure"),
                "{mode} {earlier_asks}: {}",
                closed.words
            );
            assert!(
                closed.words.contains("asked: go on"),
                "{mode} {earlier_asks}: failure end must keep its ask, got:\n{}",
                closed.words
            );
        }
    }

    // Also without an explicit `asked` field on the failure event (0, 1, 2 earlier asks): no panic.
    for earlier_asks in [0usize, 1, 2] {
        let session = format!("s-f1-noask-{earlier_asks}");
        let log = desk.log(&format!("f1-noask-{earlier_asks}"));
        for k in 0..earlier_asks {
            log.asks(&format!("prior {k}"));
            log.says(&format!("prior reply {k}"));
        }
        let (_, turn_a) = desk.start(&session, log.named(json!({"prompt": "mend the gate"})));
        log.asks("mend the gate");
        log.says("part one");
        let (_, wrong) = desk.hook(
            "start",
            &session,
            log.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
        );
        assert_eq!(wrong, "", "noask {earlier_asks}");
        log.asks("go on");

        let (out, err) = desk.hook(
            "end",
            &session,
            log.named(json!({"hook_event_name": "StopFailure", "error": "overloaded"})),
        );
        assert!(
            out.is_empty() && err.contains(TRANSCRIPT_UNREAD),
            "noask {earlier_asks}: {out} {err}"
        );
        assert_eq!(turn_id_from(&err), turn_a, "noask {earlier_asks}");
        assert!(!desk.mark_path(&session).exists(), "noask {earlier_asks}");
    }
}

/// Finding 2 (case 1, Design 05:10 d3): an unplaced goes-on before a placed named goes-on has no
/// input of its own (d2), and the placed named goes-on refuses a contradicting ask at its own
/// input so that input cuts (d3) rather than completing the open turn.
#[test]
fn an_unplaced_goes_on_before_a_placed_one_does_not_let_a_contradicting_ask_complete_the_turn() {
    let desk = Desk::new();
    let session = "s-f2-unplaced-before-placed-contra";
    let log = desk.log("f2-unplaced-before-placed-contra");

    let (_, turn_a) = desk.start(session, log.named(json!({"prompt": "mend the gate"})));
    log.asks("mend the gate");
    log.says("gate started");

    // First goes-on: unplaced promptless (door shape: `log: None`).
    let (_, wrong) = desk.hook("start", session, json!({"goes_on": true}));
    assert_eq!(wrong, "");
    // Second goes-on: placed named (`log: Some(offset)`, `ask: Named("go on")`).
    let (_, wrong) = desk.hook(
        "start",
        session,
        log.named(json!({"prompt": "go on", "goes_on": true})),
    );
    assert_eq!(wrong, "");

    // Input at the placed goes-on's offset contradicts `Named("go on")` and cuts the turn (d3).
    log.asks("paint the fence");
    log.says("unrelated fence answer");

    let (kept, _) = desk.hook("end", session, log.named(json!({})));
    let own_turn = turn_id_from(&kept);
    assert_ne!(
        own_turn, turn_a,
        "contradicting ask at placed goes-on must not complete open turn"
    );
    let mark_after = fs::read_to_string(desk.mark_path(session)).unwrap();
    assert!(
        mark_after.contains("cut ")
            && mark_after.contains(&ask_digest("paint the fence"))
            && mark_after.contains("cut-log "),
        "Design 05:10 d3: contradicting ask at placed goes-on must cut the open turn:\n{mark_after}"
    );
    let still_a = desk.turn(&turn_a);
    assert_eq!(still_a.end, "Incomplete", "{}", still_a.words);
    assert!(
        !still_a.words.contains("unrelated fence answer"),
        "{}",
        still_a.words
    );
    let done_own = desk.turn(&own_turn);
    assert_eq!(done_own.end, "Complete", "{}", done_own.words);
    assert!(
        done_own.words.contains("unrelated fence answer"),
        "{}",
        done_own.words
    );

    // Reconciliation keeps the opening work before the cut and drops nothing (I1).
    let (shown_next, _) = desk.start(session, log.named(json!({"prompt": "finish"})));
    assert!(told(&shown_next, &turn_a).is_some(), "{shown_next}");
    let closed_a = desk.turn(&turn_a);
    assert_eq!(closed_a.end, "Incomplete", "{}", closed_a.words);
    assert!(closed_a.says(CUT), "{}", closed_a.words);
    assert!(
        closed_a.words.contains("gate started")
            && !closed_a.words.contains("unrelated fence answer"),
        "{}",
        closed_a.words
    );
}

/// Design 05:10 d2 case: opening placed at 0 ("mend the gate"), then an unplaced promptless
/// goes-on (the door's), then a placed named goes-on ("go on"). When the log holds "mend the
/// gate", "go on", and a later foreign ask "paint the fence", the placed goes-on claims "go on",
/// the earlier unplaced goes-on takes NO input after that place, and "paint the fence" cuts.
#[test]
fn an_unplaced_goes_on_written_before_a_placed_one_takes_no_input_after_that_place() {
    let desk = Desk::new();
    let session = "s-d2-unplaced-before-placed-no-after";
    let log = desk.log("d2-unplaced-before-placed-no-after");

    let (_, turn_a) = desk.start(session, log.named(json!({"prompt": "mend the gate"})));
    log.asks_at(&now_rfc3339_ms(), "mend the gate");
    log.says("gate opening work");
    let note_a = desk.note(session, "Gate note d2");

    // Marks in order: unplaced promptless (door), then placed named ("go on").
    let (_, wrong) = desk.hook("start", session, json!({"goes_on": true}));
    assert_eq!(wrong, "");
    let (_, wrong) = desk.hook(
        "start",
        session,
        log.named(json!({"prompt": "go on", "goes_on": true})),
    );
    assert_eq!(wrong, "");

    log.asks_at(&now_rfc3339_ms(), "go on");
    log.says("gate resumed work");
    let note_go = desk.note(session, "Gate resumed note d2");

    thread::sleep(Duration::from_millis(4));
    let cut_at = now_rfc3339_ms();
    thread::sleep(Duration::from_millis(4));

    // Foreign ask after the placed goes-on: the earlier unplaced mark must NOT claim it.
    log.asks_at(&cut_at, "paint the fence");
    log.says("foreign fence work");
    let note_foreign = desk.note(session, "Foreign fence note d2");

    let (kept, _) = desk.hook("end", session, log.named(json!({})));
    let own_turn = turn_id_from(&kept);
    assert_ne!(
        own_turn, turn_a,
        "earlier unplaced goes-on must not claim an input after the later placed goes-on"
    );
    let mark_after = fs::read_to_string(desk.mark_path(session)).unwrap();
    assert!(
        mark_after.contains("cut ")
            && mark_after.contains(&ask_digest("paint the fence"))
            && mark_after.contains("cut-log "),
        "foreign ask after placed goes-on must cut the open turn:\n{mark_after}"
    );
    let done_own = desk.turn(&own_turn);
    assert_eq!(done_own.end, "Complete", "{}", done_own.words);
    assert!(
        done_own.words.contains("foreign fence work"),
        "{}",
        done_own.words
    );
    assert_eq!(
        done_own.wrote(),
        BTreeSet::from([note_foreign]),
        "{}",
        done_own.words
    );

    // Reconciliation closes turn A as cut keeping opening + "go on" work and notes alone.
    let (shown_next, _) = desk.start(session, log.named(json!({"prompt": "finish"})));
    assert!(told(&shown_next, &turn_a).is_some(), "{shown_next}");
    let closed_a = desk.turn(&turn_a);
    assert_eq!(closed_a.end, "Incomplete", "{}", closed_a.words);
    assert!(closed_a.says(CUT), "{}", closed_a.words);
    assert!(
        closed_a.words.contains("gate opening work")
            && closed_a.words.contains("gate resumed work")
            && !closed_a.words.contains("foreign fence work"),
        "{}",
        closed_a.words
    );
    assert_eq!(
        closed_a.wrote(),
        BTreeSet::from([note_a, note_go]),
        "{}",
        closed_a.words
    );
}

/// Finding 2 (case 2): placed goes-ons after an earlier unplaced goes-on are each judged by their
/// own place — completing the turn cleanly with all resumed work and cutting nothing — while a
/// later unclaimed dropped-start ask still cuts after the placed goes-ons.
#[test]
fn placed_goes_ons_after_an_unplaced_one_complete_the_turn_and_cut_nothing() {
    let desk = Desk::new();

    // Arm 1: unplaced promptless + placed #1 + placed #2 -> completes turn A, cuts nothing.
    let session1 = "s-f2-placed-after-unplaced";
    let log1 = desk.log("f2-placed-after-unplaced");
    let (_, turn_a1) = desk.start(session1, log1.named(json!({"prompt": "mend the gate"})));
    log1.asks("mend the gate");
    log1.says("opening words");

    let (_, wrong) = desk.hook("start", session1, json!({"goes_on": true}));
    assert_eq!(wrong, "");
    let (_, wrong) = desk.hook(
        "start",
        session1,
        log1.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
    );
    assert_eq!(wrong, "");
    log1.asks("first resume");
    log1.says("resumed words 1");

    let (_, wrong) = desk.hook(
        "start",
        session1,
        log1.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
    );
    assert_eq!(wrong, "");
    log1.asks("second resume");
    log1.says("resumed words 2");

    let (kept1, wrong1) = desk.hook("end", session1, log1.named(json!({})));
    assert_eq!(wrong1, "", "{kept1}");
    assert_eq!(
        turn_id_from(&kept1),
        turn_a1,
        "placed goes-ons after an unplaced one must complete turn A, not cut it"
    );
    assert!(!desk.mark_path(session1).exists());
    let done1 = desk.turn(&turn_a1);
    assert_eq!(done1.end, "Complete", "{}", done1.words);
    assert!(
        done1.words.contains("opening words")
            && done1.words.contains("resumed words 1")
            && done1.words.contains("resumed words 2"),
        "{}",
        done1.words
    );

    // Arm 2: a dropped-start ask AFTER the placed goes-ons must still cut (the earlier unplaced
    // goes-on must not linger past later placed goes-ons to swallow a dropped-start ask).
    let session2 = "s-f2-placed-after-unplaced-drop";
    let log2 = desk.log("f2-placed-after-unplaced-drop");
    let (_, turn_a2) = desk.start(session2, log2.named(json!({"prompt": "mend the gate"})));
    log2.asks("mend the gate");
    log2.says("opening words 2");

    let (_, wrong) = desk.hook("start", session2, json!({"goes_on": true}));
    assert_eq!(wrong, "");
    let (_, wrong) = desk.hook(
        "start",
        session2,
        log2.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
    );
    assert_eq!(wrong, "");
    log2.asks("first resume 2");
    log2.says("resumed words 2a");
    let (_, wrong) = desk.hook(
        "start",
        session2,
        log2.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
    );
    assert_eq!(wrong, "");
    log2.asks("second resume 2");
    log2.says("resumed words 2b");

    log2.asks("paint the fence");
    log2.says("dropped start answer");

    let (kept_drop, _) = desk.hook("end", session2, log2.named(json!({})));
    assert_ne!(turn_id_from(&kept_drop), turn_a2);
    let (shown_c, _) = desk.start(session2, log2.named(json!({"prompt": "finish"})));
    assert!(told(&shown_c, &turn_a2).is_some(), "{shown_c}");
    let closed_a2 = desk.turn(&turn_a2);
    assert_eq!(closed_a2.end, "Incomplete", "{}", closed_a2.words);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(
        closed_a2.words.contains("opening words 2")
            && closed_a2.words.contains("resumed words 2a")
            && closed_a2.words.contains("resumed words 2b")
            && !closed_a2.words.contains("dropped start answer"),
        "{}",
        closed_a2.words
    );
}

/// Finding 2 (case 3): in a turn whose opening had no place (`open.log = None`), a placed goes-on
/// whose target is at or before the turn's first input (`placed_target <= first`) is skipped just
/// as in `walk_placed`, so later placed goes-on work is never cut off or lost on reconciliation.
#[test]
fn a_goes_on_placed_before_the_first_input_of_a_turn_with_no_opening_place_loses_no_word() {
    let desk = Desk::new();

    // Arm 1: `went_on[0]` placed at byte 0 (`placed_target == Some(0) == first`), `went_on[1]`
    // placed at `inputs[1]`.
    let session1 = "s-f2-no-open-at-first";
    let log1 = desk.log("f2-no-open-at-first");
    let (_, turn_a1) = desk.start(session1, json!({"prompt": "mend the gate"}));
    let (_, wrong) = desk.hook(
        "start",
        session1,
        log1.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
    );
    assert_eq!(wrong, "");
    log1.asks("mend the gate");
    log1.says("opening part words");

    let (_, wrong) = desk.hook(
        "start",
        session1,
        log1.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
    );
    assert_eq!(wrong, "");
    log1.asks("go on");
    log1.says("resumed part words");

    let (shown_b1, turn_b1) =
        desk.start(session1, log1.named(json!({"prompt": "paint the fence"})));
    assert_ne!(turn_b1, turn_a1);
    assert!(told(&shown_b1, &turn_a1).is_some(), "{shown_b1}");
    let closed_a1 = desk.turn(&turn_a1);
    assert_eq!(closed_a1.end, "Incomplete", "{}", closed_a1.words);
    assert!(closed_a1.says(CUT), "{}", closed_a1.words);
    assert!(
        closed_a1.words.contains("opening part words")
            && closed_a1.words.contains("resumed part words"),
        "resumed words must not be dropped when went_on[0] targets <= first:\n{}",
        closed_a1.words
    );

    // Arm 2: `went_on[0]` placed strictly before `first` (`placed_target == Some(0) < first == 1`).
    let session2 = "s-f2-no-open-before-first";
    let log2 = desk.log("f2-no-open-before-first");
    let (_, turn_a2) = desk.start(session2, json!({"prompt": "mend the gate"}));
    let (_, wrong) = desk.hook(
        "start",
        session2,
        log2.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
    );
    assert_eq!(wrong, "");
    log2.asks("older ask");
    log2.says("older reply");
    log2.asks("mend the gate");
    log2.says("opening after older");

    let (_, wrong) = desk.hook(
        "start",
        session2,
        log2.named(json!({"hook_event_name": "SessionStart", "source": "resume"})),
    );
    assert_eq!(wrong, "");
    log2.asks("go on");
    log2.says("resumed after older");

    let (shown_b2, turn_b2) =
        desk.start(session2, log2.named(json!({"prompt": "paint the fence"})));
    assert_ne!(turn_b2, turn_a2);
    assert!(told(&shown_b2, &turn_a2).is_some(), "{shown_b2}");
    let closed_a2 = desk.turn(&turn_a2);
    assert_eq!(closed_a2.end, "Incomplete", "{}", closed_a2.words);
    assert!(closed_a2.says(CUT), "{}", closed_a2.words);
    assert!(
        closed_a2.words.contains("opening after older")
            && closed_a2.words.contains("resumed after older")
            && !closed_a2.words.contains("older reply"),
        "{}",
        closed_a2.words
    );
}

/// Finding 3 (`event_asked_contradicts`): an end's own asked words are compared strictly against
/// the turn's own inputs found in the log (as typed), never against `open.asks` / `open.went_on`;
/// a promptless opening or promptless goes-on is never a wildcard, and an unreadable own input
/// (such as image-only) leaves the end as its own turn.
#[test]
fn a_late_end_whose_ask_is_not_among_the_turns_own_inputs_completes_and_closes_nothing() {
    let desk = Desk::new();

    // Cases 1-4: B is promptless (`SessionStart`) or named (`"paint the fence"`) with a promptless
    // goes-on (unreached resume, unreached door-shape, or reached resume). In every case, A's late
    // `died` and `StopFailure` ends carrying `"asked": "mend the gate"` complete and close nothing.
    for (label, b_promptless, goes_on_mode) in [
        ("promptless-opening", true, None),
        (
            "named-with-unreached-placed-resume",
            false,
            Some(("placed", false)),
        ),
        (
            "named-with-unreached-door-goes-on",
            false,
            Some(("door", false)),
        ),
        (
            "named-with-reached-placed-resume",
            false,
            Some(("placed", true)),
        ),
    ] {
        let session = format!("s-f3-{label}");
        let log = desk.log(&format!("f3-{label}"));

        let (_, turn_a) = desk.start(&session, log.named(json!({"prompt": "mend the gate"})));
        log.asks("mend the gate");
        log.says("gate half mended");

        let b_open = if b_promptless {
            json!({"hook_event_name": "SessionStart", "source": "startup"})
        } else {
            json!({"prompt": "paint the fence"})
        };
        let (shown_b, turn_b) = desk.start(&session, log.named(b_open));
        assert!(told(&shown_b, &turn_a).is_some(), "{label}: {shown_b}");
        log.asks("paint the fence");
        log.says("fence work part 1");

        if let Some((kind, write_resume_input)) = goes_on_mode {
            let ev = if kind == "placed" {
                log.named(json!({"hook_event_name": "SessionStart", "source": "resume"}))
            } else {
                json!({"goes_on": true})
            };
            let (_, wrong) = desk.hook("start", &session, ev);
            assert_eq!(wrong, "", "{label}");
            if write_resume_input {
                log.asks("go on");
                log.says("fence work part 2");
            }
        }
        let note_b = desk.note(&session, &format!("Fence note {label}"));
        let mark_b_before = fs::read_to_string(desk.mark_path(&session)).unwrap();

        for (end_kind, late_event, expected_marker) in [
            (
                "died",
                json!({"asked": "mend the gate", "died": "interrupted"}),
                HARNESS_DIED,
            ),
            (
                "stop-failure",
                json!({"hook_event_name": "StopFailure", "error": "rate_limit", "asked": "mend the gate"}),
                TRANSCRIPT_UNREAD,
            ),
        ] {
            let (out_late, err_late) = desk.hook("end", &session, log.named(late_event));
            assert!(
                out_late.is_empty() && err_late.contains(expected_marker),
                "{label}/{end_kind}: {out_late} {err_late}"
            );
            let late_turn = turn_id_from(&err_late);
            assert_ne!(late_turn, turn_a, "{label}/{end_kind}");
            assert_ne!(
                late_turn, turn_b,
                "{label}/{end_kind}: A's late end must not close B"
            );
            let late_kept = desk.turn(&late_turn);
            assert!(
                late_kept.wrote().is_empty(),
                "{label}/{end_kind}: A's late end must steal no note: {}",
                late_kept.words
            );
            assert!(
                !late_kept.words.contains("fence work part 1"),
                "{label}/{end_kind}: A's late end must not copy B's words: {}",
                late_kept.words
            );
            assert_eq!(
                fs::read_to_string(desk.mark_path(&session)).unwrap(),
                mark_b_before,
                "{label}/{end_kind}: B's open mark must stay untouched"
            );
            let still_b = desk.turn(&turn_b);
            assert_eq!(
                still_b.end, "Incomplete",
                "{label}/{end_kind}: {}",
                still_b.words
            );
            assert!(
                !still_b.words.contains(DIED) && !still_b.words.contains(UNREAD),
                "{label}/{end_kind}: B must not be closed: {}",
                still_b.words
            );
        }

        // B's own end still completes B cleanly with all its work and its note.
        let (kept_b, wrong_b) = desk.hook("end", &session, log.named(json!({})));
        assert_eq!(wrong_b, "", "{label}: {kept_b}");
        assert_eq!(turn_id_from(&kept_b), turn_b, "{label}");
        assert!(!desk.mark_path(&session).exists(), "{label}");
        let done_b = desk.turn(&turn_b);
        assert_eq!(done_b.end, "Complete", "{label}: {}", done_b.words);
        assert!(
            done_b.words.contains("fence work part 1"),
            "{label}: {}",
            done_b.words
        );
        assert_eq!(done_b.wrote(), BTreeSet::from([note_b]), "{label}");
    }

    // Case 5: B's own input in the log is image-only (words cannot be read) -> A's late end with
    // explicit `"asked": "mend the gate"` becomes a turn of its own and closes nothing on B.
    let session_img = "s-f3-image-only";
    let log_img = desk.log("f3-image-only");
    let (_, turn_a_img) = desk.start(
        session_img,
        log_img.named(json!({"prompt": "mend the gate"})),
    );
    log_img.asks("mend the gate");
    log_img.says("gate half mended");
    let (shown_b_img, turn_b_img) = desk.start(
        session_img,
        log_img.named(json!({"hook_event_name": "SessionStart", "source": "startup"})),
    );
    assert!(told(&shown_b_img, &turn_a_img).is_some(), "{shown_b_img}");
    log_img.row(
        "user",
        json!([{"type": "image", "source": {"type": "url", "url": "https://example.invalid/b.png"}}]),
    );
    log_img.says("described the photo");
    let mark_img_before = fs::read_to_string(desk.mark_path(session_img)).unwrap();

    let (_, err_img) = desk.hook(
        "end",
        session_img,
        log_img.named(json!({"asked": "mend the gate", "died": "interrupted"})),
    );
    assert!(err_img.contains(HARNESS_DIED), "{err_img}");
    assert_ne!(turn_id_from(&err_img), turn_b_img);
    assert_eq!(
        fs::read_to_string(desk.mark_path(session_img)).unwrap(),
        mark_img_before
    );
    assert_eq!(desk.turn(&turn_b_img).end, "Incomplete");

    // Case 6: B's own input in the log is a Claude Code wrapped command (`<command-name>/paint</command-name>`):
    // compared as typed (`"/paint"`), so `"/mend"` refuses while `"/paint"` (typed or wrapped) matches.
    let session_wrap = "s-f3-wrapped";
    let log_wrap = desk.log("f3-wrapped");
    let (_, turn_a_wrap) = desk.start(session_wrap, log_wrap.named(json!({"prompt": "/mend"})));
    log_wrap.asks("<command-name>/mend</command-name>");
    log_wrap.says("mend started");
    let (shown_b_wrap, turn_b_wrap) = desk.start(
        session_wrap,
        log_wrap.named(json!({"hook_event_name": "SessionStart", "source": "startup"})),
    );
    assert!(
        told(&shown_b_wrap, &turn_a_wrap).is_some(),
        "{shown_b_wrap}"
    );
    log_wrap.asks("<command-name>/paint</command-name>");
    log_wrap.says("paint started");
    let mark_wrap_before = fs::read_to_string(desk.mark_path(session_wrap)).unwrap();

    for late_ask in ["/mend", "<command-name>/mend</command-name>"] {
        let (_, err_late) = desk.hook(
            "end",
            session_wrap,
            log_wrap.named(json!({"asked": late_ask, "died": "interrupted"})),
        );
        assert_ne!(turn_id_from(&err_late), turn_b_wrap, "{late_ask}");
        assert_eq!(
            fs::read_to_string(desk.mark_path(session_wrap)).unwrap(),
            mark_wrap_before,
            "{late_ask}"
        );
    }
    let (_, err_own) = desk.hook(
        "end",
        session_wrap,
        log_wrap.named(json!({
            "hook_event_name": "StopFailure",
            "error": "rate_limit",
            "asked": "<command-name>/paint</command-name>",
        })),
    );
    assert_eq!(turn_id_from(&err_own), turn_b_wrap, "{err_own}");
    assert!(!desk.mark_path(session_wrap).exists());
}
