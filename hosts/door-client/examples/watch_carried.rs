//! The local pair's exercise of `arrivals::ArrivalWatch` (row
//! door-client-arrivals-from-commit-cursor): a turn the Owner posts on B, carried in to A, comes
//! to the reader's watch at A's seats' door once. Run by the row's `done.sh` on two temporary
//! hosts of this machine; no installed service.
//!
//! ```text
//! watch_carried <A seats socket> <A reader folder> <place JSON> <room hex> <B program>
//!               <B Owner socket> <B caller folder>
//! ```
//!
//! The watch starts at commit 0; when the door asks for a reread, the reader reads the room back
//! as itself and the watch starts anew at the door's mark: the baseline. B's program, at B's door
//! as the caller of B's folder, reads the room until it reads and posts one turn on the head it
//! read (the forms of `post_on_b` in tools/m3/arrived_count_held_to_roster.sh). A is polled until
//! a page names that turn, at most 90 s, and the polls after it must not name it again. Exit 0
//! with one green line, 1 with the first failure, 2 on a wrong call. No key or proof is printed.

use host_door_client::arrivals::{ArrivalPage, ArrivalWatch};
use host_door_client::{OwnKey, call_as};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long one call of B's program may take, and the room may take to read on B.
const CALL_WAIT: Duration = Duration::from_secs(60);
/// How long B's turn may take to come to the reader's watch at A.
const CARRIED_WAIT: Duration = Duration::from_secs(90);
/// The pause between two polls of A, and between two reads of the room on B.
const PAUSE: Duration = Duration::from_millis(500);
/// The polls after the one that named B's turn: none may name it again.
const POLLS_AFTER: usize = 3;
/// The text of B's turn.
const TEXT: &str = "the watch's line: carried in once";

/// The pair as `done.sh` hands it over.
struct Pair {
    seat_a: PathBuf,
    reader: OwnKey,
    place: Value,
    room: String,
    program_b: PathBuf,
    door_b: PathBuf,
    caller_b: PathBuf,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pair = match pair_of(&args) {
        Ok(pair) => pair,
        Err(why) => {
            eprintln!("watch_carried: {why}");
            eprintln!(
                "usage: watch_carried <A seats socket> <A reader folder> <place JSON> <room hex> \
                 <B program> <B Owner socket> <B caller folder>"
            );
            return ExitCode::from(2);
        }
    };
    match carried_once(&pair) {
        Ok(green) => {
            println!("{green}");
            ExitCode::SUCCESS
        }
        Err(red) => {
            eprintln!("watch_carried: red: {red}");
            ExitCode::FAILURE
        }
    }
}

fn pair_of(args: &[String]) -> Result<Pair, String> {
    let [seat_a, reader, place, room, program_b, door_b, caller_b] = args else {
        return Err(format!("seven arguments, not {}", args.len()));
    };
    Ok(Pair {
        seat_a: seat_a.into(),
        reader: OwnKey::open(Path::new(reader))?,
        place: serde_json::from_str(place).map_err(|e| format!("the place is no JSON: {e}"))?,
        room: room.clone(),
        program_b: program_b.into(),
        door_b: door_b.into(),
        caller_b: caller_b.into(),
    })
}

/// The exercise: its green line, or its first failure.
fn carried_once(pair: &Pair) -> Result<String, String> {
    let (mut watch, how) = baseline(pair)?;
    let baseline = watch.cursor();
    let turn = post_on_b(pair)?;
    let (commit, polls) = wait_for(pair, &mut watch, &turn)?;
    for _ in 0..POLLS_AFTER {
        std::thread::sleep(PAUSE);
        if turns_of(pair, &mut watch)?.contains(&turn) {
            return Err(format!(
                "B's turn {turn} came to the reader's watch again, at commit {}",
                watch.cursor()
            ));
        }
    }
    Ok(format!(
        "watch_carried: green: B's turn {turn} came to the reader's watch at A once, at commit \
         {commit} (baseline {baseline}, {how}; after {polls} polls), and not in the {POLLS_AFTER} \
         polls after it (to commit {})",
        watch.cursor()
    ))
}

/// The reader's watch at A from commit 0; when the door asks for a reread, the reader reads the
/// room back and the watch starts anew at the door's mark, polled once more. The watch, and how
/// its baseline was taken.
fn baseline(pair: &Pair) -> Result<(ArrivalWatch, &'static str), String> {
    let mut watch = ArrivalWatch::new(&pair.room, pair.place.clone(), 0);
    let how = match poll(pair, &mut watch)? {
        ArrivalPage::Turns { .. } => "polled from commit 0",
        ArrivalPage::Reread { commit } => {
            read_back(pair)?;
            watch = ArrivalWatch::new(&pair.room, pair.place.clone(), commit);
            turns_of(pair, &mut watch)?;
            "read back and reseeded at the door's mark"
        }
        ArrivalPage::Refused { answer } => return Err(refused(&answer)),
    };
    Ok((watch, how))
}

/// The reader reads the room back as itself at A's seats' door.
fn read_back(pair: &Pair) -> Result<(), String> {
    let params = format!(
        "{{\"verb\":\"talk.read.room\",\"place\":{},\"args\":{}}}",
        pair.place,
        read_room_args(&pair.room)
    );
    let (answer, _) = call_as(&pair.seat_a, &pair.reader, &params)
        .map_err(|e| format!("the reader's read of the room at A failed: {e}"))?;
    if answer.pointer("/result/answer") == Some(&json!("done")) {
        return Ok(());
    }
    let message = answer.pointer("/error/message").and_then(Value::as_str);
    Err(format!(
        "the reader's read of the room at A was not done: {}",
        message.unwrap_or("no message")
    ))
}

