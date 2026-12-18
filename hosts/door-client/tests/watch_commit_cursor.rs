//! The commit cursor of `arrivals::ArrivalWatch` against a door that answers each request as it is
//! told: loss and retry, empty kept pages, unreadable turns, invalid replies and a reread signal.

use core_base::{Id, Purpose};
use host_door_client::arrivals::{ArrivalPage, ArrivalWatch};
use host_door_client::keys::{Caller, OwnKey};
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// What the door does with the next request that is no beat.
enum Reply {
    /// A challenge for each name the request asks.
    Challenges,
    /// An answer that names no challenge.
    NoChallenges,
    /// This answer, on one line.
    Line(Value),
    /// This text, on one line.
    Raw(&'static str),
    /// The connection closes with no answer.
    Lost,
}

/// The method that shuts a test door.
const SHUT: &str = "test.shut";

/// A door at a socket of its own. A beat is answered; every other request is kept, in order, and
/// answered by the next reply it was given (when they ran out, its connection closes unanswered).
struct Door {
    _dir: tempfile::TempDir,
    path: PathBuf,
    asked: Arc<Mutex<Vec<Value>>>,
    server: JoinHandle<()>,
}

impl Door {
    fn new(replies: Vec<Reply>) -> Door {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("door");
        let listener = UnixListener::bind(&path).unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);
        let server = std::thread::spawn(move || serve(&listener, replies.into(), &kept));
        Door {
            _dir: dir,
            path,
            asked,
            server,
        }
    }

    /// Shuts the door: what it was asked, beats aside, in order.
    fn shut(self) -> Vec<Value> {
        let mut stream = UnixStream::connect(&self.path).unwrap();
        writeln!(stream, "{}", json!({"method": SHUT})).unwrap();
        drop(stream);
        self.server.join().unwrap();
        self.asked.lock().unwrap().clone()
    }
}

fn serve(listener: &UnixListener, mut replies: VecDeque<Reply>, asked: &Mutex<Vec<Value>>) {
    for stream in listener.incoming() {
        let mut stream = stream.unwrap();
        let mut line = String::new();
        let _ = BufReader::new(&stream).read_line(&mut line);
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let answer = match request["method"].as_str() {
            Some(SHUT) => return,
            Some("beat") => Some(json!({"jsonrpc": "2.0", "id": 0, "result": {}}).to_string()),
            _ => {
                let answer = replies
                    .pop_front()
                    .and_then(|reply| answer(reply, &request));
                asked.lock().unwrap().push(request);
                answer
            }
        };
        if let Some(answer) = answer {
            let _ = writeln!(stream, "{answer}");
        }
    }
}

fn answer(reply: Reply, request: &Value) -> Option<String> {
    let challenges = |names: Vec<String>| {
        let each: Vec<Value> = names
            .iter()
            .map(|name| json!({"call": name, "challenge": challenge(name)}))
            .collect();
        json!({"jsonrpc": "2.0", "id": 1, "result": {"challenges": each}}).to_string()
    };
    match reply {
        Reply::Challenges => Some(challenges(names(request))),
        Reply::NoChallenges => Some(challenges(Vec::new())),
        Reply::Line(line) => Some(line.to_string()),
        Reply::Raw(text) => Some(text.to_string()),
        Reply::Lost => None,
    }
}

