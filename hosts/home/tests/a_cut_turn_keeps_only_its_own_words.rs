//! A cut turn keeps only what was said and written up to its cut: never the answer or notes of a
//! later private ask or an ask whose start was dropped, and a private ask closes the open turn by
//! its digest alone.
use host_node::door::DOOR_VAR;
use host_node::hook::{
    CUT, DIED, HARNESS_DIED, INTERRUPTED_TURNS, NOT_KEPT_WHOLE, OPEN_TURNS, REPLY_VIEW_VAR,
    SESSION_VAR, UNREAD, WROTE, utc_text,
};
use proofs_host::program::{Home, Seat, fed, note, said, text, with};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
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