/// `talk.read.room`'s arguments for the room's newest turn, as `post_on_b` writes them.
fn read_room_args(room: &str) -> String {
    format!(
        "{{\"room\":{},\"after\":null,\"rows\":1,\"order\":\"NewestFirst\",\"limit\":0}}",
        json!(room)
    )
}

/// The head of the room as B reads it now: the room is read on B until it reads, at most
/// [`CALL_WAIT`].
fn head_on_b(pair: &Pair) -> Result<Value, String> {
    let until = Instant::now() + CALL_WAIT;
    loop {
        let (page, said) = call_on_b(pair, "talk.read.room", &read_room_args(&pair.room))?;
        if page["answer"] == "done" {
            return Ok(page.pointer("/output/head").cloned().unwrap_or(Value::Null));
        }
        if Instant::now() >= until {
            let secs = CALL_WAIT.as_secs();
            return Err(format!("the room does not read on B in {secs} s: {said}"));
        }
        std::thread::sleep(PAUSE);
    }
}

/// The Owner's one turn on B in the room, posted once on the head B reads now. Its id.
fn post_on_b(pair: &Pair) -> Result<String, String> {
    let head = head_on_b(pair)?;
    let args = format!(
        concat!(
            "{{\"placing\":{{\"room\":{},\"thread\":null,\"head\":{},\"answers\":null,",
            "\"addressed\":[],\"once_for\":null,\"continues\":null,\"regenerates\":null,",
            "\"started_session\":null}},\"parts\":[{{\"text\":{},\"quote\":null}}],",
            "\"end\":\"Complete\",\"level\":null}}"
        ),
        json!(pair.room),
        head,
        json!(TEXT)
    );
    let (posted, said) = call_on_b(pair, "talk.turn.post", &args)?;
    if posted["answer"] != "done" {
        return Err(format!("talk.turn.post on B was not done: {said}"));
    }
    match posted.pointer("/output/turn").and_then(Value::as_str) {
        Some(turn) if is_id(turn) => Ok(turn.to_string()),
        _ => Err(format!("talk.turn.post on B named no turn: {said}")),
    }
}

/// Whether `text` is an id as the door writes one: the lowercase hex of its stored form.
fn is_id(text: &str) -> bool {
    core_base::hex::decode::<33>(text)
        .is_some_and(|stored| core_base::Id::from_stored(&stored).is_some())
}

/// B's program as the caller of B's folder at B's door, `call <verb> --place <place> <args>`, at
/// most [`CALL_WAIT`]: what it printed, as JSON (`null` for none), and a short line of what it
/// said for a failure.
fn call_on_b(pair: &Pair, verb: &str, args: &str) -> Result<(Value, String), String> {
    let mut child = Command::new(&pair.program_b)
        .arg("--as")
        .arg(&pair.caller_b)
        .args(["call", verb, "--place", &pair.place.to_string(), args])
        .env_clear()
        .envs(std::env::var_os("PATH").map(|path| ("PATH", path)))
        .env("ONEIRON_DOOR", &pair.door_b)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("B's program does not start: {e}"))?;
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let ended = ended_within(&mut child, CALL_WAIT);
    let (out, err) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    if !ended {
        return Err(format!(
            "{verb} on B gave no answer in {} s",
            CALL_WAIT.as_secs()
        ));
    }
    let printed: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
    let said = match (err.trim(), printed["answer"].as_str()) {
        ("", Some(answer)) => format!("answered {answer}"),
        ("", None) => "no answer".to_string(),
        (err, _) => err.chars().take(300).collect::<String>().replace('\n', " "),
    };
    Ok((printed, said))
}

/// What a pipe of B's program gives until it closes, read beside the wait.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    })
}

/// Whether `child` ended within `wait`; if not, it is killed.
fn ended_within(child: &mut Child, wait: Duration) -> bool {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// Polls A until a page names B's turn, at most [`CARRIED_WAIT`]: the commit it came at, and the
/// polls it took.
fn wait_for(pair: &Pair, watch: &mut ArrivalWatch, turn: &str) -> Result<(u64, usize), String> {
    let until = Instant::now() + CARRIED_WAIT;
    let mut polls = 0;
    loop {
        polls += 1;
        if turns_of(pair, watch)?.iter().any(|named| named == turn) {
            return Ok((watch.cursor(), polls));
        }
        if Instant::now() >= until {
            return Err(format!(
                "B's turn {turn} did not come to the reader's watch at A in {} s ({polls} polls, \
                 to commit {})",
                CARRIED_WAIT.as_secs(),
                watch.cursor()
            ));
        }
        std::thread::sleep(PAUSE);
    }
}

/// One poll of the reader's watch at A, which must give a page of turns: their ids.
fn turns_of(pair: &Pair, watch: &mut ArrivalWatch) -> Result<Vec<String>, String> {
    match poll(pair, watch)? {
        ArrivalPage::Turns { turns, .. } => Ok(turns),
        ArrivalPage::Reread { commit } => Err(format!(
            "the door at A asked for a reread at {commit}, the watch at commit {}",
            watch.cursor()
        )),
        ArrivalPage::Refused { answer } => Err(refused(&answer)),
    }
}

fn poll(pair: &Pair, watch: &mut ArrivalWatch) -> Result<ArrivalPage, String> {
    watch
        .poll(&pair.seat_a, &pair.reader)
        .map_err(|e| format!("a poll at A's seats' door failed: {e}"))
}

fn refused(answer: &Value) -> String {
    let message = answer.pointer("/error/message").and_then(Value::as_str);
    format!(
        "the door at A refused arrived: {}",
        message.unwrap_or("no message")
    )
}