/// The names a challenge request asks, in their order.
fn names(request: &Value) -> Vec<String> {
    request["params"]["calls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect()
}

/// The challenge the door hands out for the call `name`: its nonce is the name's own bytes.
fn challenge(name: &str) -> Value {
    let nonce: [u8; 32] = core_base::hex::decode(name).expect("a fresh name is 32 bytes in hex");
    json!({
        "vault": null,
        "machine": Id::of(Purpose::new("test.door.machine"), &[b"door"]).to_hex(),
        "nonce": nonce,
        "at": 0,
    })
}

/// The names `arrived` was told, each once.
fn told(params: &Value) -> HashSet<String> {
    let calls = params["calls"].as_array().unwrap();
    let names: HashSet<String> = calls
        .iter()
        .map(|call| call["call"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names.len(), calls.len());
    names
}

/// One poll of `watch` as `key` at a door that answers the challenge, then `reply` to `arrived`:
/// the page, and the params of `arrived`. Nothing else was asked: ONE challenge of 32 names, then
/// ONE `arrived` with the room, the place, the cursor and those names in their order, each with
/// `key`'s proof over its own challenge.
fn poll(watch: &mut ArrivalWatch, key: &OwnKey, reply: Reply) -> (io::Result<ArrivalPage>, Value) {
    let door = Door::new(vec![Reply::Challenges, reply]);
    let page = watch.poll(&door.path, key);
    let asked = door.shut();
    let methods: Vec<&str> = asked.iter().filter_map(|a| a["method"].as_str()).collect();
    assert_eq!(methods, ["challenge", "arrived"]);
    let names = names(&asked[0]);
    assert_eq!(names.len(), 32);
    let params = asked[1]["params"].clone();
    let fields: HashSet<&str> = params
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(fields, HashSet::from(["room", "place", "after", "calls"]));
    assert_eq!(params["room"], room());
    assert_eq!(params["place"], place());
    assert_eq!(told(&params).len(), 32);
    for (call, name) in params["calls"].as_array().unwrap().iter().zip(&names) {
        assert_eq!(call.as_object().unwrap().len(), 2, "{call}");
        assert_eq!(call["call"], json!(name));
        let caller: Caller = serde_json::from_value(call["as"].clone()).unwrap();
        let challenge: core_people::Challenge = serde_json::from_value(challenge(name)).unwrap();
        assert!(caller.key == key.public() && caller.second.is_none());
        assert!(core_secret::verify(
            &caller.key,
            core_people::proof::PURPOSE_CALLER_PROOF,
            &challenge.message(),
            &caller.signature
        ));
    }
    (page, params)
}

fn room() -> String {
    Id::of(Purpose::new("test.room"), &[b"room"]).to_hex()
}

fn place() -> Value {
    json!({"world": Id::of(Purpose::new("test.world"), &[b"world"]).to_hex()})
}

fn turn(n: u8) -> String {
    Id::of(Purpose::new("test.turn"), &[&[n]]).to_hex()
}

fn result(result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "result": result})
}

fn kept(commit: u64, turns: &[String]) -> Reply {
    Reply::Line(result(
        json!({"commit": commit, "kept": true, "turns": turns}),
    ))
}

fn reread(commit: u64) -> Reply {
    Reply::Line(result(
        json!({"commit": commit, "kept": false, "turns": []}),
    ))
}

fn turns(commit: u64, turns: &[String]) -> ArrivalPage {
    ArrivalPage::Turns {
        commit,
        turns: turns.to_vec(),
    }
}

/// A caller's own key, in a folder of its own.
fn caller() -> (tempfile::TempDir, OwnKey) {
    let dir = tempfile::tempdir().unwrap();
    let key = OwnKey::make(&dir.path().join("seat")).unwrap();
    (dir, key)
}

#[test]
fn a_page_of_turns_keeps_the_wire_order_and_moves_the_cursor_to_its_commit() {
    let (_dir, key) = caller();
    let mut watch = ArrivalWatch::new(&room(), place(), 7);
    assert_eq!(watch.cursor(), 7);
    // In the door's order of receipt, which no sort by id gives.
    let mut ids = vec![turn(1), turn(2), turn(3)];
    ids.sort();
    ids.swap(0, 2);
    let (page, params) = poll(&mut watch, &key, kept(9, &ids));
    assert_eq!(params["after"], 7);
    assert_eq!(page.unwrap(), turns(9, &ids));
    assert_eq!(watch.cursor(), 9);
}

#[test]
fn empty_kept_pages_and_gaps_in_the_commits_move_the_cursor() {
    let (_dir, key) = caller();
    let mut watch = ArrivalWatch::new(&room(), place(), 9);
    // Nothing came in since the cursor: the same commit, no turn.
    let (page, params) = poll(&mut watch, &key, kept(9, &[]));
    assert_eq!(params["after"], 9);
    assert_eq!(page.unwrap(), turns(9, &[]));
    // An empty kept page (none came in, or the caller does not read the room) moves it too.
    let (page, params) = poll(&mut watch, &key, kept(15, &[]));
    assert_eq!(params["after"], 9);
    assert_eq!(page.unwrap(), turns(15, &[]));
    assert_eq!(watch.cursor(), 15);
    // A gap in the commits is taken as it comes.
    let (page, params) = poll(&mut watch, &key, kept(1_000, &[turn(4)]));
    assert_eq!(params["after"], 15);
    assert_eq!(page.unwrap(), turns(1_000, &[turn(4)]));
    assert_eq!(watch.cursor(), 1_000);
}

#[test]
fn unreadable_turns_are_not_counted_and_not_asked_for_again() {
    let (_dir, key) = caller();
    let mut watch = ArrivalWatch::new(&room(), place(), 20);
    // The door names a turn only when the caller's own read gives it: of three that came in, the
    // caller reads the second. The page holds that one, and no count of the others.
    let (page, _) = poll(&mut watch, &key, kept(23, &[turn(2)]));
    assert_eq!(page.unwrap(), turns(23, &[turn(2)]));
    // None it reads: an empty page, and nothing more.
    let (page, params) = poll(&mut watch, &key, kept(26, &[]));
    assert_eq!(params["after"], 23);
    assert_eq!(page.unwrap(), turns(26, &[]));
    // The next poll asks after them, with no read of its own.
    let (page, params) = poll(&mut watch, &key, kept(26, &[]));
    assert_eq!(params["after"], 26);
    assert_eq!(page.unwrap(), turns(26, &[]));
}

#[test]
fn a_reread_signal_keeps_the_cursor_until_a_new_watch_starts_at_its_mark() {
    let (_dir, key) = caller();
    let mut watch = ArrivalWatch::new(&room(), place(), 30);
    let (page, params) = poll(&mut watch, &key, reread(41));
    assert_eq!(params["after"], 30);
    assert_eq!(page.unwrap(), ArrivalPage::Reread { commit: 41 });
    assert_eq!(watch.cursor(), 30);
    // Polled again, the watch asks from where it stood; a reread at that very commit is one too.
    let (page, params) = poll(&mut watch, &key, reread(30));
    assert_eq!(params["after"], 30);
    assert_eq!(page.unwrap(), ArrivalPage::Reread { commit: 30 });
    assert_eq!(watch.cursor(), 30);
    // The caller reads the room back as itself, then watches anew from the mark.
    let mut watch = ArrivalWatch::new(&room(), place(), 41);
    let (page, params) = poll(&mut watch, &key, kept(44, &[turn(5)]));
    assert_eq!(params["after"], 41);
    assert_eq!(page.unwrap(), turns(44, &[turn(5)]));
}

#[test]
fn a_lost_poll_is_asked_again_from_the_last_delivered_mark_with_fresh_names() {
    let (_dir, key) = caller();
    let mut watch = ArrivalWatch::new(&room(), place(), 50);
    // The answer to `arrived` is lost: its connection closes with no line.
    let (page, lost) = poll(&mut watch, &key, Reply::Lost);
    assert!(page.is_err());
    assert_eq!(watch.cursor(), 50);
    // Asked again on a new connection to a new socket: from the same mark, no name told before.
    let (page, again) = poll(&mut watch, &key, kept(52, &[turn(6)]));
    assert_eq!(again["after"], 50);
    assert!(told(&lost).is_disjoint(&told(&again)));
    assert_eq!(page.unwrap(), turns(52, &[turn(6)]));
    // A challenge lost, answered with none, or answered with no JSON: `arrived` is not asked.
    for reply in [Reply::Lost, Reply::NoChallenges, Reply::Raw("no json")] {
        let door = Door::new(vec![reply]);
        assert!(watch.poll(&door.path, &key).is_err());
        let asked = door.shut();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0]["method"], "challenge");
        assert_eq!(watch.cursor(), 52);
    }
    // No door at the path: an I/O error.
    let gone = tempfile::tempdir().unwrap();
    let error = watch.poll(&gone.path().join("door"), &key).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
    assert_eq!(watch.cursor(), 52);
    let (page, params) = poll(&mut watch, &key, kept(53, &[]));
    assert_eq!(params["after"], 52);
    assert_eq!(page.unwrap(), turns(53, &[]));
}

#[test]
fn an_arrived_error_is_refused_with_its_whole_envelope() {
    let (_dir, key) = caller();
    let mut watch = ArrivalWatch::new(&room(), place(), 60);
    for error in [
        json!({"code": -32602, "message": "`room` of arrived is a room's id in hex"}),
        json!({"code": 1, "message": "refused", "data": {"word": "host.door_not_the_owners_side"}}),
    ] {
        let envelope = json!({"jsonrpc": "2.0", "id": 1, "error": error});
        let (page, params) = poll(&mut watch, &key, Reply::Line(envelope.clone()));
        assert_eq!(params["after"], 60);
        assert_eq!(page.unwrap(), ArrivalPage::Refused { answer: envelope });
        assert_eq!(watch.cursor(), 60);
    }
}

#[test]
fn replies_that_do_not_read_are_invalid_data_and_never_move_the_cursor() {
    let (_dir, key) = caller();
    let mut watch = ArrivalWatch::new(&room(), place(), 70);
    let t = turn(7);
    let bare = &t[2..];
    let good = json!({"commit": 71, "kept": true, "turns": [t]});
    let mut lines = vec![
        json!([result(good.clone())]),
        json!({"id": 1, "result": good}),
        json!({"jsonrpc": "1.0", "id": 1, "result": good}),
        json!({"jsonrpc": 2.0, "id": 1, "result": good}),
        json!({"jsonrpc": "2.0", "result": good}),
        json!({"jsonrpc": "2.0", "id": 2, "result": good}),
        json!({"jsonrpc": "2.0", "id": "1", "result": good}),
        json!({"jsonrpc": "2.0", "id": null, "result": good}),
        json!({"jsonrpc": "2.0", "id": 1}),
        json!({"jsonrpc": "2.0", "id": 1, "result": good, "error": {"code": 1, "message": "no"}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": good, "error": null}),
        json!({"jsonrpc": "2.0", "id": 1, "error": "refused"}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"message": "refused"}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1}}),
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": "1", "message": "refused"}}),
    ];
    lines.extend(
        [
            json!(null),
            json!([71, true, [t]]),
            json!({"kept": true, "turns": [t]}),
            json!({"commit": "71", "kept": true, "turns": [t]}),
            json!({"commit": -1, "kept": true, "turns": []}),
            json!({"commit": 71.5, "kept": true, "turns": [t]}),
            json!({"commit": 69, "kept": true, "turns": []}),
            json!({"commit": 69, "kept": false, "turns": []}),
            json!({"commit": 71, "turns": [t]}),
            json!({"commit": 71, "kept": "true", "turns": [t]}),
            json!({"commit": 71, "kept": 1, "turns": [t]}),
            json!({"commit": 71, "kept": true}),
            json!({"commit": 71, "kept": true, "turns": t}),
            json!({"commit": 71, "kept": true, "turns": {"0": t}}),
            json!({"commit": 71, "kept": true, "turns": [7]}),
            json!({"commit": 71, "kept": true, "turns": [null]}),
            json!({"commit": 71, "kept": true, "turns": [t.to_uppercase()]}),
            json!({"commit": 71, "kept": true, "turns": [bare]}),
            json!({"commit": 71, "kept": true, "turns": [format!("00{bare}")]}),
            json!({"commit": 71, "kept": true, "turns": [format!("02{bare}")]}),
            json!({"commit": 71, "kept": true, "turns": [format!("{t}00")]}),
            json!({"commit": 71, "kept": true, "turns": [format!("0x{t}")]}),
            json!({"commit": 71, "kept": true, "turns": [turn(8), t, turn(9), t]}),
            json!({"commit": 71, "kept": false, "turns": [t]}),
            json!({"commit": 70, "kept": true, "turns": [t]}),
        ]
        .map(result),
    );
    let mut replies: Vec<(String, Reply)> = vec![("no json".into(), Reply::Raw("no json"))];
    replies.extend(
        lines
            .into_iter()
            .map(|line| (line.to_string(), Reply::Line(line))),
    );
    for (said, reply) in replies {
        let (page, params) = poll(&mut watch, &key, reply);
        assert!(
            matches!(&page, Err(e) if e.kind() == ErrorKind::InvalidData),
            "{said}: {page:?}"
        );
        assert_eq!(params["after"], 70, "{said}");
        assert_eq!(watch.cursor(), 70, "{said}");
    }
    // The watch reads on from where it stood.
    let (page, params) = poll(&mut watch, &key, Reply::Line(result(good)));
    assert_eq!(params["after"], 70);
    assert_eq!(page.unwrap(), turns(71, &[t]));
    assert_eq!(watch.cursor(), 71);
}

#[test]
fn a_watch_is_its_first_callers_alone() {
    let (_one, key) = caller();
    let (_other, other) = caller();
    let mut watch = ArrivalWatch::new(&room(), place(), 80);
    let (page, _) = poll(&mut watch, &key, kept(81, &[]));
    assert_eq!(page.unwrap(), turns(81, &[]));
    let door = Door::new(Vec::new());
    let error = watch.poll(&door.path, &other).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert!(
        door.shut().is_empty(),
        "nothing is asked for another caller"
    );
    assert_eq!(watch.cursor(), 81);
    let (page, params) = poll(&mut watch, &key, kept(82, &[turn(10)]));
    assert_eq!(params["after"], 81);
    assert_eq!(page.unwrap(), turns(82, &[turn(10)]));
}
